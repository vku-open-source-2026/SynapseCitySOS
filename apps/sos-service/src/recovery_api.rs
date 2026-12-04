// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Recovery projects: active Phase 3 work, not a statistics dashboard.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::auth::{self, Claims};
use crate::domain::tickets;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2;
use crate::web;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Project {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    title: String,
    objective: String,
    phase: String,
    status: String,
    owner: String,
    priority: String,
    target_date: Option<String>,
    dependencies: Vec<String>,
    ticket_ids: Vec<String>,
    milestones: Vec<Value>,
    evidence: Vec<Value>,
    history: Vec<Value>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.recovery.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else { return Err(ApiError::bad_request("recovery_field_invalid", format!("{key} must be a string"))) };
    let value = value.trim();
    if value.len() > max { return Err(ApiError::bad_request("recovery_field_too_long", format!("{key} exceeds {max} characters"))); }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|v| !v.is_empty()).ok_or_else(|| ApiError::bad_request("recovery_field_required", format!("{key} is required")))
}

fn list(body: &Map<String, Value>, key: &str, max: usize) -> Result<Vec<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(Vec::new()) };
    let Some(items) = value.as_array() else { return Err(ApiError::bad_request("recovery_list_invalid", format!("{key} must be an array"))) };
    if items.len() > max { return Err(ApiError::bad_request("recovery_list_invalid", format!("{key} supports at most {max} entries"))); }
    let values: Vec<String> = items.iter().filter_map(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect();
    if values.len() != items.len() { return Err(ApiError::bad_request("recovery_list_invalid", format!("{key} must contain strings"))); }
    Ok(values)
}

fn actor(session: Option<&Claims>) -> (String, String) {
    session.map(|c| (c.username.clone(), c.role.clone())).unwrap_or_else(|| ("system".into(), "system".into()))
}

fn parse(row: &Map<String, Value>) -> ApiResult<Project> {
    let project: Project = serde_json::from_value(Value::Object(row.clone())).map_err(|e| {
        tracing::warn!(error = %e, "stored recovery project is invalid");
        ApiError::bad_gateway("invalid_recovery_project", "A recovery project is not readable.")
    })?;
    if project.organization_id.is_empty() { return Err(ApiError::conflict("recovery_organization_missing", "The recovery project has no organization binding.")); }
    Ok(project)
}

fn ensure_org(project: &Project, org: &str) -> ApiResult<()> {
    if project.organization_id != org { return Err(ApiError::not_found("recovery_project_not_found", "Recovery project was not found.")); }
    Ok(())
}

fn version(headers: &HeaderMap, body: &Map<String, Value>) -> ApiResult<i64> {
    let header = tier2::requested_version(headers, Some(body))?;
    let body_v = body.get("expected_version").or_else(|| body.get("expectedVersion")).and_then(Value::as_i64);
    match (header, body_v) {
        (Some(h), Some(b)) if h != b => Err(ApiError::bad_request("version_precondition_mismatch", "If-Match and expected_version disagree.")),
        (Some(h), _) => Ok(h),
        (None, Some(b)) => Ok(b),
        (None, None) => Err(ApiError::new(StatusCode::PRECONDITION_REQUIRED, "recovery_version_required", "Send If-Match or expected_version.")),
    }
}

fn deterministic_id(org: &str, event: &str, key: &str) -> String {
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    use sha2::Digest;
    hasher.update(b"recovery|"); hasher.update(org.as_bytes()); hasher.update(b"|"); hasher.update(event.as_bytes()); hasher.update(b"|"); hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    format!("recovery-{}", digest.iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

async fn get_raw(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, tier2::RECOVERY_PROJECTS, id).await.map_err(|e| if e.status == StatusCode::NOT_FOUND { ApiError::not_found("recovery_project_not_found", "Recovery project was not found.") } else { e })
}

async fn create(state: &AppState, headers: &HeaderMap, body: &Map<String, Value>, session: Option<&Claims>, org: &str) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") { return Err(ApiError::forbidden("recovery_write_required", "Creating a recovery project requires emergency:write.")); }
    let event_id = required(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    tier2::get(&state.tier2, &opts, tier2::EVENTS, &event_id).await.map_err(|e| if e.status == StatusCode::NOT_FOUND { ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}.")) } else { e })?;
    let key = text(body, "client_request_id", 200)?.filter(|v| !v.is_empty());
    let id = key.as_deref().map(|k| deterministic_id(org, &event_id, k)).unwrap_or_else(|| format!("recovery-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok(row) = get_raw(state, &opts, &id).await { let existing = parse(&row)?; ensure_org(&existing, org)?; return Ok(web::json_response(json!({"project": existing, "idempotent": true}))); }
    }
    let now = crate::now_iso();
    let (username, _) = actor(session);
    let mut project = Project {
        id: id.clone(), organization_id: org.into(), emergency_event_id: event_id.clone(),
        title: required(body, "title", 200)?, objective: required(body, "objective", 2_000)?,
        phase: text(body, "phase", 40)?.unwrap_or_else(|| "short".into()),
        status: "planned".into(), owner: required(body, "owner", 200)?,
        priority: text(body, "priority", 40)?.unwrap_or_else(|| "medium".into()),
        target_date: text(body, "target_date", 80)?, dependencies: list(body, "dependencies", 100)?,
        ticket_ids: Vec::new(), milestones: body.get("milestones").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(100).collect(),
        evidence: body.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(50).collect(),
        history: Vec::new(), created_by: username.clone(), created_at: now.clone(), updated_by: username, updated_at: now.clone(), client_request_id: key,
    };
    if !["immediate","short","medium","long"].contains(&project.phase.as_str()) { return Err(ApiError::bad_request("recovery_phase_invalid", "phase must be immediate, short, medium or long.")); }
    if project.dependencies.iter().any(|d| d == &id) { return Err(ApiError::bad_request("recovery_dependency_self", "A recovery project cannot depend on itself.")); }
    if project.dependencies.len() != project.dependencies.iter().collect::<std::collections::HashSet<_>>().len() {
        return Err(ApiError::bad_request("recovery_dependency_duplicate", "Restoration dependencies must be unique."));
    }
    ensure_dependency_cycles(state, &opts, &id, org, &project.dependencies).await?;
    project.history.push(json!({"action":"created","at":now,"by":project.created_by}));
    let patch = serde_json::to_value(&project).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(e) if e.code == "record_exists" => { let row = get_raw(state, &opts, &id).await?; let existing = parse(&row)?; ensure_org(&existing, org)?; Ok(web::json_response(json!({"project":existing,"idempotent":true}))) }
        Err(e) => Err(e),
    }
}

async fn list_projects(state: &AppState, headers: &HeaderMap, query: &HashMap<String,String>, org: &str) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let p = parse(row)?;
        if p.organization_id != org { continue; }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) { if &p.emergency_event_id != event { continue; } }
        if let Some(status) = query.get("status") { if &p.status != status { continue; } }
        if let Some(phase) = query.get("phase") { if &p.phase != phase { continue; } }
        items.push(p);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|p| json!(p)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn ensure_completion_allowed(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    project: &Project,
    org: &str,
) -> ApiResult<()> {
    let mut unresolved = Vec::new();
    for ticket_id in &project.ticket_ids {
        let row = get_raw_ticket(state, opts, ticket_id).await?;
        let ticket: tickets::Ticket = serde_json::from_value(Value::Object(row.clone())).map_err(|e| {
            tracing::warn!(error = %e, "linked recovery ticket is invalid");
            ApiError::bad_gateway("invalid_recovery_ticket", "A linked recovery ticket is not readable.")
        })?;
        if ticket.organization_id != org {
            return Err(ApiError::not_found("ticket_not_found", "Linked recovery ticket was not found."));
        }
        if !tickets::is_terminal(&ticket) {
            unresolved.push(json!({"id": ticket.id, "status": ticket.status, "title": ticket.title}));
        }
    }
    if !unresolved.is_empty() {
        return Err(ApiError::conflict(
            "recovery_tickets_unresolved",
            "Recovery project completion requires all linked tickets to be terminal.",
        )
        .with_details(json!({ "unresolved": unresolved })));
    }
    Ok(())
}

async fn ensure_dependency_cycles(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    project_id: &str,
    org: &str,
    dependencies: &[String],
) -> ApiResult<()> {
    if dependencies.is_empty() {
        return Ok(());
    }
    let rows = tier2::list_all(&state.tier2, opts, tier2::RECOVERY_PROJECTS, state.config.max_scan_records).await?;
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for row in &rows.items {
        let p = parse(row)?;
        if p.organization_id == org {
            graph.insert(p.id.clone(), p.dependencies.clone());
        }
    }
    graph.insert(project_id.to_string(), dependencies.to_vec());
    // A cycle exists if a declared dependency can reach the new project.
    let mut stack: Vec<String> = dependencies.to_vec();
    let mut seen = std::collections::HashSet::new();
    while let Some(node) = stack.pop() {
        if node == project_id {
            return Err(ApiError::conflict(
                "recovery_dependency_cycle",
                "The restoration dependency would create a cycle.",
            ));
        }
        if !seen.insert(node.clone()) {
            continue;
        }
        if let Some(next) = graph.get(&node) {
            stack.extend(next.iter().cloned());
        }
    }
    Ok(())
}

async fn status_change(state: &AppState, headers: &HeaderMap, body: &Map<String,Value>, session: Option<&Claims>, org: &str, id: &str, action: &str) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if action == "approve" && !auth::has_permission(claims, "emergency:eop") { return Err(ApiError::forbidden("recovery_approval_required", "Approving a recovery project requires emergency:eop.")); }
    if action != "approve" && !auth::has_permission(claims, "emergency:dispatch") { return Err(ApiError::forbidden("recovery_dispatch_required", "This recovery transition requires emergency:dispatch.")); }
    let v = version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let mut project = parse(&row)?;
    ensure_org(&project, org)?;
    let (to, reason_required) = match action {
        "approve" => ("approved", false),
        "activate" => ("active", false),
        "block" => ("blocked", true),
        "resume" => ("active", false),
        "complete" => ("completed", false),
        "cancel" => ("cancelled", true),
        _ => return Err(ApiError::bad_request("recovery_transition_invalid", "Unknown recovery transition.")),
    };
    let allowed = match (project.status.as_str(), to) {
        ("planned","approved") | ("approved","active") | ("active","blocked") | ("blocked","active") | ("active","completed") | ("planned","cancelled") | ("approved","cancelled") | ("active","cancelled") | ("blocked","cancelled") => true,
        _ => false,
    };
    if !allowed { return Err(ApiError::conflict("recovery_transition_invalid", format!("cannot move recovery project from {} to {to}", project.status))); }
    if to == "completed" {
        ensure_completion_allowed(state, &opts, &project, org).await?;
    }
    let reason = text(body, "reason", 2_000)?;
    if reason_required && reason.as_deref().unwrap_or("").is_empty() { return Err(ApiError::bad_request("recovery_reason_required", "This transition requires a reason.")); }
    let (username, _) = actor(session);
    project.status = to.into(); project.updated_by = username.clone(); project.updated_at = crate::now_iso();
    project.history.push(json!({"action":action,"to":to,"at":project.updated_at,"by":username,"reason":reason}));
    let patch = serde_json::to_value(&project).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, id, patch, Some(v)).await?))
}

