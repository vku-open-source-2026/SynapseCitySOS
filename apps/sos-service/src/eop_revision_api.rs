// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Manager revision and impact analysis for EOP / recovery strategies.
//!
//! A manager never overwrites an approved version. A revision creates a new
//! draft record that references the previous version, preserves the original,
//! computes a structured difference and identifies affected tickets and
//! resource/personnel obligations. Approval and activation stay separate.

use std::collections::{HashMap, HashSet};

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::domain::tickets;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.strategy.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("revision_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("revision_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn action_key(action: &Value) -> String {
    action.get("action_id").or_else(|| action.get("id")).or_else(|| action.get("key"))
        .and_then(Value::as_str).unwrap_or("").to_string()
}

fn action_map(actions: &[Value]) -> HashMap<String, Value> {
    actions.iter().filter_map(|action| {
        let key = action_key(action);
        if key.is_empty() { None } else { Some((key, action.clone())) }
    }).collect()
}

fn resource_keys(action: &Value) -> HashSet<String> {
    let mut keys = HashSet::new();
    for field in ["required_resources", "resources", "resource_requirements"] {
        if let Some(items) = action.get(field).and_then(Value::as_array) {
            for item in items {
                if let Some(key) = item.get("id").or_else(|| item.get("key")).or_else(|| item.get("resource_type")).and_then(Value::as_str) {
                    keys.insert(key.to_string());
                } else if let Some(key) = item.as_str() {
                    keys.insert(key.to_string());
                }
            }
        }
    }
    keys
}

fn personnel_count(action: &Value) -> i64 {
    for field in ["required_personnel", "personnel", "staff_count"] {
        if let Some(value) = action.get(field) {
            if let Some(number) = value.as_i64() { return number; }
            if let Some(number) = value.get("count").and_then(Value::as_i64) { return number; }
        }
    }
    0
}

fn impact(current: &Map<String, Value>, proposed: &Map<String, Value>) -> Value {
    let current_actions = current.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
    let proposed_actions = proposed.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
    let before = action_map(&current_actions);
    let after = action_map(&proposed_actions);
    let removed: Vec<String> = before.keys().filter(|key| !after.contains_key(*key)).cloned().collect();
    let added: Vec<String> = after.keys().filter(|key| !before.contains_key(*key)).cloned().collect();
    let changed: Vec<String> = before.keys().filter(|key| after.contains_key(*key) && before.get(*key) != after.get(*key)).cloned().collect();

    let mut removed_resources = HashSet::new();
    let mut added_resources = HashSet::new();
    let mut personnel_delta = 0i64;
    for key in &removed {
        if let Some(action) = before.get(key) {
            removed_resources.extend(resource_keys(action));
            personnel_delta -= personnel_count(action);
        }
    }
    for key in &added {
        if let Some(action) = after.get(key) {
            added_resources.extend(resource_keys(action));
            personnel_delta += personnel_count(action);
        }
    }
    for key in &changed {
        let before_resources = before.get(key).map(resource_keys).unwrap_or_default();
        let after_resources = after.get(key).map(resource_keys).unwrap_or_default();
        for resource in before_resources.difference(&after_resources) { removed_resources.insert(resource.clone()); }
        for resource in after_resources.difference(&before_resources) { added_resources.insert(resource.clone()); }
        personnel_delta += after.get(key).map(personnel_count).unwrap_or(0) - before.get(key).map(personnel_count).unwrap_or(0);
    }
    let safety_removed: Vec<String> = removed.iter().filter(|key| {
        before.get(*key).and_then(|action| action.get("safety_critical")).and_then(Value::as_bool).unwrap_or(false)
            || before.get(*key).and_then(|action| action.get("kind")).and_then(Value::as_str) == Some("evacuation")
    }).cloned().collect();
    let current_projects = current.get("projects").and_then(Value::as_array).map(|items| items.len()).unwrap_or(0);
    let proposed_projects = proposed.get("projects").and_then(Value::as_array).map(|items| items.len()).unwrap_or(0);
    json!({
        "actions": {
            "added": added,
            "removed": removed,
            "changed": changed,
            "count_before": before.len(),
            "count_after": after.len(),
        },
        "resources": {
            "freed": removed_resources.into_iter().collect::<Vec<_>>(),
            "newly_required": added_resources.into_iter().collect::<Vec<_>>(),
        },
        "personnel_delta": personnel_delta,
        "projects": {
            "count_before": current_projects,
            "count_after": proposed_projects,
        },
        "safety_critical_actions_removed": safety_removed,
        "requires_review": !removed.is_empty() || !changed.is_empty() || personnel_delta != 0 || !safety_removed.is_empty(),
        "note": "Impact is a structured comparison, not a casualty or outcome prediction.",
    })
}

fn safe_id(value: &str) -> String {
    value.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '-' }).take(180).collect()
}

