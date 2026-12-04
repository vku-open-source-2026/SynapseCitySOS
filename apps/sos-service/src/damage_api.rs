// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! HTTP adapter for versioned damage assessments.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use synapsedx::RequestOptions;

use crate::auth::{self, Claims};
use crate::domain::damage::{self, Actor, DamageAssessment};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

pub async fn handle(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    segments: &[String],
    method: &str,
) -> ApiResult<Response> {
    let keys: Vec<String> = segments
        .iter()
        .map(|value| value.to_ascii_lowercase())
        .collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let organization_id = session
        .and_then(|claims| claims.organization_id.as_deref())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::forbidden(
                "organization_context_required",
                "This session has no verified organization context.",
            )
        })?;
    let now = crate::now_iso();
    if method == "GET"
        && !session
            .map(|claims| auth::has_permission(claims, "emergency:write"))
            .unwrap_or(false)
    {
        return Err(ApiError::forbidden(
            "damage_read_forbidden",
            "Damage assessments are visible only to responders and recovery staff.",
        ));
    }
    match (method, keys.as_slice()) {
        ("GET", ["v1", "emergency", "damage-assessments"]) => {
            list(state, headers, query, session, organization_id).await
        }
        ("POST", ["v1", "emergency", "damage-assessments"]) => {
            create(state, headers, body, session, organization_id, &now).await
        }
        ("GET", ["v1", "emergency", "damage-assessments", "summary"]) => {
            summary(state, headers, query, session, organization_id).await
        }
        ("GET", ["v1", "emergency", "damage-assessments", id]) => {
            get(state, headers, session, id, organization_id).await
        }
        ("POST", ["v1", "emergency", "damage-assessments", id, "verify"]) => {
            verify(state, headers, body, session, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "damage-assessments", id, "dispute"]) => {
            dispute(state, headers, body, session, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "damage-assessments", id, "correct"]) => {
            correct(state, headers, body, session, id, organization_id, &now).await
        }
        ("GET", ["v1", "emergency", "damage-assessments", id, "history"]) => {
            history(state, headers, session, id, organization_id).await
        }
        _ => Ok(web::status_json(
            StatusCode::NOT_FOUND,
            json!({ "error": "not_found", "product": "synapsecity-sos" }),
        )),
    }
}

// Actor needs borrowed strings. The handler uses this owned wrapper so the
// borrow lives for the whole request.
struct OwnedActor {
    username: String,
    role: String,
    id: String,
    admin: bool,
}

impl OwnedActor {
    fn as_actor(&self) -> Actor<'_> {
        Actor {
            username: &self.username,
            role: &self.role,
            id: &self.id,
            admin: self.admin,
        }
    }
}

fn owned_actor(session: Option<&Claims>) -> OwnedActor {
    match session {
        Some(claims) => OwnedActor {
            username: claims.username.clone(),
            role: claims.role.clone(),
            id: claims.sub.clone(),
            admin: auth::has_permission(claims, "emergency:admin"),
        },
        None => OwnedActor {
            username: "service:sos".into(),
            role: "operator".into(),
            id: "service:sos".into(),
            admin: false,
        },
    }
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.damage.write")
}

fn expected_version(headers: &HeaderMap, body: &Map<String, Value>) -> ApiResult<i64> {
    let header = tier2::requested_version(headers, Some(body))?;
    let body_version = body
        .get("expected_version")
        .or_else(|| body.get("expectedVersion"))
        .and_then(Value::as_i64);
    match (header, body_version) {
        (Some(header), Some(body)) if header != body => Err(ApiError::bad_request(
            "version_precondition_mismatch",
            "If-Match and expected_version disagree.",
        )),
        (Some(header), _) => Ok(header),
        (None, Some(body)) => Ok(body),
        (None, None) => Err(ApiError::new(
            StatusCode::PRECONDITION_REQUIRED,
            "damage_version_required",
            "Send If-Match or expected_version before mutating an assessment.",
        )),
    }
}