async fn create_ticket(state: &AppState, headers: &HeaderMap, body: &Map<String,Value>, session: Option<&Claims>, org: &str, id: &str) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") { return Err(ApiError::forbidden("recovery_write_required", "Creating recovery work requires emergency:write.")); }
    let v = version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let project = parse(&row)?;
    ensure_org(&project, org)?;
    if !matches!(project.status.as_str(), "approved" | "active" | "blocked") { return Err(ApiError::conflict("recovery_not_active", "Recovery work can only be created for an approved or active project.")); }
    let key = text(body, "client_request_id", 200)?.filter(|v| !v.is_empty()).unwrap_or_else(|| format!("recovery-ticket-{id}"));
    let ticket_id = format!("ticket-recovery-{}", deterministic_id(org, &project.emergency_event_id, &key).trim_start_matches("recovery-"));
    let now = crate::now_iso();
    let actor = tickets::Actor { id: claims.sub.clone(), username: claims.username.clone(), email: claims.email.clone(), role: claims.role.clone(), permissions: if claims.permissions.is_empty() { auth::role_permissions(&claims.role) } else { claims.permissions.clone() }, organization_id: org.into() };
    let mut input = Map::new();
    input.insert("emergency_event_id".into(), json!(project.emergency_event_id));
    input.insert("title".into(), body.get("title").cloned().unwrap_or_else(|| json!(format!("Recovery: {}", project.title))));
    input.insert("description".into(), body.get("description").cloned().unwrap_or_else(|| json!(project.objective)));
    input.insert("phase".into(), json!("recover"));
    input.insert("kind".into(), json!("recovery"));
    input.insert("priority".into(), body.get("priority").cloned().unwrap_or_else(|| json!(project.priority)));
    input.insert("owner".into(), json!({"kind":"queue","id":format!("role:{}",project.owner),"label":project.owner,"members":[]}));
    input.insert("source".into(), json!({"type":"recovery_project","id":project.id}));
    input.insert("metadata".into(), json!({"recovery_project_id":project.id,"recovery_phase":project.phase}));
    let ticket = tickets::new_ticket(&ticket_id, org, &input, &actor, &now).map_err(ApiError::from)?;
    let ticket_row = match tier2::write(&state.tier2, &opts, tier2::TICKETS, tickets::to_patch(&ticket), Some(&ticket_id)).await {
        Ok(row) => row,
        Err(e) if e.code == "record_exists" => get_raw_ticket(state, &opts, &ticket_id).await?,
        Err(e) => return Err(e),
    };
    let mut project = project.clone();
    if !project.ticket_ids.contains(&ticket_id) { project.ticket_ids.push(ticket_id.clone()); }
    project.updated_by = claims.username.clone(); project.updated_at = now.clone();
    project.history.push(json!({"action":"ticket_linked","ticket_id":ticket_id,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&project).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::update(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, id, patch, Some(v)).await {
        Ok(project_row) => Ok(web::json_response(json!({"project":project_row,"ticket":ticket_row,"idempotent":false}))),
        Err(e) => Err(ApiError::bad_gateway("recovery_ticket_partial", format!("Ticket {ticket_id} was created but the project could not be updated: {}", e.message)).with_details(json!({"project_id":id,"ticket_id":ticket_id}))),
    }
}

async fn get_raw_ticket(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<Map<String,Value>> {
    tier2::get(&state.tier2, opts, tier2::TICKETS, id).await.map_err(|e| if e.status == StatusCode::NOT_FOUND { ApiError::not_found("ticket_not_found", "Ticket was not found.") } else { e })
}

// ---------------------------------------------------------------------------
// Needs assessment
// ---------------------------------------------------------------------------

const NEED_CATEGORIES: &[&str] = &[
    "shelter", "food", "water", "medical", "sanitation", "energy", "transport",
    "communications", "education", "livelihood", "protection", "other",
];
const NEED_STATUSES: &[&str] = &["reported", "verified", "in_progress", "met", "cancelled"];
const MAX_NEED_HISTORY: usize = 500;
const MAX_NEED_EVIDENCE: usize = 50;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Need {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    title: String,
    category: String,
    description: String,
    affected_population: Option<f64>,
    population_state: String,
    required_quantity: Option<f64>,
    required_unit: Option<String>,
    quantity_state: String,
    existing_assistance: Option<f64>,
    assistance_state: String,
    unmet_quantity: Option<f64>,
    resource_shortage: String,
    service_interruption: String,
    responsible_organization: String,
    priority: String,
    status: String,
    damage_assessment_ids: Vec<String>,
    evidence: Vec<Value>,
    verification: Option<Value>,
    distribution: Option<Value>,
    duplicate_assistance_risk: Option<Value>,
    history: Vec<Value>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
}

fn quantity(body: &Map<String, Value>, key: &str) -> Result<Option<f64>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite() && *number >= 0.0)
            .map(Some)
            .ok_or_else(|| ApiError::bad_request("recovery_quantity_invalid", format!("{key} must be a non-negative number"))),
    }
}

fn string_list_bounded(body: &Map<String, Value>, key: &str, max: usize) -> Result<Vec<String>, ApiError> {
    let values = list(body, key, max)?;
    let unique: std::collections::HashSet<&String> = values.iter().collect();
    if unique.len() != values.len() {
        return Err(ApiError::bad_request("recovery_list_duplicate", format!("{key} must not contain duplicates")));
    }
    Ok(values)
}

fn compute_unmet(required: Option<f64>, existing: Option<f64>) -> Option<f64> {
    match (required, existing) {
        (Some(required), Some(existing)) => Some((required - existing).max(0.0)),
        _ => None,
    }
}

