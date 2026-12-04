// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Continuous alert classification and incident fusion.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::domain::alerts;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

const ALERT_STATUSES: &[&str] = &["active", "verified", "cancelled", "expired", "archived"];
const MAX_CLASSIFICATION_HISTORY: usize = 200;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Alert {
    id: String,
    organization_id: String,
    emergency_event_id: Option<String>,
    title: String,
    description: String,
    hazard_type: String,
    urgency: String,
    severity: String,
    certainty: String,
    actionability: String,
    geographic_scope: String,
    validity_from: Option<String>,
    validity_until: Option<String>,
    observed_at: Option<String>,
    ingested_at: String,
    population_exposure: Option<f64>,
    vulnerability: Option<Value>,
    official_risk_level: Option<String>,
    requires_verification: bool,
    status: String,
    source: Option<Value>,
    location: Option<Value>,
    observation_ids: Vec<String>,
    incident_cluster_id: Option<String>,
    classification_reasons: Vec<String>,
    classification_history: Vec<Value>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.alert.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("alerts_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("alerts_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("alerts_field_required", format!("{key} is required")))
}

fn version(headers: &HeaderMap, body: &Map<String, Value>) -> ApiResult<i64> {
    let header = tier2::requested_version(headers, Some(body))?;
    let body_version = body.get("expected_version").or_else(|| body.get("expectedVersion")).and_then(Value::as_i64);
    match (header, body_version) {
        (Some(header), Some(body_version)) if header != body_version => Err(ApiError::bad_request("version_precondition_mismatch", "If-Match and expected_version disagree.")),
        (Some(header), _) => Ok(header),
        (None, Some(body_version)) => Ok(body_version),
        (None, None) => Err(ApiError::new(StatusCode::PRECONDITION_REQUIRED, "alerts_version_required", "Send If-Match or expected_version.")),
    }
}

fn deterministic_id(org: &str, key: &str) -> String {
    use sha2::Digest;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    hasher.update(b"alert|");
    hasher.update(org.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    format!("alert-{}", hasher.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

fn number(body: &Map<String, Value>, key: &str) -> Result<Option<f64>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_f64().filter(|value| value.is_finite() && *value >= 0.0).map(Some)
            .ok_or_else(|| ApiError::bad_request("alerts_number_invalid", format!("{key} must be a non-negative number"))),
    }
}

fn parse_alert(row: &Map<String, Value>) -> ApiResult<Alert> {
    let alert: Alert = serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored alert is invalid");
        ApiError::bad_gateway("invalid_alert", "An alert is not readable.")
    })?;
    if alert.organization_id.is_empty() {
        return Err(ApiError::conflict("alerts_organization_missing", "The alert has no organization binding."));
    }
    Ok(alert)
}

async fn get_alert(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Alert, i64)> {
    let row = tier2::get(&state.tier2, opts, tier2::ALERTS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("alert_not_found", "Alert was not found.")
        } else {
            error
        }
    })?;
    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    Ok((parse_alert(&row)?, record_version))
}

fn classification_input(body: &Map<String, Value>) -> Value {
    Value::Object(body.clone())
}

