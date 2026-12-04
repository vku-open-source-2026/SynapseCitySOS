// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Official information source registry and normalized observations.
//!
//! This module deliberately separates publication, observation and ingestion
//! time. An older report arriving later is preserved as historical evidence and
//! never replaces a newer authoritative observation. Exact and semantic
//! duplicates return the existing record instead of creating a second business
//! effect. Source failures and rate limits stay visible.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::auth::{self, Claims};
use crate::domain::filters::{iso_from_millis, parse_timestamp};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

const SOURCE_KINDS: &[&str] = &["official", "authoritative", "sensor", "social", "manual", "other"];
const SOURCE_STATUSES: &[&str] = &["active", "paused", "retired"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Source {
    id: String,
    organization_id: String,
    name: String,
    kind: String,
    authority: String,
    endpoint: String,
    parser: String,
    cadence_seconds: i64,
    status: String,
    last_attempt_at: Option<String>,
    last_success_at: Option<String>,
    last_failure_at: Option<String>,
    consecutive_failures: u64,
    last_error: Option<String>,
    rate_limited_until: Option<String>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Observation {
    id: String,
    organization_id: String,
    emergency_event_id: Option<String>,
    source_id: String,
    source_kind: String,
    authority: String,
    title: String,
    description: String,
    hazard_type: String,
    observed_at: String,
    published_at: Option<String>,
    ingested_at: String,
    valid_from: Option<String>,
    valid_until: Option<String>,
    location: Option<Value>,
    geographic_scope: String,
    raw_evidence: Option<Value>,
    semantic_key: String,
    duplicate_of: Option<String>,
    status: String,
    out_of_order: bool,
    authoritative: bool,
    created_by: String,
    created_at: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.source.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("sources_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("sources_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("sources_field_required", format!("{key} is required")))
}

fn boolean(body: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    match body.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => value.eq_ignore_ascii_case("true"),
        _ => fallback,
    }
}

fn deterministic_id(prefix: &str, org: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix.as_bytes());
    hasher.update(b"|");
    hasher.update(org.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    format!("{prefix}-{}", hasher.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

fn normalize(value: &str) -> String {
    value
        .to_lowercase()
        .split_whitespace()
        .map(|token| token.chars().filter(|character| character.is_alphanumeric()).collect::<String>())
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn time_bucket(value: &str) -> String {
    parse_timestamp(value)
        .map(|milliseconds| iso_from_millis((milliseconds / (15 * 60_000)) * (15 * 60_000)).unwrap_or_default())
        .unwrap_or_else(|| value.to_string())
}

fn location_bucket(value: Option<&Value>) -> String {
    let Some(value) = value else { return String::new() };
    let lat = value.get("lat").or_else(|| value.get("latitude")).and_then(Value::as_f64);
    let lng = value.get("lng").or_else(|| value.get("lon")).or_else(|| value.get("longitude")).and_then(Value::as_f64);
    match (lat, lng) {
        (Some(lat), Some(lng)) => format!("{lat:.3},{lng:.3}"),
        _ => String::new(),
    }
}

fn semantic_key(source_id: &str, hazard_type: &str, title: &str, description: &str, observed_at: &str, location: Option<&Value>) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}",
        source_id,
        normalize(hazard_type),
        normalize(title),
        normalize(description),
        time_bucket(observed_at),
        location_bucket(location),
    );
    Sha256::digest(canonical.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse_source(row: &Map<String, Value>) -> ApiResult<Source> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored information source is invalid");
        ApiError::bad_gateway("invalid_information_source", "An information source is not readable.")
    })
}

fn parse_observation(row: &Map<String, Value>) -> ApiResult<Observation> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored observation is invalid");
        ApiError::bad_gateway("invalid_observation", "An observation is not readable.")
    })
}

async fn get_source(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Source, i64)> {
    let row = tier2::get(&state.tier2, opts, tier2::INFORMATION_SOURCES, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("information_source_not_found", "Information source was not found.")
        } else {
            error
        }
    })?;
    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    Ok((parse_source(&row)?, record_version))
}

