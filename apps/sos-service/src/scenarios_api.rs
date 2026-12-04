// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Transparent forecast and impact scenarios.
//!
//! Scenarios are structured planning records, not official meteorological
//! forecasts. Methodology, assumptions, evidence references, uncertainty and
//! freshness are explicit. Unknown population exposure stays `null` with a
//! machine-readable state instead of becoming zero.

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

const SCENARIO_TYPES: &[&str] = &["expected", "less_severe", "adverse", "cascading"];
const STATUSES: &[&str] = &["draft", "approved", "rejected", "superseded"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Scenario {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    title: String,
    scenario_type: String,
    hazard_type: String,
    forecast_refs: Vec<String>,
    assumptions: Vec<Value>,
    methodology: String,
    confidence: String,
    population_exposed: Option<f64>,
    population_state: String,
    affected_infrastructure: Vec<Value>,
    evidence_refs: Vec<Value>,
    affected_sectors: Vec<String>,
    vulnerable_groups: Vec<Value>,
    uncertainty: String,
    valid_from: Option<String>,
    valid_until: Option<String>,
    status: String,
    review: Option<Value>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.scenario.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("scenarios_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("scenarios_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("scenarios_field_required", format!("{key} is required")))
}

fn number(body: &Map<String, Value>, key: &str) -> Result<Option<f64>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_f64().filter(|number| number.is_finite() && *number >= 0.0).map(Some)
            .ok_or_else(|| ApiError::bad_request("scenarios_number_invalid", format!("{key} must be a non-negative number"))),
    }
}

fn list(body: &Map<String, Value>, key: &str, max: usize) -> Vec<Value> {
    body.get(key).and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(max).collect()
}

fn string_list(body: &Map<String, Value>, key: &str, max: usize) -> Vec<String> {
    body.get(key).and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).take(max).collect()).unwrap_or_default()
}

fn deterministic_id(org: &str, key: &str) -> String {
    use sha2::Digest;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    hasher.update(b"scenario|");
    hasher.update(org.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    format!("scenario-{}", hasher.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

fn parse(row: &Map<String, Value>) -> ApiResult<Scenario> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored impact scenario is invalid");
        ApiError::bad_gateway("invalid_impact_scenario", "An impact scenario is not readable.")
    })
}

async fn get(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Map<String, Value>, Scenario)> {
    let row = tier2::get(&state.tier2, opts, tier2::IMPACT_SCENARIOS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("impact_scenario_not_found", "Impact scenario was not found.")
        } else {
            error
        }
    })?;
    let scenario = parse(&row)?;
    Ok((row, scenario))
}