fn parse(row: &Map<String, Value>) -> ApiResult<DamageAssessment> {
    let mut assessment: DamageAssessment = serde_json::from_value(Value::Object(row.clone()))
        .map_err(|error| {
            tracing::warn!(error = %error, "stored damage assessment is invalid");
            ApiError::bad_gateway(
                "invalid_damage_record",
                "A stored damage assessment is not readable.",
            )
        })?;
    if assessment.id.is_empty() {
        assessment.id = row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
    }
    if assessment.status.is_empty() {
        assessment.status = "provisional".into();
    }
    if assessment.quantity_state.is_empty() {
        assessment.quantity_state = if assessment.quantity.is_some() {
            "known".into()
        } else {
            "unknown".into()
        };
    }
    if assessment.value_state.is_empty() {
        assessment.value_state = if assessment.estimated_value_vnd.is_some() {
            "known".into()
        } else {
            "unknown".into()
        };
    }
    if assessment.organization_id.trim().is_empty() {
        return Err(ApiError::conflict(
            "damage_organization_missing",
            "A stored damage assessment has no authoritative organization binding; it is not exposed until migrated.",
        )
        .with_details(json!({ "record_id": assessment.id })));
    }
    Ok(assessment)
}

fn ensure_damage_org(assessment: &DamageAssessment, organization_id: &str) -> ApiResult<()> {
    if assessment.organization_id != organization_id {
        return Err(not_found(&assessment.id));
    }
    Ok(())
}

fn not_found(id: &str) -> ApiError {
    ApiError::not_found(
        "damage_assessment_not_found",
        format!("Damage assessment {id} was not found."),
    )
}

async fn get_raw(
    state: &AppState,
    opts: &RequestOptions,
    id: &str,
) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, tier2::DAMAGE, id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                not_found(id)
            } else {
                error
            }
        })
}

fn correction_fingerprint(body: &Map<String, Value>) -> String {
    // Stable enough to make identical retries converge; object key ordering is
    // normalized by serializing through serde_json::Value (serde_json maps are
    // ordered deterministically by insertion, so callers should use the same
    // payload shape).
    let digest = Sha256::digest(serde_json::to_vec(body).unwrap_or_default());
    digest.iter().take(20).map(|byte| format!("{byte:02x}")).collect()
}

fn patch(assessment: &DamageAssessment) -> Map<String, Value> {
    serde_json::to_value(assessment)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

async fn write(
    state: &AppState,
    opts: &RequestOptions,
    assessment: &DamageAssessment,
) -> ApiResult<Map<String, Value>> {
    tier2::write(
        &state.tier2,
        opts,
        tier2::DAMAGE,
        patch(assessment),
        Some(&assessment.id),
    )
    .await
}

async fn list(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let rows = tier2::list_all(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        state.config.max_scan_records,
    )
    .await?;
    let mut assessments = Vec::new();
    for row in &rows.items {
        let assessment = parse(row)?;
        if assessment.organization_id == organization_id {
            assessments.push(assessment);
        }
    }
    assessments.retain(|assessment| {
        query
            .get("event_id")
            .or_else(|| query.get("emergency_event_id"))
            .map(|value| &assessment.emergency_event_id == value)
            .unwrap_or(true)
            && query
                .get("category")
                .map(|value| &assessment.category == value)
                .unwrap_or(true)
            && query
                .get("status")
                .map(|value| &assessment.status == value)
                .unwrap_or(true)
    });
    let total = assessments.len();
    let limit = tier2::limit_of(query, 100) as usize;
    let offset = tier2::offset_of(query) as usize;
    let items: Vec<Value> = assessments
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|assessment| {
            json!({
                "id": assessment.id,
                "assessment_code": assessment.assessment_code,
                "emergency_event_id": assessment.emergency_event_id,
                "category": assessment.category,
                "description": assessment.description,
                "status": assessment.status,
                "confidence": assessment.confidence,
                "quantity": assessment.quantity,
                "quantity_state": assessment.quantity_state,
                "unit": assessment.unit,
                "estimated_value_vnd": assessment.estimated_value_vnd,
                "value_state": assessment.value_state,
                "version": assessment.version,
                "supersedes": assessment.supersedes,
                "superseded_by": assessment.superseded_by,
                "duplicate_of": assessment.duplicate_of,
                "reported_at": assessment.reported_at,
                "assessed_at": assessment.assessed_at,
            })
        })
        .collect();
    Ok(web::json_response(json!({
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": rows.truncated,
    })))
}