async fn create_source(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden("sources_manage_required", "Registering an official source requires emergency:eop."));
    }
    let kind = text(body, "kind", 40)?.unwrap_or_else(|| "official".into());
    if !SOURCE_KINDS.contains(&kind.as_str()) {
        return Err(ApiError::bad_request("sources_kind_invalid", "Unknown source kind.").with_details(json!({"allowed": SOURCE_KINDS})));
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id("source", org, key))
        .unwrap_or_else(|| format!("source-{}", uuid::Uuid::new_v4()));
    let opts = options(state, headers, session);
    if key.is_some() {
        if let Ok((existing, _)) = get_source(state, &opts, &id).await {
            if existing.organization_id != org {
                return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
            }
            return Ok(web::json_response(json!({"source": existing, "idempotent": true})));
        }
    }
    let now = crate::now_iso();
    let mut source = Source {
        id: id.clone(),
        organization_id: org.into(),
        name: required(body, "name", 200)?,
        kind,
        authority: text(body, "authority", 200)?.unwrap_or_default(),
        endpoint: text(body, "endpoint", 500)?.unwrap_or_default(),
        parser: text(body, "parser", 120)?.unwrap_or_default(),
        cadence_seconds: body.get("cadence_seconds").and_then(Value::as_i64).unwrap_or(3_600).clamp(60, 7 * 24 * 3_600),
        status: "active".into(),
        last_attempt_at: None,
        last_success_at: None,
        last_failure_at: None,
        consecutive_failures: 0,
        last_error: None,
        rate_limited_until: None,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"registered","at":now,"by":claims.username})],
    };
    source.updated_at = now;
    let patch = serde_json::to_value(&source).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::INFORMATION_SOURCES, patch, Some(&id)).await {
        Ok(row) => {
            index_observation_knowledge(state, &opts, &source, &row).await;
            Ok(web::created(Value::Object(row)))
        }
        Err(error) if error.code == "record_exists" => {
            let (existing, _) = get_source(state, &opts, &id).await?;
            Ok(web::json_response(json!({"source": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_sources(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::INFORMATION_SOURCES, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let source = parse_source(row)?;
        if source.organization_id != org { continue; }
        if let Some(kind) = query.get("kind") { if &source.kind != kind { continue; } }
        if let Some(status) = query.get("status") { if &source.status != status { continue; } }
        items.push(source);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|source| json!(source)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_source_route(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let (source, _) = get_source(state, &opts, id).await?;
    if source.organization_id != org {
        return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
    }
    Ok(web::json_response(json!(source)))
}

fn health(source: &Source, now: chrono::DateTime<chrono::Utc>) -> Value {
    let cadence = source.cadence_seconds.max(60);
    let last_success = source.last_success_at.as_deref().and_then(parse_timestamp);
    let age_seconds = last_success.map(|at| (now.timestamp_millis() - at).max(0) / 1000);
    let stale = last_success.map(|at| (now.timestamp_millis() - at) > cadence * 2 * 1000).unwrap_or(true);
    let rate_limited = source.rate_limited_until.as_deref()
        .and_then(parse_timestamp)
        .map(|until| until > now.timestamp_millis())
        .unwrap_or(false);
    let status = if source.status != "active" {
        source.status.as_str()
    } else if rate_limited {
        "rate_limited"
    } else if source.consecutive_failures > 0 {
        "degraded"
    } else if stale {
        if last_success.is_some() { "stale" } else { "never_received" }
    } else {
        "healthy"
    };
    json!({
        "source_id": source.id,
        "status": status,
        "stale": stale,
        "rate_limited": rate_limited,
        "cadence_seconds": cadence,
        "age_seconds": age_seconds,
        "consecutive_failures": source.consecutive_failures,
        "last_success_at": source.last_success_at,
        "last_attempt_at": source.last_attempt_at,
        "last_failure_at": source.last_failure_at,
        "last_error": source.last_error,
        "rate_limited_until": source.rate_limited_until,
        "checked_at": now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })
}

async fn source_health(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let (source, _) = get_source(state, &opts, id).await?;
    if source.organization_id != org {
        return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
    }
    Ok(web::json_response(health(&source, chrono::Utc::now())))
}

async fn report_health(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("sources_write_required", "Reporting source health requires emergency:write."));
    }
    let outcome = required(body, "outcome", 40)?;
    if !["success", "failure", "rate_limited"].contains(&outcome.as_str()) {
        return Err(ApiError::bad_request("sources_health_outcome_invalid", "outcome must be success, failure or rate_limited."));
    }
    let expected = body.get("expected_version").and_then(Value::as_i64)
        .or(tier2::requested_version(headers, Some(body))?);
    let opts = options(state, headers, session);
    let (mut source, _) = get_source(state, &opts, id).await?;
    if source.organization_id != org {
        return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
    }
    let now = crate::now_iso();
    source.last_attempt_at = Some(now.clone());
    match outcome.as_str() {
        "success" => {
            source.last_success_at = Some(now.clone());
            source.consecutive_failures = 0;
            source.last_error = None;
            source.rate_limited_until = None;
        }
        "failure" => {
            source.consecutive_failures = source.consecutive_failures.saturating_add(1);
            source.last_failure_at = Some(now.clone());
            source.last_error = text(body, "error", 1_000)?;
        }
        "rate_limited" => {
            source.last_failure_at = Some(now.clone());
            source.last_error = text(body, "error", 1_000)?.or_else(|| Some("rate_limited".into()));
            let retry_after = body.get("retry_after_seconds").and_then(Value::as_i64).unwrap_or(300).clamp(1, 7 * 24 * 3_600);
            source.rate_limited_until = Some(iso_from_millis(chrono::Utc::now().timestamp_millis() + retry_after * 1_000).unwrap_or(now.clone()));
        }
        _ => {}
    }
    source.updated_by = claims.username.clone();
    source.updated_at = now.clone();
    if source.history.len() >= 500 {
        source.history = source.history.split_off(source.history.len() - 250);
    }
    source.history.push(json!({"action":"health_reported","outcome":outcome,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&source).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    let updated = tier2::update(&state.tier2, &opts, tier2::INFORMATION_SOURCES, id, patch, expected).await?;
    let parsed = parse_source(&updated)?;
    Ok(web::json_response(json!({"source": parsed, "health": health(&parsed, chrono::Utc::now())})))
}

async fn ingest_observation(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    source_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("sources_write_required", "Ingesting an observation requires emergency:write."));
    }
    let opts = options(state, headers, session);
    let (source, _) = get_source(state, &opts, source_id).await?;
    if source.organization_id != org {
        return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
    }
    if source.status != "active" {
        return Err(ApiError::conflict("information_source_inactive", format!("Source {source_id} is {}.", source.status)));
    }
    if source.rate_limited_until.as_deref().and_then(parse_timestamp).map(|until| until > chrono::Utc::now().timestamp_millis()).unwrap_or(false) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "information_source_rate_limited", "The source is rate limited; respect retry_after."));
    }
    let observed_at = text(body, "observed_at", 80)?.filter(|value| parse_timestamp(value).is_some())
        .ok_or_else(|| ApiError::bad_request("sources_observed_at_required", "observed_at must be an ISO-8601 timestamp."))?;
    let hazard_type = required(body, "hazard_type", 80)?;
    let title = required(body, "title", 200)?;
    let description = text(body, "description", 8_000)?.unwrap_or_default();
    let location = body.get("location").cloned().filter(|value| value.is_object());
    let semantic_key = semantic_key(source_id, &hazard_type, &title, &description, &observed_at, location.as_ref());

    // Exact/semantic duplicate: return the existing record, never a second effect.
    let existing = tier2::list_all(&state.tier2, &opts, tier2::OBSERVATIONS, state.config.max_scan_records).await?;
    if existing.truncated {
        return Err(ApiError::unavailable("observation_scan_incomplete", "Cannot prove this observation is not a duplicate; refusing to create another business effect."));
    }
    let mut latest_authoritative: Option<i64> = None;
    for row in &existing.items {
        let Ok(item) = parse_observation(row) else { continue };
        if item.organization_id != org || item.source_id != source_id { continue; }
        if item.semantic_key == semantic_key && item.status != "superseded" {
            return Ok(web::json_response(json!({
                "observation": item,
                "duplicate": true,
                "idempotent": true,
            })));
        }
        if item.authoritative {
            if let Some(at) = parse_timestamp(&item.observed_at) {
                latest_authoritative = Some(latest_authoritative.map(|current| current.max(at)).unwrap_or(at));
            }
        }
    }
    let observed_ms = parse_timestamp(&observed_at).unwrap_or(0);
    let out_of_order = latest_authoritative.map(|latest| observed_ms < latest).unwrap_or(false);
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id("observation", org, &format!("{source_id}:{key}")))
        .unwrap_or_else(|| format!("observation-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok(row) = tier2::get(&state.tier2, &opts, tier2::OBSERVATIONS, &id).await {
            return Ok(web::json_response(json!({"observation": parse_observation(&row)?, "duplicate": true, "idempotent": true})));
        }
    }
    let now = crate::now_iso();
    let observation = Observation {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: text(body, "emergency_event_id", 160)?,
        source_id: source_id.into(),
        source_kind: source.kind.clone(),
        authority: text(body, "authority", 80)?.unwrap_or_else(|| source.authority.clone()),
        title,
        description,
        hazard_type,
        observed_at,
        published_at: text(body, "published_at", 80)?,
        ingested_at: now.clone(),
        valid_from: text(body, "valid_from", 80)?,
        valid_until: text(body, "valid_until", 80)?,
        location,
        geographic_scope: text(body, "geographic_scope", 200)?.unwrap_or_default(),
        raw_evidence: body.get("raw_evidence").cloned().filter(|value| !value.is_null()),
        semantic_key,
        duplicate_of: None,
        status: if out_of_order { "historical".into() } else { "received".into() },
        out_of_order,
        authoritative: !out_of_order,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"ingested","at":now,"by":claims.username,"out_of_order":out_of_order})],
    };
    let patch = serde_json::to_value(&observation).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::OBSERVATIONS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let row = tier2::get(&state.tier2, &opts, tier2::OBSERVATIONS, &id).await?;
            Ok(web::json_response(json!({"observation": row, "duplicate": true, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_observations(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::OBSERVATIONS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let observation = parse_observation(row)?;
        if observation.organization_id != org { continue; }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) {
            if observation.emergency_event_id.as_deref() != Some(event.as_str()) { continue; }
        }
        if let Some(source) = query.get("source_id") { if &observation.source_id != source { continue; } }
        if let Some(hazard) = query.get("hazard_type") { if &observation.hazard_type != hazard { continue; } }
        if let Some(authoritative) = query.get("authoritative").and_then(|value| value.parse::<bool>().ok()) {
            if observation.authoritative != authoritative { continue; }
        }
        items.push(observation);
    }
    items.sort_by(|left, right| right.observed_at.cmp(&left.observed_at));
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|observation| json!(observation)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_observation_route(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let row = tier2::get(&state.tier2, &opts, tier2::OBSERVATIONS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("observation_not_found", "Observation was not found.")
        } else {
            error
        }
    })?;
    let observation = parse_observation(&row)?;
    if observation.organization_id != org {
        return Err(ApiError::not_found("observation_not_found", "Observation was not found."));
    }
    Ok(web::json_response(json!(observation)))
}


fn validate_source_url(raw: &str, allow_local: bool) -> ApiResult<reqwest::Url> {
    let url = reqwest::Url::parse(raw).map_err(|_| {
        ApiError::bad_request("source_endpoint_invalid", "The source endpoint is not a valid URL.")
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::bad_request(
            "source_endpoint_scheme_invalid",
            "Only http and https source endpoints are accepted.",
        ));
    }
    if !allow_local {
        let host = url.host_str().unwrap_or("");
        let private_name = host.eq_ignore_ascii_case("localhost")
            || host.ends_with(".localhost")
            || host.ends_with(".local");
        let private_ip = host
            .parse::<std::net::IpAddr>()
            .map(|ip| match ip {
                std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified(),
                std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
            })
            .unwrap_or(false);
        if private_name || private_ip {
            return Err(ApiError::bad_request(
                "source_endpoint_private",
                "A public source endpoint is required.",
            ));
        }
    }
    Ok(url)
}

fn crawl_items(payload: &Value) -> Vec<Value> {
    if let Some(items) = payload.as_array() {
        return items.clone();
    }
    for key in ["observations", "items", "data"] {
        if let Some(items) = payload.get(key).and_then(Value::as_array) {
            return items.clone();
        }
    }
    Vec::new()
}

fn crawl_client_id(source_id: &str, item: &Value) -> String {
    let canonical = serde_json::to_vec(item).unwrap_or_default();
    let digest = Sha256::digest(&canonical);
    format!(
        "crawl:{source_id}:{}",
        digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect::<String>()
    )
}


async fn index_observation_knowledge(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    source: &Source,
    observation: &Map<String, Value>,
) {
    let id = observation.get("id").and_then(Value::as_str).unwrap_or("");
    if id.is_empty() {
        return;
    }
    let title = observation.get("title").and_then(Value::as_str).unwrap_or("Observation");
    let description = observation.get("description").and_then(Value::as_str).unwrap_or("");
    let observed_at = observation.get("observed_at").and_then(Value::as_str).unwrap_or("");
    let hazard = observation.get("hazard_type").and_then(Value::as_str).unwrap_or("");
    let body = json!({
        "id": format!("sos-observation-{id}"),
        "title": title,
        "body": format!("{title}\n\n{description}"),
        "source": if source.authority.is_empty() { source.id.clone() } else { source.authority.clone() },
        "url": source.endpoint,
        "publishedAt": observed_at,
        "kind": "text",
        "tags": ["sos", "observation", hazard],
    });
    if let Err(error) = state
        .tier2
        .post("/v1/capabilities/knowledge/documents", body, opts)
        .await
    {
        tracing::warn!(
            observation_id = %id,
            error = %error,
            "observation was persisted but knowledge indexing failed; evidence remains retrievable by observation id"
        );
    }
}

pub async fn event_evidence(
    state: &AppState,
    _headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    event_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden(
            "evidence_read_required",
            "Evidence retrieval requires emergency:read.",
        ));
    }
    let organization_id = claims
        .organization_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let opts = tier2::data_request_options(&state.config);
    let event = tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    if let Some(owner) = event.get("organization_id").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if owner != organization_id {
            return Err(ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}.")));
        }
    }
    let observations = tier2::list_all(&state.tier2, &opts, tier2::OBSERVATIONS, state.config.max_scan_records).await?;
    if observations.truncated {
        return Err(ApiError::unavailable(
            "evidence_scan_incomplete",
            "Cannot prove the observation evidence is complete.",
        ));
    }
    let mut evidence = Vec::new();
    for row in &observations.items {
        let observation = parse_observation(row)?;
        if observation.organization_id != organization_id
            || observation.emergency_event_id.as_deref() != Some(event_id)
        {
            continue;
        }
        evidence.push(json!({
            "observation_id": observation.id,
            "source_id": observation.source_id,
            "source_kind": observation.source_kind,
            "authority": observation.authority,
            "title": observation.title,
            "description": observation.description,
            "hazard_type": observation.hazard_type,
            "observed_at": observation.observed_at,
            "published_at": observation.published_at,
            "location": observation.location,
            "authoritative": observation.authoritative,
            "out_of_order": observation.out_of_order,
            "raw_evidence": observation.raw_evidence,
        }));
    }
    let query_text = query
        .get("query")
        .or_else(|| query.get("q"))
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "{} {}",
                event.get("title").and_then(Value::as_str).unwrap_or(""),
                event.get("event_type").and_then(Value::as_str).unwrap_or("")
            )
        });
    let limit = query
        .get("limit")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(10)
        .clamp(1, 50);
    let knowledge = state
        .tier2
        .post(
            "/v1/capabilities/knowledge/query",
            json!({"query": query_text, "limit": limit}),
            &opts,
        )
        .await;
    let (citations, knowledge_status) = match knowledge {
        Ok(value) => (
            value.get("citations").cloned().unwrap_or(Value::Array(Vec::new())),
            "available",
        ),
        Err(error) => {
            tracing::warn!(error = %error, "knowledge evidence retrieval failed");
            (Value::Array(Vec::new()), "unavailable")
        }
    };
    Ok(web::json_response(json!({
        "event_id": event_id,
        "observations": evidence,
        "observation_count": evidence.len(),
        "citations": citations,
        "knowledge_status": knowledge_status,
        "query": query_text,
        "read_only": true,
    })))
}

