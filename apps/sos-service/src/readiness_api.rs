// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Preparedness readiness HTTP adapter.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use synapsedx::RequestOptions;

use crate::auth::{self, Claims};
use crate::domain::readiness::{self, Actor, ReadinessItem};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.readiness.write")
}

fn actor(session: Option<&Claims>) -> Actor<'_> {
    match session {
        Some(claims) => Actor {
            username: &claims.username,
            role: &claims.role,
            id: &claims.sub,
            organization_id: claims.organization_id.as_deref().unwrap_or(""),
        },
        None => Actor {
            username: "system",
            role: "system",
            id: "system",
            organization_id: "",
        },
    }
}

fn parse(row: &Map<String, Value>) -> ApiResult<ReadinessItem> {
    let item: ReadinessItem = serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(error = %error, "stored readiness record is invalid");
        ApiError::bad_gateway("invalid_readiness_record", "A readiness record is not readable.")
    })?;
    if item.organization_id.trim().is_empty() {
        return Err(ApiError::conflict(
            "readiness_organization_missing",
            "The readiness record has no authoritative organization binding.",
        ));
    }
    Ok(item)
}

fn ensure_org(item: &ReadinessItem, organization_id: &str) -> ApiResult<()> {
    if item.organization_id != organization_id {
        return Err(ApiError::not_found(
            "readiness_not_found",
            "Readiness record was not found.",
        ));
    }
    Ok(())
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
            "readiness_version_required",
            "Send If-Match or expected_version before mutating a readiness record.",
        )),
    }
}

fn deterministic_id(organization_id: &str, event_id: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"readiness|");
    hasher.update(organization_id.as_bytes());
    hasher.update(b"|");
    hasher.update(event_id.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let suffix: String = digest.iter().take(20).map(|byte| format!("{byte:02x}")).collect();
    format!("readiness-{suffix}")
}

async fn get_raw(state: &AppState, opts: &RequestOptions, id: &str) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, tier2::READINESS, id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found("readiness_not_found", "Readiness record was not found.")
            } else {
                error
            }
        })
}

async fn write(state: &AppState, opts: &RequestOptions, item: &ReadinessItem) -> ApiResult<Map<String, Value>> {
    let mut patch = serde_json::to_value(item)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    patch.insert("id".into(), json!(item.id));
    tier2::write(&state.tier2, opts, tier2::READINESS, patch, Some(&item.id)).await
}

async fn create(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    organization_id: &str,
) -> ApiResult<Response> {
    let actor = actor(session);
    if !auth::has_permission(session.ok_or_else(|| ApiError::unauthorized("A session is required."))?, "emergency:write") {
        return Err(ApiError::forbidden(
            "readiness_write_required",
            "Creating readiness records requires emergency:write.",
        ));
    }
    let event_id = body
        .get("emergency_event_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("emergency_event_id_required", "emergency_event_id is required."))?;
    let opts = options(state, headers, session);
    tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
            } else {
                error
            }
        })?;
    let key = body
        .get("client_request_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut input = body.clone();
    input.insert("organization_id".into(), json!(organization_id));
    let id = key
        .as_deref()
        .map(|key| deterministic_id(organization_id, event_id, key))
        .unwrap_or_else(|| format!("readiness-{}", uuid::Uuid::new_v4()));
    if let Some(key) = key.as_deref() {
        input.insert("client_request_id".into(), json!(key));
    }
    let item = readiness::new_item(&id, organization_id, &input, &actor, &crate::now_iso())
        .map_err(ApiError::from)?;
    if key.is_some() {
        if let Ok(existing) = get_raw(state, &opts, &id).await {
            let existing = parse(&existing)?;
            ensure_org(&existing, organization_id)?;
            return Ok(web::json_response(json!({ "item": existing, "idempotent": true })));
        }
    }
    match write(state, &opts, &item).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let existing = parse(&get_raw(state, &opts, &id).await?)?;
            ensure_org(&existing, organization_id)?;
            Ok(web::json_response(json!({ "item": existing, "idempotent": true })))
        }
        Err(error) => Err(error),
    }
}