async fn get(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let assessment = parse(&row)?;
    ensure_damage_org(&assessment, organization_id)?;
    Ok(web::send_record(row))
}

async fn create(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let owned = owned_actor(session);
    let actor = owned.as_actor();
    if !(auth::has_permission(
        session.ok_or_else(|| ApiError::unauthorized("A session is required."))?,
        "emergency:write",
    )) {
        return Err(ApiError::forbidden(
            "damage_write_required",
            "Creating a damage assessment requires emergency:write.",
        ));
    }
    let opts = options(state, headers, session);
    let event_id = body
        .get("emergency_event_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if event_id.is_empty() {
        return Err(ApiError::bad_request(
            "emergency_event_id_required",
            "emergency_event_id is required.",
        ));
    }
    tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found(
                    "emergency_event_not_found",
                    format!("No emergency event {event_id}."),
                )
            } else {
                error
            }
        })?;

    let rows = tier2::list_all(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        state.config.max_scan_records,
    )
    .await?;
    let mut existing = Vec::new();
    for row in &rows.items {
        existing.push(parse(row)?);
    }
    let client_request_id = body
        .get("client_request_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let source_id = body
        .get("source")
        .and_then(Value::as_object)
        .and_then(|source| source.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let category = body.get("category").and_then(Value::as_str).unwrap_or("");
    if let Some(duplicate) = existing.iter().find(|assessment| {
        assessment.emergency_event_id == event_id
            && ((client_request_id.is_some()
                && assessment
                    .metadata
                    .get("client_request_id")
                    .and_then(Value::as_str)
                    == client_request_id)
                || (source_id.is_some()
                    && assessment.category == category
                    && assessment
                        .source
                        .as_ref()
                        .and_then(|source| source.get("id"))
                        .and_then(Value::as_str)
                        == source_id))
    }) {
        return Err(ApiError::conflict(
            "damage_duplicate",
            "A matching damage assessment already exists.",
        )
        .with_details(json!({ "existing_id": duplicate.id })));
    }

    let id = format!("damage-{}", uuid::Uuid::new_v4());
    let mut input = body.clone();
    if let Some(key) = client_request_id {
        let mut metadata = input
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        metadata.insert("client_request_id".into(), json!(key));
        input.insert("metadata".into(), Value::Object(metadata));
    }
    let assessment = damage::new_assessment(&id, organization_id, &input, &actor, now)?;
    let row = write(state, &opts, &assessment).await?;
    Ok(web::created(Value::Object(row)))
}

async fn verify(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:dispatch") {
        return Err(ApiError::forbidden(
            "damage_dispatch_required",
            "Verifying a damage assessment requires emergency:dispatch.",
        ));
    }
    let owned = owned_actor(session);
    let actor = owned.as_actor();
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse(&row)?;
    ensure_damage_org(&current, organization_id)?;
    let updated = damage::verify(&current, body, &actor, now)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        id,
        patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn dispute(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:dispatch") {
        return Err(ApiError::forbidden(
            "damage_dispatch_required",
            "Disputing a damage assessment requires emergency:dispatch.",
        ));
    }
    let owned = owned_actor(session);
    let actor = owned.as_actor();
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse(&row)?;
    ensure_damage_org(&current, organization_id)?;
    let updated = damage::dispute(&current, body, &actor, now)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        id,
        patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

fn correction_id(current: &DamageAssessment, body: &Map<String, Value>) -> String {
    let correction_key = body
        .get("client_request_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| correction_fingerprint(body));
    format!(
        "damage-{}",
        &correction_fingerprint(&{
            let mut map = body.clone();
            map.insert("target".into(), json!(current.id));
            map.insert("correction_key".into(), json!(correction_key));
            map
        })[..40]
    )
}

fn correction_pending_active(pending: &Value, now: &str) -> bool {
    let Some(at) = pending.get("at").and_then(Value::as_str) else {
        return false;
    };
    let (Ok(at), Ok(now)) = (
        chrono::DateTime::parse_from_rfc3339(at),
        chrono::DateTime::parse_from_rfc3339(now),
    ) else {
        // An unparseable marker is treated as stale so an operator is never
        // permanently locked out by a corrupt field.
        return false;
    };
    now.signed_duration_since(at).num_seconds() < 600
}

async fn correct(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let owned = owned_actor(session);
    let actor = owned.as_actor();
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse(&row)?;
    ensure_damage_org(&current, organization_id)?;
    let dispatcher = matches!(actor.role, "operator" | "manager" | "admin");
    if !dispatcher && !current.created_by.eq_ignore_ascii_case(actor.username) {
        return Err(ApiError::forbidden(
            "damage_correction_forbidden",
            "Only the original assessor or a dispatcher may correct this assessment.",
        ));
    }
    let new_id = correction_id(&current, body);
    let record_version = row
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    // Idempotent recovery: the deterministic correction may already exist
    // because a previous attempt created it but could not finish the source
    // CAS. Finish that edge instead of creating another version.
    if let Ok(existing_row) = get_raw(state, &opts, &new_id).await {
        let existing = parse(&existing_row)?;
        if existing.supersedes.as_deref() != Some(current.id.as_str()) {
            return Err(ApiError::conflict(
                "damage_correction_idempotency_conflict",
                "The deterministic correction id belongs to another assessment.",
            ));
        }
        if current.superseded_by.as_deref() == Some(new_id.as_str()) {
            return Ok(web::json_response(json!({
                "assessment": existing_row,
                "previous": row,
                "idempotent": true,
            })));
        }
        if matches!(current.status.as_str(), "superseded" | "archived") {
            return Err(ApiError::conflict(
                "damage_correction_state_conflict",
                "The source assessment is already superseded by another correction.",
            )
            .with_details(json!({ "superseded_by": current.superseded_by })));
        }
        let (_, mut previous) = damage::correct(&current, &new_id, body, &actor, now)?;
        previous.correction_pending = None;
        return match tier2::update_known(
            &state.tier2,
            &opts,
            tier2::DAMAGE,
            id,
            patch(&previous),
            record_version,
        )
        .await
        {
            Ok(updated) => Ok(web::json_response(json!({
                "assessment": existing_row,
                "previous": updated,
                "idempotent": true,
            }))),
            Err(error) => Err(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "damage_correction_partial",
                format!(
                    "The corrected assessment {new_id} exists, but the previous record could not be marked superseded: {}",
                    error.message
                ),
            )
            .with_details(json!({
                "created_id": new_id,
                "previous_id": id,
                "created": existing_row,
            }))),
        };
    }

    // Serialize concurrent corrections on the source record. The marker is
    // durable, bounded by the recovery window, and cleared by the final CAS.
    let pending_is_ours = current
        .correction_pending
        .as_ref()
        .and_then(|pending| pending.get("id"))
        .and_then(Value::as_str)
        == Some(new_id.as_str());
    if let Some(pending) = current.correction_pending.as_ref() {
        if !pending_is_ours && correction_pending_active(pending, now) {
            return Err(ApiError::conflict(
                "damage_correction_in_progress",
                "Another correction of this assessment is in flight; retry after recovery.",
            )
            .with_details(json!({ "pending": pending })));
        }
    }
    let (next, mut previous) = damage::correct(&current, &new_id, body, &actor, now)?;
    previous.correction_pending = None;
    let locked_version = if pending_is_ours {
        // A previous attempt already took the lock and may have created the
        // deterministic correction. Use the current record version so a retry
        // with the pre-lock expected version can finish the operation.
        record_version
    } else {
        let mut lock = Map::new();
        lock.insert(
            "correction_pending".into(),
            json!({ "id": new_id, "at": now, "by": actor.username }),
        );
        let locked = tier2::update(
            &state.tier2,
            &opts,
            tier2::DAMAGE,
            id,
            lock,
            Some(version),
        )
        .await
        .map_err(|error| {
            if error.status == StatusCode::CONFLICT {
                ApiError::conflict(
                    "damage_correction_conflict",
                    "The source assessment changed while the correction was starting; retry with the current version.",
                )
            } else {
                error
            }
        })?;
        locked
            .get("record_version")
            .and_then(Value::as_i64)
            .unwrap_or(version.saturating_add(1))
    };
    let created = match write(state, &opts, &next).await {
        Ok(row) => row,
        Err(error) => {
            let mut cleared = current.clone();
            cleared.correction_pending = None;
            let _ = tier2::update_known(
                &state.tier2,
                &opts,
                tier2::DAMAGE,
                id,
                patch(&cleared),
                locked_version,
            )
            .await;
            return Err(error);
        }
    };
    match tier2::update_known(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        id,
        patch(&previous),
        locked_version,
    )
    .await
    {
        Ok(updated) => Ok(web::json_response(json!({
            "assessment": created,
            "previous": updated,
        }))),
        Err(error) => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "damage_correction_partial",
            format!(
                "The corrected assessment {new_id} was created, but the previous record could not be marked superseded: {}",
                error.message
            ),
        )
        .with_details(json!({
            "created_id": new_id,
            "previous_id": id,
            "created": created,
        }))),
    }
}

