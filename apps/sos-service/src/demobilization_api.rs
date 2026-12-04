// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Resource demobilization and inventory reconciliation.
//!
//! A resource may only be released when no active dispatch order or operational
//! ticket still depends on it. Demobilization never silently releases a unit
//! that is in use, and damaged equipment can only move to maintenance.

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::domain::tickets;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

const DEMOBILIZATION_CONDITIONS: &[&str] = &["good", "damaged", "maintenance"];

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("demobilization_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("demobilization_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn quantity(body: &Map<String, Value>, key: &str) -> Result<Option<f64>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite() && *number >= 0.0)
            .map(Some)
            .ok_or_else(|| ApiError::bad_request("demobilization_quantity_invalid", format!("{key} must be a non-negative number"))),
    }
}

fn version(headers: &HeaderMap, body: &Map<String, Value>) -> ApiResult<i64> {
    let header = tier2::requested_version(headers, Some(body))?;
    let body_version = body.get("expected_version").or_else(|| body.get("expectedVersion")).and_then(Value::as_i64);
    match (header, body_version) {
        (Some(header), Some(body_version)) if header != body_version => Err(ApiError::bad_request("version_precondition_mismatch", "If-Match and expected_version disagree.")),
        (Some(header), _) => Ok(header),
        (None, Some(body_version)) => Ok(body_version),
        (None, None) => Err(ApiError::new(StatusCode::PRECONDITION_REQUIRED, "demobilization_version_required", "Send If-Match or expected_version.")),
    }
}

fn ticket_references_resource(ticket: &tickets::Ticket, resource_id: &str) -> bool {
    if !tickets::is_terminal(ticket) {
        for key in ["assigned_resource_unit_id", "resource_unit_id"] {
            if ticket.metadata.get(key).and_then(Value::as_str) == Some(resource_id) {
                return true;
            }
        }
        if let Some(ids) = ticket.metadata.get("resource_unit_ids").and_then(Value::as_array) {
            if ids.iter().any(|value| value.as_str() == Some(resource_id)) {
                return true;
            }
        }
        if let Some(ids) = ticket.metadata.get("assigned_resource_unit_ids").and_then(Value::as_array) {
            if ids.iter().any(|value| value.as_str() == Some(resource_id)) {
                return true;
            }
        }
    }
    false
}

async fn active_ticket_references(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    resource_id: &str,
    organization_id: &str,
) -> ApiResult<Vec<String>> {
    let rows = tier2::list_all(&state.tier2, opts, tier2::TICKETS, state.config.max_scan_records).await?;
    if rows.truncated {
        return Err(ApiError::unavailable("demobilization_scan_incomplete", "Cannot prove no active ticket depends on this resource."));
    }
    let mut matches = Vec::new();
    for row in &rows.items {
        let ticket = serde_json::from_value::<tickets::Ticket>(Value::Object(row.clone())).map_err(|_| {
            ApiError::unavailable(
                "demobilization_scan_malformed",
                "An operational ticket is unreadable; refusing to prove this resource is unassigned.",
            )
        })?;
        if ticket.organization_id != organization_id {
            continue;
        }
        if ticket_references_resource(&ticket, resource_id) {
            matches.push(ticket.id);
        }
    }
    Ok(matches)
}

async fn active_dispatch_references(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    resource_id: &str,
    organization_id: &str,
) -> ApiResult<Vec<String>> {
    let rows = tier2::list_all(&state.tier2, opts, tier2::DISPATCH, state.config.max_scan_records).await?;
    if rows.truncated {
        return Err(ApiError::unavailable("demobilization_scan_incomplete", "Cannot prove no active dispatch order depends on this resource."));
    }
    let mut matches = Vec::new();
    for row in &rows.items {
        let status = row.get("status").and_then(Value::as_str).unwrap_or("");
        if ["completed", "canceled", "rejected"].contains(&status) {
            continue;
        }
        match row.get("assigned_resource_unit_id") {
            None | Some(Value::Null) => {}
            Some(Value::String(value)) if value == resource_id => {}
            Some(Value::String(_)) => continue,
            Some(_) => {
                return Err(ApiError::unavailable(
                    "demobilization_scan_malformed",
                    "An active dispatch order has an unreadable assignment; refusing to prove release safety.",
                ));
            }
        }
        if row.get("assigned_resource_unit_id").and_then(Value::as_str) != Some(resource_id) {
            continue;
        }
        let row_org = row.get("organization_id").and_then(Value::as_str).unwrap_or("");
        if !row_org.is_empty() && row_org != organization_id {
            continue;
        }
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            matches.push(id.to_string());
        }
    }
    Ok(matches)
}

