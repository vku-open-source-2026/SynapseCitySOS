// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Event-scoped operational communication and shift periods.
//!
//! Groups are the authorization boundary for operational messages. A message
//! is data, not an order: official decisions are stored as structured records,
//! and converting a message into work always goes through the ticket domain so
//! ownership, audit and dependency rules still apply.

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

pub const GROUP_CATEGORIES: &[&str] = &[
    "command", "planning", "operations", "rescue", "medical", "logistics",
    "infrastructure", "shelter", "communications", "volunteers", "recovery",
];
const MESSAGE_KINDS: &[&str] = &["message", "announcement", "decision"];
const MAX_MEMBERS: usize = 200;
const MAX_ATTACHMENTS: usize = 10;
const MAX_ACKS: usize = 500;
const MAX_MESSAGES_SCAN: i64 = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Group {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    name: String,
    purpose: String,
    category: String,
    members: Vec<Member>,
    status: String,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Member {
    id: String,
    kind: String,
    label: String,
    role: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Message {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    group_id: String,
    kind: String,
    body: String,
    attachments: Vec<Value>,
    requires_ack: bool,
    acks: Vec<Value>,
    decision: Option<Value>,
    status: String,
    converted_ticket_id: Option<String>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Period {
    id: String,
    organization_id: String,
    emergency_event_id: String,
    sequence: u32,
    name: String,
    starts_at: String,
    ends_at: Option<String>,
    objectives: Vec<Value>,
    active_incident_ids: Vec<String>,
    assigned_unit_ids: Vec<String>,
    critical_open_work: Vec<Value>,
    resource_status: Vec<Value>,
    safety_concerns: Vec<Value>,
    changes_from_previous: Vec<Value>,
    command_instructions: Vec<Value>,
    handover_obligations: Vec<Value>,
    status: String,
    handover: Option<Value>,
    created_by: String,
    created_at: String,
    updated_by: String,
    updated_at: String,
    client_request_id: Option<String>,
    history: Vec<Value>,
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> synapsedx::RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.communication.write")
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let Some(value) = value.as_str() else {
        return Err(ApiError::bad_request("communications_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.len() > max {
        return Err(ApiError::bad_request("communications_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, ApiError> {
    text(body, key, max)?.filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("communications_field_required", format!("{key} is required")))
}

fn string_list(body: &Map<String, Value>, key: &str, max: usize) -> Result<Vec<String>, ApiError> {
    let Some(value) = body.get(key) else { return Ok(Vec::new()) };
    if value.is_null() { return Ok(Vec::new()); }
    let Some(items) = value.as_array() else {
        return Err(ApiError::bad_request("communications_list_invalid", format!("{key} must be an array")));
    };
    if items.len() > max {
        return Err(ApiError::bad_request("communications_list_invalid", format!("{key} supports at most {max} entries")));
    }
    let mut values = Vec::new();
    for item in items {
        let Some(item) = item.as_str() else {
            return Err(ApiError::bad_request("communications_list_invalid", format!("{key} must contain strings")));
        };
        let item = item.trim();
        if !item.is_empty() { values.push(item.to_string()); }
    }
    Ok(values)
}

fn value_list(body: &Map<String, Value>, key: &str, max: usize) -> Vec<Value> {
    body.get(key).and_then(Value::as_array).cloned().unwrap_or_default().into_iter().take(max).collect()
}


fn boolish(body: &Map<String, Value>, key: &str) -> Option<bool> {
    match body.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::String(value)) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn version(headers: &HeaderMap, body: &Map<String, Value>) -> ApiResult<i64> {
    let header = tier2::requested_version(headers, Some(body))?;
    let body_v = body.get("expected_version").or_else(|| body.get("expectedVersion")).and_then(Value::as_i64);
    match (header, body_v) {
        (Some(header), Some(body_v)) if header != body_v => Err(ApiError::bad_request("version_precondition_mismatch", "If-Match and expected_version disagree.")),
        (Some(header), _) => Ok(header),
        (None, Some(body_v)) => Ok(body_v),
        (None, None) => Err(ApiError::new(StatusCode::PRECONDITION_REQUIRED, "communications_version_required", "Send If-Match or expected_version.")),
    }
}

fn deterministic_id(prefix: &str, org: &str, event: &str, key: &str) -> String {
    use sha2::Digest;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    hasher.update(prefix.as_bytes());
    hasher.update(b"|");
    hasher.update(org.as_bytes());
    hasher.update(b"|");
    hasher.update(event.as_bytes());
    hasher.update(b"|");
    hasher.update(key.as_bytes());
    format!("{prefix}-{}", hasher.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect::<String>())
}

fn parse_group(row: &Map<String, Value>) -> ApiResult<Group> {
    let group: Group = serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored communication group is invalid");
        ApiError::bad_gateway("invalid_communication_group", "A communication group is not readable.")
    })?;
    if group.organization_id.is_empty() {
        return Err(ApiError::conflict("communications_organization_missing", "The communication group has no organization binding."));
    }
    Ok(group)
}

fn parse_message(row: &Map<String, Value>) -> ApiResult<Message> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored operational message is invalid");
        ApiError::bad_gateway("invalid_operational_message", "An operational message is not readable.")
    })
}

fn parse_period(row: &Map<String, Value>) -> ApiResult<Period> {
    serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
        tracing::warn!(%error, "stored operational period is invalid");
        ApiError::bad_gateway("invalid_operational_period", "An operational period is not readable.")
    })
}