fn parse_need(row: &Map<String, Value>) -> ApiResult<Need> {
    let need: Need = serde_json::from_value(Value::Object(row.clone())).map_err(|e| {
        tracing::warn!(error = %e, "stored needs assessment is invalid");
        ApiError::bad_gateway("invalid_needs_assessment", "A needs assessment is not readable.")
    })?;
    if need.organization_id.is_empty() {
        return Err(ApiError::conflict("needs_organization_missing", "The needs assessment has no organization binding."));
    }
    Ok(need)
}

fn ensure_need_org(need: &Need, org: &str) -> ApiResult<()> {
    if need.organization_id != org {
        return Err(ApiError::not_found("needs_assessment_not_found", "Needs assessment was not found."));
    }
    Ok(())
}

async fn get_raw_need(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, tier2::NEEDS, id).await.map_err(|e| {
        if e.status == StatusCode::NOT_FOUND {
            ApiError::not_found("needs_assessment_not_found", "Needs assessment was not found.")
        } else {
            e
        }
    })
}

/// A needs record may reference damage assessments, but only verified
/// assessments from the same event and organization can justify a need.
async fn ensure_verified_damage(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    ids: &[String],
    org: &str,
    event_id: &str,
) -> ApiResult<()> {
    for id in ids {
        let row = tier2::get(&state.tier2, opts, tier2::DAMAGE, id).await.map_err(|e| {
            if e.status == StatusCode::NOT_FOUND {
                ApiError::bad_request("needs_damage_not_found", format!("No damage assessment {id}."))
            } else {
                e
            }
        })?;
        let status = row.get("status").and_then(Value::as_str).unwrap_or("");
        let row_org = row.get("organization_id").and_then(Value::as_str).unwrap_or("");
        if !row_org.is_empty() && row_org != org {
            return Err(ApiError::not_found("damage_assessment_not_found", "Damage assessment was not found."));
        }
        let row_event = row.get("emergency_event_id").and_then(Value::as_str).unwrap_or("");
        if !row_event.is_empty() && row_event != event_id {
            return Err(ApiError::bad_request("needs_damage_event_mismatch", "Damage assessments must belong to the same emergency event."));
        }
        if status != "verified" {
            return Err(ApiError::conflict(
                "needs_damage_not_verified",
                format!("Damage assessment {id} is {status}; only verified damage can justify a needs assessment."),
            ).with_details(json!({"damage_assessment_id": id, "status": status})));
        }
    }
    Ok(())
}

/// Detect the risk that two needs records describe the same assistance target.
/// This is deliberately bounded and conservative: a shared verified damage
/// reference in the same category is strong evidence, not an automatic merge.
async fn duplicate_assistance_risk(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    org: &str,
    event_id: &str,
    category: &str,
    damage_ids: &[String],
) -> ApiResult<Value> {
    if damage_ids.is_empty() {
        return Ok(json!({"detected": false, "matches": []}));
    }
    let rows = tier2::list_all(&state.tier2, opts, tier2::NEEDS, state.config.max_scan_records).await?;
    let mut matches = Vec::new();
    for row in &rows.items {
        let Ok(existing) = parse_need(row) else { continue };
        if existing.organization_id != org
            || existing.emergency_event_id != event_id
            || existing.category != category
            || existing.status == "cancelled"
        {
            continue;
        }
        let overlap: Vec<&String> = existing
            .damage_assessment_ids
            .iter()
            .filter(|id| damage_ids.contains(id))
            .collect();
        if !overlap.is_empty() {
            matches.push(json!({
                "id": existing.id,
                "status": existing.status,
                "shared_damage_assessment_ids": overlap,
            }));
        }
    }
    Ok(json!({"detected": !matches.is_empty(), "matches": matches}))
}

async fn create_need(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("needs_write_required", "Creating a needs assessment requires emergency:write."));
    }
    let event_id = required(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    let event = tier2::get(&state.tier2, &opts, tier2::EVENTS, &event_id).await.map_err(|e| {
        if e.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            e
        }
    })?;
    if let Some(event_org) = event.get("organization_id").and_then(Value::as_str).filter(|v| !v.is_empty()) {
        if event_org != org {
            return Err(ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}.")));
        }
    }
    let damage_ids = string_list_bounded(body, "damage_assessment_ids", 50)?;
    ensure_verified_damage(state, &opts, &damage_ids, org, &event_id).await?;
    let category = text(body, "category", 40)?
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "other".into());
    if !NEED_CATEGORIES.contains(&category.as_str()) {
        return Err(ApiError::bad_request("needs_category_invalid", "Unknown needs category.").with_details(json!({"allowed": NEED_CATEGORIES})));
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key
        .as_deref()
        .map(|key| deterministic_id(org, &event_id, &format!("need:{key}")))
        .unwrap_or_else(|| format!("need-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok(row) = get_raw_need(state, &opts, &id).await {
            let existing = parse_need(&row)?;
            ensure_need_org(&existing, org)?;
            return Ok(web::json_response(json!({"need": existing, "idempotent": true})));
        }
    }
    let required_quantity = quantity(body, "required_quantity")?;
    let existing_assistance = quantity(body, "existing_assistance")?;
    let affected_population = quantity(body, "affected_population")?;
    let now = crate::now_iso();
    let (username, _) = actor(session);
    let mut need = Need {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: event_id.clone(),
        title: required(body, "title", 200)?,
        category: category.clone(),
        description: text(body, "description", 4_000)?.unwrap_or_default(),
        affected_population,
        population_state: if affected_population.is_some() { "known".into() } else { "unknown".into() },
        required_quantity,
        required_unit: text(body, "required_unit", 40)?,
        quantity_state: if required_quantity.is_some() { "reported".into() } else { "unknown".into() },
        existing_assistance,
        assistance_state: if existing_assistance.is_some() { "reported".into() } else { "unknown".into() },
        unmet_quantity: compute_unmet(required_quantity, existing_assistance),
        resource_shortage: text(body, "resource_shortage", 1_000)?.unwrap_or_default(),
        service_interruption: text(body, "service_interruption", 1_000)?.unwrap_or_default(),
        responsible_organization: text(body, "responsible_organization", 200)?.unwrap_or_default(),
        priority: text(body, "priority", 40)?.unwrap_or_else(|| "medium".into()),
        status: "reported".into(),
        damage_assessment_ids: damage_ids.clone(),
        evidence: body.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(MAX_NEED_EVIDENCE).collect(),
        verification: None,
        distribution: body.get("distribution").cloned(),
        duplicate_assistance_risk: Some(duplicate_assistance_risk(state, &opts, org, &event_id, &category, &damage_ids).await?),
        history: Vec::new(),
        created_by: username.clone(),
        created_at: now.clone(),
        updated_by: username,
        updated_at: now.clone(),
        client_request_id: key,
    };
    need.history.push(json!({"action":"reported","at":now,"by":need.created_by}));
    let patch = serde_json::to_value(&need).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::NEEDS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(e) if e.code == "record_exists" => {
            let existing = parse_need(&get_raw_need(state, &opts, &id).await?)?;
            ensure_need_org(&existing, org)?;
            Ok(web::json_response(json!({"need": existing, "idempotent": true})))
        }
        Err(e) => Err(e),
    }
}

async fn list_needs(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::NEEDS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let need = parse_need(row)?;
        if need.organization_id != org {
            continue;
        }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) {
            if &need.emergency_event_id != event {
                continue;
            }
        }
        if let Some(status) = query.get("status") {
            if &need.status != status {
                continue;
            }
        }
        if let Some(category) = query.get("category") {
            if &need.category != category {
                continue;
            }
        }
        if let Some(priority) = query.get("priority") {
            if &need.priority != priority {
                continue;
            }
        }
        items.push(need);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|need| json!(need)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_need(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let need = parse_need(&get_raw_need(state, &opts, id).await?)?;
    ensure_need_org(&need, org)?;
    Ok(web::json_response(json!(need)))
}