pub async fn demobilize(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:dispatch") {
        return Err(ApiError::forbidden("demobilization_dispatch_required", "Demobilizing a resource requires emergency:dispatch."));
    }
    let organization_id = claims.organization_id.as_deref().filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let expected = version(headers, body)?;
    let reason = text(body, "reason", 2_000)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("demobilization_reason_required", "Demobilization requires a documented reason."))?;
    let condition = text(body, "condition", 40)?.unwrap_or_else(|| "good".into());
    if !DEMOBILIZATION_CONDITIONS.contains(&condition.as_str()) {
        return Err(ApiError::bad_request("demobilization_condition_invalid", "condition must be good, damaged or maintenance.")
            .with_details(json!({"allowed": DEMOBILIZATION_CONDITIONS})));
    }
    let consumed = quantity(body, "consumed_quantity")?;
    let remaining = quantity(body, "remaining_quantity")?;
    if consumed.is_some() != remaining.is_some() {
        return Err(ApiError::bad_request("demobilization_inventory_incomplete", "consumed_quantity and remaining_quantity must be supplied together."));
    }
    let opts = tier2::data_request_options(&state.config);
    let current = tier2::get(&state.tier2, &opts, tier2::RESOURCES, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("resource_unit_not_found", format!("No resource unit {id}."))
        } else {
            error
        }
    })?;
    if let Some(resource_org) = current.get("organization_id").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if resource_org != organization_id {
            return Err(ApiError::not_found("resource_unit_not_found", format!("No resource unit {id}.")));
        }
    }
    let capacity = current.get("capacity").and_then(Value::as_f64);
    if let (Some(remaining), Some(capacity)) = (remaining, capacity) {
        if remaining > capacity {
            return Err(ApiError::bad_request("demobilization_inventory_exceeds_capacity", "remaining_quantity cannot exceed the resource capacity.")
                .with_details(json!({"remaining_quantity": remaining, "capacity": capacity})));
        }
    }

    let dispatch_refs = active_dispatch_references(state, &opts, id, organization_id).await?;
    if !dispatch_refs.is_empty() {
        return Err(ApiError::conflict(
            "resource_still_assigned",
            "The resource is still assigned to an active dispatch order.",
        ).with_details(json!({"dispatch_order_ids": dispatch_refs})));
    }
    let ticket_refs = active_ticket_references(state, &opts, id, organization_id).await?;
    if !ticket_refs.is_empty() {
        return Err(ApiError::conflict(
            "resource_still_assigned",
            "The resource is still referenced by active operational work.",
        ).with_details(json!({"ticket_ids": ticket_refs})));
    }

    let now = crate::now_iso();
    let next_status = if condition == "good" { "available" } else { "maintenance" };
    let mut history = current.get("status_history").and_then(Value::as_array).cloned().unwrap_or_default();
    history.push(json!({
        "from": current.get("status").and_then(Value::as_str).unwrap_or("assigned"),
        "to": next_status,
        "action": "demobilized",
        "at": now,
        "by": claims.username,
        "reason": reason,
        "condition": condition,
    }));
    let mut patch = Map::new();
    patch.insert("status".into(), json!(next_status));
    patch.insert("status_changed_at".into(), json!(now));
    patch.insert("status_history".into(), Value::Array(history));
    patch.insert("assigned_dispatch_order_id".into(), Value::Null);
    patch.insert("assigned_at".into(), Value::Null);
    patch.insert("assigned_by".into(), Value::Null);
    patch.insert("demobilized_at".into(), json!(now));
    patch.insert("demobilization".into(), json!({
        "by": claims.username,
        "actor_id": claims.sub,
        "role": claims.role,
        "at": now,
        "reason": reason,
        "condition": condition,
        "consumed_quantity": consumed,
        "remaining_quantity": remaining,
        "unit": body.get("unit").cloned().unwrap_or(Value::Null),
        "notes": body.get("notes").cloned().unwrap_or(Value::Null),
    }));
    if let Some(value) = remaining {
        patch.insert("remaining_quantity".into(), json!(value));
        patch.insert("inventory_reconciled_at".into(), json!(now));
    }
    if let Some(value) = body.get("damage_notes").cloned().filter(|value| !value.is_null()) {
        patch.insert("damage_notes".into(), value);
    }
    let envelope = tier2::protected_mutation(
        claims,
        headers,
        "resource.demobilize",
        id,
        expected,
        body,
    )?;
    let mut merged = current;
    for (key, value) in patch {
        merged.insert(key, value);
    }
    let updated = tier2::protected_update(
        &state.tier2,
        &opts,
        tier2::RESOURCES,
        id,
        merged,
        expected,
        &envelope,
    )
    .await?;
    Ok(web::json_response(json!({
        "resource": updated,
        "status": next_status,
        "condition": condition,
        "inventory_reconciled": remaining.is_some(),
        "released_assignments": {
            "dispatch_orders": [],
            "tickets": [],
        },
    })))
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
    fn dataset(id: &str, name: &str, entity: &str, description: &str, public: bool) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":public,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }
    async fn mount_common(server: &MockServer) {
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-resource-units","SynapseCitySOS resource units","ResourceUnit","Emergency response resources",false))).mount(server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-dispatch-orders")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-dispatch-orders","SynapseCitySOS dispatch orders","DispatchOrder","Emergency dispatch orders",false))).mount(server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-operational-tickets","SynapseCitySOS operational tickets","OperationalTicket","Event-linked operational work, ownership and handoff history",false))).mount(server).await;
    }

    #[tokio::test]
    async fn active_dispatch_work_blocks_demobilization() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("boat-1",3,json!({"id":"boat-1","organization_id":"org-a","resource_type":"boat","status":"assigned","assigned_dispatch_order_id":"order-1"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-dispatch-orders/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[rec("order-1",1,json!({"id":"order-1","organization_id":"org-a","status":"on_scene","assigned_resource_unit_id":"boat-1"}))],"total":1,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("PUT")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1/protected")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/resources/boat-1/demobilize", Some(json!({"expected_version":3,"reason":"Shift ended"}))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "resource_still_assigned");
    }

    #[tokio::test]
    async fn good_resource_is_released_with_inventory_reconciliation() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("boat-1",3,json!({"id":"boat-1","organization_id":"org-a","resource_type":"boat","status":"assigned","capacity":100,"unit":"litre"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-dispatch-orders/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("PUT")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1/protected")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"boat-1","version":4,"created":false,"replayed":false,"audit":{"operation_id":"demob-boat-1","audit_id":"a-1","committed":true,"replayed":false}}))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/resources/boat-1/demobilize", Some(json!({"expected_version":3,"reason":"Task complete","condition":"good","consumed_quantity":70,"remaining_quantity":30,"unit":"litre"}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "available");
        assert_eq!(body["inventory_reconciled"], true);
    }

    #[tokio::test]
    async fn damaged_resource_moves_to_maintenance_not_available() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("boat-1",2,json!({"id":"boat-1","organization_id":"org-a","resource_type":"boat","status":"deployed"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-dispatch-orders/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("PUT")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1/protected")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"boat-1","version":3,"created":false,"replayed":false,"audit":{"operation_id":"demob-boat-1","audit_id":"a-1","committed":true,"replayed":false}}))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/resources/boat-1/demobilize", Some(json!({"expected_version":2,"reason":"Hull damaged","condition":"damaged"}))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "maintenance");
    }

    #[tokio::test]
    async fn malformed_active_ticket_blocks_demobilization() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("boat-1",3,json!({"id":"boat-1","organization_id":"org-a","resource_type":"boat","status":"assigned"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-dispatch-orders/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[rec("bad-ticket",1,json!({"id":"bad-ticket","organization_id":"org-a","priority":{"unexpected":true}}))],"total":1,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("PUT")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1/protected")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/resources/boat-1/demobilize", Some(json!({"expected_version":3,"reason":"Task complete"}))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert_eq!(body["error"], "demobilization_scan_malformed");
    }

    #[tokio::test]
    async fn inventory_above_capacity_is_rejected_before_write() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("boat-1",3,json!({"id":"boat-1","organization_id":"org-a","resource_type":"boat","status":"assigned","capacity":100})))).mount(&server).await;
        Mock::given(method("PUT")).and(path("/v1/capabilities/datasets/sos-resource-units/records/boat-1/protected")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/resources/boat-1/demobilize", Some(json!({"expected_version":3,"reason":"Count","consumed_quantity":10,"remaining_quantity":120}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], "demobilization_inventory_exceeds_capacity");
    }
}