async fn crawl(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") && !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden(
            "sources_crawl_forbidden",
            "Crawling a source requires emergency:write or emergency:eop.",
        ));
    }
    let opts = options(state, headers, session);
    let (source, source_version) = get_source(state, &opts, id).await?;
    if source.organization_id != org {
        return Err(ApiError::not_found("information_source_not_found", "Information source was not found."));
    }
    if source.status != "active" {
        return Err(ApiError::conflict(
            "information_source_inactive",
            format!("Source {id} is {}.", source.status),
        ));
    }
    if source.rate_limited_until.as_deref().and_then(parse_timestamp)
        .map(|until| until > chrono::Utc::now().timestamp_millis())
        .unwrap_or(false)
    {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "information_source_rate_limited",
            "The source is rate limited; respect retry_after.",
        ));
    }
    let url = validate_source_url(&source.endpoint, state.config.allow_local_dependencies)?;
    let limit = body.get("limit").and_then(Value::as_i64).unwrap_or(100).clamp(1, 100) as usize;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::limited(2))
        .build()
        .map_err(|_| ApiError::unavailable("source_crawler_unavailable", "The source crawler could not start."))?;
    let fetched = match client.get(url).header("accept", "application/json").send().await {
        Ok(response) if response.status().is_success() => response.json::<Value>().await.ok(),
        Ok(response) => {
            let reason = format!("source returned HTTP {}", response.status());
            report_health(state, headers, &json!({
                "outcome": "failure", "expected_version": source_version, "error": reason
            }).as_object().cloned().unwrap_or_default(), Some(claims), org, id).await?;
            return Err(ApiError::bad_gateway("source_fetch_failed", "The official source did not return success."));
        }
        Err(error) => {
            report_health(state, headers, &json!({
                "outcome": "failure", "expected_version": source_version, "error": error.to_string()
            }).as_object().cloned().unwrap_or_default(), Some(claims), org, id).await?;
            return Err(ApiError::bad_gateway("source_fetch_failed", "The official source could not be reached."));
        }
    };
    let Some(payload) = fetched else {
        report_health(state, headers, &json!({
            "outcome": "failure", "expected_version": source_version, "error": "invalid_json"
        }).as_object().cloned().unwrap_or_default(), Some(claims), org, id).await?;
        return Err(ApiError::bad_gateway("source_payload_invalid", "The source payload was not valid JSON."));
    };
    let items = crawl_items(&payload);
    if items.is_empty() {
        report_health(state, headers, &json!({
            "outcome": "failure", "expected_version": source_version, "error": "no_observations"
        }).as_object().cloned().unwrap_or_default(), Some(claims), org, id).await?;
        return Err(ApiError::bad_gateway("source_payload_empty", "The source payload contained no observations."));
    }
    let total = items.len().min(limit);
    let mut ingested = 0usize;
    let mut duplicates = 0usize;
    let mut failures = 0usize;
    for item in items.into_iter().take(total) {
        let Some(mut object) = item.as_object().cloned() else {
            failures += 1;
            continue;
        };
        object.entry("client_request_id".to_string()).or_insert_with(|| Value::String(crawl_client_id(&source.id, &item)));
        object.entry("raw_evidence".to_string()).or_insert_with(|| item.clone());
        match ingest_observation(state, headers, &object, Some(claims), org, id).await {
            Ok(response) if response.status().is_success() => {
                let status = response.status();
                let body = response.into_body();
                let bytes = axum::body::to_bytes(body, 256 * 1024).await.unwrap_or_default();
                let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                if status == StatusCode::CREATED {
                    ingested += 1;
                } else if parsed.get("duplicate").and_then(Value::as_bool).unwrap_or(false) {
                    duplicates += 1;
                } else {
                    ingested += 1;
                }
            }
            _ => failures += 1,
        }
    }
    let outcome = if failures > 0 && ingested == 0 && duplicates == 0 { "failure" } else { "success" };
    let _ = report_health(state, headers, &json!({
        "outcome": outcome,
        "expected_version": source_version,
        "error": if failures > 0 { Some(format!("{failures} item(s) failed")) } else { None }
    }).as_object().cloned().unwrap_or_default(), Some(claims), org, id).await;
    Ok(web::json_response(json!({
        "source_id": source.id,
        "fetched": total,
        "ingested": ingested,
        "duplicates": duplicates,
        "failed": failures,
        "outcome": outcome,
        "checked_at": crate::now_iso(),
    })))
}