async fn list(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::READINESS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let item = parse(row)?;
        if item.organization_id == organization_id && readiness::filters_match(&item, query) {
            items.push(item);
        }
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|item| json!(item)).collect();
    Ok(web::json_response(json!({
        "items": page,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": rows.truncated,
    })))
}

async fn summary(state: &AppState, headers: &HeaderMap, organization_id: &str) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::READINESS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let item = parse(row)?;
        if item.organization_id == organization_id {
            items.push(item);
        }
    }
    let mut value = readiness::summary(&items);
    value["truncated"] = json!(rows.truncated);
    Ok(web::json_response(value))
}

async fn update(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    organization_id: &str,
    id: &str,
) -> ApiResult<Response> {
    if !auth::has_permission(session.ok_or_else(|| ApiError::unauthorized("A session is required."))?, "emergency:write") {
        return Err(ApiError::forbidden("readiness_write_required", "Updating readiness requires emergency:write."));
    }
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let current = parse(&get_raw(state, &opts, id).await?)?;
    ensure_org(&current, organization_id)?;
    let updated = readiness::update_item(&current, body, &actor(session), &crate::now_iso()).map_err(ApiError::from)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::READINESS,
        id,
        serde_json::to_value(&updated).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default(),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn verify(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    organization_id: &str,
    id: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, &Map::new())?;
    let opts = options(state, headers, session);
    let current = parse(&get_raw(state, &opts, id).await?)?;
    ensure_org(&current, organization_id)?;
    let updated = readiness::verify_item(&current, &actor(session), &crate::now_iso()).map_err(ApiError::from)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::READINESS,
        id,
        serde_json::to_value(&updated).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default(),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn waive(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    organization_id: &str,
    id: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let current = parse(&get_raw(state, &opts, id).await?)?;
    ensure_org(&current, organization_id)?;
    let updated = readiness::waive_item(&current, body, &actor(session), &crate::now_iso()).map_err(ApiError::from)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::READINESS,
        id,
        serde_json::to_value(&updated).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default(),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn corrective_ticket(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    organization_id: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden(
            "readiness_write_required",
            "Creating a corrective ticket requires emergency:write.",
        ));
    }
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let current = parse(&get_raw(state, &opts, id).await?)?;
    ensure_org(&current, organization_id)?;
    if matches!(current.status.as_str(), "verified" | "waived") {
        return Err(ApiError::conflict(
            "readiness_terminal",
            "A verified or waived readiness item cannot spawn corrective work.",
        ));
    }
    let ticket_actor = crate::domain::tickets::Actor {
        id: claims.sub.clone(),
        username: claims.username.clone(),
        email: claims.email.clone(),
        role: claims.role.clone(),
        permissions: if claims.permissions.is_empty() {
            auth::role_permissions(&claims.role)
        } else {
            claims.permissions.clone()
        },
        organization_id: organization_id.to_string(),
    };
    let key = body
        .get("client_request_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("readiness-{id}"));
    let ticket_id = format!("ticket-readiness-{}", deterministic_id(organization_id, &current.emergency_event_id, &key).trim_start_matches("readiness-"));
    let now = crate::now_iso();
    let mut ticket_input = Map::new();
    ticket_input.insert("emergency_event_id".into(), json!(current.emergency_event_id));
    ticket_input.insert(
        "title".into(),
        body.get("title").cloned().unwrap_or_else(|| json!(format!("Readiness deficiency: {}", current.requirement))),
    );
    ticket_input.insert(
        "description".into(),
        json!(format!(
            "Pillar: {}. Requirement: {}. Target: {:?}. Actual: {:?}. Owner: {}.",
            current.pillar, current.requirement, current.target_quantity, current.actual_quantity, current.owner
        )),
    );
    ticket_input.insert("phase".into(), json!("prepare"));
    ticket_input.insert("kind".into(), json!("readiness"));
    ticket_input.insert(
        "priority".into(),
        body.get("priority").cloned().unwrap_or_else(|| json!("high")),
    );
    ticket_input.insert(
        "owner".into(),
        json!({
            "kind": "queue",
            "id": format!("role:{}", current.owner),
            "label": current.owner,
            "members": []
        }),
    );
    ticket_input.insert(
        "source".into(),
        json!({ "type": "readiness_item", "id": current.id }),
    );
    ticket_input.insert(
        "metadata".into(),
        json!({
            "readiness_item_id": current.id,
            "readiness_pillar": current.pillar,
            "readiness_requirement": current.requirement,
            "readiness_target_quantity": current.target_quantity,
            "readiness_actual_quantity": current.actual_quantity,
        }),
    );
    let ticket = crate::domain::tickets::new_ticket(&ticket_id, organization_id, &ticket_input, &ticket_actor, &now)
        .map_err(ApiError::from)?;
    let ticket_row = match tier2::write(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        crate::domain::tickets::to_patch(&ticket),
        Some(&ticket_id),
    )
    .await
    {
        Ok(row) => row,
        Err(error) if error.code == "record_exists" => get_raw(state, &opts, &ticket_id).await?,
        Err(error) => return Err(error),
    };
    let mut updated = current.clone();
    updated.corrective_ticket_id = Some(ticket_id.clone());
    updated.status = "in_progress".into();
    updated.updated_by = claims.username.clone();
    updated.updated_at = now.clone();
    updated.history.push(json!({
        "action": "corrective_ticket_created",
        "at": now,
        "by": claims.username,
        "role": claims.role,
        "ticket_id": ticket_id,
    }));
    match tier2::update(
        &state.tier2,
        &opts,
        tier2::READINESS,
        id,
        serde_json::to_value(&updated).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default(),
        Some(version),
    )
    .await
    {
        Ok(row) => Ok(web::json_response(json!({
            "readiness": row,
            "ticket": ticket_row,
            "idempotent": false,
        }))),
        Err(error) => Err(ApiError::bad_gateway(
            "readiness_corrective_ticket_partial",
            format!("Ticket {ticket_id} was created but the readiness record could not be updated: {}", error.message),
        )
        .with_details(json!({ "readiness_id": id, "ticket_id": ticket_id }))),
    }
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
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    match (method, keys.as_slice()) {
        ("GET", ["v1", "emergency", "preparedness", "readiness"]) => list(state, headers, query, org).await,
        ("POST", ["v1", "emergency", "preparedness", "readiness"]) => create(state, headers, body, session, org).await,
        ("GET", ["v1", "emergency", "preparedness", "readiness", "summary"]) => summary(state, headers, org).await,
        ("GET", ["v1", "emergency", "preparedness", "readiness", id]) => {
            let opts = options(state, headers, session);
            let item = parse(&get_raw(state, &opts, id).await?)?;
            ensure_org(&item, org)?;
            Ok(web::json_response(json!(item)))
        }
        ("PUT", ["v1", "emergency", "preparedness", "readiness", id]) => update(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "preparedness", "readiness", id, "verify"]) => verify(state, headers, session, org, id).await,
        ("POST", ["v1", "emergency", "preparedness", "readiness", id, "waive"]) => waive(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "preparedness", "readiness", id, "corrective-ticket"]) => {
            corrective_ticket(state, headers, body, session, org, id).await
        }
        _ => Ok(web::status_json(StatusCode::NOT_FOUND, json!({ "error": "not_found" }))),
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

    fn record(id: &str, version: i64, data: Value) -> Value {
        json!({
            "id": id,
            "version": version,
            "createdAt": "2026-12-03T00:00:00.000Z",
            "updatedAt": "2026-12-03T00:00:00.000Z",
            "data": data
        })
    }

    fn token() -> String {
        let config = Config::for_test("http://127.0.0.1:1");
        let user = crate::auth::shell_user(
            "dispatch-1",
            Some("dispatch@example.test"),
            Some("dispatch-1"),
            None,
            "operator",
        );
        crate::auth::issue_session(
            &config,
            &user,
            crate::auth::SessionExtras {
                auth_source: Some("demo".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .access_token
    }

    async fn call(app: Router, method: axum::http::Method, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {token}"));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder.body(Body::from(body.map(|value| value.to_string()).unwrap_or_default())).unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
        (status, value)
    }

    #[tokio::test]
    async fn create_readiness_record_verifies_the_event_and_binds_the_organization() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-readiness-items"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-readiness-items",
                "slug": "sos-readiness-items",
                "name": "SynapseCitySOS preparedness readiness items",
                "entityType": "ReadinessItem",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Four-on-the-spot preparedness requirements, gaps and verification",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-emergency-events"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-emergency-events",
                "slug": "sos-emergency-events",
                "name": "SynapseCitySOS emergency events",
                "entityType": "EmergencyEvent",
                "license": "CC-BY-4.0",
                "public": true,
                "status": "created",
                "description": "Emergency event command records",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "event-1",
                1,
                json!({ "id": "event-1", "title": "Flood", "status": "active" }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/datasets/sos-readiness-items/records"))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "readiness-1",
                1,
                json!({
                    "id": "readiness-1",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "pillar": "forces",
                    "requirement": "12 rescue personnel",
                    "owner": "rescue",
                    "status": "gap",
                    "target_quantity": 12.0,
                    "actual_quantity": 8.0
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(
            Config::for_test(&server.uri()),
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/preparedness/readiness",
            &token(),
            Some(json!({
                "emergency_event_id": "event-1",
                "pillar": "forces",
                "requirement": "12 rescue personnel",
                "owner": "rescue",
                "target_quantity": 12,
                "actual_quantity": 8,
                "client_request_id": "readiness-1"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["organization_id"], "org-a");
        assert_eq!(body["status"], "gap");
    }

    #[tokio::test]
    async fn a_readiness_gap_can_create_a_deterministic_corrective_ticket() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-readiness-items"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-readiness-items",
                "slug": "sos-readiness-items",
                "name": "SynapseCitySOS preparedness readiness items",
                "entityType": "ReadinessItem",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Four-on-the-spot preparedness requirements, gaps and verification",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-readiness-items/records/readiness-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "readiness-1",
                3,
                json!({
                    "id": "readiness-1",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "pillar": "forces",
                    "requirement": "12 rescue personnel",
                    "owner": "rescue",
                    "status": "gap",
                    "target_quantity": 12.0,
                    "actual_quantity": 8.0,
                    "history": []
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-operational-tickets",
                "slug": "sos-operational-tickets",
                "name": "SynapseCitySOS operational tickets",
                "entityType": "OperationalTicket",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Event-linked operational work, ownership and handoff history",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records"))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "ticket-readiness-1",
                1,
                json!({
                    "id": "ticket-readiness-1",
                    "organization_id": "org-a",
                    "status": "received",
                    "title": "Readiness deficiency: 12 rescue personnel"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/v1/capabilities/datasets/sos-readiness-items/records/readiness-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "readiness-1",
                4,
                json!({
                    "id": "readiness-1",
                    "organization_id": "org-a",
                    "status": "in_progress",
                    "corrective_ticket_id": "ticket-readiness-1"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(
            Config::for_test(&server.uri()),
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let (status, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/preparedness/readiness/readiness-1/corrective-ticket",
            &token(),
            Some(json!({ "expected_version": 3, "client_request_id": "readiness-gap-1" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["readiness"]["status"], "in_progress");
        assert!(body["ticket"]["id"].as_str().unwrap().starts_with("ticket-readiness-"));
    }
}