async fn create(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    event_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("scenarios_write_required", "Creating an impact scenario requires emergency:write."));
    }
    let opts = options(state, headers, session);
    tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    let scenario_type = text(body, "scenario_type", 40)?.unwrap_or_else(|| "expected".into());
    if !SCENARIO_TYPES.contains(&scenario_type.as_str()) {
        return Err(ApiError::bad_request("scenarios_type_invalid", "Unknown scenario type.").with_details(json!({"allowed": SCENARIO_TYPES})));
    }
    let methodology = required(body, "methodology", 4_000)?;
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id(org, &format!("{event_id}:{key}")))
        .unwrap_or_else(|| format!("scenario-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok((_, existing)) = get(state, &opts, &id).await {
            if existing.organization_id != org { return Err(ApiError::not_found("impact_scenario_not_found", "Impact scenario was not found.")); }
            return Ok(web::json_response(json!({"scenario": existing, "idempotent": true})));
        }
    }
    let population = number(body, "population_exposed")?;
    let now = crate::now_iso();
    let scenario = Scenario {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: event_id.into(),
        title: required(body, "title", 200)?,
        scenario_type,
        hazard_type: text(body, "hazard_type", 80)?.unwrap_or_default(),
        forecast_refs: string_list(body, "forecast_refs", 50),
        assumptions: list(body, "assumptions", 100),
        methodology,
        confidence: text(body, "confidence", 40)?.unwrap_or_else(|| "unknown".into()),
        population_exposed: population,
        population_state: if population.is_some() { "known".into() } else { "unknown".into() },
        affected_infrastructure: list(body, "affected_infrastructure", 500),
        evidence_refs: list(body, "evidence_refs", 500),
        affected_sectors: string_list(body, "affected_sectors", 50),
        vulnerable_groups: list(body, "vulnerable_groups", 50),
        uncertainty: text(body, "uncertainty", 2_000)?.unwrap_or_default(),
        valid_from: text(body, "valid_from", 80)?,
        valid_until: text(body, "valid_until", 80)?,
        status: "draft".into(),
        review: None,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"created","at":now,"by":claims.username})],
    };
    let patch = serde_json::to_value(&scenario).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::IMPACT_SCENARIOS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let (_, existing) = get(state, &opts, &id).await?;
            Ok(web::json_response(json!({"scenario": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_scenarios(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
    event_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::IMPACT_SCENARIOS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let scenario = parse(row)?;
        if scenario.organization_id != org || scenario.emergency_event_id != event_id { continue; }
        if let Some(kind) = query.get("scenario_type") { if &scenario.scenario_type != kind { continue; } }
        if let Some(status) = query.get("status") { if &scenario.status != status { continue; } }
        items.push(scenario);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|scenario| json!(scenario)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_route(state: &AppState, headers: &HeaderMap, org: &str, id: &str) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let (_, scenario) = get(state, &opts, id).await?;
    if scenario.organization_id != org {
        return Err(ApiError::not_found("impact_scenario_not_found", "Impact scenario was not found."));
    }
    Ok(web::json_response(json!(scenario)))
}


async fn generate_from_evidence(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    event_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden(
            "scenarios_write_required",
            "Generating an evidence-based scenario requires emergency:write.",
        ));
    }
    let opts = options(state, headers, session);
    let event = tier2::get(&state.tier2, &opts, tier2::EVENTS, event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    let observations = tier2::list_all(&state.tier2, &opts, tier2::OBSERVATIONS, state.config.max_scan_records).await?;
    if observations.truncated {
        return Err(ApiError::unavailable(
            "scenario_evidence_incomplete",
            "Cannot prove the observation evidence is complete.",
        ));
    }
    let mut relevant = Vec::new();
    for row in &observations.items {
        let owner = row.get("organization_id").and_then(Value::as_str).unwrap_or("");
        if !owner.is_empty() && owner != org {
            continue;
        }
        if row.get("emergency_event_id").and_then(Value::as_str) != Some(event_id) {
            continue;
        }
        relevant.push(row.clone());
    }
    if relevant.is_empty() {
        return Err(ApiError::conflict(
            "scenario_evidence_required",
            "No authoritative observations are linked to this event; refusing to fabricate a forecast.",
        ));
    }
    let mut hazards: HashMap<String, usize> = HashMap::new();
    let mut evidence_refs = Vec::new();
    for row in &relevant {
        if let Some(hazard) = row.get("hazard_type").and_then(Value::as_str).filter(|value| !value.is_empty()) {
            *hazards.entry(hazard.to_string()).or_default() += 1;
        }
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            evidence_refs.push(json!({
                "kind": "observation",
                "id": id,
                "source_id": row.get("source_id"),
                "observed_at": row.get("observed_at"),
                "authoritative": row.get("authoritative"),
            }));
        }
    }
    let hazard_type = hazards
        .iter()
        .max_by_key(|(_, count)| **count)
        .map(|(hazard, _)| hazard.clone())
        .unwrap_or_else(|| "multi_hazard".into());
    let scenario_type = text(body, "scenario_type", 40)?.unwrap_or_else(|| "adverse".into());
    if !SCENARIO_TYPES.contains(&scenario_type.as_str()) {
        return Err(ApiError::bad_request("scenarios_type_invalid", "Unknown scenario type."));
    }
    let title = text(body, "title", 200)?.unwrap_or_else(|| {
        format!(
            "Evidence-based {} scenario for {}",
            hazard_type,
            event.get("title").and_then(Value::as_str).unwrap_or(event_id)
        )
    });
    let methodology = text(body, "methodology", 4_000)?.unwrap_or_else(|| {
        "Deterministic aggregation of authoritative observations and indexed evidence; explicit uncertainty; not an official forecast.".into()
    });
    let confidence = if relevant.len() >= 5 { "medium" } else { "low" };
    let assumptions = vec![
        json!({"id": "a1", "text": format!("{} authoritative observation(s) linked to the event", relevant.len())}),
        json!({"id": "a2", "text": format!("Dominant observed hazard type: {hazard_type}")}),
        json!({"id": "a3", "text": "Population exposure remains unknown unless separately verified."}),
    ];
    let mut generated = body.clone();
    generated.insert("title".into(), json!(title));
    generated.insert("scenario_type".into(), json!(scenario_type));
    generated.insert("hazard_type".into(), json!(hazard_type));
    generated.insert("methodology".into(), json!(methodology));
    generated.insert("confidence".into(), json!(confidence));
    generated.insert("assumptions".into(), Value::Array(assumptions));
    generated.insert("evidence_refs".into(), Value::Array(evidence_refs));
    generated.insert("uncertainty".into(), json!("Scenario is an evidence summary, not an official meteorological forecast. Population exposure and cascading impacts require human verification."));
    if !generated.contains_key("client_request_id") {
        generated.insert("client_request_id".into(), json!(format!("evidence-{event_id}-{}", crate::now_iso())));
    }
    create(state, headers, &generated, session, org, event_id).await
}

async fn review(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden("scenarios_review_required", "Reviewing an impact scenario requires emergency:eop."));
    }
    let expected = body.get("expected_version").and_then(Value::as_i64)
        .or(tier2::requested_version(headers, Some(body))?)
        .ok_or_else(|| ApiError::new(StatusCode::PRECONDITION_REQUIRED, "scenarios_version_required", "Send If-Match or expected_version."))?;
    let decision = required(body, "decision", 20)?;
    if !["approve", "reject", "supersede"].contains(&decision.as_str()) {
        return Err(ApiError::bad_request("scenarios_decision_invalid", "decision must be approve, reject or supersede."));
    }
    let opts = options(state, headers, session);
    let (_, mut scenario) = get(state, &opts, id).await?;
    if scenario.organization_id != org {
        return Err(ApiError::not_found("impact_scenario_not_found", "Impact scenario was not found."));
    }
    let next = match decision.as_str() { "approve" => "approved", "reject" => "rejected", _ => "superseded" };
    if scenario.status == next {
        return Ok(web::json_response(json!({"scenario": scenario, "idempotent": true})));
    }
    let now = crate::now_iso();
    scenario.status = next.into();
    scenario.review = Some(json!({"decision": decision, "by": claims.username, "actor_id": claims.sub, "role": claims.role, "at": now, "note": body.get("note").cloned().unwrap_or(Value::Null)}));
    scenario.updated_by = claims.username.clone();
    scenario.updated_at = now.clone();
    scenario.history.push(json!({"action":"reviewed","to":next,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&scenario).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::IMPACT_SCENARIOS, id, patch, Some(expected)).await?))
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
        ("GET", ["v1", "emergency", "events", event_id, "scenarios"]) => list_scenarios(state, headers, query, org, event_id).await,
        ("POST", ["v1", "emergency", "events", event_id, "scenarios"]) => create(state, headers, body, session, org, event_id).await,
        ("POST", ["v1", "emergency", "events", event_id, "scenarios", "from-evidence"]) => generate_from_evidence(state, headers, body, session, org, event_id).await,
        ("GET", ["v1", "emergency", "scenarios", id]) => get_route(state, headers, org, id).await,
        ("POST", ["v1", "emergency", "scenarios", id, "review"]) => review(state, headers, body, session, org, id).await,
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

    #[tokio::test]
    async fn unknown_population_stays_null_and_approved_scenario_is_versioned() {
        let server = MockServer::start().await;
        let mut events = dataset("sos-emergency-events","SynapseCitySOS emergency events","EmergencyEvent","Emergency event command records");
        events["public"] = json!(true);
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events")).respond_with(ResponseTemplate::new(200).set_body_json(events)).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","organization_id":"org-a"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-impact-scenarios")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-impact-scenarios","SynapseCitySOS impact scenarios","ImpactScenario","Structured expected, adverse and cascading impact scenarios with explicit uncertainty"))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-impact-scenarios/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("scenario-1",1,json!({"id":"scenario-1","organization_id":"org-a","population_exposed":null,"population_state":"unknown","status":"draft"})))).expect(1).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-impact-scenarios/records/scenario-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("scenario-1",1,json!({"id":"scenario-1","organization_id":"org-a","population_exposed":null,"population_state":"unknown","status":"draft"})))).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-impact-scenarios/records/scenario-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("scenario-1",2,json!({"id":"scenario-1","organization_id":"org-a","status":"approved"})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app.clone(), "/v1/emergency/events/event-1/scenarios", json!({"title":"Adverse flood scenario","scenario_type":"adverse","methodology":"Synthetic scenario method","confidence":"low","client_request_id":"sc-1"})).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["population_state"], "unknown");
        assert!(body["population_exposed"].is_null());
        let (status, body) = call(app, "/v1/emergency/scenarios/scenario-1/review", json!({"expected_version":1,"decision":"approve"})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "approved");
    }
}