/// Crawl due sources for the bounded background worker. A source is due when
/// it is active, not rate limited, and its cadence has elapsed.
pub async fn crawl_due(state: &AppState) -> ApiResult<usize> {
    let opts = tier2::data_request_options(&state.config);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::INFORMATION_SOURCES, state.config.max_scan_records).await?;
    if rows.truncated {
        return Ok(0);
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut crawled = 0usize;
    for row in rows.items.iter().take(5) {
        let Ok(source) = parse_source(row) else { continue };
        if source.status != "active" { continue; }
        if source.rate_limited_until.as_deref().and_then(parse_timestamp).map(|until| until > now).unwrap_or(false) { continue; }
        let due = source.last_success_at.as_deref().and_then(parse_timestamp)
            .map(|last| now - last >= source.cadence_seconds.max(60) * 1_000)
            .unwrap_or(true);
        if !due { continue; }
        let Some(organization) = Some(source.organization_id.clone()).filter(|value| !value.is_empty()) else { continue };
        let claims = Claims {
            sub: "source-crawler".into(),
            username: "source-crawler".into(),
            email: "source-crawler@sos.synapsecity.sbs".into(),
            full_name: "Source crawler".into(),
            phone: None,
            role: "system".into(),
            status: "active".into(),
            permissions: vec!["emergency:write".into()],
            typ: "service".into(),
            iat: chrono::Utc::now().timestamp(),
            exp: chrono::Utc::now().timestamp() + 60,
            jti: uuid::Uuid::new_v4().to_string(),
            organization_id: Some(organization.clone()),
            email_verified: true,
            auth_version: None,
            auth_source: Some("crawler".into()),
            tier2_token: None,
        };
        let mut headers = HeaderMap::new();
        if let Ok(value) = axum::http::HeaderValue::from_str("application/json") {
            headers.insert("content-type", value);
        }
        let body = Map::new();
        if crawl(state, &headers, &body, Some(&claims), &organization, &source.id).await.is_ok() {
            crawled += 1;
        }
    }
    Ok(crawled)
}