fn ensure_group_org(group: &Group, org: &str) -> ApiResult<()> {
    if group.organization_id != org {
        return Err(ApiError::not_found("communication_group_not_found", "Communication group was not found."));
    }
    Ok(())
}

fn is_member(group: &Group, claims: &Claims) -> bool {
    group.members.iter().any(|member| match member.kind.as_str() {
        "person" => {
            member.id == claims.sub
                || (!claims.username.is_empty() && member.id.eq_ignore_ascii_case(&claims.username))
        }
        // A role member grants access to that role, never to every person who
        // happens to share the role string on an individual membership.
        "role" => {
            (!member.role.is_empty() && member.role.eq_ignore_ascii_case(&claims.role))
                || member.id.eq_ignore_ascii_case(&format!("role:{}", claims.role))
        }
        _ => false,
    })
}

fn manages_communication(claims: &Claims) -> bool {
    auth::has_permission(claims, "emergency:eop") || auth::has_permission(claims, "emergency:dispatch")
}

fn require_group_read(group: &Group, claims: &Claims) -> ApiResult<()> {
    if is_member(group, claims) || manages_communication(claims) {
        Ok(())
    } else {
        Err(ApiError::forbidden("communication_group_forbidden", "You are not a member of this operational group."))
    }
}

async fn get_group(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Group, i64)> {
    let row = tier2::get(&state.tier2, opts, tier2::COMMUNICATION_GROUPS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("communication_group_not_found", "Communication group was not found.")
        } else {
            error
        }
    })?;
    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    Ok((parse_group(&row)?, record_version))
}

async fn get_message(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Message, i64)> {
    let row = tier2::get(&state.tier2, opts, tier2::OPERATIONAL_MESSAGES, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("operational_message_not_found", "Operational message was not found.")
        } else {
            error
        }
    })?;
    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    Ok((parse_message(&row)?, record_version))
}

fn member_from(input: &Value) -> Result<Member, ApiError> {
    let Some(object) = input.as_object() else {
        return Err(ApiError::bad_request("communications_member_invalid", "A member must be an object."));
    };
    let id = object.get("id").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
        .ok_or_else(|| ApiError::bad_request("communications_member_invalid", "A member requires an id."))?;
    let kind = object.get("kind").and_then(Value::as_str).unwrap_or("person");
    if !["person", "team", "role"].contains(&kind) {
        return Err(ApiError::bad_request("communications_member_invalid", "Member kind must be person, team or role."));
    }
    Ok(Member {
        id: id.chars().take(200).collect(),
        kind: kind.into(),
        label: object.get("label").and_then(Value::as_str).unwrap_or(id).chars().take(200).collect(),
        role: object.get("role").and_then(Value::as_str).unwrap_or("").chars().take(80).collect(),
    })
}