async fn verify_need(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden("needs_verification_required", "Verifying a needs assessment requires emergency:eop."));
    }
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw_need(state, &opts, id).await?;
    let mut need = parse_need(&row)?;
    ensure_need_org(&need, org)?;
    if need.status == "verified" {
        return Ok(web::json_response(json!({"need": need, "idempotent": true})));
    }
    if !matches!(need.status.as_str(), "reported" | "in_progress") {
        return Err(ApiError::conflict("needs_not_verifiable", format!("Needs assessment is {}.", need.status)));
    }
    if need.history.len() >= MAX_NEED_HISTORY {
        return Err(ApiError::conflict("needs_history_limit", "The needs history limit has been reached."));
    }
    if let Some(value) = quantity(body, "required_quantity")? {
        need.required_quantity = Some(value);
        need.quantity_state = "verified".into();
        need.unmet_quantity = compute_unmet(need.required_quantity, need.existing_assistance);
    }
    if let Some(unit) = text(body, "required_unit", 40)? {
        need.required_unit = Some(unit);
    }
    if let Some(value) = quantity(body, "existing_assistance")? {
        need.existing_assistance = Some(value);
        need.assistance_state = "verified".into();
        need.unmet_quantity = compute_unmet(need.required_quantity, need.existing_assistance);
    }
    if let Some(value) = quantity(body, "affected_population")? {
        need.affected_population = Some(value);
        need.population_state = "verified".into();
    }
    let now = crate::now_iso();
    need.status = "verified".into();
    need.verification = Some(json!({
        "state": "verified",
        "by": claims.username,
        "actor_id": claims.sub,
        "role": claims.role,
        "at": now,
        "note": body.get("note").cloned().unwrap_or(Value::Null),
    }));
    need.history.push(json!({"action":"verified","from":"reported","to":"verified","at":now,"by":claims.username}));
    need.updated_by = claims.username.clone();
    need.updated_at = now;
    let patch = serde_json::to_value(&need).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::NEEDS, id, patch, Some(expected)).await?))
}

// ---------------------------------------------------------------------------
// Recovery strategy activation (exact approved version)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RecoveryActivation {
    id: String,
    organization_id: String,
    eop_plan_id: String,
    plan_version: i64,
    plan_record_version: i64,
    event_id: String,
    state: String,
    project_ids: Vec<String>,
    ticket_ids: Vec<String>,
    last_error: Option<String>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
}

fn parse_activation(row: &Map<String, Value>) -> ApiResult<RecoveryActivation> {
    let activation: RecoveryActivation = serde_json::from_value(Value::Object(row.clone())).map_err(|e| {
        tracing::warn!(error = %e, "stored recovery activation is invalid");
        ApiError::bad_gateway("invalid_recovery_activation", "A recovery activation is not readable.")
    })?;
    if activation.organization_id.is_empty() {
        return Err(ApiError::conflict("recovery_activation_organization_missing", "The recovery activation has no organization binding."));
    }
    Ok(activation)
}