pub async fn revise(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden("revision_eop_required", "Revising a strategy requires emergency:eop."));
    }
    let organization_id = claims.organization_id.as_deref().filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let expected = body.get("expected_version").and_then(Value::as_i64)
        .or(tier2::requested_version(headers, Some(body))?)
        .ok_or_else(|| ApiError::new(StatusCode::PRECONDITION_REQUIRED, "revision_version_required", "Send If-Match or expected_version."))?;
    let reason = text(body, "reason", 2_000)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("revision_reason_required", "A revision requires a documented reason."))?;
    let opts = options(state, headers, session);
    let current = tier2::get(&state.tier2, &opts, tier2::EOP, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("eop_plan_not_found", format!("No EOP plan {id}."))
        } else {
            error
        }
    })?;
    if let Some(org) = current.get("organization_id").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if org != organization_id {
            return Err(ApiError::not_found("eop_plan_not_found", format!("No EOP plan {id}.")));
        }
    }
    let current_version = current.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    if current_version != expected {
        return Err(ApiError::conflict("revision_version_stale", "The strategy changed; reload before revising.")
            .with_details(json!({"current_version": current_version})));
    }
    let changes = body.get("changes").and_then(Value::as_object).cloned().unwrap_or_default();
    if changes.is_empty() {
        return Err(ApiError::bad_request("revision_changes_required", "changes must contain at least one field."));
    }
    let mut proposed = current.clone();
    for (key, value) in &changes {
        proposed.insert(key.clone(), value.clone());
    }
    let old_domain_version = current.get("version").and_then(Value::as_i64).unwrap_or(1);
    let new_domain_version = old_domain_version + 1;
    let new_id = safe_id(&format!("{id}-rev-{new_domain_version}"));
    let now = crate::now_iso();
    proposed.insert("id".into(), json!(new_id));
    proposed.insert("version".into(), json!(new_domain_version));
    proposed.insert("status".into(), json!("draft"));
    proposed.insert("supersedes".into(), json!(id));
    proposed.insert("previous_version".into(), json!(old_domain_version));
    proposed.insert("revision_reason".into(), json!(reason));
    proposed.insert("revision_by".into(), json!(claims.username));
    proposed.insert("revision_at".into(), json!(now));
    proposed.insert("revision_of_record_version".into(), json!(current_version));
    proposed.insert("created_by".into(), json!(claims.username));
    proposed.insert("created_at".into(), json!(now));
    proposed.insert("updated_at".into(), json!(now));
    proposed.remove("approved_at");
    proposed.remove("approved_by");
    proposed.remove("approval_id");
    proposed.remove("approved_role");
    proposed.remove("approval_roles");
    proposed.remove("published_at");
    proposed.remove("published_by");
    proposed.remove("record_version");
    let computed = impact(&current, &proposed);

    // Tickets created from the old version remain authoritative work. The
    // revision identifies them; it never rewrites or cancels them.
    let rows = tier2::list_all(&state.tier2, &opts, tier2::TICKETS, state.config.max_scan_records).await?;
    let mut affected_tickets = Vec::new();
    for row in &rows.items {
        let Ok(ticket) = serde_json::from_value::<tickets::Ticket>(Value::Object(row.clone())) else { continue };
        if ticket.organization_id != organization_id || tickets::is_terminal(&ticket) { continue; }
        let same_plan = ticket.metadata.get("eop_plan_id").and_then(Value::as_str) == Some(id)
            || ticket.metadata.get("recovery_strategy_id").and_then(Value::as_str) == Some(id);
        let same_source = ticket.source.as_ref().map(|source| {
            matches!(source.get("type").and_then(Value::as_str), Some("eop_action") | Some("recovery_strategy"))
                && source.get("id").and_then(Value::as_str).map(|value| value.starts_with(&format!("{id}:"))).unwrap_or(false)
        }).unwrap_or(false);
        if same_plan || same_source {
            affected_tickets.push(json!({"id": ticket.id, "status": ticket.status, "title": ticket.title}));
        }
    }
    let mut impact = computed;
    impact["affected_open_tickets"] = json!(affected_tickets);
    impact["affected_ticket_count"] = json!(affected_tickets.len());
    proposed.insert("revision_impact".into(), impact.clone());
    match tier2::write(&state.tier2, &opts, tier2::EOP, proposed, Some(&new_id)).await {
        Ok(row) => Ok(web::created(json!({"revision": row, "impact": impact, "previous_id": id, "previous_preserved": true}))),
        Err(error) if error.code == "record_exists" => Err(ApiError::conflict("revision_exists", "This revision already exists.")),
        Err(error) => Err(error),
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
    async fn call(app: Router, uri: &str, body: Value) -> (StatusCode, Value) {
        let response = app.oneshot(Request::builder().method(axum::http::Method::POST).uri(uri)
            .header("authorization", format!("Bearer {}", token()))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }
    fn dataset(id: &str, name: &str, entity: &str, description: &str) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":false,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }

    #[test]
    fn impact_identifies_removed_safety_work_resources_and_personnel() {
        let current = json!({"actions":[
            {"action_id":"rescue","required_personnel":30,"required_resources":[{"id":"boat"}]},
            {"action_id":"evacuate","kind":"evacuation","safety_critical":true,"required_personnel":10}
        ]});
        let proposed = json!({"actions":[
            {"action_id":"rescue","required_personnel":10,"required_resources":[{"id":"boat"}]}
        ]});
        let result = impact(current.as_object().unwrap(), proposed.as_object().unwrap());
        assert_eq!(result["actions"]["removed"][0], "evacuate");
        assert_eq!(result["actions"]["changed"][0], "rescue");
        assert_eq!(result["personnel_delta"], -30);
        assert_eq!(result["safety_critical_actions_removed"][0], "evacuate");
        assert_eq!(result["requires_review"], true);
    }

    #[tokio::test]
    async fn revision_preserves_the_original_and_reports_affected_open_tickets() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-eop-plans","SynapseCitySOS EOP plans","EmergencyOperationsPlan","Emergency operations plans"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("eop-1",4,json!({
            "id":"eop-1","organization_id":"org-a","emergency_event_id":"event-1","title":"EOP","version":2,"status":"approved",
            "actions":[{"action_id":"rescue","title":"Rescue","required_personnel":30},{"action_id":"evacuate","title":"Evacuate","kind":"evacuation","safety_critical":true}]
        })))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-operational-tickets","SynapseCitySOS operational tickets","OperationalTicket","Event-linked operational work, ownership and handoff history"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[rec("ticket-1",1,json!({
            "id":"ticket-1","organization_id":"org-a","status":"in_progress","title":"Rescue work","metadata":{"eop_plan_id":"eop-1"}
        }))],"total":1,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-eop-plans/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("eop-1-rev-3",1,json!({"id":"eop-1-rev-3","organization_id":"org-a","status":"draft","version":3})))).expect(1).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, "/v1/emergency/eop/eop-1/revisions", json!({
            "expected_version":4,"reason":"Reduce rescue staffing and remove evacuation",
            "changes":{"actions":[{"action_id":"rescue","title":"Rescue","required_personnel":10}]}
        })).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["previous_preserved"], true);
        assert_eq!(body["impact"]["actions"]["removed"][0], "evacuate");
        assert_eq!(body["impact"]["affected_ticket_count"], 1);
        assert_eq!(body["impact"]["affected_open_tickets"][0]["id"], "ticket-1");
    }

    #[tokio::test]
    async fn stale_revision_is_rejected_before_write() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-eop-plans","SynapseCitySOS EOP plans","EmergencyOperationsPlan","Emergency operations plans"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("eop-1",4,json!({"id":"eop-1","organization_id":"org-a","status":"approved","version":2})))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-eop-plans/records")).respond_with(ResponseTemplate::new(201).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, "/v1/emergency/eop/eop-1/revisions", json!({"expected_version":3,"reason":"stale","changes":{"actions":[]}})).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "revision_version_stale");
    }
}