async fn create_group(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("communications_write_required", "Creating a group requires emergency:write."));
    }
    let event_id = required(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    tier2::get(&state.tier2, &opts, tier2::EVENTS, &event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    let category = text(body, "category", 40)?.unwrap_or_else(|| "operations".into());
    if !GROUP_CATEGORIES.contains(&category.as_str()) {
        return Err(ApiError::bad_request("communications_category_invalid", "Unknown communication group category.")
            .with_details(json!({"allowed": GROUP_CATEGORIES})));
    }
    let raw_members = body.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
    if raw_members.len() > MAX_MEMBERS {
        return Err(ApiError::bad_request("communications_members_too_many", format!("A group supports at most {MAX_MEMBERS} members.")));
    }
    let mut members = Vec::new();
    for value in &raw_members {
        members.push(member_from(value)?);
    }
    // The creator is always a member, so a group can never be created into an
    // unreadable state.
    if !members.iter().any(|member| member.id == claims.sub) {
        members.push(Member { id: claims.sub.clone(), kind: "person".into(), label: claims.username.clone(), role: claims.role.clone() });
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id("group", org, &event_id, key))
        .unwrap_or_else(|| format!("group-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok((existing, _)) = get_group(state, &opts, &id).await {
            ensure_group_org(&existing, org)?;
            return Ok(web::json_response(json!({"group": existing, "idempotent": true})));
        }
    }
    let now = crate::now_iso();
    let mut group = Group {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: event_id,
        name: required(body, "name", 200)?,
        purpose: text(body, "purpose", 2_000)?.unwrap_or_default(),
        category,
        members,
        status: "active".into(),
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"created","at":now,"by":claims.username})],
    };
    group.updated_at = now;
    let patch = serde_json::to_value(&group).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::COMMUNICATION_GROUPS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let (existing, _) = get_group(state, &opts, &id).await?;
            ensure_group_org(&existing, org)?;
            Ok(web::json_response(json!({"group": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_groups(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:read") {
        return Err(ApiError::forbidden("communications_read_required", "Reading groups requires emergency:read."));
    }
    let opts = options(state, headers, session);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::COMMUNICATION_GROUPS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let group = parse_group(row)?;
        if group.organization_id != org {
            continue;
        }
        if !is_member(&group, claims) && !manages_communication(claims) {
            continue;
        }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) {
            if &group.emergency_event_id != event { continue; }
        }
        if let Some(category) = query.get("category") {
            if &group.category != category { continue; }
        }
        items.push(group);
    }
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|group| json!(group)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_group_route(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let opts = options(state, headers, session);
    let (group, _) = get_group(state, &opts, id).await?;
    ensure_group_org(&group, org)?;
    require_group_read(&group, claims)?;
    Ok(web::json_response(json!(group)))
}

async fn mutate_member(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
    add: bool,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let (mut group, _current_version) = get_group(state, &opts, id).await?;
    ensure_group_org(&group, org)?;
    if !manages_communication(claims) && group.created_by != claims.username {
        return Err(ApiError::forbidden("communications_group_manage_required", "Managing members requires emergency dispatch authority or group ownership."));
    }
    let member = member_from(body.get("member").ok_or_else(|| ApiError::bad_request("communications_member_required", "member is required."))?)?;
    if add {
        if group.members.len() >= MAX_MEMBERS {
            return Err(ApiError::conflict("communications_members_too_many", "The group membership limit has been reached."));
        }
        if !group.members.iter().any(|existing| existing.id == member.id) {
            group.members.push(member.clone());
        }
    } else {
        group.members.retain(|existing| existing.id != member.id);
        if group.members.is_empty() {
            return Err(ApiError::conflict("communications_group_empty", "A group must retain at least one member."));
        }
    }
    let now = crate::now_iso();
    group.updated_by = claims.username.clone();
    group.updated_at = now.clone();
    group.history.push(json!({"action":if add {"member_added"} else {"member_removed"},"member":member.id,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&group).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update_known(&state.tier2, &opts, tier2::COMMUNICATION_GROUPS, id, patch, expected).await?))
}

async fn post_message(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    group_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("communications_write_required", "Posting an operational message requires emergency:write."));
    }
    let opts = options(state, headers, session);
    let (group, _) = get_group(state, &opts, group_id).await?;
    ensure_group_org(&group, org)?;
    require_group_read(&group, claims)?;
    if group.status != "active" {
        return Err(ApiError::conflict("communications_group_closed", "The communication group is not active."));
    }
    let kind = text(body, "kind", 40)?.unwrap_or_else(|| "message".into());
    if !MESSAGE_KINDS.contains(&kind.as_str()) {
        return Err(ApiError::bad_request("communications_message_kind_invalid", "Message kind must be message, announcement or decision."));
    }
    if kind == "announcement" && !manages_communication(claims) {
        return Err(ApiError::forbidden("communications_announcement_required", "Official announcements require emergency dispatch authority."));
    }
    let message_body = required(body, "body", 8_000)?;
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id("message", org, &group.emergency_event_id, &format!("{group_id}:{key}")))
        .unwrap_or_else(|| format!("message-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok((existing, _)) = get_message(state, &opts, &id).await {
            if existing.organization_id != org || existing.group_id != group_id {
                return Err(ApiError::not_found("operational_message_not_found", "Operational message was not found."));
            }
            return Ok(web::json_response(json!({"message": existing, "idempotent": true})));
        }
    }
    let attachments = value_list(body, "attachments", MAX_ATTACHMENTS);
    let requires_ack = boolish(body, "requires_ack").unwrap_or(kind != "message");
    let decision = body.get("decision").cloned().filter(|value| value.is_object());
    if kind == "decision" && decision.is_none() {
        return Err(ApiError::bad_request("communications_decision_required", "A decision message requires a structured decision object."));
    }
    let now = crate::now_iso();
    let message = Message {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: group.emergency_event_id.clone(),
        group_id: group_id.into(),
        kind,
        body: message_body,
        attachments,
        requires_ack,
        acks: Vec::new(),
        decision,
        status: "sent".into(),
        converted_ticket_id: None,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"posted","at":now,"by":claims.username})],
    };
    let patch = serde_json::to_value(&message).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::OPERATIONAL_MESSAGES, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let (existing, _) = get_message(state, &opts, &id).await?;
            Ok(web::json_response(json!({"message": existing, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn list_messages(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    org: &str,
    group_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let opts = options(state, headers, session);
    let (group, _) = get_group(state, &opts, group_id).await?;
    ensure_group_org(&group, org)?;
    require_group_read(&group, claims)?;
    let rows = tier2::list_all(&state.tier2, &opts, tier2::OPERATIONAL_MESSAGES, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let message = parse_message(row)?;
        if message.organization_id != org || message.group_id != group_id { continue; }
        if let Some(kind) = query.get("kind") { if &message.kind != kind { continue; } }
        items.push(message);
    }
    items.sort_by(|left, right| left.created_at.cmp(&right.created_at));
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|message| json!(message)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn acknowledge_message(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    group_id: &str,
    message_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let (group, _) = get_group(state, &opts, group_id).await?;
    ensure_group_org(&group, org)?;
    require_group_read(&group, claims)?;
    let (mut message, _) = get_message(state, &opts, message_id).await?;
    if message.organization_id != org || message.group_id != group_id {
        return Err(ApiError::not_found("operational_message_not_found", "Operational message was not found."));
    }
    if message.acks.iter().any(|ack| ack.get("user_id").and_then(Value::as_str) == Some(claims.sub.as_str())) {
        return Ok(web::json_response(json!({"message": message, "idempotent": true})));
    }
    if message.acks.len() >= MAX_ACKS {
        return Err(ApiError::conflict("communications_ack_limit", "The acknowledgment limit has been reached."));
    }
    let now = crate::now_iso();
    message.acks.push(json!({
        "user_id": claims.sub,
        "username": claims.username,
        "role": claims.role,
        "at": now,
        "note": body.get("note").cloned().unwrap_or(Value::Null),
    }));
    message.updated_by = claims.username.clone();
    message.updated_at = now.clone();
    message.history.push(json!({"action":"acknowledged","at":now,"by":claims.username}));
    let patch = serde_json::to_value(&message).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::OPERATIONAL_MESSAGES, message_id, patch, Some(expected)).await?))
}

async fn message_to_ticket(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    group_id: &str,
    message_id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("communications_write_required", "Creating work from a message requires emergency:write."));
    }
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let (group, _) = get_group(state, &opts, group_id).await?;
    ensure_group_org(&group, org)?;
    require_group_read(&group, claims)?;
    let (message, _) = get_message(state, &opts, message_id).await?;
    if message.organization_id != org || message.group_id != group_id {
        return Err(ApiError::not_found("operational_message_not_found", "Operational message was not found."));
    }
    if let Some(ticket_id) = message.converted_ticket_id.as_deref() {
        let row = tier2::get(&state.tier2, &opts, tier2::TICKETS, ticket_id).await?;
        return Ok(web::json_response(json!({"message": message, "ticket": row, "idempotent": true})));
    }
    let ticket_id = format!("ticket-message-{}", deterministic_id("message-ticket", org, &message.emergency_event_id, message_id).trim_start_matches("message-ticket-"));
    let title = text(body, "title", 200)?.unwrap_or_else(|| {
        let first_line = message.body.lines().next().unwrap_or("Operational message").trim();
        format!("Follow up: {}", first_line.chars().take(180).collect::<String>())
    });
    let owner_role = text(body, "owner_role", 80)?.unwrap_or_else(|| group.category.clone());
    let priority = text(body, "priority", 40)?.unwrap_or_else(|| if message.kind == "announcement" { "high".into() } else { "medium".into() });
    let phase = text(body, "phase", 40)?.unwrap_or_else(|| "respond".into());
    let kind = text(body, "ticket_kind", 40)?.unwrap_or_else(|| "other".into());
    let now = crate::now_iso();
    let actor = tickets::Actor {
        id: claims.sub.clone(),
        username: claims.username.clone(),
        email: claims.email.clone(),
        role: claims.role.clone(),
        permissions: if claims.permissions.is_empty() { auth::role_permissions(&claims.role) } else { claims.permissions.clone() },
        organization_id: org.into(),
    };
    let mut input = Map::new();
    input.insert("emergency_event_id".into(), json!(message.emergency_event_id));
    input.insert("title".into(), json!(title));
    input.insert("description".into(), json!(message.body));
    input.insert("phase".into(), json!(phase));
    input.insert("kind".into(), json!(kind));
    input.insert("priority".into(), json!(priority));
    input.insert("owner".into(), json!({"kind":"queue","id":format!("role:{owner_role}"),"label":owner_role,"members":[]}));
    input.insert("source".into(), json!({"type":"operational_message","id":format!("{group_id}:{message_id}")}));
    input.insert("metadata".into(), json!({"communication_group_id":group_id,"message_id":message_id,"message_kind":message.kind}));
    let ticket = tickets::new_ticket(&ticket_id, org, &input, &actor, &now).map_err(ApiError::from)?;
    let ticket_row = match tier2::write(&state.tier2, &opts, tier2::TICKETS, tickets::to_patch(&ticket), Some(&ticket_id)).await {
        Ok(row) => row,
        Err(error) if error.code == "record_exists" => {
            tier2::get(&state.tier2, &opts, tier2::TICKETS, &ticket_id).await?
        }
        Err(error) => return Err(error),
    };
    let mut message = message;
    if message.history.len() >= 500 {
        return Err(ApiError::conflict("communications_message_history_limit", "The message history limit has been reached."));
    }
    message.converted_ticket_id = Some(ticket_id.clone());
    message.updated_by = claims.username.clone();
    message.updated_at = now.clone();
    message.history.push(json!({"action":"converted_to_ticket","ticket_id":ticket_id,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&message).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::update(&state.tier2, &opts, tier2::OPERATIONAL_MESSAGES, message_id, patch, Some(expected)).await {
        Ok(message_row) => Ok(web::json_response(json!({"message": message_row, "ticket": ticket_row, "idempotent": false}))),
        Err(error) => Err(ApiError::bad_gateway(
            "communications_ticket_partial",
            format!("Ticket {ticket_id} was created but the message link could not be committed: {}", error.message),
        ).with_details(json!({"ticket_id":ticket_id,"message_id":message_id}))),
    }
}

async fn create_period(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:write") {
        return Err(ApiError::forbidden("periods_write_required", "Creating an operational period requires emergency:write."));
    }
    let event_id = required(body, "emergency_event_id", 160)?;
    let opts = options(state, headers, session);
    tier2::get(&state.tier2, &opts, tier2::EVENTS, &event_id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("emergency_event_not_found", format!("No emergency event {event_id}."))
        } else {
            error
        }
    })?;
    let rows = tier2::list_all(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, state.config.max_scan_records).await?;
    let mut sequence = 0u32;
    for row in &rows.items {
        let period = parse_period(row)?;
        if period.organization_id == org && period.emergency_event_id == event_id {
            sequence = sequence.max(period.sequence);
        }
    }
    sequence += 1;
    if sequence > 10_000 {
        return Err(ApiError::conflict("periods_sequence_limit", "The operational period sequence limit has been reached."));
    }
    let key = text(body, "client_request_id", 200)?.filter(|value| !value.is_empty());
    let id = key.as_deref().map(|key| deterministic_id("period", org, &event_id, key))
        .unwrap_or_else(|| format!("period-{}", uuid::Uuid::new_v4()));
    if key.is_some() {
        if let Ok(row) = tier2::get(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, &id).await {
            let existing = parse_period(&row)?;
            if existing.organization_id != org {
                return Err(ApiError::not_found("operational_period_not_found", "Operational period was not found."));
            }
            return Ok(web::json_response(json!({"period": existing, "idempotent": true})));
        }
    }
    let now = crate::now_iso();
    let period = Period {
        id: id.clone(),
        organization_id: org.into(),
        emergency_event_id: event_id,
        sequence,
        name: text(body, "name", 200)?.unwrap_or_else(|| format!("Operational period {sequence}")),
        starts_at: text(body, "starts_at", 80)?.unwrap_or_else(|| now.clone()),
        ends_at: text(body, "ends_at", 80)?,
        objectives: value_list(body, "objectives", 100),
        active_incident_ids: string_list(body, "active_incident_ids", 200)?,
        assigned_unit_ids: string_list(body, "assigned_unit_ids", 500)?,
        critical_open_work: value_list(body, "critical_open_work", 200),
        resource_status: value_list(body, "resource_status", 200),
        safety_concerns: value_list(body, "safety_concerns", 100),
        changes_from_previous: value_list(body, "changes_from_previous", 100),
        command_instructions: value_list(body, "command_instructions", 100),
        handover_obligations: value_list(body, "handover_obligations", 200),
        status: "open".into(),
        handover: None,
        created_by: claims.username.clone(),
        created_at: now.clone(),
        updated_by: claims.username.clone(),
        updated_at: now.clone(),
        client_request_id: key,
        history: vec![json!({"action":"opened","at":now,"by":claims.username})],
    };
    let patch = serde_json::to_value(&period).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    match tier2::write(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, patch, Some(&id)).await {
        Ok(row) => Ok(web::created(Value::Object(row))),
        Err(error) if error.code == "record_exists" => {
            let row = tier2::get(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, &id).await?;
            Ok(web::json_response(json!({"period": row, "idempotent": true})))
        }
        Err(error) => Err(error),
    }
}