async fn get_raw_activation(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<Option<(Map<String, Value>, i64)>> {
    match tier2::get(&state.tier2, opts, tier2::RECOVERY_ACTIVATIONS, id).await {
        Ok(row) => {
            let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
            Ok(Some((row, record_version)))
        }
        Err(error) if error.status == StatusCode::NOT_FOUND => Ok(None),
        Err(error) => Err(error),
    }
}

async fn set_activation_state(
    state: &AppState,
    opts: &synapsedx::RequestOptions,
    row: &Map<String, Value>,
    record_version: i64,
    state_value: &str,
    project_ids: &[String],
    ticket_ids: &[String],
    last_error: Option<&str>,
) -> ApiResult<(Map<String, Value>, i64)> {
    let mut record = row.clone();
    record.insert("state".into(), json!(state_value));
    record.insert("project_ids".into(), json!(project_ids));
    record.insert("ticket_ids".into(), json!(ticket_ids));
    record.insert("last_error".into(), json!(last_error));
    record.insert("updated_at".into(), json!(crate::now_iso()));
    let id = record.get("id").and_then(Value::as_str).unwrap_or("recovery-activation").to_string();
    let updated = tier2::update_known(&state.tier2, opts, tier2::RECOVERY_ACTIVATIONS, &id, record, record_version).await?;
    let new_version = updated.get("record_version").and_then(Value::as_i64).unwrap_or(record_version + 1);
    Ok((updated, new_version))
}

#[derive(Clone, Debug)]
struct StrategyProjectSpec {
    key: String,
    title: String,
    objective: String,
    owner: String,
    phase: String,
    priority: String,
    target_date: Option<String>,
    dependencies: Vec<String>,
    needs_assessment_ids: Vec<String>,
    milestones: Vec<Value>,
    evidence: Vec<Value>,
}

fn strategy_projects(plan: &Map<String, Value>) -> ApiResult<Vec<StrategyProjectSpec>> {
    let projects = plan.get("projects").and_then(Value::as_array).cloned().unwrap_or_default();
    if projects.is_empty() {
        return Err(ApiError::conflict("recovery_strategy_has_no_projects", "The approved recovery strategy has no projects."));
    }
    if projects.len() > 100 {
        return Err(ApiError::bad_request("recovery_strategy_too_large", "A recovery strategy supports at most 100 projects."));
    }
    let mut specs = Vec::new();
    let mut keys = std::collections::HashSet::new();
    for (index, value) in projects.iter().enumerate() {
        let object = value.as_object().ok_or_else(|| ApiError::bad_request("recovery_strategy_project_invalid", "Every strategy project must be an object."))?;
        let key = object
            .get("key")
            .or_else(|| object.get("project_key"))
            .or_else(|| object.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("project-{}", index + 1));
        if key.len() > 120 {
            return Err(ApiError::bad_request("recovery_strategy_project_invalid", "A project key is too long."));
        }
        if !keys.insert(key.clone()) {
            return Err(ApiError::conflict("recovery_strategy_project_duplicate", format!("Project key {key} is duplicated.")));
        }
        let title = object.get("title").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
            .ok_or_else(|| ApiError::bad_request("recovery_strategy_project_invalid", format!("Project {key} requires a title.")))?;
        let objective = object.get("objective").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
            .ok_or_else(|| ApiError::bad_request("recovery_strategy_project_invalid", format!("Project {key} requires an objective.")))?;
        let owner = object.get("owner").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
            .ok_or_else(|| ApiError::bad_request("recovery_strategy_project_invalid", format!("Project {key} requires an owner.")))?;
        let phase = object.get("phase").and_then(Value::as_str).unwrap_or("short").to_string();
        if !["immediate", "short", "medium", "long"].contains(&phase.as_str()) {
            return Err(ApiError::bad_request("recovery_strategy_project_invalid", format!("Project {key} has an invalid phase.")));
        }
        let dependencies = object.get("dependencies").and_then(Value::as_array).map(|values| {
            values.iter().filter_map(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect::<Vec<_>>()
        }).unwrap_or_default();
        if dependencies.len() > 100 {
            return Err(ApiError::bad_request("recovery_strategy_project_invalid", format!("Project {key} has too many dependencies.")));
        }
        specs.push(StrategyProjectSpec {
            key,
            title: title.chars().take(200).collect(),
            objective: objective.chars().take(2_000).collect(),
            owner: owner.chars().take(200).collect(),
            phase,
            priority: object.get("priority").and_then(Value::as_str).unwrap_or("high").to_string(),
            target_date: object.get("target_date").and_then(Value::as_str).map(str::to_string),
            dependencies,
            needs_assessment_ids: object.get("needs_assessment_ids").and_then(Value::as_array).map(|values| {
                values.iter().filter_map(Value::as_str).map(str::to_string).collect()
            }).unwrap_or_default(),
            milestones: object.get("milestones").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(100).collect(),
            evidence: object.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(50).collect(),
        });
    }
    // Dependency cycles inside the strategy are rejected before any write.
    let by_key: HashMap<&str, &StrategyProjectSpec> = specs.iter().map(|spec| (spec.key.as_str(), spec)).collect();
    for spec in &specs {
        for dependency in &spec.dependencies {
            if !by_key.contains_key(dependency.as_str()) {
                return Err(ApiError::bad_request("recovery_strategy_dependency_unknown", format!("Project {} depends on unknown project {dependency}.", spec.key)));
            }
        }
    }
    fn reaches(by_key: &HashMap<&str, &StrategyProjectSpec>, start: &str, target: &str, seen: &mut std::collections::HashSet<String>) -> bool {
        if !seen.insert(start.to_string()) {
            return false;
        }
        if let Some(spec) = by_key.get(start) {
            for dependency in &spec.dependencies {
                if dependency == target || reaches(by_key, dependency, target, seen) {
                    return true;
                }
            }
        }
        false
    }
    for spec in &specs {
        if reaches(&by_key, &spec.key, &spec.key, &mut std::collections::HashSet::new()) {
            return Err(ApiError::conflict("recovery_strategy_dependency_cycle", format!("Project {} participates in a restoration dependency cycle.", spec.key)));
        }
    }
    Ok(specs)
}

async fn activate_strategy(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    plan_id: &str,
    expected_override: Option<i64>,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:eop") {
        return Err(ApiError::forbidden("recovery_strategy_activation_required", "Activating a recovery strategy requires emergency:eop."));
    }
    let expected = match expected_override {
        Some(value) => value,
        None => version(headers, body)?,
    };
    let opts = options(state, headers, session);
    let plan = tier2::get(&state.tier2, &opts, tier2::EOP, plan_id).await.map_err(|e| {
        if e.status == StatusCode::NOT_FOUND {
            ApiError::not_found("recovery_strategy_not_found", format!("No recovery strategy {plan_id}."))
        } else {
            e
        }
    })?;
    let plan_record_version = plan.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    if plan_record_version != expected {
        return Err(ApiError::conflict(
            "recovery_strategy_version_stale",
            format!("Expected recovery strategy version {expected}, found {plan_record_version}."),
        ).with_details(json!({"current_version": plan_record_version})));
    }
    let status = plan.get("status").and_then(Value::as_str).unwrap_or("");
    if status != "approved" {
        return Err(ApiError::conflict("recovery_strategy_not_approved", format!("Recovery strategy {plan_id} is {status}; only an approved version can activate.")));
    }
    let strategy_type = plan.get("strategy_type").or_else(|| plan.get("plan_type")).or_else(|| plan.get("kind")).and_then(Value::as_str).unwrap_or("");
    if strategy_type != "recovery" {
        return Err(ApiError::conflict("recovery_strategy_type_invalid", "The plan is not a recovery strategy (strategy_type=recovery)."));
    }
    let event_id = plan.get("emergency_event_id").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
        .ok_or_else(|| ApiError::conflict("recovery_strategy_unlinked", "The recovery strategy is not linked to an emergency event."))?.to_string();
    let plan_version = plan.get("version").and_then(Value::as_i64).unwrap_or(plan_record_version);
    let specs = strategy_projects(&plan)?;
    let actions = plan.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
    if actions.len() > 1_000 {
        return Err(ApiError::bad_request("recovery_strategy_too_large", "A recovery strategy supports at most 1000 actions."));
    }
    let activation_id = format!("activation-{}", deterministic_id(org, plan_id, &format!("recovery-strategy-record-v{plan_record_version}")));
    let now = crate::now_iso();
    let (mut activation_row, mut activation_version, mut activation) = match get_raw_activation(state, &opts, &activation_id).await? {
        Some((row, record_version)) => {
            let activation = parse_activation(&row)?;
            if activation.organization_id != org {
                return Err(ApiError::not_found("recovery_activation_not_found", "Recovery activation was not found."));
            }
            if activation.plan_record_version != plan_record_version || activation.eop_plan_id != plan_id {
                return Err(ApiError::conflict("recovery_activation_binding_mismatch", "The activation record does not match this strategy version."));
            }
            if activation.state == "COMPLETED" {
                return Ok(web::json_response(json!({
                    "activation_id": activation.id,
                    "plan_id": plan_id,
                    "plan_version": activation.plan_version,
                    "plan_record_version": activation.plan_record_version,
                    "event_id": activation.event_id,
                    "state": activation.state,
                    "project_ids": activation.project_ids,
                    "ticket_ids": activation.ticket_ids,
                    "idempotent": true,
                })));
            }
            if activation.state == "APPLYING" {
                return Err(ApiError::conflict("recovery_activation_in_progress", "Another activation attempt is applying this strategy."));
            }
            (row, record_version, activation)
        }
        None => {
            let activation = RecoveryActivation {
                id: activation_id.clone(),
                organization_id: org.into(),
                eop_plan_id: plan_id.into(),
                plan_version,
                plan_record_version,
                event_id: event_id.clone(),
                state: "PENDING".into(),
                project_ids: Vec::new(),
                ticket_ids: Vec::new(),
                last_error: None,
                created_by: claims.username.clone(),
                created_at: now.clone(),
                updated_by: claims.username.clone(),
                updated_at: now.clone(),
            };
            let input = serde_json::to_value(&activation).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
            match tier2::write(&state.tier2, &opts, tier2::RECOVERY_ACTIVATIONS, input, Some(&activation_id)).await {
                Ok(row) => {
                    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
                    (row, record_version, activation)
                }
                Err(error) if error.code == "record_exists" => {
                    let (row, record_version) = get_raw_activation(state, &opts, &activation_id).await?
                        .ok_or_else(|| ApiError::bad_gateway("recovery_activation_missing", "The activation record disappeared."))?;
                    let activation = parse_activation(&row)?;
                    if activation.state == "COMPLETED" {
                        return Ok(web::json_response(json!({"activation_id": activation.id, "state": activation.state, "idempotent": true})));
                    }
                    (row, record_version, activation)
                }
                Err(error) => return Err(error),
            }
        }
    };
    let (applying, applying_version) = set_activation_state(
        state, &opts, &activation_row, activation_version, "APPLYING",
        &activation.project_ids, &activation.ticket_ids, None,
    ).await?;
    activation_row = applying;
    activation_version = applying_version;

    // Resolve deterministic project identities first so dependencies can refer
    // to project records that may not exist yet.
    let mut project_ids: HashMap<String, String> = HashMap::new();
    for spec in &specs {
        let id = deterministic_id(org, &event_id, &format!("recovery-strategy:{activation_id}:project:{}", spec.key));
        project_ids.insert(spec.key.clone(), id);
    }
    let mut created_projects = Vec::new();
    let mut existing_projects = Vec::new();
    let mut all_project_ids: Vec<String> = activation.project_ids.clone();
    for spec in &specs {
        let project_id = project_ids.get(&spec.key).cloned().unwrap_or_default();
        if !all_project_ids.contains(&project_id) {
            all_project_ids.push(project_id.clone());
        }
        match get_raw(state, &opts, &project_id).await {
            Ok(row) => {
                let existing = parse(&row)?;
                ensure_org(&existing, org)?;
                existing_projects.push(json!({"id": project_id, "title": existing.title}));
                continue;
            }
            Err(error) if error.status == StatusCode::NOT_FOUND => {}
            Err(error) => {
                let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                    &all_project_ids, &activation.ticket_ids, Some(&error.message)).await;
                return Err(ApiError::bad_gateway("recovery_activation_partial", "Recovery activation stopped while reading projects; retry with the same strategy version.").with_details(json!({"activation_id": activation_id})));
            }
        }
        let dependencies: Vec<String> = spec.dependencies.iter().filter_map(|key| project_ids.get(key).cloned()).collect();
        let mut project = Project {
            id: project_id.clone(),
            organization_id: org.into(),
            emergency_event_id: event_id.clone(),
            title: spec.title.clone(),
            objective: spec.objective.clone(),
            phase: spec.phase.clone(),
            status: "approved".into(),
            owner: spec.owner.clone(),
            priority: spec.priority.clone(),
            target_date: spec.target_date.clone(),
            dependencies,
            ticket_ids: Vec::new(),
            milestones: spec.milestones.clone(),
            evidence: spec.evidence.clone(),
            history: vec![json!({
                "action": "created_from_recovery_strategy",
                "at": now,
                "by": claims.username,
                "strategy_id": plan_id,
                "strategy_version": plan_version,
                "strategy_record_version": plan_record_version,
                "activation_id": activation_id,
                "needs_assessment_ids": spec.needs_assessment_ids,
            })],
            created_by: claims.username.clone(),
            created_at: now.clone(),
            updated_by: claims.username.clone(),
            updated_at: now.clone(),
            client_request_id: Some(format!("{activation_id}:{}", spec.key)),
        };
        project.updated_at = now.clone();
        let patch = serde_json::to_value(&project).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
        match tier2::write(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, patch, Some(&project_id)).await {
            Ok(row) => created_projects.push(json!({"id": project_id, "title": spec.title})),
            Err(error) if error.code == "record_exists" => {
                existing_projects.push(json!({"id": project_id, "title": spec.title}));
            }
            Err(error) => {
                let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                    &all_project_ids, &activation.ticket_ids, Some(&error.message)).await;
                return Err(ApiError::bad_gateway("recovery_activation_partial", "Recovery activation stopped while creating projects; retry with the same strategy version.").with_details(json!({"activation_id": activation_id, "created": created_projects, "existing": existing_projects})));
            }
        }
    }

    // Create recovery tickets from the same approved strategy version. Ticket
    // identity is deterministic, so a retry cannot duplicate work.
    let tickets_by_project: std::collections::HashMap<String, Vec<String>> = {
        let mut map: std::collections::HashMap<String, Vec<String>> = HashMap::new();
        for action in &actions {
            let Some(object) = action.as_object() else { continue };
            let project_key = object.get("project_key").or_else(|| object.get("project")).and_then(Value::as_str).unwrap_or("");
            if !project_ids.contains_key(project_key) {
                let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                    &all_project_ids, &activation.ticket_ids, Some("recovery_strategy_action_project_invalid")).await;
                return Err(ApiError::bad_request("recovery_strategy_action_project_invalid", format!("Action references unknown project {project_key}.")));
            }
            let action_key = object.get("key").or_else(|| object.get("action_id")).or_else(|| object.get("id")).and_then(Value::as_str)
                .map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
                .unwrap_or_else(|| format!("action-{}", map.values().map(Vec::len).sum::<usize>() + 1));
            let ticket_id = format!("ticket-recovery-{}", deterministic_id(org, &event_id, &format!("{activation_id}:ticket:{action_key}")).trim_start_matches("recovery-"));
            map.entry(project_key.to_string()).or_default().push(ticket_id);
        }
        map
    };
    let mut created_tickets = Vec::new();
    let mut existing_tickets = Vec::new();
    let mut all_ticket_ids: Vec<String> = activation.ticket_ids.clone();
    for action in &actions {
        let Some(object) = action.as_object() else { continue };
        let project_key = object.get("project_key").or_else(|| object.get("project")).and_then(Value::as_str).unwrap_or("");
        let Some(project_id) = project_ids.get(project_key).cloned() else { continue };
        let action_key = object.get("key").or_else(|| object.get("action_id")).or_else(|| object.get("id")).and_then(Value::as_str)
            .map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
            .unwrap_or_else(|| format!("action-{}", all_ticket_ids.len() + 1));
        let ticket_id = format!("ticket-recovery-{}", deterministic_id(org, &event_id, &format!("{activation_id}:ticket:{action_key}")).trim_start_matches("recovery-"));
        if !all_ticket_ids.contains(&ticket_id) {
            all_ticket_ids.push(ticket_id.clone());
        }
        match get_raw_ticket(state, &opts, &ticket_id).await {
            Ok(row) => {
                let existing = serde_json::from_value::<tickets::Ticket>(Value::Object(row)).map_err(|e| ApiError::bad_gateway("invalid_recovery_ticket", format!("A recovery ticket is not readable: {e}")))?;
                if existing.organization_id != org {
                    return Err(ApiError::not_found("ticket_not_found", "Recovery ticket was not found."));
                }
                existing_tickets.push(json!({"id": ticket_id, "title": existing.title}));
                continue;
            }
            Err(error) if error.status == StatusCode::NOT_FOUND => {}
            Err(error) => {
                let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                    &all_project_ids, &all_ticket_ids, Some(&error.message)).await;
                return Err(ApiError::bad_gateway("recovery_activation_partial", "Recovery activation stopped while reading tickets; retry with the same strategy version.").with_details(json!({"activation_id": activation_id})));
            }
        }
        let title = object.get("title").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("Recovery action");
        let owner_role = object.get("owner_role").and_then(Value::as_str).unwrap_or("recovery");
        let priority = object.get("priority").and_then(Value::as_str).unwrap_or("high");
        let (priority, priority_valid) = if tickets::PRIORITIES.contains(&priority) { (priority, true) } else { ("high", false) };
        let mut input = Map::new();
        input.insert("emergency_event_id".into(), json!(event_id));
        input.insert("title".into(), json!(title));
        input.insert("description".into(), json!(object.get("description").and_then(Value::as_str).unwrap_or("")));
        input.insert("phase".into(), json!("recover"));
        input.insert("kind".into(), json!("recovery"));
        input.insert("priority".into(), json!(priority));
        input.insert("urgency".into(), json!(priority));
        input.insert("owner".into(), json!({"kind":"queue","id":format!("role:{owner_role}"),"label":owner_role,"members":[]}));
        input.insert("source".into(), json!({"type":"recovery_strategy","id":format!("{plan_id}:{action_key}")}));
        input.insert("metadata".into(), json!({
            "recovery_project_id": project_id,
            "recovery_strategy_id": plan_id,
            "recovery_strategy_version": plan_version,
            "recovery_strategy_record_version": plan_record_version,
            "recovery_activation_id": activation_id,
            "recovery_action_id": action_key,
            "priority_coerced": !priority_valid,
        }));
        let ticket_actor = tickets::Actor {
            id: claims.sub.clone(),
            username: claims.username.clone(),
            email: claims.email.clone(),
            role: claims.role.clone(),
            permissions: if claims.permissions.is_empty() { auth::role_permissions(&claims.role) } else { claims.permissions.clone() },
            organization_id: org.into(),
        };
        let ticket = tickets::new_ticket(&ticket_id, org, &input, &ticket_actor, &now).map_err(ApiError::from)?;
        match tier2::write(&state.tier2, &opts, tier2::TICKETS, tickets::to_patch(&ticket), Some(&ticket_id)).await {
            Ok(row) => created_tickets.push(Value::Object(row)),
            Err(error) if error.code == "record_exists" => {
                existing_tickets.push(json!({"id": ticket_id, "title": title}));
            }
            Err(error) => {
                let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                    &all_project_ids, &all_ticket_ids, Some(&error.message)).await;
                return Err(ApiError::bad_gateway("recovery_activation_partial", "Recovery activation stopped while creating tickets; retry with the same strategy version.").with_details(json!({"activation_id": activation_id, "created": created_tickets, "existing": existing_tickets})));
            }
        }
    }

    // Link the deterministic tickets to their projects. A retry re-reads each
    // project and only writes when the link is missing.
    for (project_key, ticket_ids) in &tickets_by_project {
        let Some(project_id) = project_ids.get(project_key).cloned() else { continue };
        let row = get_raw(state, &opts, &project_id).await?;
        let mut project = parse(&row)?;
        let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
        let mut changed = false;
        for ticket_id in ticket_ids {
            if !project.ticket_ids.contains(ticket_id) {
                project.ticket_ids.push(ticket_id.clone());
                changed = true;
            }
        }
        if changed {
            project.updated_at = crate::now_iso();
            project.updated_by = claims.username.clone();
            project.history.push(json!({"action":"strategy_tickets_linked","at":project.updated_at,"by":claims.username,"activation_id":activation_id}));
            let patch = serde_json::to_value(&project).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
            match tier2::update_known(&state.tier2, &opts, tier2::RECOVERY_PROJECTS, &project_id, patch, record_version).await {
                Ok(_) => {}
                Err(error) => {
                    let _ = set_activation_state(state, &opts, &activation_row, activation_version, "RECONCILIATION_REQUIRED",
                        &all_project_ids, &all_ticket_ids, Some(&error.message)).await;
                    return Err(ApiError::bad_gateway("recovery_activation_partial", "Recovery tickets were created but project links could not be committed; retry the same strategy version.").with_details(json!({"activation_id": activation_id})));
                }
            }
        }
    }
    let (completed, _) = set_activation_state(
        state, &opts, &activation_row, activation_version, "COMPLETED",
        &all_project_ids, &all_ticket_ids, None,
    ).await?;
    Ok(web::json_response(json!({
        "activation_id": activation_id,
        "plan_id": plan_id,
        "plan_version": plan_version,
        "plan_record_version": plan_record_version,
        "event_id": event_id,
        "state": completed.get("state").and_then(Value::as_str).unwrap_or("COMPLETED"),
        "project_ids": all_project_ids,
        "ticket_ids": all_ticket_ids,
        "created": {"projects": created_projects, "tickets": created_tickets},
        "existing": {"projects": existing_projects, "tickets": existing_tickets},
        "idempotent": created_projects.is_empty() && created_tickets.is_empty(),
    })))
}

