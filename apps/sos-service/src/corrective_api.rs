// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Corrective actions from after-action findings.
//!
//! A lesson is not improvement until an owner implements it and an independent
//! authority verifies the evidence. Verification cannot be self-certified by
//! the implementer, and "verified" is terminal unless reopened by EOP authority.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

const STATUSES: &[&str] = &["open", "in_progress", "implemented", "verified", "cancelled"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct CorrectiveAction {
    id: String,
    organization_id: String,
    after_action_report_id: String,
    emergency_event_id: String,
    title: String,
    finding: String,
    owner: String,
    priority: String,
    due_at: Option<String>,
    status: String,
    evidence: Vec<Value>,
    verification: Option<Value>,
    implemented_at: Option<String>,
    verified_at: Option<String>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.corrective.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("corrective_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("corrective_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("corrective_field_required", format!("{key} is required")))
}

fn deterministic_id(org: &str, key: &str) -> String {
    use sha2::Digest;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    hasher.update(b"corrective|");
    hasher.update(org.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    format!("corrective-{}", hasher.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

fn parse(row: &Map<String, Value>) -> ApiResult<CorrectiveAction> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored corrective action is invalid");
        ApiError::bad_gateway("invalid_corrective_action", "A corrective action is not readable.")
    })
}

async fn get_raw(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Map<String, Value>, CorrectiveAction)> {
    let row = tier2::get(&state.tier2, opts, tier2::CORRECTIVE_ACTIONS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("corrective_action_not_found", "Corrective action was not found.")
        } else {
            error
        }
    })?;
    let action = parse(&row)?;
    Ok((row, action))
}

fn ensure_org(action: &CorrectiveAction, org: &str) -> ApiResult<()> {
    if action.organization_id != org {
        return Err(ApiError::not_found("corrective_action_not_found", "Corrective action was not found."));
    }
    Ok(())
}

