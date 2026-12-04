// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Read-only historical replay for one emergency event.
//!
//! Replay reconstructs what the system knew from durable records. It never
//! writes, notifies, reserves, activates or creates work. Each timeline entry
//! keeps its source entity type and record id so a reviewer can inspect the
//! authoritative record rather than trusting a generated summary.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

const MAX_TIMELINE: usize = 1_000;

fn timestamp(record: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = record.get(*key).and_then(Value::as_str).filter(|value| !value.is_empty()) {
            return Some(value.to_string());
        }
    }
    None
}

fn excerpt(value: &Value, max: usize) -> String {
    let text = value.as_str().unwrap_or("").trim();
    text.chars().take(max).collect()
}

fn entry(kind: &str, record: &Map<String, Value>, at: Option<String>, summary: Value) -> Value {
    json!({
        "entity_type": kind,
        "id": record.get("id").cloned().unwrap_or(Value::Null),
        "at": at,
        "status": record.get("status").cloned().unwrap_or(Value::Null),
        "summary": summary,
    })
}

async fn collect(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    spec: tier2::DatasetSpec,
    event_id: &str,
    organization_id: &str,
    kind: &str,
    time_keys: &[&str],
    summarize: impl Fn(&Map<String, Value>) -> Value,
    out: &mut Vec<Value>,
) -> ApiResult<()> {
    let rows = tier2::list_all(&state.tier2, opts, spec, state.config.max_scan_records).await?;
    if rows.truncated {
        return Err(ApiError::unavailable("replay_scan_incomplete", "Replay cannot prove the timeline is complete; refusing a partial reconstruction."));
    }
    for row in &rows.items {
        let row_org = row.get("organization_id").and_then(Value::as_str).unwrap_or("");
        if !row_org.is_empty() && row_org != organization_id {
            continue;
        }
        let event = row.get("emergency_event_id").and_then(Value::as_str);
        if event != Some(event_id) {
            continue;
        }
        let at = timestamp(row, time_keys);
        out.push(entry(kind, row, at, summarize(row)));
        if out.len() >= MAX_TIMELINE {
            break;
        }
    }
    Ok(())
}