async fn get_period(state: &AppState, opts: &synapsedx::RequestOptions, id: &str) -> ApiResult<(Period, i64)> {
    let row = tier2::get(&state.tier2, opts, tier2::OPERATIONAL_PERIODS, id).await.map_err(|error| {
        if error.status == StatusCode::NOT_FOUND {
            ApiError::not_found("operational_period_not_found", "Operational period was not found.")
        } else {
            error
        }
    })?;
    let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
    Ok((parse_period(&row)?, record_version))
}

async fn list_periods(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    org: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, state.config.max_scan_records).await?;
    let mut items = Vec::new();
    for row in &rows.items {
        let period = parse_period(row)?;
        if period.organization_id != org { continue; }
        if let Some(event) = query.get("event_id").or_else(|| query.get("emergency_event_id")) {
            if &period.emergency_event_id != event { continue; }
        }
        if let Some(status) = query.get("status") {
            if &period.status != status { continue; }
        }
        items.push(period);
    }
    items.sort_by_key(|period| period.sequence);
    let total = items.len();
    let offset = tier2::offset_of(query).max(0) as usize;
    let limit = tier2::limit_of(query, 100).max(0) as usize;
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).map(|period| json!(period)).collect();
    Ok(web::json_response(json!({"items":page,"total":total,"limit":limit,"offset":offset,"truncated":rows.truncated})))
}