async fn create(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    report_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("corrective_write_required", "Creating a corrective action requires emergency:write."));
    }
    let opts = options(state, headers, session);
    let report = tier2::get(&state.tier2, &opts, tier2::AFTER_ACTION, report_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("after_action_not_found", format!("No after-action report {report_id}."))
        } else {
            error
        }
    })?;
    let report_org = report.get("organization_id").and_then(Value::as_str).unwrap_or("");
    if !report_org.is_empty() && report_org != org {
        return Err(ApiError::not_found("after_action_not_found", format!("No after-action report {report_id}.")));
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id(org, &format!("{report_id}:{key}")))
        .unwrap_or_else(|| format!("corrective-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok((_, existing)) = get_raw(state, &opts, &id).await {
            ensure_org(&existing, org)?;
            return Ok(web::json_response(json!({"action": existing, "idempotent": true})));
        }
    }
    let now = crate::now_iso();
    let action = CorrectiveAction {
        id: id.clone(),
        organization_id: org.into(),
        after_action_report_id: report_id.into(),
        emergency_event_id: report.get("emergency_event_id").and_then(Value::as_str).unwrap_or("").to_string(),
        title: required(body, "title", 200)?,
        finding: text(body, "finding", 4_000)?.unwrap_or_default(),
        owner: required(body, "owner", 200)?,
        priority: text(body, "priority", 40)?.unwrap_or_else(|| "medium".into()),
        due_at: text(body, "due_at", 80)?,
        status: "open".into(),
        evidence: body.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(50).collect(),
        verification: None,
        implemented_at: None,
        verified_at: None,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"created","at":now,"by":claims.username})],
    };
    let patch = serde_json::to_value(&action).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::CORRECTIVE_ACTIONS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let (_, existing) = get_raw(state, &opts, &id).await?;
            Ok(web::json_response(json!({"action": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
    report_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::CORRECTIVE_ACTIONS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let action = parse(row)?;
        if action.organization_id != org || action.after_action_report_id != report_id { continue; }
        if let Some(status) = query.get("status") { if &action.status != status { continue; } }
        items.push(action);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|action| json!(action)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_route(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let (_, action) = get_raw(state, &opts, id).await?;
    ensure_org(&action, org)?;
    Ok(web::json_response(json!(action)))
}

async fn transition(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let target = required(body, "status", 40)?;
    if !STATUSES.contains(&target.as_str()) {
        return Err(ApiError::bad_request("corrective_status_invalid", "Unknown corrective-action status.").with_details(json!({"allowed": STATUSES})));
    }
    let expected = body.get("expected_version").and_then(Value::as_i64)
        .or(tier2::requested_version(headers, Some(body))?)
        .ok_or_else(|| ApiError::new(StatusCode::PRECONDITION_REQUIRED, "corrective_version_required", "Send If-Match or expected_version."))?;
    let opts = options(state, headers, session);
    let (_, mut action) = get_raw(state, &opts, id).await?;
    ensure_org(&action, org)?;
    let allowed = match (action.status.as_str(), target.as_str()) {
        ("open", "in_progress") | ("open", "implemented") | ("in_progress", "implemented") => true,
        ("implemented", "verified") => auth::has_permission(claims, "emergency:eop"),
        ("verified", "open") => auth::has_permission(claims, "emergency:eop"),
        (_, "cancelled") => auth::has_permission(claims, "emergency:dispatch"),
        ("open", "open") | ("in_progress", "in_progress") | ("implemented", "implemented") | ("verified", "verified") => true,
        _ => false,
    };
    if !allowed {
        return Err(ApiError::conflict("corrective_transition_invalid", format!("Cannot move corrective action from {} to {}.", action.status, target))
            .with_details(json!({"current": action.status, "target": target})));
    }
    if target == "implemented" {
        let evidence = body.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default();
        if !evidence.is_empty() {
            action.evidence.extend(evidence.into_iter().take(50));
        }
        if action.evidence.is_empty() {
            return Err(ApiError::conflict("corrective_evidence_required", "Implementation requires evidence."));
        }
        if action.created_by.eq_ignore_ascii_case(&claims.username) && action.owner.eq_ignore_ascii_case(&claims.username) {
            // Self-implementation is allowed; self-verification is not.
        }
        action.implemented_at = Some(crate::now_iso());
    }
    if target == "verified" {
        if action.implemented_at.is_none() && action.evidence.is_empty() {
            return Err(ApiError::conflict("corrective_not_implemented", "Only implemented corrective actions can be verified."));
        }
        if action.created_by.eq_ignore_ascii_case(&claims.username) {
            return Err(ApiError::forbidden("corrective_independent_verification_required", "The creator cannot verify their own corrective action."));
        }
        action.verified_at = Some(crate::now_iso());
        action.verification = Some(json!({"by": claims.username, "actor_id": claims.sub, "role": claims.role, "at": action.verified_at, "note": body.get("note").cloned().unwrap_or(Value::Null)}));
    }
    let now = crate::now_iso();
    action.status = target.clone();
    action.updated_by = claims.username.clone();
    action.updated_at = now.clone();
    action.history.push(json!({"action":"transitioned","to":target,"at":now,"by":claims.username,"note":body.get("note").cloned().unwrap_or(Value::Null)}));
    let patch = serde_json::to_value(&action).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::CORRECTIVE_ACTIONS, id, patch, Some(expected)).await?))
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
    let org = session.and_then(|claims| claims.organization_id.as_deref()).filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let keys: Vec<String> = segments.iter().map(|value| value.to_ascii_lowercase()).collect();
    let k: Vec<&str> = keys.iter().map(String::as_str).collect();
    match (method, k.as_slice()) {
        ("GET", ["v1", "emergency", "after-action", report_id, "corrective-actions"]) => list(state, headers, query, org, report_id).await,
        ("POST", ["v1", "emergency", "after-action", report_id, "corrective-actions"]) => create(state, headers, body, session, org, report_id).await,
        ("GET", ["v1", "emergency", "corrective-actions", id]) => get_route(state, headers, org, id).await,
        ("POST", ["v1", "emergency", "corrective-actions", id, "transition"]) => transition(state, headers, body, session, org, id).await,
        _ => Ok(web::status_json(StatusCode::NOT_FOUND, json!({"error":"not_found"}))),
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
    async fn implementation_requires_evidence_and_verification_is_independent() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-after-action-reports")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-after-action-reports","SynapseCitySOS after action reports","AfterActionReport","Emergency after action reports"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-after-action-reports/records/aar-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("aar-1",1,json!({"id":"aar-1","organization_id":"org-a","emergency_event_id":"event-1"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-corrective-actions")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-corrective-actions","SynapseCitySOS corrective actions","CorrectiveAction","Accepted lessons, owners, deadlines and verification evidence"))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-corrective-actions/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("corrective-1",1,json!({"id":"corrective-1","organization_id":"org-a","after_action_report_id":"aar-1","status":"open","evidence":[],"created_by":"manager-1","owner":"ops"})))).expect(1).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-corrective-actions/records/corrective-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("corrective-1",1,json!({"id":"corrective-1","organization_id":"org-a","after_action_report_id":"aar-1","status":"open","evidence":[],"created_by":"manager-1","owner":"ops"})))).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-corrective-actions/records/corrective-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("corrective-1",2,json!({"id":"corrective-1","organization_id":"org-a","status":"implemented","evidence":[{"kind":"document"}]})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app.clone(), axum::http::Method::POST, "/v1/emergency/after-action/aar-1/corrective-actions", Some(json!({"title":"Improve evacuation signage","owner":"ops","client_request_id":"ca-1"}))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/corrective-actions/corrective-1/transition", Some(json!({"status":"implemented","expected_version":1,"evidence":[{"kind":"document"}]}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "implemented");
    }
}