pub async fn replay(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    event_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden("replay_read_required", "Historical replay requires emergency:read."));
    }
    let organization_id = claims.organization_id.as_deref().filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let opts = tier2::data_request_options(&state.config);
    let event = tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    if let Some(event_org) = event.get("organization_id").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        if event_org != organization_id {
            return Err(ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}.")));
        }
    }

    let mut timeline = Vec::new();
    timeline.push(entry("event", &event, timestamp(&event, &["created_at", "updated_at"]), json!({
        "title": event.get("title").cloned().unwrap_or(Value::Null),
        "phase": event.get("phase").cloned().unwrap_or(Value::Null),
        "severity": event.get("severity").cloned().unwrap_or(Value::Null),
    })));
    collect(state, &opts, tier2::EOP, event_id, organization_id, "eop_plan", &["approved_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "version": row.get("version"), "approved_by": row.get("approved_by")}), &mut timeline).await?;
    collect(state, &opts, tier2::TICKETS, event_id, organization_id, "ticket", &["updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "owner": row.get("owner"), "priority": row.get("priority"), "phase": row.get("phase")}), &mut timeline).await?;
    collect(state, &opts, tier2::DAMAGE, event_id, organization_id, "damage_assessment", &["updated_at", "assessed_at", "created_at"],
        |row| json!({"category": row.get("category"), "quantity": row.get("quantity"), "quantity_state": row.get("quantity_state"), "supersedes": row.get("supersedes")}), &mut timeline).await?;
    collect(state, &opts, tier2::SITREP, event_id, organization_id, "sitrep", &["updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "version": row.get("version"), "published_at": row.get("published_at")}), &mut timeline).await?;
    collect(state, &opts, tier2::ALERTS, event_id, organization_id, "alert", &["observed_at", "created_at"],
        |row| json!({"title": row.get("title"), "urgency": row.get("urgency"), "severity": row.get("severity"), "certainty": row.get("certainty")}), &mut timeline).await?;
    collect(state, &opts, tier2::RECOVERY_PROJECTS, event_id, organization_id, "recovery_project", &["updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "phase": row.get("phase"), "owner": row.get("owner")}), &mut timeline).await?;
    collect(state, &opts, tier2::RECOVERY_ACTIVATIONS, event_id, organization_id, "recovery_activation", &["updated_at", "created_at"],
        |row| json!({"plan_id": row.get("eop_plan_id"), "plan_version": row.get("plan_version"), "state": row.get("state")}), &mut timeline).await?;
    collect(state, &opts, tier2::DISPATCH, event_id, organization_id, "dispatch_order", &["completed_at", "updated_at", "created_at"],
        |row| json!({"task_title": row.get("task_title"), "status": row.get("status"), "assigned_resource_unit_id": row.get("assigned_resource_unit_id"), "priority": row.get("priority")}), &mut timeline).await?;
    collect(state, &opts, tier2::COMMUNICATION_GROUPS, event_id, organization_id, "communication_group", &["updated_at", "created_at"],
        |row| json!({"name": row.get("name"), "visibility": row.get("visibility"), "member_count": row.get("members").and_then(Value::as_array).map(|v| v.len())}), &mut timeline).await?;
    collect(state, &opts, tier2::OPERATIONAL_MESSAGES, event_id, organization_id, "operational_message", &["updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "kind": row.get("kind"), "requires_ack": row.get("requires_ack"), "author": row.get("author")}), &mut timeline).await?;
    collect(state, &opts, tier2::OPERATIONAL_PERIODS, event_id, organization_id, "operational_period", &["closed_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "commander": row.get("commander")}), &mut timeline).await?;
    collect(state, &opts, tier2::READINESS, event_id, organization_id, "readiness_item", &["verified_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "category": row.get("category")}), &mut timeline).await?;
    collect(state, &opts, tier2::NEEDS, event_id, organization_id, "needs_assessment", &["verified_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "unmet_quantity": row.get("unmet_quantity")}), &mut timeline).await?;
    collect(state, &opts, tier2::CORRECTIVE_ACTIONS, event_id, organization_id, "corrective_action", &["verified_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "owner": row.get("owner")}), &mut timeline).await?;
    collect(state, &opts, tier2::IMPACT_SCENARIOS, event_id, organization_id, "impact_scenario", &["reviewed_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "population_state": row.get("population_state")}), &mut timeline).await?;
    collect(state, &opts, tier2::OBSERVATIONS, event_id, organization_id, "observation", &["observed_at", "created_at"],
        |row| json!({"title": row.get("title"), "source_id": row.get("source_id"), "authoritative": row.get("authoritative"), "out_of_order": row.get("out_of_order")}), &mut timeline).await?;
    collect(state, &opts, tier2::AFTER_ACTION, event_id, organization_id, "after_action_report", &["published_at", "updated_at", "created_at"],
        |row| json!({"title": row.get("title"), "status": row.get("status"), "report_code": row.get("report_code")}), &mut timeline).await?;

    timeline.sort_by(|left, right| {
        let left_at = left.get("at").and_then(Value::as_str).unwrap_or("");
        let right_at = right.get("at").and_then(Value::as_str).unwrap_or("");
        left_at.cmp(right_at)
            .then_with(|| left.get("entity_type").and_then(Value::as_str).unwrap_or("").cmp(right.get("entity_type").and_then(Value::as_str).unwrap_or("")))
            .then_with(|| left.get("id").and_then(Value::as_str).unwrap_or("").cmp(right.get("id").and_then(Value::as_str).unwrap_or("")))
    });
    let total = timeline.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 200).clamp(1, 500) as usize;
    let page: Vec<Value> = timeline.into_iter().skip(offset).take(limit).collect();
    let truncated = total > offset + page.len();
    Ok(web::json_response(json!({
        "event_id": event_id,
        "mode": "historical_replay",
        "read_only": true,
        "side_effects": "none",
        "items": page,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": truncated,
        "note": "Entries reference authoritative records; replay never mutates them.",
        "source_excerpt": excerpt(event.get("description").unwrap_or(&Value::Null), 500),
    })))
}



/// Reconstruct the business state at a selected time from the authoritative
/// protected audit journal. No current business record is used as a substitute
/// when a historical snapshot exists.
pub async fn reconstruct(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    event_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden("replay_read_required", "Historical reconstruction requires emergency:read."));
    }
    let organization_id = claims.organization_id.as_deref().filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let at = query.get("at").or_else(|| query.get("before")).map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request("reconstruction_time_required", "at must be an ISO-8601 timestamp."))?;
    let opts = tier2::data_request_options(&state.config);
    let mut timeline = Vec::new();
    let mut event_snapshot: Option<Map<String, Value>> = None;
    for spec in tier2::DATASETS.iter() {
        let path = format!(
            "/v1/capabilities/history/reconstruct?dataset_id={}&at={}&limit=5000",
            spec.id, at
        );
        let response = match state.tier2.get(&path, &opts).await {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(dataset = spec.id, error = %error, "historical reconstruction source failed");
                continue;
            }
        };
        let items = response.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        for item in items {
            let Some(data) = item.get("data").and_then(Value::as_object).cloned() else { continue };
            let row_org = data.get("organization_id").and_then(Value::as_str).unwrap_or("");
            if !row_org.is_empty() && row_org != organization_id {
                continue;
            }
            if spec.id == tier2::EVENTS.id {
                if data.get("id").and_then(Value::as_str) == Some(event_id) {
                    event_snapshot = Some(data);
                }
                continue;
            }
            if data.get("emergency_event_id").and_then(Value::as_str) != Some(event_id) {
                continue;
            }
            let kind = match spec.id {
                "sos-eop-plans" => "eop_plan",
                "sos-operational-tickets" => "ticket",
                "sos-damage-assessments" => "damage_assessment",
                "sos-sitreps" => "sitrep",
                "sos-alerts" => "alert",
                "sos-recovery-projects" => "recovery_project",
                "sos-recovery-activations" => "recovery_activation",
                "sos-dispatch-orders" => "dispatch_order",
                "sos-communication-groups" => "communication_group",
                "sos-operational-messages" => "operational_message",
                "sos-operational-periods" => "operational_period",
                "sos-readiness-items" => "readiness_item",
                "sos-needs-assessments" => "needs_assessment",
                "sos-corrective-actions" => "corrective_action",
                "sos-impact-scenarios" => "impact_scenario",
                "sos-observations" => "observation",
                "sos-after-action-reports" => "after_action_report",
                _ => spec.entity_type,
            };
            timeline.push(entry(kind, &data, timestamp(&data, &["updated_at", "created_at", "observed_at", "assessed_at"]), json!({
                "title": data.get("title").or_else(|| data.get("task_title")).or_else(|| data.get("name")),
                "status": data.get("status"),
            })));
        }
    }
    let Some(event) = event_snapshot else {
        return Err(ApiError::not_found(
            "historical_event_not_found",
            format!("No authoritative event snapshot exists for {event_id} at {at}."),
        ));
    };
    timeline.push(entry("event", &event, timestamp(&event, &["updated_at", "created_at"]), json!({
        "title": event.get("title"),
        "phase": event.get("phase"),
        "severity": event.get("severity"),
    })));
    timeline.sort_by(|left, right| {
        left.get("at").and_then(Value::as_str).unwrap_or("")
            .cmp(right.get("at").and_then(Value::as_str).unwrap_or(""))
            .then_with(|| left.get("id").and_then(Value::as_str).unwrap_or("").cmp(right.get("id").and_then(Value::as_str).unwrap_or("")))
    });
    let total = timeline.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 200).clamp(1, 500) as usize;
    let page: Vec<Value> = timeline.into_iter().skip(offset).take(limit).collect();
    Ok(web::json_response(json!({
        "event_id": event_id,
        "at": at,
        "mode": "historical_reconstruction",
        "read_only": true,
        "side_effects": "none",
        "items": page,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": total > offset + page.len(),
        "note": "Reconstructed only from protected before/after audit snapshots; current records are not substituted.",
    })))
}

/// Read-only historical analytics derived from the same reconstruction as/// Read-only historical analytics derived from the same reconstruction as
/// replay. It does not mutate records or create work.
pub async fn analytics(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    event_id: &str,
) -> ApiResult<Response> {
    let mut query = HashMap::new();
    query.insert("limit".to_string(), "500".to_string());
    let replay_response = replay(state, headers, &query, session, event_id).await?;
    let body = axum::body::to_bytes(replay_response.into_body(), 4 * 1024 * 1024)
        .await
        .map_err(|_| ApiError::unavailable("replay_analytics_failed", "Could not read the replay timeline."))?;
    let replay: Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError::unavailable("replay_analytics_failed", "The replay timeline was not valid JSON."))?;
    let items = replay.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut entity_counts: HashMap<String, usize> = HashMap::new();
    let mut status_counts: HashMap<String, usize> = HashMap::new();
    let mut first_at: Option<String> = None;
    let mut last_at: Option<String> = None;
    for item in &items {
        if let Some(kind) = item.get("entity_type").and_then(Value::as_str) {
            *entity_counts.entry(kind.to_string()).or_default() += 1;
        }
        if let Some(status) = item.get("status").and_then(Value::as_str).filter(|value| !value.is_empty()) {
            *status_counts.entry(status.to_string()).or_default() += 1;
        }
        if let Some(at) = item.get("at").and_then(Value::as_str).filter(|value| !value.is_empty()) {
            if first_at.as_deref().map(|current| at < current).unwrap_or(true) {
                first_at = Some(at.to_string());
            }
            if last_at.as_deref().map(|current| at > current).unwrap_or(true) {
                last_at = Some(at.to_string());
            }
        }
    }
    Ok(web::json_response(json!({
        "event_id": event_id,
        "mode": "historical_analytics",
        "read_only": true,
        "side_effects": "none",
        "total_entries": items.len(),
        "entity_counts": entity_counts,
        "status_counts": status_counts,
        "first_entry_at": first_at,
        "last_entry_at": last_at,
        "replay_total": replay.get("total").cloned().unwrap_or(Value::Null),
        "truncated": replay.get("truncated").cloned().unwrap_or(Value::Bool(false)),
        "note": "Derived only from authoritative replay records; no live rows are changed.",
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
    async fn call(app: Router, uri: &str) -> (StatusCode, Value) {
        let response = app.oneshot(Request::builder().method(axum::http::Method::GET).uri(uri)
            .header("authorization", format!("Bearer {}", token()))
            .body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }
    fn dataset(id: &str, name: &str, entity: &str, description: &str) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":false,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }

    #[tokio::test]
    async fn replay_is_sorted_read_only_and_uses_only_get_requests() {
        let server = MockServer::start().await;
        let specs: Vec<(tier2::DatasetSpec, &str, &str, &str, bool)> = tier2::DATASETS
            .iter()
            .filter(|spec| spec.id != "sos-emergency-events")
            .map(|spec| (*spec, spec.name, spec.entity_type, spec.description, spec.public))
            .collect();
        for (spec, name, entity, desc, public) in specs {
            let mut ds = dataset(spec.id, name, entity, desc);
            ds["public"] = json!(public);
            Mock::given(method("GET")).and(path(format!("/v1/capabilities/datasets/{}", spec.id).as_str())).respond_with(ResponseTemplate::new(200).set_body_json(ds)).mount(&server).await;
            let items = match spec.id {
                "sos-operational-tickets" => vec![rec("ticket-1",1,json!({"id":"ticket-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Ticket","status":"assigned","updated_at":"2026-12-04T02:00:00.000Z"}))],
                "sos-alerts" => vec![rec("alert-1",1,json!({"id":"alert-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Alert","status":"verified","observed_at":"2026-12-04T01:00:00.000Z"}))],
                "sos-damage-assessments" => vec![rec("damage-1",1,json!({"id":"damage-1","organization_id":"org-a","emergency_event_id":"event-1","category":"housing","status":"verified","assessed_at":"2026-12-04T03:00:00.000Z"}))],
                _ => vec![],
            };
            Mock::given(method("GET")).and(path(format!("/v1/capabilities/datasets/{}/records", spec.id).as_str())).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":items,"total":items.len(),"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        }
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","organization_id":"org-a","title":"Storm","status":"active","description":"Synthetic storm","created_at":"2026-12-04T00:00:00.000Z"})))).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app.clone(), "/v1/emergency/events/event-1/replay").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["read_only"], true);
        assert_eq!(body["side_effects"], "none");
        let items = body["items"].as_array().unwrap();
        assert!(items.len() >= 4, "{body}");
        let times: Vec<&str> = items.iter().filter_map(|item| item["at"].as_str()).collect();
        let mut sorted = times.clone();
        sorted.sort();
        assert_eq!(times, sorted);
        assert!(items.iter().any(|item| item["entity_type"] == "alert"));
        assert!(items.iter().any(|item| item["entity_type"] == "recovery_project" || item["entity_type"] == "ticket"));

        let (status, analytics) = call(app, "/v1/emergency/events/event-1/analytics").await;
        assert_eq!(status, StatusCode::OK, "{analytics}");
        assert_eq!(analytics["read_only"], true);
        assert!(analytics["total_entries"].as_u64().unwrap_or(0) >= 4);
        assert!(analytics["entity_counts"]["alert"].as_u64().unwrap_or(0) >= 1);
    }
}