async fn create_alert(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("alerts_write_required", "Creating an alert requires emergency:write."));
    }
    let event_id = text(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    if let Some(event_id) = event_id.as_deref() {
        tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id).await.map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
            } else {
                error
            }
        })?;
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id(org, key)).unwrap_or_else(|| format!("alert-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok((existing, _)) = get_alert(state, &opts, &id).await {
            if existing.organization_id != org {
                return Err(ApiError::not_found("alert_not_found", "Alert was not found."));
            }
            return Ok(web::json_response(json!({"alert": existing, "idempotent": true})));
        }
    }
    let classification = alerts::classify(&classification_input(body));
    // Explicit manager-set dimensions are allowed, but only from the known
    // vocabularies. Official risk level always remains a separate field.
    let urgency = text(body, "urgency", 20)?.unwrap_or(classification.urgency);
    let severity = text(body, "severity", 20)?.unwrap_or(classification.severity);
    let certainty = text(body, "certainty", 20)?.unwrap_or(classification.certainty);
    let actionability = text(body, "actionability", 20)?.unwrap_or(classification.actionability);
    if !alerts::URGENCIES.contains(&urgency.as_str()) || !alerts::SEVERITIES.contains(&severity.as_str())
        || !alerts::CERTAINTIES.contains(&certainty.as_str()) || !alerts::ACTIONABILITY.contains(&actionability.as_str())
    {
        return Err(ApiError::bad_request("alerts_classification_invalid", "Alert classification contains an unknown value."));
    }
    let now = crate::now_iso();
    let mut alert = Alert {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: event_id,
        title: required(body, "title", 200)?,
        description: text(body, "description", 8_000)?.unwrap_or_default(),
        hazard_type: text(body, "hazard_type", 80)?.unwrap_or_else(|| "other".into()),
        urgency,
        severity,
        certainty,
        actionability,
        geographic_scope: text(body, "geographic_scope", 200)?.unwrap_or_default(),
        validity_from: text(body, "validity_from", 80)?,
        validity_until: text(body, "validity_until", 80)?,
        observed_at: text(body, "observed_at", 80)?,
        ingested_at: now.clone(),
        population_exposure: number(body, "population_exposure")?,
        vulnerability: body.get("vulnerability").cloned(),
        official_risk_level: classification.official_risk_level.clone(),
        requires_verification: classification.requires_verification,
        status: "active".into(),
        source: body.get("source").cloned(),
        location: body.get("location").cloned(),
        observation_ids: body.get("observation_ids").and_then(Value::as_array).map(|values| values.iter().filter_map(Value::as_str).map(str::to_string).take(200).collect()).unwrap_or_default(),
        incident_cluster_id: text(body, "incident_cluster_id", 200)?,
        classification_reasons: classification.reasons.clone(),
        classification_history: Vec::new(),
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: Vec::new(),
    };
    alert.classification_history.push(json!({
        "at": now, "by": claims.username,
        "urgency": alert.urgency, "severity": alert.severity, "certainty": alert.certainty,
        "actionability": alert.actionability, "requires_verification": alert.requires_verification,
        "reasons": alert.classification_reasons,
    }));
    alert.history.push(json!({"action":"created","at":now,"by":claims.username}));
    let patch = serde_json::to_value(&alert).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::ALERTS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let (existing, _) = get_alert(state, &opts, &id).await?;
            Ok(web::json_response(json!({"alert": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_alerts(
    state: &AppState,
    _headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
) -> ApiResult<Response> {
    let opts = options(state, &HeaderMap::new(), None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::ALERTS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let alert = parse_alert(row)?;
        if alert.organization_id != org { continue; }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) {
            if alert.emergency_event_id.as_deref() != Some(event.as_str()) { continue; }
        }
        if let Some(status) = query.get("status") { if &alert.status != status { continue; } }
        if let Some(urgency) = query.get("urgency") { if &alert.urgency != urgency { continue; } }
        if let Some(severity) = query.get("severity") { if &alert.severity != severity { continue; } }
        if let Some(certainty) = query.get("certainty") { if &alert.certainty != certainty { continue; } }
        if query.get("requires_verification").and_then(|value| value.parse::<bool>().ok()) == Some(true) && !alert.requires_verification {
            continue;
        }
        items.push(alert);
    }
    items.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|alert| json!(alert)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_alert_route(
    state: &AppState,
    _headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, &HeaderMap::new(), None);
    let (alert, _) = get_alert(state, &opts, id).await?;
    if alert.organization_id != org {
        return Err(ApiError::not_found("alert_not_found", "Alert was not found."));
    }
    Ok(web::json_response(json!(alert)))
}

async fn reclassify_alert(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:dispatch") {
        return Err(ApiError::forbidden("alerts_reclassify_required", "Reclassifying an alert requires emergency:dispatch."));
    }
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let (mut alert, _) = get_alert(state, &opts, id).await?;
    if alert.organization_id != org {
        return Err(ApiError::not_found("alert_not_found", "Alert was not found."));
    }
    if alert.status == "archived" {
        return Err(ApiError::conflict("alert_archived", "Archived alerts cannot be reclassified."));
    }
    if alert.classification_history.len() >= MAX_CLASSIFICATION_HISTORY {
        return Err(ApiError::conflict("alert_history_limit", "The alert classification history limit has been reached."));
    }
    let previous = json!({
        "urgency": alert.urgency, "severity": alert.severity, "certainty": alert.certainty,
        "actionability": alert.actionability, "status": alert.status,
        "official_risk_level": alert.official_risk_level,
    });
    let urgency = text(body, "urgency", 20)?.unwrap_or_else(|| alert.urgency.clone());
    let severity = text(body, "severity", 20)?.unwrap_or_else(|| alert.severity.clone());
    let certainty = text(body, "certainty", 20)?.unwrap_or_else(|| alert.certainty.clone());
    let actionability = text(body, "actionability", 20)?.unwrap_or_else(|| alert.actionability.clone());
    if !alerts::URGENCIES.contains(&urgency.as_str()) || !alerts::SEVERITIES.contains(&severity.as_str())
        || !alerts::CERTAINTIES.contains(&certainty.as_str()) || !alerts::ACTIONABILITY.contains(&actionability.as_str())
    {
        return Err(ApiError::bad_request("alerts_classification_invalid", "Alert classification contains an unknown value."));
    }
    if let Some(official) = text(body, "official_risk_level", 80)? {
        alert.official_risk_level = Some(official);
    }
    let status = text(body, "status", 20)?.unwrap_or_else(|| alert.status.clone());
    if !ALERT_STATUSES.contains(&status.as_str()) {
        return Err(ApiError::bad_request("alerts_status_invalid", "Unknown alert status."));
    }
    if status == "cancelled" && text(body, "reason", 1_000)?.as_deref().unwrap_or("").is_empty() {
        return Err(ApiError::bad_request("alerts_cancel_reason_required", "Cancelling an alert requires a reason."));
    }
    let now = crate::now_iso();
    alert.urgency = urgency;
    alert.severity = severity;
    alert.certainty = certainty;
    alert.actionability = actionability;
    alert.status = status;
    alert.requires_verification = alert.certainty == "low" || alert.certainty == "unknown";
    alert.updated_by = claims.username.clone();
    alert.updated_at = now.clone();
    alert.classification_history.push(json!({
        "at": now, "by": claims.username, "previous": previous,
        "urgency": alert.urgency, "severity": alert.severity, "certainty": alert.certainty,
        "actionability": alert.actionability, "status": alert.status,
        "official_risk_level": alert.official_risk_level,
        "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        "evidence": body.get("evidence").cloned().unwrap_or(Value::Null),
    }));
    alert.history.push(json!({"action":"reclassified","at":now,"by":claims.username,"to":alert.status}));
    let patch = serde_json::to_value(&alert).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::ALERTS, id, patch, Some(expected)).await?))
}