async fn history(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let mut chain = Vec::new();
    let mut current = id.to_string();
    let mut seen = std::collections::HashSet::new();
    while !current.is_empty() && seen.insert(current.clone()) && chain.len() < 50 {
        let row = get_raw(state, &opts, &current).await?;
        let assessment = parse(&row)?;
        ensure_damage_org(&assessment, organization_id)?;
        let next = assessment.supersedes.clone();
        chain.push(json!({
            "id": assessment.id,
            "version": assessment.version,
            "status": assessment.status,
            "quantity": assessment.quantity,
            "quantity_state": assessment.quantity_state,
            "estimated_value_vnd": assessment.estimated_value_vnd,
            "value_state": assessment.value_state,
            "history": assessment.history,
            "supersedes": assessment.supersedes,
            "superseded_by": assessment.superseded_by,
        }));
        current = next.unwrap_or_default();
    }
    Ok(web::json_response(json!({
        "assessment_id": id,
        "chain": chain,
        "total": chain.len(),
    })))
}

async fn summary(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let rows = tier2::list_all(
        &state.tier2,
        &opts,
        tier2::DAMAGE,
        state.config.max_scan_records,
    )
    .await?;
    let mut assessments = Vec::new();
    for row in &rows.items {
        let assessment = parse(row)?;
        if assessment.organization_id == organization_id {
            assessments.push(assessment);
        }
    }
    assessments.retain(|assessment| {
        query
            .get("event_id")
            .or_else(|| query.get("emergency_event_id"))
            .map(|value| &assessment.emergency_event_id == value)
            .unwrap_or(true)
    });
    let mut value = damage::summary(&assessments, &crate::now_iso());
    value["truncated"] = json!(rows.truncated);
    Ok(web::json_response(value))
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

    fn state(uri: &str) -> AppState {
        AppState::new(
            Config::for_test(uri),
            Client::new(uri, Credentials::none()).unwrap(),
        )
    }

    fn app(state: AppState) -> Router {
        Router::new().fallback(dispatch).with_state(state)
    }

    fn token(role: &str, username: &str) -> String {
        let config = Config::for_test("http://127.0.0.1:1");
        let user = auth::shell_user(
            username,
            Some(&format!("{username}@example.test")),
            Some(username),
            None,
            role,
        );
        auth::issue_session(
            &config,
            &user,
            auth::SessionExtras {
                auth_source: Some("demo".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .access_token
    }

    async fn call(
        app: Router,
        method: axum::http::Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        let body = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&value).unwrap())
            }
            None => Body::empty(),
        };
        let response = app.oneshot(builder.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    }

    async fn mount_dataset(
        server: &MockServer,
        id: &str,
        name: &str,
        entity: &str,
        description: &str,
        public: bool,
    ) {
        Mock::given(method("GET"))
            .and(path(format!("/v1/capabilities/datasets/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": id,
                "slug": id,
                "name": name,
                "entityType": entity,
                "license": "CC-BY-4.0",
                "public": public,
                "status": "created",
                "description": description,
                "schemaVersion": "1.0.0",
                "createdAt": "2026-11-01T00:00:00.000Z",
                "updatedAt": "2026-11-01T00:00:00.000Z"
            })))
            .mount(server)
            .await;
    }

    fn record(id: &str, version: i64, mut data: Value) -> Value {
        if let Some(object) = data.as_object_mut() {
            object
                .entry("organization_id".to_string())
                .or_insert_with(|| json!("org-a"));
        }
        json!({
            "id": id,
            "version": version,
            "createdAt": "2026-12-03T00:00:00.000Z",
            "updatedAt": "2026-12-03T00:00:00.000Z",
            "data": data
        })
    }

    fn assessment_record(status: &str) -> Value {
        json!({
            "id": "damage-1",
            "emergency_event_id": "event-1",
            "category": "housing",
            "description": "Ten houses damaged",
            "status": status,
            "confidence": "medium",
            "quantity": 10.0,
            "quantity_state": "known",
            "unit": "houses",
            "estimated_value_vnd": 1000.0,
            "value_state": "known",
            "version": 1,
            "created_by": "assessor-1",
            "history": []
        })
    }

    #[tokio::test]
    async fn create_keeps_an_unknown_quantity_as_null() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        mount_dataset(
            &server,
            "sos-emergency-events",
            "SynapseCitySOS emergency events",
            "EmergencyEvent",
            "Emergency event command records",
            true,
        )
        .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-emergency-events/records/event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "event-1",
                1,
                json!({ "id": "event-1", "status": "active" }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [], "total": 0, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "damage-created",
                1,
                json!({
                    "id": "damage-created",
                    "emergency_event_id": "event-1",
                    "category": "housing",
                    "description": "Unknown number of houses",
                    "status": "provisional",
                    "quantity": null,
                    "quantity_state": "unknown"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "assessor-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments",
            Some(&token),
            Some(json!({
                "emergency_event_id": "event-1",
                "category": "housing",
                "description": "Unknown number of houses",
                "quantity": null
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["quantity"], Value::Null);
        assert_eq!(body["quantity_state"], "unknown");
    }

    #[tokio::test]
    async fn responders_cannot_verify_damage_assessments() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                1,
                assessment_record("provisional"),
            )))
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "verifier-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/verify",
            Some(&token),
            Some(json!({ "expected_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "damage_dispatch_required");
    }

    #[tokio::test]
    async fn an_unrelated_responder_cannot_correct_someone_elses_assessment() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                1,
                assessment_record("provisional"),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "unrelated-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(json!({
                "expected_version": 1,
                "quantity": 7,
                "reason": "unverified change"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "damage_correction_forbidden");
    }

    #[tokio::test]
    async fn a_correction_creates_a_new_version_and_marks_the_old_record_superseded() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                1,
                assessment_record("verified"),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "damage-new",
                1,
                json!({
                    "id": "damage-new",
                    "emergency_event_id": "event-1",
                    "category": "housing",
                    "description": "Seven houses damaged",
                    "status": "provisional",
                    "quantity": 7.0,
                    "quantity_state": "known",
                    "version": 2,
                    "supersedes": "damage-1"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                2,
                json!({
                    "id": "damage-1",
                    "status": "superseded",
                    "superseded_by": "damage-new",
                    "quantity": 10.0,
                    "quantity_state": "known"
                }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(json!({
                "expected_version": 1,
                "quantity": 7,
                "description": "Seven houses damaged",
                "reason": "duplicate structure counted twice"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["assessment"]["id"], "damage-new");
        assert_eq!(body["assessment"]["supersedes"], "damage-1");
        assert_eq!(body["previous"]["status"], "superseded");
        assert_eq!(body["previous"]["superseded_by"], "damage-new");
    }

    #[tokio::test]
    async fn a_recent_correction_lock_rejects_a_second_correction_before_any_write() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        let mut data = assessment_record("verified");
        data["correction_pending"] = json!({
            "id": "damage-other",
            "at": crate::now_iso(),
            "by": "dispatch-1"
        });
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                5,
                data,
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(json!({
                "expected_version": 5,
                "quantity": 7,
                "description": "Seven houses damaged",
                "reason": "recount"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "damage_correction_in_progress");
    }

    #[tokio::test]
    async fn a_stale_correction_lock_can_be_taken_over() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        let mut data = assessment_record("verified");
        data["correction_pending"] = json!({
            "id": "damage-abandoned",
            "at": "2020-01-01T00:00:00Z",
            "by": "dispatch-1"
        });
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                5,
                data,
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "damage-taken-over",
                1,
                json!({
                    "id": "damage-taken-over",
                    "emergency_event_id": "event-1",
                    "status": "provisional",
                    "supersedes": "damage-1"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                6,
                json!({
                    "id": "damage-1",
                    "status": "superseded",
                    "superseded_by": "damage-taken-over"
                }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(json!({
                "expected_version": 5,
                "quantity": 7,
                "description": "Seven houses damaged",
                "reason": "recount after stale lock"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["assessment"]["id"], "damage-taken-over");
        assert_eq!(body["previous"]["status"], "superseded");
    }

    #[tokio::test]
    async fn an_existing_deterministic_correction_finishes_the_source_cas_without_creating_another() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        let current_data = assessment_record("verified");
        let current: DamageAssessment = serde_json::from_value(current_data.clone()).unwrap();
        let body_value = json!({
            "client_request_id": "correction-retry-1",
            "expected_version": 5,
            "quantity": 7,
            "description": "Seven houses damaged",
            "reason": "recount"
        });
        let new_id = correction_id(&current, body_value.as_object().unwrap());
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                5,
                current_data,
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!(
                "/v1/capabilities/datasets/sos-damage-assessments/records/{new_id}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                &new_id,
                1,
                json!({
                    "id": new_id,
                    "emergency_event_id": "event-1",
                    "status": "provisional",
                    "supersedes": "damage-1"
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                6,
                json!({
                    "id": "damage-1",
                    "status": "superseded",
                    "superseded_by": new_id
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(body_value),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["idempotent"], true);
        assert_eq!(body["assessment"]["id"], new_id);
        assert_eq!(body["previous"]["status"], "superseded");
    }

    #[tokio::test]
    async fn a_retry_that_already_holds_the_correction_lock_finishes_with_the_current_version() {
        let server = MockServer::start().await;
        mount_dataset(
            &server,
            "sos-damage-assessments",
            "SynapseCitySOS damage assessments",
            "DamageAssessment",
            "Versioned provisional, verified and disputed damage assessments",
            false,
        )
        .await;
        let body_value = json!({
            "client_request_id": "correction-retry-after-lock",
            "expected_version": 5,
            "quantity": 7,
            "description": "Seven houses damaged",
            "reason": "recount"
        });
        let current_data = assessment_record("verified");
        let current_for_id: DamageAssessment =
            serde_json::from_value(current_data.clone()).unwrap();
        let new_id = correction_id(&current_for_id, body_value.as_object().unwrap());
        let mut locked_data = current_data;
        locked_data["correction_pending"] = json!({
            "id": new_id,
            "at": crate::now_iso(),
            "by": "dispatch-1"
        });
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                6,
                locked_data,
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                &new_id,
                1,
                json!({
                    "id": new_id,
                    "emergency_event_id": "event-1",
                    "status": "provisional",
                    "supersedes": "damage-1"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-damage-assessments/records/damage-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "damage-1",
                7,
                json!({
                    "id": "damage-1",
                    "status": "superseded",
                    "superseded_by": new_id
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/damage-assessments/damage-1/correct",
            Some(&token),
            Some(body_value),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["assessment"]["id"], new_id);
        assert_eq!(body["previous"]["status"], "superseded");
    }
}