async fn get_period_route(
    state: &AppState,
    headers: &HeaderMap,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, None);
    let (period, _) = get_period(state, &opts, id).await?;
    if period.organization_id != org {
        return Err(ApiError::not_found("operational_period_not_found", "Operational period was not found."));
    }
    Ok(web::json_response(json!(period)))
}

async fn handover_period(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    org: &str,
    id: &str,
) -> ApiResult<Response> {
    let claims = session.ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(claims, "emergency:dispatch") {
        return Err(ApiError::forbidden("periods_handover_required", "Closing an operational period requires emergency:dispatch."));
    }
    let expected = version(headers, body)?;
    let opts = options(state, headers, session);
    let (mut period, _) = get_period(state, &opts, id).await?;
    if period.organization_id != org {
        return Err(ApiError::not_found("operational_period_not_found", "Operational period was not found."));
    }
    if period.status != "open" {
        return Err(ApiError::conflict("periods_not_open", format!("Operational period is {}.", period.status)));
    }
    let successor = required(body, "successor", 200)?;
    let acknowledged = boolish(body, "obligations_acknowledged").unwrap_or(false);
    let no_obligations = boolish(body, "no_outstanding_obligations").unwrap_or(false);
    if !period.handover_obligations.is_empty() && !acknowledged {
        return Err(ApiError::conflict("periods_obligations_unacknowledged", "Outstanding handover obligations must be acknowledged before closing.")
            .with_details(json!({"obligations": period.handover_obligations})));
    }
    if period.handover_obligations.is_empty() && !no_obligations && !acknowledged {
        return Err(ApiError::conflict("periods_handover_confirmation_required", "Confirm that there are no outstanding obligations or acknowledge the listed obligations."));
    }
    let now = crate::now_iso();
    period.status = "closed".into();
    period.ends_at = Some(text(body, "ends_at", 80)?.unwrap_or_else(|| now.clone()));
    period.handover = Some(json!({
        "successor": successor,
        "by": claims.username,
        "at": now,
        "acknowledged": acknowledged,
        "no_outstanding_obligations": no_obligations,
        "notes": body.get("notes").cloned().unwrap_or(Value::Null),
        "obligations": period.handover_obligations,
    }));
    period.updated_by = claims.username.clone();
    period.updated_at = now.clone();
    period.history.push(json!({"action":"handover","successor":successor,"at":now,"by":claims.username}));
    let patch = serde_json::to_value(&period).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    Ok(web::send_record(tier2::update(&state.tier2, &opts, tier2::OPERATIONAL_PERIODS, id, patch, Some(expected)).await?))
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
        ("GET", ["v1", "emergency", "communications", "groups"]) => list_groups(state, headers, query, session, org).await,
        ("POST", ["v1", "emergency", "communications", "groups"]) => create_group(state, headers, body, session, org).await,
        ("GET", ["v1", "emergency", "communications", "groups", id]) => get_group_route(state, headers, session, org, id).await,
        ("POST", ["v1", "emergency", "communications", "groups", id, "members"]) => mutate_member(state, headers, body, session, org, id, true).await,
        ("POST", ["v1", "emergency", "communications", "groups", id, "members", "remove"]) => mutate_member(state, headers, body, session, org, id, false).await,
        ("GET", ["v1", "emergency", "communications", "groups", id, "messages"]) => list_messages(state, headers, query, session, org, id).await,
        ("POST", ["v1", "emergency", "communications", "groups", id, "messages"]) => post_message(state, headers, body, session, org, id).await,
        ("POST", ["v1", "emergency", "communications", "groups", id, "messages", message_id, "acknowledge"]) => acknowledge_message(state, headers, body, session, org, id, message_id).await,
        ("POST", ["v1", "emergency", "communications", "groups", id, "messages", message_id, "to-ticket"]) => message_to_ticket(state, headers, body, session, org, id, message_id).await,
        ("GET", ["v1", "emergency", "periods"]) => list_periods(state, headers, query, org).await,
        ("POST", ["v1", "emergency", "periods"]) => create_period(state, headers, body, session, org).await,
        ("GET", ["v1", "emergency", "periods", id]) => get_period_route(state, headers, org, id).await,
        ("POST", ["v1", "emergency", "periods", id, "handover"]) => handover_period(state, headers, body, session, org, id).await,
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
        token_for("manager-1", "manager")
    }
    fn token_for(username: &str, role: &str) -> String {
        let config = Config::for_test("http://127.0.0.1:1");
        let user = crate::auth::shell_user(username, None, None, None, role);
        crate::auth::issue_session(&config, &user, crate::auth::SessionExtras { auth_source: Some("demo".into()), ..Default::default() }).unwrap().access_token
    }
    async fn call(app: Router, method: axum::http::Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        call_as(app, method, uri, body, &token()).await
    }
    async fn call_as(app: Router, method: axum::http::Method, uri: &str, body: Option<Value>, token: &str) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri).header("authorization", format!("Bearer {token}"));
        if body.is_some() { builder = builder.header("content-type", "application/json"); }
        let response = app.oneshot(builder.body(Body::from(body.map(|value| value.to_string()).unwrap_or_default())).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }
    fn dataset(id: &str, name: &str, entity: &str, description: &str, public: bool) -> Value {
        json!({"id":id,"slug":id,"name":name,"entityType":entity,"license":"CC-BY-4.0","public":public,"status":"created","description":description,"schemaVersion":"1.0.0","createdAt":"2026-12-03T00:00:00.000Z","updatedAt":"2026-12-03T00:00:00.000Z"})
    }

    fn claims(sub: &str, role: &str, permissions: &[&str]) -> crate::auth::Claims {
        crate::auth::Claims {
            sub: sub.into(),
            username: sub.into(),
            email: String::new(),
            full_name: String::new(),
            phone: None,
            role: role.into(),
            status: "active".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            typ: "access".into(),
            iat: 0,
            exp: i64::MAX,
            jti: format!("test-{sub}"),
            organization_id: Some("org-a".into()),
            email_verified: true,
            auth_version: None,
            auth_source: Some("test".into()),
            tier2_token: None,
        }
    }

    #[test]
    fn only_members_or_command_can_read_a_group() {
        let responder = claims("responder-9", "responder", &["emergency:read"]);
        let group = Group {
            organization_id: "org-a".into(),
            members: vec![Member { id: "paramedic-1".into(), kind: "person".into(), ..Default::default() }],
            ..Default::default()
        };
        assert!(require_group_read(&group, &responder).is_err());
        let manager = claims("manager-1", "manager", &["emergency:dispatch", "emergency:read"]);
        assert!(require_group_read(&group, &manager).is_ok());
    }

    #[tokio::test]
    async fn a_member_can_post_and_acknowledge_an_announcement() {
        let server = MockServer::start().await;
        let group = json!({"id":"group-1","organization_id":"org-a","emergency_event_id":"event-1","name":"Rescue","category":"rescue","status":"active",
            "members":[{"id":"manager-1","kind":"person","label":"manager-1","role":"manager"}]});
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-communication-groups")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-communication-groups","SynapseCitySOS communication groups","CommunicationGroup","Event-scoped operational communication groups and membership",false))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-communication-groups/records/group-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("group-1",1,group))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-messages")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-operational-messages","SynapseCitySOS operational messages","OperationalMessage","Event-scoped messages, announcements, structured decisions and acknowledgments",false))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-operational-messages/records")).respond_with(ResponseTemplate::new(201).set_body_json(rec("message-1",1,json!({"id":"message-1","organization_id":"org-a","group_id":"group-1","kind":"announcement","body":"Evacuate sector 3","requires_ack":true,"acks":[],"status":"sent"})))).expect(1).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/communications/groups/group-1/messages", Some(json!({"kind":"announcement","body":"Evacuate sector 3","client_request_id":"m-1"}))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["requires_ack"], true);
    }

    #[tokio::test]
    async fn a_non_member_cannot_post_to_a_group() {
        let server = MockServer::start().await;
        let group = json!({"id":"group-1","organization_id":"org-a","emergency_event_id":"event-1","name":"Medical","category":"medical","status":"active",
            "members":[{"id":"someone-else","kind":"person","label":"someone-else","role":"responder"}]});
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-communication-groups")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-communication-groups","SynapseCitySOS communication groups","CommunicationGroup","Event-scoped operational communication groups and membership",false))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-communication-groups/records/group-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("group-1",1,group))).mount(&server).await;
        Mock::given(method("POST")).and(path("/v1/capabilities/datasets/sos-operational-messages/records")).respond_with(ResponseTemplate::new(201).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call_as(app, axum::http::Method::POST, "/v1/emergency/communications/groups/group-1/messages", Some(json!({"body":"Hello"})), &token_for("responder-1", "responder")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "communication_group_forbidden");
    }

    #[tokio::test]
    async fn period_handover_requires_acknowledging_outstanding_obligations() {
        let server = MockServer::start().await;
        let period = json!({"id":"period-1","organization_id":"org-a","emergency_event_id":"event-1","sequence":1,"name":"Night shift","status":"open",
            "handover_obligations":[{"id":"ob-1","description":"Confirm shelter generator fuel"}]});
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-periods")).respond_with(ResponseTemplate::new(200).set_body_json(dataset("sos-operational-periods","SynapseCitySOS operational periods","OperationalPeriod","Shift periods, handover obligations and command instructions",false))).mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/capabilities/datasets/sos-operational-periods/records/period-1")).respond_with(ResponseTemplate::new(200).set_body_json(rec("period-1",2,period))).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/v1/capabilities/datasets/sos-operational-periods/records/period-1")).respond_with(ResponseTemplate::new(200).set_body_json(json!({}))).expect(0).mount(&server).await;
        let app = Router::new().fallback(dispatch).with_state(AppState::new(Config::for_test(&server.uri()), Client::new(&server.uri(), Credentials::none()).unwrap()));
        let (status, body) = call(app, axum::http::Method::POST, "/v1/emergency/periods/period-1/handover", Some(json!({"expected_version":2,"successor":"day-shift"}))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "periods_obligations_unacknowledged");
    }
}