async fn classify_preview(
    _state: &AppState,
    _headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden("alerts_read_required", "Classification preview requires emergency:read."));
    }
    let classification = alerts::classify(&classification_input(body));
    Ok(web::json_response(json!({
        "urgency": classification.urgency,
        "severity": classification.severity,
        "certainty": classification.certainty,
        "actionability": classification.actionability,
        "requires_verification": classification.requires_verification,
        "official_risk_level": classification.official_risk_level,
        "reasons": classification.reasons,
        "engine": "deterministic-rules",
    })))
}

async fn fuse_incidents(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden("alerts_read_required", "Incident fusion requires emergency:read."));
    }
    let observations = body.get("observations").and_then(Value::as_array).cloned().unwrap_or_default();
    if observations.is_empty() {
        return Err(ApiError::bad_request("fusion_observations_required", "observations must be a non-empty array."));
    }
    if observations.len() > 200 {
        return Err(ApiError::bad_request("fusion_observations_too_many", "A fusion request supports at most 200 observations."));
    }
    if observations.iter().any(|value| !value.is_object()) {
        return Err(ApiError::bad_request("fusion_observation_invalid", "Every observation must be an object."));
    }
    let window_minutes = body.get("window_minutes").and_then(Value::as_i64).unwrap_or(30).clamp(1, 360);
    let radius_m = body.get("radius_m").and_then(Value::as_f64).unwrap_or(500.0).clamp(1.0, 5_000.0);
    let fused = alerts::fuse(&observations, window_minutes, radius_m);
    let persist = body.get("persist").and_then(Value::as_bool).unwrap_or(false);
    if !persist {
        return Ok(web::json_response(fused));
    }
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("alerts_write_required", "Persisting incident clusters requires emergency:write."));
    }
    let event_id = text(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    let mut ids: Vec<String> = Vec::new();
    let mut persisted = Vec::new();
    let clusters = fused.get("clusters").and_then(Value::as_array).cloned().unwrap_or_default();
    for cluster in clusters {
        let observation_ids = cluster.get("observation_ids").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut sorted: Vec<String> = observation_ids.iter().filter_map(Value::as_str).map(str::to_string).collect();
        sorted.sort();
        let key = format!("{}:{}", event_id.clone().unwrap_or_default(), sorted.join(","));
        let id = format!("cluster-{}", deterministic_id(org, &key).trim_start_matches("alert-"));
        let input = Map::from_iter([
            ("id".to_string(), json!(id)),
            ("organization_id".to_string(), json!(org)),
            ("emergency_event_id".to_string(), json!(event_id)),
            ("observation_ids".to_string(), json!(sorted)),
            ("size".to_string(), cluster.get("size").cloned().unwrap_or(json!(0))),
            ("hazard_types".to_string(), cluster.get("hazard_types").cloned().unwrap_or(json!([]))),
            ("contains_verified_observation".to_string(), cluster.get("contains_verified_observation").cloned().unwrap_or(json!(false))),
            ("links".to_string(), fused.get("links").cloned().unwrap_or(json!([]))),
            ("reasoning".to_string(), json!("deterministic fusion; human review may split or merge")),
            ("status".to_string(), json!("proposed")),
            ("created_at".to_string(), json!(crate::now_iso())),
            ("updated_at".to_string(), json!(crate::now_iso())),
        ]);
        match tier2::write(&state.tier2, &opts, tier2::INCIDENT_CLUSTERS, input, Some(&id)).await {
            Ok(row) => { ids.push(id); persisted.push(Value::Object(row)); }
            Err(error) if error.code == "record_exists" => { ids.push(id.clone()); persisted.push(json!({"id":id,"idempotent":true})); }
            Err(error) => return Err(error),
        }
    }
    Ok(web::json_response(json!({
        "clusters": persisted,
        "cluster_ids": ids,
        "links": fused.get("links").cloned().unwrap_or(json!([])),
        "nearby_distinct": fused.get("nearby_distinct").cloned().unwrap_or(json!([])),
        "persisted": true,
    })))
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
        ("GET", ["v1", "emergency", "alerts"]) => list_alerts(state, headers, query, org).await,
        ("POST", ["v1", "emergency", "alerts"]) => create_alert(state, headers, body, session, org).await,
        ("POST", ["v1", "emergency", "alerts", "classify"]) => classify_preview(state, headers, body, session).await,
        ("GET", ["v1", "emergency", "alerts", id]) => get_alert_route(state, headers, org, id).await,
        ("POST", ["v1", "emergency", "alerts", id, "reclassify"]) => reclassify_alert(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "incidents", "fuse"]) => fuse_incidents(state, headers, body, session, org).await,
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

    #[tokio::test]
    async fn low_certainty_severe_alert_is_created_and_flagged_for_verification() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-alerts")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-alerts","SynapseCitySOS alerts","Alert","Independent urgency, severity, certainty, exposure and verification state"))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-alerts/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("alert-1",1,json!({"id":"alert-1","organization_id":"org-a","status":"active","severity":"catastrophic","certainty":"low","urgency":"critical","requires_verification":true,"official_risk_level":null})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/alerts", Some(json!({
            "title":"Sạt lở nghiêm trọng","description":"Có thương vong và nhiều người mắc kẹt","hazard_type":"landslide","source_type":"social","certainty":"low","client_request_id":"a-1"
        }))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["urgency"], "critical");
        assert_eq!(body["requires_verification"], true);
    }

    #[test]
    fn official_risk_level_does_not_override_internal_severity() {
        let classification = alerts::classify(&json!({
            "title":"Bão","description":"Bão mạnh cấp 12","hazard_type":"storm",
            "source_type":"official","official_risk_level":"level-3","severity":"severe","certainty":"high"
        }));
        assert_eq!(classification.official_risk_level.as_deref(), Some("level-3"));
        assert_eq!(classification.severity, "severe");
        assert_eq!(classification.urgency, "critical");
    }
}