fn activation_is_stale(updated_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    let Some(updated_at) = updated_at else { return true };
    match chrono::DateTime::parse_from_rfc3339(updated_at) {
        Ok(value) => now.signed_duration_since(value.with_timezone(&chrono::Utc)).num_seconds() >= 120,
        // A malformed timestamp must not strand a partial activation forever.
        Err(_) => true,
    }
}

fn system_claims(organization_id: &str) -> Claims {
    Claims {
        sub: "system:reconciler".into(),
        username: "system:reconciler".into(),
        email: String::new(),
        full_name: "Durable reconciler".into(),
        phone: None,
        role: auth::ROLE_MANAGER.into(),
        status: "active".into(),
        permissions: vec![
            "emergency:read".into(),
            "emergency:write".into(),
            "emergency:dispatch".into(),
            "emergency:eop".into(),
        ],
        typ: "system".into(),
        iat: 0,
        exp: i64::MAX / 2,
        jti: "system-reconciler".into(),
        organization_id: Some(organization_id.into()),
        email_verified: true,
        auth_version: None,
        auth_source: Some("system".into()),
        tier2_token: None,
    }
}

/// Retry durable recovery activations that were interrupted or partially
/// applied. Only stale records are touched, so an in-flight HTTP activation is
/// never raced. A completed activation is returned idempotently by the normal
/// activation path.
pub async fn reconcile_pending_activations(state: &AppState) -> ApiResult<usize> {
    let opts = tier2::data_request_options(&state.config);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::RECOVERY_ACTIVATIONS, state.config.max_scan_records).await?;
    if rows.truncated {
        return Err(ApiError::unavailable("recovery_activation_scan_incomplete", "Cannot prove every pending activation was discovered."));
    }
    let now = chrono::Utc::now();
    let mut reconciled = 0usize;
    for row in rows.items.iter().take(100) {
        let state_value = row.get("state").and_then(Value::as_str).unwrap_or("");
        if !matches!(state_value, "APPLYING" | "RECONCILIATION_REQUIRED" | "FAILED_RETRYABLE") {
            continue;
        }
        if !activation_is_stale(row.get("updated_at").and_then(Value::as_str), now) {
            continue;
        }
        let Some(plan_id) = row.get("eop_plan_id").and_then(Value::as_str).filter(|value| !value.is_empty()) else { continue };
        let Some(version) = row.get("plan_record_version").and_then(Value::as_i64) else { continue };
        let Some(organization_id) = row.get("organization_id").and_then(Value::as_str).filter(|value| !value.is_empty()) else { continue };
        let claims = system_claims(organization_id);
        let empty_body = Map::new();
        match activate_strategy(state, &HeaderMap::new(), &empty_body, Some(&claims), organization_id, plan_id, Some(version)).await {
            Ok(_) => reconciled += 1,
            Err(error) => {
                tracing::warn!(
                    activation = row.get("id").and_then(serde_json::Value::as_str).unwrap_or(""),
                    error = %error.message,
                    "recovery activation reconciliation attempt failed; durable state remains"
                );
            }
        }
    }
    Ok(reconciled)
}