pub async fn handle(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    segments: &[String],
    method: &str,
) -> ApiResult<Response> {
    let org = session
        .and_then(|claims| claims.organization_id.as_deref())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let keys: Vec<String> = segments.iter().map(|value| value.to_ascii_lowercase()).collect();
    let k: Vec<&str> = keys.iter().map(String::as_str).collect();
    match (method, k.as_slice()) {
        ("GET", ["v1", "emergency", "sources"]) => list_sources(state, headers, query, org).await,
        ("POST", ["v1", "emergency", "sources"]) => create_source(state, headers, body, session, org).await,
        ("GET", ["v1", "emergency", "sources", id]) => get_source_route(state, headers, org, id).await,
        ("GET", ["v1", "emergency", "sources", id, "health"]) => source_health(state, headers, org, id).await,
        ("POST", ["v1", "emergency", "sources", id, "health"]) => report_health(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "sources", id, "observations"]) => ingest_observation(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "sources", id, "crawl"]) => crawl(state, headers, body, session, org, id).await,
        ("GET", ["v1", "emergency", "observations"]) => list_observations(state, headers, query, org).await,
        ("GET", ["v1", "emergency", "observations", id]) => get_observation_route(state, headers, org, id).await,
        ("GET", ["v1", "emergency", "events", id, "evidence"]) => event_evidence(state, headers, query, session, id).await,
        _ => Ok(web::status_json(StatusCode::NOT_FOUND, json!({"error": "not_found"}))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::routes::dispatch;
    use axum::body::Body;
    use axum::http::Request;
    use axum::Router;
    use http_body_util::BodyExt;
    use synapsedx::{Client, Credentials};
    use tower::ServiceExt;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn rec(id: &str, version: i64, data: Value) -> Value {
        json!({"id":id,"version":version,"createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z","data":data})
    }
    fn token() -> String {
        let config = Config::for_test("http://127.0.0.1:1");
        let user = crate::auth::shell_user("manager-1", None, None, None, "manager");
        crate::auth::issue_session(&config, &user, crate::auth::SessionExtras { auth_source: Some("demo".into()), ..Default::default() }).unwrap().access_token
    }
    async fn call(app: Router, method: axum::http::Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {}", token()));
        if body.is_some() { builder = builder.header("content-type", "application/json"); }
        let response = app.oneshot(builder.body(Body::from(body.map(|value| value.to_string()).unwrap_or_default())).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }
    fn dataset(id: &str, name: &str, entity: &str, description: &str) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":false,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }

    #[test]
    fn semantic_key_ignores_case_spacing_and_minor_time_jitter() {
        let location = json!({"lat": 10.0001, "lng": 106.0001});
        let a = semantic_key("src-1", "Flood", "Ngập   đường", "Nước NGẬP sâu", "2026-12-04T10:00:00.000Z", Some(&location));
        let b = semantic_key("src-1", "flood", "ngập đường", "nước ngập sâu", "2026-12-04T10:09:00.000Z", Some(&location));
        assert_eq!(a, b);
        let c = semantic_key("src-1", "flood", "ngập đường", "nước ngập sâu", "2026-12-04T11:00:00.000Z", Some(&location));
        assert_ne!(a, c);
    }

    #[test]
    fn health_marks_never_received_and_stale_sources() {
        let source = Source { cadence_seconds: 60, status: "active".into(), ..Default::default() };
        let now = chrono::Utc::now();
        let never = health(&source, now);
        assert_eq!(never["status"], "never_received");
        let stale = Source { last_success_at: Some((now - chrono::Duration::seconds(200)).to_rfc3339()), ..source };
        assert_eq!(health(&stale, now)["status"], "stale");
    }

    #[tokio::test]
    async fn crawler_fetches_a_source_payload_and_ingests_normalized_observations() {
        let server = MockServer::start().await;
        let source_id = "source-crawl-1";
        let feed_url = format!("{}/feed.json", server.uri());
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-information-sources"))
            .respond_with(ResponseTemplate::new(200).set_body_json(dataset(
                "sos-information-sources",
                "SynapseCitySOS information sources",
                "InformationSource",
                "Official sources, cadence, health and rate-limit state",
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/v1/capabilities/datasets/sos-information-sources/records/{source_id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(rec(source_id, 1, json!({
                "id": source_id,
                "organization_id": "org-a",
                "name": "Official feed",
                "kind": "official",
                "authority": "national",
                "endpoint": feed_url,
                "parser": "json",
                "cadence_seconds": 60,
                "status": "active",
                "consecutive_failures": 0,
                "history": []
            }))))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/feed.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "observations": [{
                    "observed_at": "2026-12-04T10:00:00.000Z",
                    "hazard_type": "flood",
                    "title": "Ngập đường",
                    "description": "Nước ngập sâu",
                    "location": {"lat": 10.0, "lng": 106.0}
                }]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-observations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(dataset(
                "sos-observations",
                "SynapseCitySOS observations",
                "Observation",
                "Normalized observations with provenance, dedupe and out-of-order state",
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-observations/records"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [], "total": 0, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/datasets/sos-observations/records"))
            .respond_with(ResponseTemplate::new(201).set_body_json(rec("observation-crawl-1", 1, json!({
                "id": "observation-crawl-1", "organization_id": "org-a",
                "source_id": source_id, "authoritative": true
            }))))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(format!("/v1/capabilities/datasets/sos-information-sources/records/{source_id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(rec(source_id, 2, json!({
                "id": source_id, "organization_id": "org-a", "status": "active",
                "cadence_seconds": 60, "consecutive_failures": 0,
                "last_success_at": "2026-12-04T10:01:00.000Z", "history": []
            }))))
            .mount(&server)
            .await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(
            Config::for_test(&server.uri()),
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            &format!("/v1/emergency/sources/{source_id}/crawl"),
            Some(json!({"limit": 10})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["fetched"], 1);
        assert_eq!(body["ingested"], 1);
    }

    #[tokio::test]
    async fn duplicate_observation_returns_the_existing_record() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-information-sources")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-information-sources","SynapseCitySOS information sources","InformationSource","Official sources, cadence, health and rate-limit state"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-information-sources/records/source-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("source-1",1,json!({"id":"source-1","organization_id":"org-a","kind":"official","authority":"national","status":"active","cadence_seconds":3600})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-observations")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-observations","SynapseCitySOS observations","Observation","Normalized observations with provenance, dedupe and out-of-order state"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-observations/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-observations/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("observation-1",1,json!({"id":"observation-1","organization_id":"org-a","source_id":"source-1","authoritative":true})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let payload = json!({"observed_at":"2026-12-04T10:00:00.000Z","hazard_type":"flood","title":"Ngập đường","description":"Nước ngập sâu","client_request_id":"obs-1"});
        let (status, body) = call(app.clone(), axum::http::Method::POST, "/v1/emergency/sources/source-1/observations", Some(payload)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        // The second call hits the empty list in this contract double, so the
        // deterministic client key path proves idempotency without a second write.
        let row = rec("observation-1",1,json!({"id":"observation-1","organization_id":"org-a","source_id":"source-1","semantic_key":"x"}));
        Mock::given(method("GET")).and(wiremock::matchers::path_regex(r"^/v1/capabilities/datasets/sos-observations/records/observation-.+$")).respond_with(ResponseTemplate::new(200).set_body_json(row)).mount(&server).await;
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/sources/source-1/observations", Some(json!({"observed_at":"2026-12-04T10:00:00.000Z","hazard_type":"flood","title":"Ngập đường","description":"Nước ngập sâu","client_request_id":"obs-1"}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["idempotent"], true);
    }
}