async fn recovery_activation_get(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let Some((row, _)) = get_raw_activation(state, &opts, id).await? else {
        return Err(ApiError::not_found("recovery_activation_not_found", "Recovery activation was not found."));
    };
    let activation = parse_activation(&row)?;
    if activation.organization_id != org {
        return Err(ApiError::not_found("recovery_activation_not_found", "Recovery activation was not found."));
    }
    Ok(web::json_response(json!(activation)))
}

async fn recovery_activation_reconcile(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let Some((row, _)) = get_raw_activation(state, &opts, id).await? else {
        return Err(ApiError::not_found("recovery_activation_not_found", "Recovery activation was not found."));
    };
    let activation = parse_activation(&row)?;
    if activation.organization_id != org {
        return Err(ApiError::not_found("recovery_activation_not_found", "Recovery activation was not found."));
    }
    activate_strategy(state, headers, body, session, org, &activation.eop_plan_id, Some(activation.plan_record_version)).await
}

pub async fn handle(state: &AppState, headers: &HeaderMap, query: &HashMap<String,String>, body: &Map<String,Value>, session: Option<&Claims>, segments: &[String], method: &str) -> ApiResult<Response> {
    let org = session.and_then(|c| c.organization_id.as_deref()).filter(|v| !v.is_empty()).ok_or_else(|| ApiError::forbidden("organization_context_required", "This session has no verified organization context."))?;
    let keys: Vec<String> = segments.iter().map(|v| v.to_ascii_lowercase()).collect();
    let k: Vec<&str> = keys.iter().map(String::as_str).collect();
    match (method, k.as_slice()) {
        ("GET", ["v1","emergency","recovery","needs"]) => list_needs(state, headers, query, org).await,
        ("POST", ["v1","emergency","recovery","needs"]) => create_need(state, headers, body, session, org).await,
        ("GET", ["v1","emergency","recovery","needs",id]) => get_need(state, headers, org, id).await,
        ("POST", ["v1","emergency","recovery","needs",id,"verify"]) => verify_need(state, headers, body, session, org, id).await,
        ("POST", ["v1","emergency","recovery","strategies",id,"activate"]) => activate_strategy(state, headers, body, session, org, id, None).await,
        ("GET", ["v1","emergency","recovery","activations",id]) => recovery_activation_get(state, headers, org, id).await,
        ("POST", ["v1","emergency","recovery","activations",id,"reconcile"]) => recovery_activation_reconcile(state, headers, body, session, org, id).await,
        ("GET", ["v1","emergency","recovery","projects"]) => list_projects(state, headers, query, org).await,
        ("POST", ["v1","emergency","recovery","projects"]) => create(state, headers, body, session, org).await,
        ("GET", ["v1","emergency","recovery","projects",id]) => { let opts = options(state, headers, session); let p = parse(&get_raw(state,&opts,id).await?)?; ensure_org(&p,org)?; Ok(web::json_response(json!(p))) },
        ("POST", ["v1","emergency","recovery","projects",id,action]) if ["approve","activate","block","resume","complete","cancel"].contains(action) => status_change(state,headers,body,session,org,id,action).await,
        ("POST", ["v1","emergency","recovery","projects",id,"tickets"]) => create_ticket(state,headers,body,session,org,id).await,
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
        let c = Config::for_test("http://127.0.0.1:1");
        let u = crate::auth::shell_user("manager-1", None, None, None, "manager");
        crate::auth::issue_session(&c, &u, crate::auth::SessionExtras { auth_source: Some("demo".into()), ..Default::default() }).unwrap().access_token
    }
    async fn call(app: Router, method: axum::http::Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut b = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {}", token()));
        if body.is_some() { b = b.header("content-type","application/json"); }
        let r = app.oneshot(b.body(Body::from(body.map(|v| v.to_string()).unwrap_or_default())).unwrap()).await.unwrap();
        let s = r.status(); let bytes = r.into_body().collect().await.unwrap().to_bytes();
        (s, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }
    fn dataset(id: &str, name: &str, entity: &str, description: &str) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":false,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }
    #[tokio::test]
    async fn create_recovery_project_binds_org_and_event() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-projects","SynapseCitySOS recovery projects","RecoveryProject","Recovery objectives, restoration dependencies, linked operational work and status"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"sos-emergency-events","slug":"sos-emergency-events","name":"SynapseCitySOS emergency events","entityType":"EmergencyEvent","license":"CC-BY-4.0","public":true,"status":"created","description":"Emergency event command records","schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","status":"active"})))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("recovery-1",1,json!({"id":"recovery-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Restore water","objective":"Restore water","phase":"short","status":"planned","owner":"utilities","priority":"high"})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/projects",Some(json!({"emergency_event_id":"event-1","title":"Restore water","objective":"Restore water","owner":"utilities","priority":"high","client_request_id":"rp-1"}))).await;
        assert_eq!(s,StatusCode::CREATED,"{b}"); assert_eq!(b["organization_id"],"org-a"); assert_eq!(b["status"],"planned");
    }
    #[tokio::test]
    async fn restoration_dependency_cycle_is_rejected_before_write() {
        let server = MockServer::start().await;
        let new_id = deterministic_id("org-a", "event-1", "rp-cycle");
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-projects","SynapseCitySOS recovery projects","RecoveryProject","Recovery objectives, restoration dependencies, linked operational work and status"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"sos-emergency-events","slug":"sos-emergency-events","name":"SynapseCitySOS emergency events","entityType":"EmergencyEvent","license":"CC-BY-4.0","public":true,"status":"created","description":"Emergency event command records","schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","status":"active"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[rec("recovery-2",1,json!({"id":"recovery-2","organization_id":"org-a","emergency_event_id":"event-1","status":"planned","dependencies":[new_id]}))],"total":1,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records")).respond_with(ResponseTemplate::new(201).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/projects",Some(json!({"emergency_event_id":"event-1","title":"Restore road","objective":"Restore road","owner":"infra","client_request_id":"rp-cycle","dependencies":["recovery-2"]}))).await;
        assert_eq!(s,StatusCode::CONFLICT,"{b}"); assert_eq!(b["error"],"recovery_dependency_cycle");
    }

    #[tokio::test]
    async fn completing_recovery_project_with_open_tickets_is_rejected() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-projects","SynapseCitySOS recovery projects","RecoveryProject","Recovery objectives, restoration dependencies, linked operational work and status"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records/recovery-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("recovery-1",3,json!({"id":"recovery-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Restore water","objective":"Restore water","phase":"short","status":"active","owner":"utilities","ticket_ids":["ticket-1"]})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"sos-operational-tickets","slug":"sos-operational-tickets","name":"SynapseCitySOS operational tickets","entityType":"OperationalTicket","license":"CC-BY-4.0","public":false,"status":"created","description":"Event-linked operational work, ownership and handoff history","schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("ticket-1",1,json!({"id":"ticket-1","organization_id":"org-a","status":"in_progress","title":"Repair pump"})))).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records/recovery-1")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/projects/recovery-1/complete",Some(json!({"expected_version":3}))).await;
        assert_eq!(s,StatusCode::CONFLICT,"{b}"); assert_eq!(b["error"],"recovery_tickets_unresolved");
    }

    #[tokio::test]
    async fn approve_recovery_project_requires_exact_version() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-projects","SynapseCitySOS recovery projects","RecoveryProject","Recovery objectives, restoration dependencies, linked operational work and status"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records/recovery-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("recovery-1",1,json!({"id":"recovery-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Restore water","objective":"Restore water","phase":"short","status":"planned","owner":"utilities","priority":"high"})))).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records/recovery-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("recovery-1",2,json!({"id":"recovery-1","organization_id":"org-a","status":"approved"})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/projects/recovery-1/approve",Some(json!({"expected_version":1}))).await;
        assert_eq!(s,StatusCode::OK,"{b}"); assert_eq!(b["status"],"approved");
    }

    #[tokio::test]
    async fn needs_assessment_rejects_unverified_damage_and_preserves_unknown_quantities() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-needs-assessments")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-needs-assessments","SynapseCitySOS needs assessments","NeedsAssessment","Recovery needs linked to verified damage, affected populations and assistance gaps"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"sos-emergency-events","slug":"sos-emergency-events","name":"SynapseCitySOS emergency events","entityType":"EmergencyEvent","license":"CC-BY-4.0","public":true,"status":"published","description":"Emergency event command records","schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","organization_id":"org-a","status":"active"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-damage-assessments")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-damage-assessments","SynapseCitySOS damage assessments","DamageAssessment","Versioned provisional, verified and disputed damage assessments"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-damage-assessments/records/damage-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("damage-1",3,json!({"id":"damage-1","organization_id":"org-a","emergency_event_id":"event-1","status":"provisional","category":"housing","quantity":null,"quantity_state":"unknown"})))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-needs-assessments/records")).respond_with(ResponseTemplate::new(201).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/needs",Some(json!({"emergency_event_id":"event-1","title":"Shelter for displaced households","category":"shelter","damage_assessment_ids":["damage-1"]}))).await;
        assert_eq!(s,StatusCode::CONFLICT,"{b}");
        assert_eq!(b["error"],"needs_damage_not_verified");
    }

    #[tokio::test]
    async fn needs_assessment_unknown_quantity_stays_unknown_until_verified() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-needs-assessments")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-needs-assessments","SynapseCitySOS needs assessments","NeedsAssessment","Recovery needs linked to verified damage, affected populations and assistance gaps"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"sos-emergency-events","slug":"sos-emergency-events","name":"SynapseCitySOS emergency events","entityType":"EmergencyEvent","license":"CC-BY-4.0","public":true,"status":"published","description":"Emergency event command records","schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("event-1",1,json!({"id":"event-1","organization_id":"org-a","status":"active"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-damage-assessments")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-damage-assessments","SynapseCitySOS damage assessments","DamageAssessment","Versioned provisional, verified and disputed damage assessments"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-damage-assessments/records/damage-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("damage-1",3,json!({"id":"damage-1","organization_id":"org-a","emergency_event_id":"event-1","status":"verified","category":"housing","quantity":null,"quantity_state":"unknown"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-needs-assessments/records")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[],"total":0,"limit":500,"offset":0,"nextCursor":null}))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-needs-assessments/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("need-1",1,json!({"id":"need-1","organization_id":"org-a","emergency_event_id":"event-1","title":"Shelter","category":"shelter","status":"reported","required_quantity":null,"quantity_state":"unknown","unmet_quantity":null})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/needs",Some(json!({"emergency_event_id":"event-1","title":"Shelter","category":"shelter","damage_assessment_ids":["damage-1"]}))).await;
        assert_eq!(s,StatusCode::CREATED,"{b}");
        assert_eq!(b["quantity_state"],"unknown");
        assert!(b["unmet_quantity"].is_null(),"{b}");
    }

    #[test]
    fn only_stale_activation_records_are_reconciled() {
        let now = chrono::Utc::now();
        assert!(!activation_is_stale(Some(&(now - chrono::Duration::seconds(30)).to_rfc3339()), now));
        assert!(activation_is_stale(Some(&(now - chrono::Duration::seconds(300)).to_rfc3339()), now));
        assert!(activation_is_stale(None, now));
        assert!(activation_is_stale(Some("not-a-time"), now));
    }

    #[test]
    fn recovery_strategy_rejects_dependency_cycles_before_any_write() {
        let plan = json!({
            "projects": [
                {"key":"water","title":"Restore water","objective":"Restore water","owner":"utilities","dependencies":["power"]},
                {"key":"power","title":"Restore power","objective":"Restore power","owner":"energy","dependencies":["water"]}
            ]
        });
        let error = strategy_projects(plan.as_object().unwrap()).unwrap_err();
        assert_eq!(error.code, "recovery_strategy_dependency_cycle");
    }

    #[tokio::test]
    async fn recovery_strategy_activation_requires_the_exact_approved_version() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-eop-plans","SynapseCitySOS EOP plans","EmergencyOperationsPlan","Emergency operations plans"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("eop-1",5,json!({"id":"eop-1","organization_id":"org-a","emergency_event_id":"event-1","status":"approved","strategy_type":"recovery","version":2,"projects":[]})))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-recovery-activations/records")).respond_with(ResponseTemplate::new(201).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/strategies/eop-1/activate",Some(json!({"expected_version":4}))).await;
        assert_eq!(s,StatusCode::CONFLICT,"{b}");
        assert_eq!(b["error"],"recovery_strategy_version_stale");
    }

    #[tokio::test]
    async fn recovery_strategy_activation_is_deterministic_and_completes() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-eop-plans","SynapseCitySOS EOP plans","EmergencyOperationsPlan","Emergency operations plans"))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("eop-1",5,json!({
            "id":"eop-1","organization_id":"org-a","emergency_event_id":"event-1","status":"approved","strategy_type":"recovery","version":2,
            "projects":[{"key":"water","title":"Restore water","objective":"Restore water","owner":"utilities","phase":"short","priority":"high","dependencies":[]}]
        })))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-activations")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-activations","SynapseCitySOS recovery strategy activations","RecoveryActivation","Durable activation of an exact approved recovery strategy version"))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-recovery-activations/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("activation-x",1,json!({"id":"activation-x","organization_id":"org-a","eop_plan_id":"eop-1","plan_record_version":5,"state":"PENDING"})))).expect(1).mount(&server).await;
        Mock::given(method("PATCH")).and(wiremock::matchers::path_regex(r"^/v1/capabilities/datasets/sos-recovery-activations/records/.+$")).respond_with(ResponseTemplate::new(200).set_body_json(rec("activation-x",2,json!({"id":"activation-x","organization_id":"org-a","eop_plan_id":"eop-1","plan_record_version":5,"state":"COMPLETED"})))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-recovery-projects")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-recovery-projects","SynapseCitySOS recovery projects","RecoveryProject","Recovery objectives, restoration dependencies, linked operational work and status"))).mount(&server).await;
        Mock::given(method("GET")).and(wiremock::matchers::path_regex(r"^/v1/capabilities/datasets/sos-recovery-projects/records/.+$")).respond_with(ResponseTemplate::new(404).set_body_json(json!({"error":"not_found"}))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-recovery-projects/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("project-x",1,json!({"id":"project-x","organization_id":"org-a","status":"approved"})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (s,b)=call(app,axum::http::Method::POST,"/v1/emergency/recovery/strategies/eop-1/activate",Some(json!({"expected_version":5}))).await;
        assert_eq!(s,StatusCode::OK,"{b}");
        assert_eq!(b["state"],"COMPLETED");
        assert_eq!(b["project_ids"].as_array().unwrap().len(),1);
        assert_eq!(b["plan_record_version"],5);
    }
}
