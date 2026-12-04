// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! HTTP adapter for operational tickets.
//!
//! Every mutation is optimistic: the caller must send `If-Match: <version>` or
//! `expected_version`, and the Tier-2 conditional write is the concurrency
//! barrier. The domain module decides transitions and ownership; this adapter
//! only loads records, verifies references and persists the merged state.

use std::collections::HashMap;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use synapsedx::RequestOptions;

use crate::auth::{self, Claims};
use crate::domain::tickets::{self, Actor, Owner, Ticket};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tier2::{self, DatasetSpec};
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
    debug_assert!(segments.len() >= 3);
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
    let actor = actor_from(session);
    let now = crate::now_iso();

    if method == "GET" {
        let commander_view = matches!(
            keys.as_slice(),
            ["v1", "emergency", "tickets", "summary"]
                | ["v1", "emergency", "tickets", "routing", "suggest"]
        );
        if commander_view && !actor.dispatcher() {
            return Err(ApiError::forbidden(
                "ticket_dispatch_required",
                "The ticket summary and routing views require emergency:dispatch.",
            ));
        }
        if !commander_view && !actor.writer() {
            return Err(ApiError::forbidden(
                "ticket_read_forbidden",
                "Operational tickets are visible only to responders and command staff.",
            ));
        }
    }

    match (method, keys.as_slice()) {
        ("GET", ["v1", "emergency", "tickets"]) => {
            list_tickets(state, headers, query, session, &actor, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets"]) => {
            create_ticket(state, headers, body, session, &actor, organization_id, &now).await
        }
        ("GET", ["v1", "emergency", "tickets", "summary"]) => {
            summary(state, headers, query, session, organization_id).await
        }
        ("GET", ["v1", "emergency", "tickets", "routing", "suggest"]) => {
            routing_suggest(state, headers, query, session, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets", "from-eop"]) => {
            from_eop(state, headers, body, session, &actor, organization_id, &now).await
        }
        ("GET", ["v1", "emergency", "tickets", "notifications", "pending"]) => {
            notifications_pending(state, headers, query, session, &actor, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "audit", obligation_id, "retry"]) => {
            audit_retry(state, headers, session, id, obligation_id, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "notifications", intent_id, "retry"]) => {
            notifications_retry(
                state,
                headers,
                session,
                id,
                intent_id,
                organization_id,
            )
            .await
        }
        ("GET", ["v1", "emergency", "tickets", id]) => {
            get_ticket(state, headers, session, id, organization_id).await
        }
        ("GET", ["v1", "emergency", "tickets", id, "history"]) => {
            history(state, headers, query, session, id, organization_id).await
        }
        ("GET", ["v1", "emergency", "tickets", id, "comments"]) => {
            comments(state, headers, query, session, id, organization_id).await
        }
        ("GET", ["v1", "emergency", "tickets", id, "children"]) => {
            children_list(state, headers, query, session, id, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "children"]) => {
            create_children(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("GET", ["v1", "emergency", "tickets", id, "relationships"]) => {
            relationships(state, headers, session, id, organization_id).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "dependencies"]) => {
            add_dependency(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "relationships"]) => {
            add_relationship(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "transfer"]) => {
            request_transfer(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "transfer", "accept"]) => {
            accept_transfer(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "transfer", "decline"]) => {
            decline_transfer(state, headers, body, session, &actor, id, organization_id, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "actions", action_name]) => {
            run_action(state, headers, body, session, &actor, id, organization_id, action_name, &now).await
        }
        ("POST", ["v1", "emergency", "tickets", id, "comments"]) => {
            run_action(state, headers, body, session, &actor, id, organization_id, "comment", &now).await
        }
        _ => Ok(web::status_json(
            StatusCode::NOT_FOUND,
            json!({ "error": "not_found", "product": "synapsecity-sos" }),
        )),
    }
}

fn actor_from(session: Option<&Claims>) -> Actor {
    match session {
        Some(claims) => Actor {
            id: claims.sub.clone(),
            username: claims.username.clone(),
            email: claims.email.clone(),
            role: claims.role.clone(),
            permissions: if claims.permissions.is_empty() {
                auth::role_permissions(&claims.role)
            } else {
                claims.permissions.clone()
            },
            organization_id: claims.organization_id.clone().unwrap_or_default(),
        },
        None => Actor::service(),
    }
}

fn options(state: &AppState, headers: &HeaderMap, session: Option<&Claims>) -> RequestOptions {
    tier2::protected_request_options(&state.config, headers, session, "sos.ticket.write")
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
            "ticket_version_required",
            "Send If-Match: <record version> or expected_version before mutating a ticket.",
        )),
    }
}

fn parse_ticket(row: &Map<String, Value>) -> ApiResult<Ticket> {
    let mut ticket: Ticket =
        serde_json::from_value(Value::Object(row.clone())).map_err(|error| {
            tracing::warn!(error = %error, "stored ticket record is invalid");
            ApiError::bad_gateway(
                "invalid_ticket_record",
                "A stored operational ticket is not readable.",
            )
        })?;
    if ticket.id.is_empty() {
        ticket.id = row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
    }
    if ticket.status.is_empty() {
        ticket.status = "received".into();
    }
    if ticket.owner.kind.is_empty() {
        ticket.owner = Owner::queue("event-command");
    }
    if ticket.organization_id.trim().is_empty() {
        return Err(ApiError::conflict(
            "ticket_organization_missing",
            "A stored ticket has no authoritative organization binding; it is not exposed until migrated.",
        )
        .with_details(json!({ "record_id": ticket.id })));
    }
    Ok(ticket)
}

fn ensure_ticket_org(ticket: &Ticket, organization_id: &str) -> ApiResult<()> {
    if ticket.organization_id != organization_id {
        return Err(ticket_not_found(&ticket.id));
    }
    Ok(())
}

fn ticket_not_found(id: &str) -> ApiError {
    ApiError::not_found(
        "ticket_not_found",
        format!("Operational ticket {id} was not found."),
    )
}

#[derive(Clone)]
struct TicketGraph {
    organization_id: String,
    event_id: String,
    edges: Map<String, Value>,
    version: i64,
}

fn graph_id(event_id: &str) -> String {
    format!("graph-{}", safe_id(event_id))
}

fn parse_graph(row: &Map<String, Value>) -> ApiResult<TicketGraph> {
    let organization_id = row
        .get("organization_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if organization_id.is_empty() {
        return Err(ApiError::conflict(
            "ticket_graph_organization_missing",
            "The ticket dependency graph has no authoritative organization binding.",
        ));
    }
    Ok(TicketGraph {
        organization_id,
        event_id: row
            .get("event_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        edges: row
            .get("edges")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        version: row.get("record_version").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn graph_edges_as_strings(graph: &TicketGraph) -> ApiResult<HashMap<String, Vec<String>>> {
    let mut output = HashMap::new();
    for (node, value) in &graph.edges {
        let Some(items) = value.as_array() else {
            return Err(ApiError::conflict(
                "ticket_graph_corrupt",
                "The stored dependency graph has a non-array edge list.",
            ));
        };
        let mut deps = Vec::with_capacity(items.len());
        for item in items {
            let Some(dep) = item.as_str() else {
                return Err(ApiError::conflict(
                    "ticket_graph_corrupt",
                    "The stored dependency graph has a non-string edge target.",
                ));
            };
            deps.push(dep.to_string());
        }
        output.insert(node.clone(), deps);
    }
    Ok(output)
}

async fn get_raw_spec(
    state: &AppState,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, spec, id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found(
                    "ticket_graph_not_found",
                    format!("Record {id} was not found."),
                )
            } else {
                error
            }
        })
}

async fn load_graph(
    state: &AppState,
    opts: &RequestOptions,
    organization_id: &str,
    event_id: &str,
) -> ApiResult<TicketGraph> {
    let id = graph_id(event_id);
    match get_raw_spec(state, opts, tier2::TICKET_GRAPHS, &id).await {
        Ok(row) => {
            let graph = parse_graph(&row)?;
            if graph.organization_id != organization_id {
                return Err(ApiError::not_found(
                    "ticket_graph_not_found",
                    "Ticket dependency graph was not found.",
                ));
            }
            Ok(graph)
        }
        Err(error) if error.status == StatusCode::NOT_FOUND => {
            // Seed the authoritative graph from existing ticket relationships
            // so legacy data cannot bypass the new serialization boundary. A
            // truncated or failed seed must fail closed: an empty graph built
            // from an incomplete scan could admit a cycle.
            let (tickets, truncated) =
                load_all(state, opts, organization_id).await.map_err(|error| {
                    ApiError::bad_gateway(
                        "ticket_graph_seed_failed",
                        "The dependency graph could not be seeded from existing tickets; refusing to create an empty authoritative graph.",
                    )
                    .with_details(json!({ "cause": error.code }))
                })?;
            if truncated {
                return Err(ApiError::conflict(
                    "ticket_graph_seed_truncated",
                    "The dependency graph cannot be initialized because the ticket scan exceeded the configured bound.",
                ));
            }
            let mut edges = Map::new();
            {
                for ticket in tickets
                    .into_iter()
                    .filter(|ticket| ticket.emergency_event_id == event_id)
                {
                    let mut deps = Vec::new();
                    for relation in &ticket.relationships {
                        if matches!(
                            relation.get("kind").and_then(Value::as_str),
                            Some("depends_on") | Some("blocked_by")
                        ) {
                            if let Some(target) =
                                relation.get("target_id").and_then(Value::as_str)
                            {
                                deps.push(json!(target));
                            }
                        }
                    }
                    if !deps.is_empty() {
                        edges.insert(ticket.id, Value::Array(deps));
                    }
                }
            }
            let input = Map::from_iter([
                ("id".to_string(), json!(id)),
                ("organization_id".to_string(), json!(organization_id)),
                ("event_id".to_string(), json!(event_id)),
                ("edges".to_string(), Value::Object(edges)),
            ]);
            match tier2::write(
                &state.tier2,
                opts,
                tier2::TICKET_GRAPHS,
                input,
                Some(&id),
            )
            .await
            {
                Ok(row) => parse_graph(&row),
                Err(error) if error.code == "record_exists" => {
                    let row = get_raw_spec(state, opts, tier2::TICKET_GRAPHS, &id).await?;
                    let graph = parse_graph(&row)?;
                    if graph.organization_id != organization_id {
                        return Err(ApiError::not_found(
                            "ticket_graph_not_found",
                            "Ticket dependency graph was not found.",
                        ));
                    }
                    Ok(graph)
                }
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

async fn persist_graph(
    state: &AppState,
    opts: &RequestOptions,
    graph: &TicketGraph,
    edges: &Map<String, Value>,
) -> ApiResult<TicketGraph> {
    let mut patch = Map::new();
    patch.insert("edges".into(), Value::Object(edges.clone()));
    patch.insert("updated_at".into(), json!(crate::now_iso()));
    let row = tier2::update(
        &state.tier2,
        opts,
        tier2::TICKET_GRAPHS,
        &graph_id(&graph.event_id),
        patch,
        Some(graph.version),
    )
    .await
    .map_err(|error| {
        if error.status == StatusCode::CONFLICT {
            ApiError::conflict(
                "ticket_graph_conflict",
                "The ticket dependency graph changed concurrently; reload and retry.",
            )
        } else {
            error
        }
    })?;
    parse_graph(&row)
}

/// Deterministic JSON so the same create payload produces the same
/// idempotency fingerprint regardless of object key order.
fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                out.push_str(&canonical_json(&map[key]));
            }
            out.push('}');
            out
        }
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn ticket_create_fingerprint(body: &Map<String, Value>) -> String {
    let selected = json!({
        "title": body.get("title"),
        "description": body.get("description"),
        "emergency_event_id": body.get("emergency_event_id"),
        "incident_id": body.get("incident_id"),
        "parent_id": body.get("parent_id"),
        "phase": body.get("phase"),
        "kind": body.get("kind"),
        "priority": body.get("priority"),
        "urgency": body.get("urgency"),
        "owner": body.get("owner"),
        "required_capability": body.get("required_capability"),
        "jurisdiction": body.get("jurisdiction"),
        "location": body.get("location"),
        "required_by": body.get("required_by"),
        "acknowledge_by": body.get("acknowledge_by"),
        "mandatory": body.get("mandatory"),
        "tags": body.get("tags"),
    });
    let digest = Sha256::digest(canonical_json(&selected).as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn deterministic_ticket_id(organization_id: &str, event_id: &str, key: &str) -> String {
    let digest =
        Sha256::digest(format!("ticket|{organization_id}|{event_id}|{key}").as_bytes());
    let suffix: String = digest
        .iter()
        .take(20)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("ticket-{suffix}")
}

async fn audit_retry(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    obligation_id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    if !state.config.audit_enabled {
        return Err(ApiError::conflict(
            "audit_disabled",
            "Business audit delivery is disabled on this deployment.",
        ));
    }
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    let actor = actor_from(session);
    if !actor.dispatcher() && !actor.owns(&ticket.owner) {
        return Err(ApiError::forbidden(
            "ticket_audit_retry_forbidden",
            "Only a dispatcher or the accountable owner may retry an audit obligation.",
        ));
    }
    let obligation = ticket
        .audit_obligations
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(obligation_id))
        .cloned()
        .ok_or_else(|| {
            ApiError::not_found(
                "audit_obligation_not_found",
                format!("Audit obligation {obligation_id} was not found on ticket {id}."),
            )
        })?;
    let state_value = obligation.get("state").and_then(Value::as_str).unwrap_or("");
    if !matches!(state_value, "pending" | "failed") {
        return Err(ApiError::conflict(
            "audit_obligation_not_retryable",
            format!("Audit obligation {obligation_id} is {state_value}."),
        ));
    }
    deliver_audit(state, &opts, &ticket, obligation_id, &row).await;
    let updated = get_raw(state, &opts, id).await?;
    Ok(web::send_record(updated))
}

async fn notifications_pending(
    state: &AppState,
    headers: &HeaderMap,
    _query: &HashMap<String, String>,
    session: Option<&Claims>,
    actor: &Actor,
    organization_id: &str,
) -> ApiResult<Response> {
    if !actor.dispatcher() {
        return Err(ApiError::forbidden(
            "ticket_dispatch_required",
            "The pending-notification queue requires emergency:dispatch.",
        ));
    }
    let opts = options(state, headers, session);
    let (tickets, truncated) = load_all(state, &opts, organization_id).await?;
    let mut items = Vec::new();
    for ticket in tickets {
        for intent in &ticket.notification_intents {
            let state_value = intent.get("state").and_then(Value::as_str).unwrap_or("");
            if !matches!(state_value, "pending" | "failed") {
                continue;
            }
            items.push(json!({
                "ticket_id": ticket.id,
                "ticket_number": ticket.ticket_number,
                "title": ticket.title,
                "intent": intent,
            }));
            if items.len() >= 200 {
                break;
            }
        }
        if items.len() >= 200 {
            break;
        }
    }
    Ok(web::json_response(json!({
        "items": items,
        "truncated": truncated || items.len() >= 200,
        "limit": 200,
    })))
}

async fn notifications_retry(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    intent_id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    let actor = actor_from(session);
    if !actor.dispatcher() && !actor.owns(&ticket.owner) {
        return Err(ApiError::forbidden(
            "ticket_notification_retry_forbidden",
            "Only a dispatcher or the accountable owner may retry a notification.",
        ));
    }
    if !state.config.notifications_enabled {
        return Err(ApiError::conflict(
            "notifications_disabled",
            "Ticket notification delivery is disabled on this deployment.",
        ));
    }
    let intent = ticket
        .notification_intents
        .iter()
        .find(|intent| intent.get("id").and_then(Value::as_str) == Some(intent_id))
        .cloned()
        .ok_or_else(|| {
            ApiError::not_found(
                "notification_intent_not_found",
                format!("Notification intent {intent_id} was not found on ticket {id}."),
            )
        })?;
    let state_value = intent.get("state").and_then(Value::as_str).unwrap_or("");
    if !matches!(state_value, "pending" | "failed") {
        return Err(ApiError::conflict(
            "notification_intent_not_retryable",
            format!("Notification intent {intent_id} is {state_value}."),
        ));
    }
    if notification_recipient(&ticket).is_none() {
        return Err(ApiError::conflict(
            "notification_recipient_missing",
            "The ticket owner has no email recipient; configure a recipient before retrying.",
        ));
    }
    let action = intent
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("ticket");
    deliver_notification(state, &opts, &ticket, action, intent_id, &row).await;
    let updated = get_raw(state, &opts, id).await?;
    Ok(web::send_record(updated))
}

fn audit_projection(ticket: &Ticket) -> Value {
    json!({
        "status": ticket.status,
        "owner": ticket.owner,
        "priority": ticket.priority,
        "phase": ticket.phase,
        "title": ticket.title,
        "resolution_evidence": ticket.resolution_evidence.iter().take(20).cloned().collect::<Vec<_>>(),
    })
}

fn audit_obligation(
    before: &Ticket,
    after: &Ticket,
    actor: &Actor,
    action: &str,
    audit_id: &str,
    version: i64,
    body: &Map<String, Value>,
    now: &str,
) -> Value {
    json!({
        "id": audit_id,
        "action": action,
        "state": "pending",
        "at": now,
        "actor": actor.audit_json(),
        "before": audit_projection(before),
        "after": audit_projection(after),
        "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        "previous_version": version,
        "created_at": now,
    })
}

async fn deliver_audit(
    state: &AppState,
    _opts: &RequestOptions,
    ticket: &Ticket,
    audit_id: &str,
    row: &Map<String, Value>,
) {
    if !state.config.audit_enabled {
        return;
    }
    let Some(obligation) = ticket
        .audit_obligations
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(audit_id))
        .cloned()
    else {
        return;
    };
    let actor = obligation.get("actor").cloned().unwrap_or(Value::Null);
    let actor_name = actor
        .get("username")
        .and_then(Value::as_str)
        .or_else(|| actor.get("id").and_then(Value::as_str))
        .unwrap_or("unknown");
    let payload = json!({
        "eventId": audit_id,
        "organizationId": ticket.organization_id,
        "product": "sos",
        "entityType": "ticket",
        "entityId": ticket.id,
        "action": format!("ticket.{}", obligation.get("action").and_then(Value::as_str).unwrap_or("update")),
        "actor": actor_name,
        "actorType": "human",
        "actorAuthority": actor.get("role").and_then(Value::as_str).unwrap_or(""),
        "datasetId": tier2::TICKETS.id,
        "recordId": ticket.id,
        "recordVersion": row.get("record_version").and_then(Value::as_i64).unwrap_or(0),
        "previousVersion": obligation.get("previous_version").and_then(Value::as_i64).unwrap_or(0),
        "before": obligation.get("before").cloned().unwrap_or(Value::Null),
        "after": obligation.get("after").cloned().unwrap_or(Value::Null),
        "reason": obligation.get("reason").cloned().unwrap_or(Value::Null),
        "correlationId": audit_id,
        "at": obligation.get("at").cloned().unwrap_or_else(|| json!(crate::now_iso())),
        "outcome": "committed",
    });
    let url = format!("{}/v1/capabilities/audit/events", state.config.tier2_url.trim_end_matches('/'));
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = %error, "audit client could not be built");
            return;
        }
    };
    let mut request = client.post(&url).json(&payload);
    if let Some(key) = state.config.tier2_api_key.as_deref() {
        request = request.header("x-api-key", key);
    } else if let Some(token) = state.config.tier2_token.as_deref() {
        request = request.bearer_auth(token);
    }
    let (state_value, error) = match request.send().await {
        Ok(response) if response.status().is_success() || response.status() == StatusCode::CONFLICT => {
            ("submitted", None)
        }
        Ok(response) => (
            "failed",
            Some(format!("audit append returned {}", response.status())),
        ),
        Err(error) => ("failed", Some(error.to_string())),
    };
    let mut obligations = ticket.audit_obligations.clone();
    if let Some(item) = obligations
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(audit_id))
    {
        if let Some(object) = item.as_object_mut() {
            object.insert("state".into(), json!(state_value));
            object.insert("error".into(), json!(error));
            object.insert("updated_at".into(), json!(crate::now_iso()));
        }
    }
    let record_version = row
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut record = row.clone();
    record.insert("audit_obligations".into(), Value::Array(obligations));
    if let Err(error) = tier2::update_known(
        &state.tier2,
        &tier2::data_request_options(&state.config),
        tier2::TICKETS,
        &ticket.id,
        record,
        record_version,
    )
    .await
    {
        tracing::warn!(
            ticket = %ticket.id,
            audit = %audit_id,
            error = %error.message,
            "audit obligation status could not be stored; the obligation remains pending"
        );
    }
}

fn notification_recipient(ticket: &Ticket) -> Option<String> {
    if ticket.owner.id.contains('@') {
        return Some(ticket.owner.id.clone());
    }
    ticket
        .owner
        .members
        .iter()
        .find(|member| member.contains('@'))
        .cloned()
}

fn notification_intent(ticket: &Ticket, action: &str, notification_id: &str) -> Value {
    json!({
        "id": notification_id,
        "action": action,
        "state": "pending",
        "recipient": notification_recipient(ticket),
        "created_at": crate::now_iso(),
    })
}

async fn deliver_notification(
    state: &AppState,
    opts: &RequestOptions,
    ticket: &Ticket,
    action: &str,
    intent_id: &str,
    row: &Map<String, Value>,
) {
    if !state.config.notifications_enabled {
        return;
    }
    let Some(recipient) = notification_recipient(ticket) else {
        return;
    };
    let body = json!({
        "channels": ["email"],
        "recipient": { "email": recipient },
        "subject": format!("SOS ticket {} {}", ticket.ticket_number, action),
        "body": format!(
            "Operational ticket {} is now {} ({}). Event {}.",
            ticket.title, ticket.status, ticket.priority, ticket.emergency_event_id
        ),
        "idempotencyKey": intent_id,
        "priority": ticket.priority,
        "data": {
            "ticketId": ticket.id,
            "action": action,
            "organizationId": ticket.organization_id,
        },
    });
    let result = state
        .tier2
        .notifications()
        .send(body, opts)
        .await;
    let (state_value, notification_id, error) = match result {
        Ok(value) => (
            "submitted",
            value
                .get("notifications")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(|item| item.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string),
            None,
        ),
        Err(error) => ("failed", None, Some(error.to_string())),
    };
    let mut intents = ticket.notification_intents.clone();
    if let Some(intent) = intents.iter_mut().find(|intent| {
        intent.get("id").and_then(Value::as_str) == Some(intent_id)
    }) {
        if let Some(object) = intent.as_object_mut() {
            object.insert("state".into(), json!(state_value));
            object.insert("notification_id".into(), json!(notification_id));
            object.insert("error".into(), json!(error));
            object.insert("updated_at".into(), json!(crate::now_iso()));
        }
    }
    let record_version = row
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut record = row.clone();
    record.insert("notification_intents".into(), Value::Array(intents));
    if let Err(error) = tier2::update_known(
        &state.tier2,
        opts,
        tier2::TICKETS,
        &ticket.id,
        record,
        record_version,
    )
    .await
    {
        tracing::warn!(
            ticket = %ticket.id,
            intent = %intent_id,
            error = %error.message,
            "notification intent status could not be stored; the durable intent remains pending"
        );
    }
}

/// Bounded automatic recovery for durable notification and audit obligations.
///
/// One obligation per ticket is claimed per cycle. The claim is a conditional
/// record update, so two reconciler workers cannot deliver the same obligation
/// concurrently. An obligation that fails delivery stays `failed` and is
/// retried with bounded attempts; after the attempt limit it remains visible
/// for an authorized operator instead of looping forever.
#[derive(Clone, Debug, Default)]
pub struct ReconcileReport {
    pub tickets_scanned: usize,
    pub claims: usize,
    pub notifications_submitted: usize,
    pub notifications_failed: usize,
    pub audit_submitted: usize,
    pub audit_failed: usize,
    pub conflicts: usize,
}

const RECONCILE_MAX_ATTEMPTS: u64 = 3;

pub async fn reconcile_once(state: &AppState) -> ApiResult<ReconcileReport> {
    let mut report = ReconcileReport::default();
    if !state.config.notifications_enabled && !state.config.audit_enabled {
        return Ok(report);
    }
    let opts = tier2::data_request_options(&state.config);
    let rows = tier2::list_all(&state.tier2, &opts, tier2::TICKETS, state.config.max_scan_records).await?;
    let scan_limit = rows.items.len().min(500);
    for row in rows.items.iter().take(scan_limit) {
        report.tickets_scanned += 1;
        if report.claims >= 50 {
            break;
        }
        let ticket = match parse_ticket(row) {
            Ok(ticket) => ticket,
            Err(_) => continue,
        };
        let record_version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);

        let mut notification: Option<(String, String)> = None;
        if state.config.notifications_enabled {
            for intent in &ticket.notification_intents {
                let state_value = intent.get("state").and_then(Value::as_str).unwrap_or("");
                let attempts = intent.get("auto_attempts").and_then(Value::as_u64).unwrap_or(0);
                if matches!(state_value, "pending" | "failed") && attempts < RECONCILE_MAX_ATTEMPTS {
                    if let Some(id) = intent.get("id").and_then(Value::as_str) {
                        let action = intent.get("action").and_then(Value::as_str).unwrap_or("ticket").to_string();
                        notification = Some((id.to_string(), action));
                    }
                    break;
                }
            }
        }
        let mut audit: Option<String> = None;
        if notification.is_none() && state.config.audit_enabled {
            for obligation in &ticket.audit_obligations {
                let state_value = obligation.get("state").and_then(Value::as_str).unwrap_or("");
                let attempts = obligation.get("auto_attempts").and_then(Value::as_u64).unwrap_or(0);
                if matches!(state_value, "pending" | "failed") && attempts < RECONCILE_MAX_ATTEMPTS {
                    if let Some(id) = obligation.get("id").and_then(Value::as_str) {
                        audit = Some(id.to_string());
                    }
                    break;
                }
            }
        }
        if notification.is_none() && audit.is_none() {
            continue;
        }

        let mut record = row.clone();
        if let Some((intent_id, _)) = &notification {
            if let Some(items) = record.get_mut("notification_intents").and_then(Value::as_array_mut) {
                if let Some(intent) = items.iter_mut().find(|item| item.get("id").and_then(Value::as_str) == Some(intent_id.as_str())) {
                    if let Some(object) = intent.as_object_mut() {
                        let attempts = object.get("auto_attempts").and_then(Value::as_u64).unwrap_or(0);
                        object.insert("state".into(), json!("applying"));
                        object.insert("auto_attempts".into(), json!(attempts + 1));
                        object.insert("claimed_at".into(), json!(crate::now_iso()));
                    }
                }
            }
        } else if let Some(obligation_id) = &audit {
            if let Some(items) = record.get_mut("audit_obligations").and_then(Value::as_array_mut) {
                if let Some(obligation) = items.iter_mut().find(|item| item.get("id").and_then(Value::as_str) == Some(obligation_id.as_str())) {
                    if let Some(object) = obligation.as_object_mut() {
                        let attempts = object.get("auto_attempts").and_then(Value::as_u64).unwrap_or(0);
                        object.insert("state".into(), json!("applying"));
                        object.insert("auto_attempts".into(), json!(attempts + 1));
                        object.insert("claimed_at".into(), json!(crate::now_iso()));
                    }
                }
            }
        }
        let updated = match tier2::update_known(
            &state.tier2,
            &opts,
            tier2::TICKETS,
            &ticket.id,
            record,
            record_version,
        )
        .await
        {
            Ok(updated) => updated,
            Err(error) if error.status == StatusCode::CONFLICT => {
                report.conflicts += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        report.claims += 1;
        let claimed_ticket = match parse_ticket(&updated) {
            Ok(ticket) => ticket,
            Err(_) => continue,
        };
        if let Some((intent_id, action)) = notification {
            deliver_notification(state, &opts, &claimed_ticket, &action, &intent_id, &updated).await;
            if let Ok(after) = get_raw(state, &opts, &ticket.id).await {
                if let Ok(after_ticket) = parse_ticket(&after) {
                    if let Some(intent) = after_ticket.notification_intents.iter().find(|item| item.get("id").and_then(Value::as_str) == Some(intent_id.as_str())) {
                        match intent.get("state").and_then(Value::as_str).unwrap_or("") {
                            "submitted" => report.notifications_submitted += 1,
                            "failed" => report.notifications_failed += 1,
                            _ => {}
                        }
                    }
                }
            }
        } else if let Some(obligation_id) = audit {
            deliver_audit(state, &opts, &claimed_ticket, &obligation_id, &updated).await;
            if let Ok(after) = get_raw(state, &opts, &ticket.id).await {
                if let Ok(after_ticket) = parse_ticket(&after) {
                    if let Some(obligation) = after_ticket.audit_obligations.iter().find(|item| item.get("id").and_then(Value::as_str) == Some(obligation_id.as_str())) {
                        match obligation.get("state").and_then(Value::as_str).unwrap_or("") {
                            "submitted" => report.audit_submitted += 1,
                            "failed" => report.audit_failed += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    Ok(report)
}

async fn get_raw(
    state: &AppState,
    opts: &RequestOptions,
    id: &str,
) -> ApiResult<Map<String, Value>> {
    tier2::get(&state.tier2, opts, tier2::TICKETS, id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ticket_not_found(id)
            } else {
                error
            }
        })
}

async fn get_ticket(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    Ok(web::send_record(row))
}

async fn load_all(state: &AppState, opts: &RequestOptions, organization_id: &str) -> ApiResult<(Vec<Ticket>, bool)> {
    let rows = tier2::list_all(
        &state.tier2,
        opts,
        tier2::TICKETS,
        state.config.max_scan_records,
    )
    .await?;
    let mut tickets = Vec::with_capacity(rows.items.len());
    for row in &rows.items {
        let ticket = parse_ticket(row)?;
        if ticket.organization_id == organization_id {
            tickets.push(ticket);
        }
    }
    Ok((tickets, rows.truncated))
}

fn actor_in_owner(owner: &Owner, actor: &Actor) -> bool {
    let identities = [
        actor.id.to_ascii_lowercase(),
        actor.username.to_ascii_lowercase(),
        actor.email.to_ascii_lowercase(),
    ];
    if owner.kind == "person" {
        return identities
            .iter()
            .any(|value| !value.is_empty() && value == &owner.id.to_ascii_lowercase());
    }
    owner.members.iter().any(|member| {
        let member = member.to_ascii_lowercase();
        identities
            .iter()
            .any(|value| !value.is_empty() && value == &member)
    })
}

fn ticket_matches(ticket: &Ticket, query: &HashMap<String, String>, actor: &Actor) -> bool {
    if let Some(value) = query.get("status") {
        if ticket.status != *value {
            return false;
        }
    }
    if let Some(value) = query.get("priority") {
        if ticket.priority != *value {
            return false;
        }
    }
    if let Some(value) = query.get("kind") {
        if ticket.kind != *value {
            return false;
        }
    }
    if let Some(value) = query.get("phase") {
        if ticket.phase != *value {
            return false;
        }
    }
    if let Some(value) = query
        .get("event_id")
        .or_else(|| query.get("emergency_event_id"))
    {
        if &ticket.emergency_event_id != value {
            return false;
        }
    }
    if let Some(value) = query.get("owner_id") {
        if &ticket.owner.id != value {
            return false;
        }
    }
    if let Some(value) = query.get("parent_id") {
        if ticket.parent_id.as_deref() != Some(value.as_str()) {
            return false;
        }
    }
    if query
        .get("mine")
        .map(|value| matches!(value.as_str(), "true" | "1" | "yes"))
        .unwrap_or(false)
        && !actor_in_owner(&ticket.owner, actor)
    {
        return false;
    }
    if query
        .get("open")
        .map(|value| matches!(value.as_str(), "true" | "1" | "yes"))
        .unwrap_or(false)
        && tickets::is_terminal(ticket)
    {
        return false;
    }
    if let Some(value) = query.get("q") {
        let needle = value.to_ascii_lowercase();
        if !ticket.title.to_ascii_lowercase().contains(&needle)
            && !ticket.description.to_ascii_lowercase().contains(&needle)
            && !ticket.id.to_ascii_lowercase().contains(&needle)
            && !ticket.ticket_number.to_ascii_lowercase().contains(&needle)
        {
            return false;
        }
    }
    true
}

fn list_projection(ticket: &Ticket) -> Value {
    json!({
        "id": ticket.id,
        "ticket_number": ticket.ticket_number,
        "emergency_event_id": ticket.emergency_event_id,
        "parent_id": ticket.parent_id,
        "phase": ticket.phase,
        "kind": ticket.kind,
        "title": ticket.title,
        "priority": ticket.priority,
        "urgency": ticket.urgency,
        "status": ticket.status,
        "owner": ticket.owner,
        "pending_transfer": ticket.pending_transfer,
        "required_by": ticket.required_by,
        "acknowledge_by": ticket.acknowledge_by,
        "assigned_at": ticket.assigned_at,
        "accepted_at": ticket.accepted_at,
        "resolved_at": ticket.resolved_at,
        "verified_at": ticket.verified_at,
        "closed_at": ticket.closed_at,
        "escalated_at": ticket.escalated_at,
        "escalated_to": ticket.escalated_to,
        "created_at": ticket.created_at,
        "updated_at": ticket.updated_at,
    })
}

async fn list_tickets(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    actor: &Actor,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let (mut tickets, truncated) = load_all(state, &opts, organization_id).await?;
    tickets.retain(|ticket| ticket_matches(ticket, query, actor));
    tickets.sort_by(|left, right| {
        priority_rank(&right.priority)
            .cmp(&priority_rank(&left.priority))
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.id.cmp(&right.id))
    });
    let total = tickets.len();
    let limit = tier2::limit_of(query, 100) as usize;
    let offset = tier2::offset_of(query) as usize;
    let items: Vec<Value> = tickets
        .iter()
        .skip(offset)
        .take(limit)
        .map(list_projection)
        .collect();
    let mut response = web::json_response(json!({
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": truncated,
    }));
    if truncated {
        response.headers_mut().insert(
            "x-sos-scan-truncated",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    Ok(response)
}

fn priority_rank(value: &str) -> u8 {
    match value {
        "critical" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

async fn summary(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let (tickets, truncated) = load_all(state, &opts, organization_id).await?;
    let filtered: Vec<Ticket> = tickets
        .into_iter()
        .filter(|ticket| {
            query
                .get("event_id")
                .or_else(|| query.get("emergency_event_id"))
                .map(|value| &ticket.emergency_event_id == value)
                .unwrap_or(true)
        })
        .collect();
    let mut value = tickets::summary(&filtered, &crate::now_iso());
    value["truncated"] = json!(truncated);
    if truncated {
        value["note"] = json!("the scan budget was exhausted; counts are a lower bound");
    }
    Ok(web::json_response(value))
}

async fn history(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    let total = ticket.history.len();
    let limit = tier2::limit_of(query, 100) as usize;
    let offset = tier2::offset_of(query) as usize;
    let items: Vec<Value> = ticket
        .history
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect();
    Ok(web::json_response(json!({
        "ticket_id": ticket.id,
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
    })))
}

async fn comments(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    let total = ticket.comments.len();
    let limit = tier2::limit_of(query, 100) as usize;
    let offset = tier2::offset_of(query) as usize;
    let items: Vec<Value> = ticket
        .comments
        .iter()
        .skip(offset)
        .take(limit)
        .cloned()
        .collect();
    Ok(web::json_response(json!({
        "ticket_id": ticket.id,
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
    })))
}

async fn relationships(
    state: &AppState,
    headers: &HeaderMap,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let ticket = parse_ticket(&row)?;
    ensure_ticket_org(&ticket, organization_id)?;
    Ok(web::json_response(json!({
        "ticket_id": ticket.id,
        "parent_id": ticket.parent_id,
        "relationships": ticket.relationships,
        "pending_transfer": ticket.pending_transfer,
        "previous_owner": ticket.previous_owner,
    })))
}

async fn children_list(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    id: &str,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let parent = parse_ticket(&row)?;
    if parent.organization_id != organization_id {
        return Err(ticket_not_found(id));
    }
    let (tickets, truncated) = load_all(state, &opts, organization_id).await?;
    let mut children: Vec<&Ticket> = tickets
        .iter()
        .filter(|ticket| ticket.parent_id.as_deref() == Some(id))
        .collect();
    children.sort_by(|left, right| left.created_at.cmp(&right.created_at));
    let total = children.len();
    let limit = tier2::limit_of(query, 100) as usize;
    let offset = tier2::offset_of(query) as usize;
    let items: Vec<Value> = children
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(list_projection)
        .collect();
    Ok(web::json_response(json!({
        "parent_id": id,
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
        "truncated": truncated,
    })))
}

async fn create_ticket(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    if !actor.writer() {
        return Err(ApiError::forbidden(
            "ticket_write_required",
            "Creating a ticket requires emergency:write.",
        ));
    }
    let opts = options(state, headers, session);
    let idempotency = body
        .get("client_request_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            headers
                .get("idempotency-key")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        });
    let event_id = body
        .get("emergency_event_id")
        .and_then(Value::as_str)
        .unwrap_or("");

    let fingerprint = ticket_create_fingerprint(body);
    if let Some(key) = idempotency.as_deref() {
        if event_id.is_empty() {
            return Err(ApiError::bad_request(
                "emergency_event_id_required",
                "emergency_event_id is required.",
            ));
        }
        let deterministic_id = deterministic_ticket_id(organization_id, event_id, key);
        if let Ok(existing_row) = get_raw(state, &opts, &deterministic_id).await {
            let existing = parse_ticket(&existing_row)?;
            ensure_ticket_org(&existing, organization_id)?;
            if existing.client_request_id.as_deref() == Some(key)
                && existing.client_request_hash.as_deref() == Some(fingerprint.as_str())
            {
                let mut response = web::json_response(json!({
                    "ticket": list_projection(&existing),
                    "idempotent": true,
                }));
                response.headers_mut().insert(
                    "x-idempotent-replay",
                    axum::http::HeaderValue::from_static("true"),
                );
                return Ok(response);
            }
            return Err(ApiError::conflict(
                "idempotency_key_reuse",
                "This idempotency key was already used with a different ticket payload.",
            )
            .with_details(json!({ "existing_id": existing.id })));
        }
    }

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

    if let Some(parent_id) = body
        .get("parent_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let parent_row = get_raw(state, &opts, parent_id).await?;
        let parent = parse_ticket(&parent_row)?;
        ensure_ticket_org(&parent, organization_id)?;
        if tickets::is_terminal(&parent) {
            return Err(ApiError::conflict(
                "ticket_parent_terminal",
                "A terminal parent cannot receive new child work.",
            ));
        }
    }

    let id = idempotency
        .as_deref()
        .map(|key| deterministic_ticket_id(organization_id, event_id, key))
        .unwrap_or_else(|| format!("ticket-{}", uuid::Uuid::new_v4()));
    let mut input = body.clone();
    if let Some(key) = idempotency.as_deref() {
        input.insert("client_request_id".into(), json!(key));
        input.insert("client_request_hash".into(), json!(fingerprint));
    }
    let ticket = tickets::new_ticket(&id, organization_id, &input, actor, now)?;
    match tier2::write(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        tickets::to_patch(&ticket),
        Some(&id),
    )
    .await
    {
        Ok(row) => {
            parse_ticket(&row)?;
            Ok(web::created(Value::Object(row)))
        }
        Err(error) if error.code == "record_exists" => {
            // The atomic create lost a race. Re-read the deterministic record
            // and return the same result only if the payload matches.
            let existing_row = get_raw(state, &opts, &id).await?;
            let existing = parse_ticket(&existing_row)?;
            ensure_ticket_org(&existing, organization_id)?;
            if existing.client_request_hash.as_deref() == Some(fingerprint.as_str())
                && existing.client_request_id.as_deref() == idempotency.as_deref()
            {
                let mut response = web::json_response(json!({
                    "ticket": list_projection(&existing),
                    "idempotent": true,
                }));
                response.headers_mut().insert(
                    "x-idempotent-replay",
                    axum::http::HeaderValue::from_static("true"),
                );
                Ok(response)
            } else {
                Err(ApiError::conflict(
                    "idempotency_key_reuse",
                    "This idempotency key was already used with a different ticket payload.",
                )
                .with_details(json!({ "existing_id": existing.id })))
            }
        }
        Err(error) => Err(error),
    }
}

async fn run_action(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    action: &str,
    now: &str,
) -> ApiResult<Response> {
    if !actor.writer() {
        return Err(ApiError::forbidden(
            "ticket_write_required",
            "This ticket action requires emergency:write.",
        ));
    }
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;

    if action == "close" {
        if current.child_creation_pending {
            return Err(ApiError::conflict(
                "ticket_child_creation_incomplete",
                "A child-creation operation is still pending; reconcile it before closing the parent.",
            ));
        }
        let (children, truncated) = children_of(state, &opts, id, organization_id).await?;
        if truncated {
            return Err(ApiError::unavailable(
                "ticket_scan_truncated",
                "The child-work scan was truncated; refusing to close an incompletely checked ticket.",
            ));
        }
        let dependencies = dependencies_of(state, &opts, &current, organization_id).await?;
        tickets::assert_can_close(&current, &children, &dependencies)?;
    }
    if action == "start" {
        let dependencies = dependencies_of(state, &opts, &current, organization_id).await?;
        let unresolved = tickets::unresolved_dependencies(&dependencies);
        if !unresolved.is_empty() {
            return Err(ApiError::conflict(
                "ticket_dependencies_unresolved",
                "Work cannot start while an execution dependency is unresolved.",
            )
            .with_details(json!({ "open_dependencies": unresolved })));
        }
    }

    let mut updated = tickets::apply_action(&current, action, body, actor, now)?;
    let notification_id = if state.config.notifications_enabled
        && notification_recipient(&updated).is_some()
        && !matches!(action, "comment" | "progress")
    {
        let notification_id = format!("notification-{id}-{version}-{action}");
        updated.notification_intents.push(notification_intent(
            &updated,
            action,
            &notification_id,
        ));
        Some(notification_id)
    } else {
        None
    };
    let audit_id = if state.config.audit_enabled {
        if updated.audit_obligations.len() >= 200 {
            return Err(ApiError::conflict(
                "ticket_audit_obligation_limit",
                "The ticket has reached its pending audit-obligation limit.",
            ));
        }
        let audit_id = format!("audit-{id}-{version}-{action}");
        updated.audit_obligations.push(audit_obligation(
            &current,
            &updated,
            actor,
            action,
            &audit_id,
            version,
            body,
            now,
        ));
        Some(audit_id)
    } else {
        None
    };
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await?;
    if let Some(notification_id) = notification_id {
        deliver_notification(
            state,
            &opts,
            &updated,
            action,
            &notification_id,
            &row,
        )
        .await;
    }
    if let Some(audit_id) = audit_id {
        // Notification and audit status are separate CAS updates. Re-read so
        // the audit update does not use the pre-notification record version.
        let audit_row = get_raw(state, &opts, id).await.unwrap_or_else(|_| row.clone());
        deliver_audit(state, &opts, &updated, &audit_id, &audit_row).await;
    }
    Ok(web::send_record(row))
}

async fn children_of(
    state: &AppState,
    opts: &RequestOptions,
    id: &str,
    organization_id: &str,
) -> ApiResult<(Vec<Ticket>, bool)> {
    let (tickets, truncated) = load_all(state, opts, organization_id).await?;
    Ok((
        tickets
            .into_iter()
            .filter(|ticket| ticket.parent_id.as_deref() == Some(id))
            .collect(),
        truncated,
    ))
}

async fn dependencies_of(
    state: &AppState,
    opts: &RequestOptions,
    ticket: &Ticket,
    organization_id: &str,
) -> ApiResult<Vec<Ticket>> {
    let mut dependencies = Vec::new();
    for relation in &ticket.relationships {
        let Some(kind) = relation.get("kind").and_then(Value::as_str) else {
            continue;
        };
        if !matches!(kind, "depends_on" | "blocked_by") {
            continue;
        }
        let Some(target_id) = relation.get("target_id").and_then(Value::as_str) else {
            continue;
        };
        match get_raw(state, opts, target_id).await {
            Ok(row) => {
                let dependency = parse_ticket(&row)?;
                ensure_ticket_org(&dependency, organization_id)?;
                dependencies.push(dependency);
            }
            // A missing dependency is not "done"; fail closed with an
            // unresolved placeholder so close cannot silently succeed.
            Err(error) if error.status == StatusCode::NOT_FOUND => dependencies.push(Ticket {
                id: target_id.to_string(),
                status: "missing".into(),
                ..Default::default()
            }),
            Err(error) => return Err(error),
        }
    }
    Ok(dependencies)
}

async fn request_transfer(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;
    let updated = tickets::request_transfer(&current, body, actor, now)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn accept_transfer(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;
    let request_id = body
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let updated = tickets::accept_transfer(&current, actor, now, request_id)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn decline_transfer(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;
    let updated = tickets::decline_transfer(&current, body, actor, now)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn add_dependency(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let target_id = body
        .get("target_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("target_id_required", "target_id is required."))?;
    let kind = body
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("depends_on");
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;
    let target = parse_ticket(&get_raw(state, &opts, target_id).await?)?;
    ensure_ticket_org(&target, organization_id)?;
    if current.emergency_event_id != target.emergency_event_id {
        return Err(ApiError::conflict(
            "ticket_dependency_cross_event",
            "Execution dependencies must stay within the same emergency event.",
        )
        .with_details(json!({
            "source_event_id": current.emergency_event_id,
            "target_event_id": target.emergency_event_id,
        })));
    }
    let graph = load_graph(state, &opts, organization_id, &current.emergency_event_id).await?;
    if graph.edges.len() > 500 {
        return Err(ApiError::conflict(
            "ticket_graph_too_large",
            "The event dependency graph exceeds the supported 500-node bound.",
        ));
    }
    let mut graph_map = graph_edges_as_strings(&graph)?;
    let new_edge = graph_map
        .get(id)
        .map(|deps| !deps.iter().any(|dep| dep == target_id))
        .unwrap_or(true);
    if new_edge {
        graph_map.entry(id.to_string()).or_default().push(target_id.to_string());
    }
    let updated = tickets::add_dependency(&current, target_id, kind, &graph_map, actor, now)?;
    let mut updated_graph = graph.clone();
    if new_edge {
        let mut edges = graph.edges.clone();
        let entry = edges
            .entry(id.to_string())
            .or_insert_with(|| json!([]));
        let Some(list) = entry.as_array_mut() else {
            return Err(ApiError::conflict(
                "ticket_graph_corrupt",
                "The stored dependency graph has a non-array edge list.",
            ));
        };
        list.push(json!(target_id));
        updated_graph = persist_graph(state, &opts, &graph, &edges).await?;
    }
    match tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await
    {
        Ok(row) => Ok(web::send_record(row)),
        Err(error) => {
            if new_edge {
                let mut rollback = updated_graph.edges.clone();
                if let Some(list) = rollback.get_mut(id).and_then(Value::as_array_mut) {
                    list.retain(|value| value.as_str() != Some(target_id));
                }
                if let Err(compensation) = persist_graph(state, &opts, &updated_graph, &rollback).await {
                    tracing::warn!(
                        ticket = %id,
                        target = %target_id,
                        error = %compensation.message,
                        "dependency edge rolled back in graph but ticket update failed and graph compensation failed"
                    );
                    return Err(ApiError::bad_gateway(
                        "ticket_graph_compensation_failed",
                        "The dependency graph was updated but the ticket could not be; manual reconciliation is required.",
                    ));
                }
            }
            Err(error)
        }
    }
}

async fn add_relationship(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    let version = expected_version(headers, body)?;
    let target_id = body
        .get("target_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("target_id_required", "target_id is required."))?;
    let kind = body
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("kind_required", "kind is required."))?;
    let opts = options(state, headers, session);
    let row = get_raw(state, &opts, id).await?;
    let current = parse_ticket(&row)?;
    ensure_ticket_org(&current, organization_id)?;
    let target = parse_ticket(&get_raw(state, &opts, target_id).await?)?;
    ensure_ticket_org(&target, organization_id)?;
    let updated = tickets::add_relationship(&current, target_id, kind, actor, now)?;
    let row = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        tickets::to_patch(&updated),
        Some(version),
    )
    .await?;
    Ok(web::send_record(row))
}

async fn create_children(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    id: &str,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    if !actor.writer() {
        return Err(ApiError::forbidden(
            "ticket_write_required",
            "Creating child work requires emergency:write.",
        ));
    }
    let opts = options(state, headers, session);
    let parent_row = get_raw(state, &opts, id).await?;
    let parent = parse_ticket(&parent_row)?;
    ensure_ticket_org(&parent, organization_id)?;
    let version = expected_version(headers, body)?;
    let parent_version = parent_row
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if parent_version > 0 && version != parent_version {
        return Err(ApiError::conflict(
            "record_version_conflict",
            format!("expected version {version}, found {parent_version}"),
        )
        .with_details(json!({ "current_version": parent_version })));
    }
    if tickets::is_terminal(&parent) {
        return Err(ApiError::conflict(
            "ticket_terminal",
            "a terminal ticket cannot spawn child work",
        ));
    }
    if !actor.owns(&parent.owner) {
        return Err(ApiError::forbidden(
            "ticket_owner_required",
            "only the accountable owner or a dispatcher may create child work",
        ));
    }
    // Serialize child creation against parent closure by CAS-ing the parent
    // before writing any child. A close that read the old version will lose.
    if !parent.child_creation_pending {
        let mut start = Map::new();
        start.insert("child_creation_pending".into(), json!(true));
        start.insert(
            "child_creation_count".into(),
            json!(parent.child_creation_count.saturating_add(1)),
        );
        tier2::update(
            &state.tier2,
            &opts,
            tier2::TICKETS,
            id,
            start,
            Some(parent_version),
        )
        .await
        .map_err(|error| {
            if error.status == StatusCode::CONFLICT {
                ApiError::conflict(
                    "ticket_parent_changed",
                    "The parent changed while child creation was starting; retry with the current version.",
                )
            } else {
                error
            }
        })?;
    }
    let relation = body
        .get("relation")
        .and_then(Value::as_str)
        .unwrap_or("delegate");
    if !matches!(relation, "delegate" | "assist" | "split") {
        return Err(ApiError::bad_request(
            "invalid_child_relation",
            "relation must be delegate, assist or split.",
        ));
    }
    let children = body
        .get("children")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            ApiError::bad_request("ticket_children_required", "children[] is required.")
        })?;
    if children.is_empty() || children.len() > 20 {
        return Err(ApiError::bad_request(
            "ticket_children_invalid",
            "children[] must contain 1..20 entries.",
        ));
    }

    let mut prepared: Vec<Ticket> = Vec::new();
    for (index, child) in children.iter().enumerate() {
        let Some(mut input) = child.as_object().cloned() else {
            return Err(ApiError::bad_request(
                "ticket_child_invalid",
                format!("children[{index}] must be an object"),
            ));
        };
        input
            .entry("emergency_event_id".to_string())
            .or_insert_with(|| json!(parent.emergency_event_id));
        input
            .entry("parent_id".to_string())
            .or_insert_with(|| json!(parent.id));
        input
            .entry("phase".to_string())
            .or_insert_with(|| json!(parent.phase));
        input
            .entry("jurisdiction".to_string())
            .or_insert_with(|| Value::Object(parent.jurisdiction.clone()));
        if !input.contains_key("owner") {
            input.insert(
                "owner".into(),
                serde_json::to_value(&parent.owner).unwrap_or(Value::Null),
            );
        }
        let mut metadata = input
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        metadata.insert("parent_ticket_id".into(), json!(parent.id));
        metadata.insert("child_relation".into(), json!(relation));
        input.insert("metadata".into(), Value::Object(metadata));
        input.insert(
            "source".into(),
            json!({
                "type": "ticket",
                "id": parent.id,
                "relation": relation,
            }),
        );
        let fingerprint = ticket_create_fingerprint(&input);
        input.insert("client_request_hash".into(), json!(fingerprint));
        let child_key = input
            .get("client_request_id")
            .and_then(Value::as_str)
            .map(|key| format!("child|{key}"))
            .unwrap_or_else(|| format!("child|{index}|{fingerprint}"));
        let child_id = deterministic_ticket_id(
            &parent.organization_id,
            &parent.id,
            &child_key,
        );
        let ticket = tickets::new_ticket(&child_id, &parent.organization_id, &input, actor, now)?;
        prepared.push(ticket);
    }

    let mut created = Vec::new();
    for ticket in &prepared {
        match tier2::write(
            &state.tier2,
            &opts,
            tier2::TICKETS,
            tickets::to_patch(ticket),
            Some(&ticket.id),
        )
        .await
        {
            Ok(row) => created.push(Value::Object(row)),
            Err(error) if error.code == "record_exists" => {
                let existing_row = get_raw(state, &opts, &ticket.id).await?;
                let existing = parse_ticket(&existing_row)?;
                ensure_ticket_org(&existing, organization_id)?;
                if existing.parent_id.as_deref() != Some(parent.id.as_str()) {
                    return Err(ApiError::conflict(
                        "ticket_child_idempotency_conflict",
                        "The deterministic child id belongs to a different parent.",
                    ));
                }
                created.push(Value::Object(existing_row));
            }
            Err(error) => {
                return Err(ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "ticket_child_partial",
                    format!(
                        "{} child ticket(s) were created, then {} failed: {}",
                        created.len(),
                        ticket.id,
                        error.message
                    ),
                )
                .with_details(json!({
                    "parent_id": parent.id,
                    "created": created,
                    "failed_id": ticket.id,
                    "relation": relation,
                })))
            }
        }
    }
    let mut finish = Map::new();
    finish.insert("child_creation_pending".into(), json!(false));
    if let Err(error) = tier2::update(
        &state.tier2,
        &opts,
        tier2::TICKETS,
        id,
        finish,
        None,
    )
    .await
    {
        return Err(ApiError::bad_gateway(
            "ticket_child_reconciliation_required",
            format!(
                "Child tickets were created but the parent batch could not be marked complete: {}",
                error.message
            ),
        )
        .with_details(json!({
            "parent_id": parent.id,
            "created": created,
            "relation": relation,
        })));
    }
    Ok(web::created(json!({
        "parent_id": parent.id,
        "relation": relation,
        "created": created,
    })))
}

async fn routing_suggest(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    session: Option<&Claims>,
    organization_id: &str,
) -> ApiResult<Response> {
    let opts = options(state, headers, session);
    let resources = tier2::list_all(
        &state.tier2,
        &opts,
        tier2::RESOURCES,
        state.config.max_scan_records,
    )
    .await?;
    let (tickets, truncated) = load_all(state, &opts, organization_id).await?;
    let open: Vec<Map<String, Value>> = tickets
        .iter()
        .filter(|ticket| !tickets::is_terminal(ticket))
        .filter_map(|ticket| serde_json::to_value(ticket).ok()?.as_object().cloned())
        .collect();
    let mut need = Map::new();
    for key in [
        "capability",
        "required_capability",
        "kind",
        "quantity",
        "lat",
        "lng",
        "event_id",
    ] {
        if let Some(value) = query.get(key) {
            if let Ok(number) = value.parse::<f64>() {
                need.insert(key.to_string(), json!(number));
            } else {
                need.insert(key.to_string(), json!(value));
            }
        }
    }
    let limit = query
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20);
    let candidates = tickets::rank_candidates(&resources.items, &open, &need, limit);
    Ok(web::json_response(json!({
        "candidates": candidates,
        "filters": need,
        "scanned_resources": resources.scanned,
        "scanned_tickets": tickets.len(),
        "truncated": resources.truncated || truncated,
        "note": "eligibility is deterministic; ranking is a heuristic, not an optimum",
    })))
}

fn activation_id(plan_id: &str, version: i64) -> String {
    safe_id(&format!("activation-{plan_id}-v{version}"))
}

async fn activation_get(
    state: &AppState,
    opts: &RequestOptions,
    id: &str,
) -> ApiResult<Option<(Map<String, Value>, i64)>> {
    match tier2::get(&state.tier2, opts, tier2::STRATEGY_ACTIVATIONS, id).await {
        Ok(row) => {
            let version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
            Ok(Some((row, version)))
        }
        Err(error) if error.status == StatusCode::NOT_FOUND => Ok(None),
        Err(error) => Err(error),
    }
}

async fn activation_set(
    state: &AppState,
    opts: &RequestOptions,
    row: &Map<String, Value>,
    version: i64,
    state_value: &str,
    ticket_ids: &[String],
    last_error: Option<&str>,
) -> ApiResult<Map<String, Value>> {
    let mut record = row.clone();
    record.insert("state".into(), json!(state_value));
    record.insert("ticket_ids".into(), json!(ticket_ids));
    record.insert("last_error".into(), json!(last_error));
    record.insert("updated_at".into(), json!(crate::now_iso()));
    tier2::update_known(
        &state.tier2,
        opts,
        tier2::STRATEGY_ACTIVATIONS,
        row.get("id").and_then(Value::as_str).unwrap_or("activation"),
        record,
        version,
    )
    .await
}

async fn from_eop(
    state: &AppState,
    headers: &HeaderMap,
    body: &Map<String, Value>,
    session: Option<&Claims>,
    actor: &Actor,
    organization_id: &str,
    now: &str,
) -> ApiResult<Response> {
    if !actor.manager() {
        return Err(ApiError::forbidden(
            "ticket_eop_required",
            "Turning an approved EOP into work requires emergency:eop.",
        ));
    }
    let plan_id = body
        .get("eop_plan_id")
        .or_else(|| body.get("plan_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("eop_plan_id_required", "eop_plan_id is required."))?;
    let opts = options(state, headers, session);
    let plan = tier2::get(&state.tier2, &opts, tier2::EOP, plan_id)
        .await
        .map_err(|error| {
            if error.status == StatusCode::NOT_FOUND {
                ApiError::not_found("eop_plan_not_found", format!("No EOP plan {plan_id}."))
            } else {
                error
            }
        })?;
    let status = plan.get("status").and_then(Value::as_str).unwrap_or("");
    if !matches!(status, "approved" | "published") {
        return Err(ApiError::conflict(
            "eop_plan_not_approved",
            format!(
                "EOP plan {plan_id} is {status}; only approved or published plans can seed work."
            ),
        ));
    }
    let event_id = plan
        .get("emergency_event_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if event_id.is_empty() {
        return Err(ApiError::conflict(
            "eop_plan_unlinked",
            "The EOP plan is not linked to an emergency event.",
        ));
    }
    let action_filter: Vec<String> = body
        .get("action_ids")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let actions = plan
        .get("actions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if actions.is_empty() {
        return Err(ApiError::conflict(
            "eop_plan_has_no_actions",
            "The approved EOP plan has no executable actions.",
        ));
    }

    let plan_version = plan
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let activation_id = activation_id(plan_id, plan_version);
    let mut created = Vec::new();
    let mut existing = Vec::new();
    let mut skipped = Vec::new();
    let (mut activation_row, mut activation_version) = match activation_get(state, &opts, &activation_id).await? {
        Some((row, version)) => {
            if row.get("state").and_then(Value::as_str) == Some("COMPLETED") {
                let ids: Vec<String> = row
                    .get("ticket_ids")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default();
                let tickets: Vec<Value> = ids
                    .iter()
                    .filter_map(|id| ids.iter().find(|candidate| candidate == &id).map(|_| json!({ "id": id })))
                    .collect();
                return Ok(web::json_response(json!({
                    "plan_id": plan_id,
                    "plan_version": plan_version,
                    "event_id": event_id,
                    "activation_id": activation_id,
                    "state": "COMPLETED",
                    "created": [],
                    "existing": tickets,
                    "skipped": [],
                    "idempotent": true,
                })));
            }
            (row, version)
        }
        None => {
            let input = Map::from_iter([
                ("id".to_string(), json!(activation_id)),
                ("organization_id".to_string(), json!(organization_id)),
                ("eop_plan_id".to_string(), json!(plan_id)),
                ("plan_version".to_string(), json!(plan_version)),
                ("event_id".to_string(), json!(event_id)),
                ("state".to_string(), json!("PENDING")),
                ("ticket_ids".to_string(), json!([])),
                ("created_at".to_string(), json!(now)),
                ("updated_at".to_string(), json!(now)),
            ]);
            match tier2::write(&state.tier2, &opts, tier2::STRATEGY_ACTIVATIONS, input, Some(&activation_id)).await {
                Ok(row) => {
                    let version = row.get("record_version").and_then(Value::as_i64).unwrap_or(0);
                    (row, version)
                }
                Err(error) if error.code == "record_exists" => {
                    activation_get(state, &opts, &activation_id)
                        .await?
                        .ok_or_else(|| ApiError::bad_gateway("activation_missing", "The activation record disappeared."))?
                }
                Err(error) => return Err(error),
            }
        }
    };
    let applying = activation_set(
        state,
        &opts,
        &activation_row,
        activation_version,
        "APPLYING",
        &[],
        None,
    )
    .await?;
    activation_row = applying;
    activation_version = activation_row
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(activation_version + 1);
    for action in actions {
        let Some(action) = action.as_object() else {
            skipped.push(json!({ "reason": "action_not_an_object" }));
            continue;
        };
        let action_id = action
            .get("action_id")
            .or_else(|| action.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| safe_id(&format!("action-{}", created.len() + 1)));
        if !action_filter.is_empty() && !action_filter.contains(&action_id) {
            continue;
        }
        let ticket_id = safe_id(&format!("ticket-eop-{plan_id}-{action_id}"));
        match get_raw(state, &opts, &ticket_id).await {
            Ok(existing_row) => {
                let existing_ticket = parse_ticket(&existing_row)?;
                ensure_ticket_org(&existing_ticket, organization_id)?;
                existing.push(Value::Object(existing_row));
                continue;
            }
            Err(error) if error.status == StatusCode::NOT_FOUND => {}
            Err(error) => {
                let ids: Vec<String> = created
                    .iter()
                    .chain(existing.iter())
                    .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect();
                let _ = activation_set(
                    state,
                    &opts,
                    &activation_row,
                    activation_version,
                    "RECONCILIATION_REQUIRED",
                    &ids,
                    Some(&error.message),
                )
                .await;
                return Err(ApiError::bad_gateway(
                    "strategy_activation_partial",
                    "Strategy activation stopped before all tickets were created; retry with the same activation id.",
                )
                .with_details(json!({
                    "activation_id": activation_id,
                    "plan_id": plan_id,
                    "state": "RECONCILIATION_REQUIRED",
                    "created": created,
                    "existing": existing,
                })));
            }
        }
        let title = action
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("EOP action");
        let phase = action
            .get("phase")
            .and_then(Value::as_str)
            .filter(|value| tickets::PHASES.contains(value))
            .unwrap_or("respond");
        let owner_role = action
            .get("owner_role")
            .and_then(Value::as_str)
            .unwrap_or("operations");
        let mut input = Map::new();
        input.insert("title".into(), json!(title));
        input.insert(
            "description".into(),
            json!(action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")),
        );
        input.insert("emergency_event_id".into(), json!(event_id));
        input.insert("phase".into(), json!(phase));
        input.insert("kind".into(), json!("other"));
        input.insert(
            "priority".into(),
            json!(action
                .get("priority")
                .and_then(Value::as_str)
                .or_else(|| plan.get("priority").and_then(Value::as_str))
                .unwrap_or("medium")),
        );
        input.insert(
            "required_capability".into(),
            json!(action
                .get("required_capability")
                .and_then(Value::as_str)
                .unwrap_or("personnel")),
        );
        input.insert(
            "owner".into(),
            json!({
                "kind": "queue",
                "id": format!("role:{owner_role}"),
                "label": owner_role,
                "role": owner_role,
                "members": []
            }),
        );
        input.insert(
            "source".into(),
            json!({
                "type": "eop_action",
                "id": format!("{plan_id}:{action_id}"),
            }),
        );
        input.insert(
            "metadata".into(),
            json!({
                "eop_plan_id": plan_id,
                "eop_action_id": action_id,
                "eop_action_title": title,
            }),
        );
        let ticket = tickets::new_ticket(&ticket_id, organization_id, &input, actor, now)?;
        match tier2::write(
            &state.tier2,
            &opts,
            tier2::TICKETS,
            tickets::to_patch(&ticket),
            Some(&ticket_id),
        )
        .await
        {
            Ok(row) => created.push(Value::Object(row)),
            Err(error) if error.code == "record_exists" => {
                existing.push(Value::Object(get_raw(state, &opts, &ticket_id).await?));
            }
            Err(error) => {
                let ids: Vec<String> = created
                    .iter()
                    .chain(existing.iter())
                    .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect();
                let _ = activation_set(
                    state,
                    &opts,
                    &activation_row,
                    activation_version,
                    "RECONCILIATION_REQUIRED",
                    &ids,
                    Some(&error.message),
                )
                .await;
                return Err(ApiError::bad_gateway(
                    "strategy_activation_partial",
                    "Strategy activation stopped before all tickets were created; retry with the same activation id.",
                )
                .with_details(json!({
                    "activation_id": activation_id,
                    "plan_id": plan_id,
                    "state": "RECONCILIATION_REQUIRED",
                    "created": created,
                    "existing": existing,
                })));
            }
        }
    }
    let ticket_ids: Vec<String> = created
        .iter()
        .chain(existing.iter())
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let completed = activation_set(
        state,
        &opts,
        &activation_row,
        activation_version,
        "COMPLETED",
        &ticket_ids,
        None,
    )
    .await?;
    Ok(web::json_response(json!({
        "plan_id": plan_id,
        "plan_version": plan_version,
        "activation_id": activation_id,
        "state": completed.get("state").and_then(Value::as_str).unwrap_or("COMPLETED"),
        "event_id": event_id,
        "created": created,
        "existing": existing,
        "skipped": skipped,
        "idempotent": created.is_empty(),
    })))
}

fn safe_id(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
                ch
            } else {
                '-'
            }
        })
        .take(180)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_ids_are_stable_and_bounded() {
        assert_eq!(safe_id("ticket-eop-plan/a b"), "ticket-eop-plan-a-b");
        assert_eq!(safe_id(&"x".repeat(300)).len(), 180);
    }

    #[test]
    fn actor_mapping_matches_owner_for_person_and_roster() {
        let actor = Actor {
            id: "user-1".into(),
            username: "rescue@example.test".into(),
            email: "rescue@example.test".into(),
            role: "responder".into(),
            permissions: vec!["emergency:write".into()],
            organization_id: "org-a".into(),
        };
        assert!(actor_in_owner(&Owner::person("user-1"), &actor));
        let mut unit = Owner::queue("unit-1");
        unit.members = vec!["rescue@example.test".into()];
        assert!(actor_in_owner(&unit, &actor));
        assert!(!actor_in_owner(&Owner::person("other"), &actor));
    }

    use crate::auth;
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
        let config = Config::for_test(uri);
        let client = Client::new(uri, Credentials::none()).unwrap();
        AppState::new(config, client)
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
    ) -> (StatusCode, axum::http::HeaderMap, Value) {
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
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, headers, value)
    }

    async fn mount_dataset(server: &MockServer) {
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
                "createdAt": "2026-11-01T00:00:00.000Z",
                "updatedAt": "2026-11-01T00:00:00.000Z"
            })))
            .mount(server)
            .await;
    }

    async fn mount_event_dataset(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-emergency-events"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-emergency-events",
                "slug": "sos-emergency-events",
                "name": "SynapseCitySOS emergency events",
                "entityType": "EmergencyEvent",
                "license": "CC-BY-4.0",
                "public": true,
                "status": "published",
                "description": "Emergency event command records",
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

    fn pending_ticket() -> Value {
        json!({
            "id": "ticket-1",
            "ticket_number": "TKT-1",
            "emergency_event_id": "event-1",
            "title": "Transfer me",
            "status": "accepted",
            "priority": "high",
            "owner": { "kind": "person", "id": "team-a", "label": "team-a", "members": [] },
            "pending_transfer": {
                "to": { "kind": "person", "id": "responder", "label": "responder", "members": [] },
                "requested_by": "team-a",
                "requested_at": "2026-12-03T00:00:00.000Z",
                "reason": "specialty"
            },
            "history": []
        })
    }

    #[tokio::test]
    async fn create_ticket_verifies_the_event_and_persists_a_received_record() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        mount_event_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-emergency-events/records/event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "event-1",
                1,
                json!({ "id": "event-1", "status": "active", "title": "Flood" }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "ticket-created",
                1,
                json!({
                    "id": "ticket-created",
                    "emergency_event_id": "event-1",
                    "title": "Medical support",
                    "status": "received",
                    "owner": { "kind": "queue", "id": "event-command", "members": [] }
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets",
            Some(&token),
            Some(json!({
                "emergency_event_id": "event-1",
                "title": "Medical support",
                "kind": "medical",
                "priority": "high"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["emergency_event_id"], "event-1");
        assert_eq!(body["status"], "received");
    }

    #[tokio::test]
    async fn a_ticket_from_another_organization_is_not_found() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-org-b",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-org-b",
                2,
                json!({
                    "id": "ticket-org-b",
                    "organization_id": "org-b",
                    "emergency_event_id": "event-1",
                    "title": "Other tenant",
                    "status": "assigned",
                    "owner": { "kind": "person", "id": "other", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/ticket-org-b",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(body["error"], "ticket_not_found");
    }

    #[tokio::test]
    async fn a_legacy_ticket_without_org_is_not_exposed() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/legacy-ticket",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "legacy-ticket",
                "version": 1,
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z",
                "data": {
                    "id": "legacy-ticket",
                    "emergency_event_id": "event-1",
                    "status": "assigned",
                    "owner": { "kind": "person", "id": "rescue-1", "members": [] }
                }
            })))
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/legacy-ticket",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_organization_missing");
    }

    #[tokio::test]
    async fn a_client_body_cannot_override_the_verified_organization() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        mount_event_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-emergency-events/records/event-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "event-1",
                1,
                json!({ "id": "event-1", "status": "active" }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records"))
            .and(wiremock::matchers::body_partial_json(json!({
                "data": { "organization_id": "org-a" }
            })))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "ticket-created",
                1,
                json!({
                    "id": "ticket-created",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "status": "received",
                    "title": "Spoof attempt"
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets",
            Some(&token),
            Some(json!({
                "organization_id": "org-b",
                "emergency_event_id": "event-1",
                "title": "Spoof attempt"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["organization_id"], "org-a");
    }

    #[tokio::test]
    async fn a_relationship_cannot_cross_organizations() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "graph-event-1",
                2,
                json!({
                    "id": "graph-event-1",
                    "event_id": "event-1",
                    "edges": { "target-1": ["source-1"] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "source-1",
                1,
                json!({
                    "id": "source-1",
                    "organization_id": "org-a",
                    "status": "assigned",
                    "owner": { "kind": "person", "id": "rescue-1", "members": [] },
                    "relationships": []
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/foreign-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "foreign-1",
                1,
                json!({
                    "id": "foreign-1",
                    "organization_id": "org-b",
                    "status": "assigned",
                    "owner": { "kind": "person", "id": "other", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/relationships",
            Some(&token),
            Some(json!({
                "target_id": "foreign-1",
                "kind": "related_to",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(body["error"], "ticket_not_found");
    }

    mod stateful_tier2 {
        use super::*;
        use axum::extract::{Path, Query, State};
        use axum::http::{HeaderMap, StatusCode};
        use axum::response::{IntoResponse, Response};
        use axum::{Json, Router};
        use std::sync::{Arc, Mutex};

        #[derive(Default)]
        pub(super) struct Store {
            records: HashMap<(String, String), (Value, i64)>,
            ticket_create_count: usize,
            fail_ticket_create_at: Option<usize>,
            pub(super) audit_events: Vec<Value>,
            pub(super) fail_audit: bool,
        }

        pub(super) type Shared = Arc<Mutex<Store>>;

        pub(super) fn clear_fault(store: &Shared) {
            store.lock().unwrap().fail_ticket_create_at = None;
        }

        fn unauthorized() -> Response {
            (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response()
        }

        fn forbidden() -> Response {
            (StatusCode::FORBIDDEN, Json(json!({ "error": "workspace_action_required" }))).into_response()
        }

        fn not_found() -> Response {
            (StatusCode::NOT_FOUND, Json(json!({ "error": "record_not_found" }))).into_response()
        }

        fn machine_only(headers: &HeaderMap) -> Result<(), Response> {
            // The real Tier-2 product policy rejects user bearers for product
            // datasets. This double enforces the same boundary.
            if headers.get("authorization").is_some() {
                return Err(forbidden());
            }
            match headers.get("x-api-key").and_then(|value| value.to_str().ok()) {
                Some("test-key") => Ok(()),
                _ => Err(unauthorized()),
            }
        }

        fn dataset_spec(id: &str) -> (&'static str, &'static str, &'static str, bool) {
            match id {
                "sos-emergency-events" => (
                    "SynapseCitySOS emergency events",
                    "EmergencyEvent",
                    "Emergency event command records",
                    true,
                ),
                "sos-eop-plans" => (
                    "SynapseCitySOS EOP plans",
                    "EmergencyOperationsPlan",
                    "Emergency operations plans",
                    false,
                ),
                "sos-dispatch-orders" => (
                    "SynapseCitySOS dispatch orders",
                    "DispatchOrder",
                    "Emergency dispatch orders",
                    false,
                ),
                "sos-resource-units" => (
                    "SynapseCitySOS resource units",
                    "ResourceUnit",
                    "Emergency response resources",
                    false,
                ),
                "sos-sitreps" => (
                    "SynapseCitySOS situation reports",
                    "SituationReport",
                    "Emergency situation reports",
                    false,
                ),
                "sos-hazard-layers" => (
                    "SynapseCitySOS hazard layers",
                    "HazardLayer",
                    "Flood, storm and other hazard observations",
                    true,
                ),
                "sos-after-action-reports" => (
                    "SynapseCitySOS after action reports",
                    "AfterActionReport",
                    "Emergency after action reports",
                    false,
                ),
                "sos-hazard-ingest-runs" => (
                    "SynapseCitySOS hazard ingest runs",
                    "HazardIngestRun",
                    "VNDMS ingest run history",
                    false,
                ),
                "sos-mutual-aid-requests" => (
                    "SynapseCitySOS mutual aid requests",
                    "MutualAidRequest",
                    "Cross-agency resource requests, accepts and handoffs",
                    false,
                ),
                "sos-operational-tickets" => (
                    "SynapseCitySOS operational tickets",
                    "OperationalTicket",
                    "Event-linked operational work, ownership and handoff history",
                    false,
                ),
                "sos-damage-assessments" => (
                    "SynapseCitySOS damage assessments",
                    "DamageAssessment",
                    "Versioned provisional, verified and disputed damage assessments",
                    false,
                ),
                "sos-ticket-graphs" => (
                    "SynapseCitySOS ticket dependency graphs",
                    "TicketDependencyGraph",
                    "Bounded per-event dependency graph used for serialized cycle validation",
                    false,
                ),
                "sos-strategy-activations" => (
                    "SynapseCitySOS strategy activations",
                    "StrategyActivation",
                    "Durable activation state for an exact approved EOP version",
                    false,
                ),
                _ => ("dataset", "Record", "", false),
            }
        }

        async fn dataset(State(_store): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            let (name, entity_type, description, public) = dataset_spec(&id);
            Json(json!({
                "id": id,
                "slug": id,
                "name": name,
                "entityType": entity_type,
                "license": "CC-BY-4.0",
                "public": public,
                "status": "created",
                "description": description,
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            }))
            .into_response()
        }

        async fn list(
            State(store): State<Shared>,
            headers: HeaderMap,
            Path(dataset): Path<String>,
            Query(query): Query<HashMap<String, String>>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            let store = store.lock().unwrap();
            let mut items: Vec<Value> = store
                .records
                .iter()
                .filter(|((ds, _), _)| ds == &dataset)
                .map(|(_, (data, version))| {
                    json!({
                        "id": data.get("id"),
                        "version": version,
                        "createdAt": data.get("created_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                        "updatedAt": data.get("updated_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                        "data": data
                    })
                })
                .collect();
            let offset = query.get("offset").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let limit = query.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(100);
            let total = items.len();
            items = items.into_iter().skip(offset).take(limit).collect();
            Json(json!({ "items": items, "total": total, "limit": limit, "offset": offset, "nextCursor": null }))
                .into_response()
        }

        async fn get(
            State(store): State<Shared>,
            headers: HeaderMap,
            Path((dataset, id)): Path<(String, String)>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            let store = store.lock().unwrap();
            match store.records.get(&(dataset, id)) {
                Some((data, version)) => Json(json!({
                    "id": data.get("id"),
                    "version": version,
                    "createdAt": data.get("created_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                    "updatedAt": data.get("updated_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                    "data": data
                }))
                .into_response(),
                None => not_found(),
            }
        }

        async fn create(
            State(store): State<Shared>,
            headers: HeaderMap,
            Path(dataset): Path<String>,
            Json(body): Json<Value>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            let data = body.get("data").cloned().unwrap_or_else(|| json!({}));
            let id = body
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| data.get("id").and_then(Value::as_str))
                .unwrap_or("record")
                .to_string();
            let mut store = store.lock().unwrap();
            if dataset == "sos-operational-tickets" {
                store.ticket_create_count += 1;
                if store.fail_ticket_create_at == Some(store.ticket_create_count) {
                    return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "injected_write_failure" }))).into_response();
                }
            }
            if store.records.contains_key(&(dataset.clone(), id.clone())) {
                return (StatusCode::CONFLICT, Json(json!({ "error": "record_already_exists" }))).into_response();
            }
            let mut data = data;
            if let Some(object) = data.as_object_mut() {
                object.insert("id".into(), json!(id));
            }
            store.records.insert(
                (dataset.clone(), id.clone()),
                (data.clone(), 1),
            );
            (StatusCode::CREATED, Json(json!({
                "id": id,
                "version": 1,
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z",
                "data": data
            })))
                .into_response()
        }

        async fn patch(
            State(store): State<Shared>,
            headers: HeaderMap,
            Path((dataset, id)): Path<(String, String)>,
            Json(body): Json<Value>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            let expected = headers
                .get("if-match")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim_matches('"').parse::<i64>().ok());
            let mut store = store.lock().unwrap();
            let Some((current, version)) = store.records.get_mut(&(dataset.clone(), id.clone())) else {
                return not_found();
            };
            if expected.is_some() && expected != Some(*version) {
                return (StatusCode::CONFLICT, Json(json!({ "error": "version_conflict" }))).into_response();
            }
            if let (Some(object), Some(patch)) = (current.as_object_mut(), body.get("data").and_then(Value::as_object)) {
                for (key, value) in patch {
                    object.insert(key.clone(), value.clone());
                }
            }
            *version += 1;
            Json(json!({
                "id": id,
                "version": version,
                "createdAt": current.get("created_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                "updatedAt": current.get("updated_at").cloned().unwrap_or_else(|| json!("2026-12-03T00:00:00.000Z")),
                "data": current
            }))
            .into_response()
        }

        async fn notification_send(
            State(_store): State<Shared>,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            if body.get("idempotencyKey").and_then(Value::as_str).is_none() {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "idempotency_required" }))).into_response();
            }
            (StatusCode::ACCEPTED, Json(json!({
                "notifications": [{ "id": "notification-platform-1", "status": "queued" }]
            })))
                .into_response()
        }

        async fn audit_append(
            State(store): State<Shared>,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> Response {
            if let Err(response) = machine_only(&headers) {
                return response;
            }
            if body.get("eventId").and_then(Value::as_str).is_none() {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "eventId_required" }))).into_response();
            }
            let mut store = store.lock().unwrap();
            if store.fail_audit {
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "audit_unavailable" }))).into_response();
            }
            store.audit_events.push(body);
            (StatusCode::CREATED, Json(json!({ "id": "audit-event", "idempotent": false }))).into_response()
        }

        pub async fn start() -> (String, tokio::task::JoinHandle<()>) {
            let (uri, handle, _) = start_with_fault(None).await;
            (uri, handle)
        }

        pub(super) async fn start_with_fault(
            fail_ticket_create_at: Option<usize>,
        ) -> (String, tokio::task::JoinHandle<()>, Shared) {
            let store: Shared = Arc::new(Mutex::new(Store::default()));
            store.lock().unwrap().fail_ticket_create_at = fail_ticket_create_at;
            {
                let mut store = store.lock().unwrap();
                store.records.insert(
                    ("sos-emergency-events".into(), "event-1".into()),
                    (
                        json!({
                            "id": "event-1",
                            "title": "Flood",
                            "event_code": "EV-1",
                            "status": "active"
                        }),
                        1,
                    ),
                );
                store.records.insert(
                    ("sos-operational-tickets".into(), "ticket-1".into()),
                    (
                        json!({
                            "id": "ticket-1",
                            "organization_id": "org-a",
                            "emergency_event_id": "event-1",
                            "title": "Rescue stranded family",
                            "status": "in_progress",
                            "priority": "critical",
                            "owner": {
                                "kind": "person",
                                "id": "team-a",
                                "members": []
                            },
                            "relationships": []
                        }),
                        1,
                    ),
                );
                store.records.insert(
                    ("sos-operational-tickets".into(), "ticket-notify".into()),
                    (
                        json!({
                            "id": "ticket-notify",
                            "organization_id": "org-a",
                            "emergency_event_id": "event-1",
                            "ticket_number": "TKT-NOTIFY",
                            "title": "Notify responder",
                            "status": "assigned",
                            "priority": "high",
                            "owner": {
                                "kind": "person",
                                "id": "rescue@example.com",
                                "members": []
                            },
                            "notification_intents": [{
                                "id": "notification-ticket-notify-1-accept",
                                "action": "accept",
                                "state": "pending",
                                "recipient": "rescue@example.com",
                                "created_at": "2026-12-03T00:00:00Z"
                            }],
                            "relationships": []
                        }),
                        1,
                    ),
                );
                store.records.insert(
                    ("sos-eop-plans".into(), "eop-1".into()),
                    (
                        json!({
                            "id": "eop-1",
                            "organization_id": "org-a",
                            "emergency_event_id": "event-1",
                            "status": "approved",
                            "priority": "high",
                            "actions": [
                                { "action_id": "a1", "title": "Action one", "phase": "respond", "owner_role": "operations", "priority": "high", "required_capability": "personnel" },
                                { "action_id": "a2", "title": "Action two", "phase": "respond", "owner_role": "medical", "priority": "high", "required_capability": "medical" },
                                { "action_id": "a3", "title": "Action three", "phase": "recover", "owner_role": "logistics", "priority": "medium", "required_capability": "logistics" }
                            ]
                        }),
                        1,
                    ),
                );
                for id in ["a", "b", "c"] {
                    store.records.insert(
                        ("sos-operational-tickets".into(), id.into()),
                        (
                            json!({
                                "id": id,
                                "organization_id": "org-a",
                                "emergency_event_id": "event-1",
                                "title": format!("Ticket {id}"),
                                "status": "assigned",
                                "owner": {
                                    "kind": "person",
                                    "id": "dispatch-1",
                                    "members": []
                                },
                                "relationships": []
                            }),
                            1,
                        ),
                    );
                }
            }
            let app = Router::new()
                .route("/v1/capabilities/datasets/{id}", axum::routing::get(dataset))
                .route(
                    "/v1/capabilities/datasets/{id}/records",
                    axum::routing::get(list).post(create),
                )
                .route(
                    "/v1/capabilities/datasets/{id}/records/{record}",
                    axum::routing::get(get).patch(patch),
                )
                .route(
                    "/v1/capabilities/notifications/send",
                    axum::routing::post(notification_send),
                )
                .route(
                    "/v1/capabilities/audit/events",
                    axum::routing::post(audit_append),
                )
                .with_state(store.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let handle = tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            (format!("http://{address}"), handle, store)
        }
    }

    #[tokio::test]
    async fn the_stateful_tier2_double_proves_the_machine_credential_data_path() {
        let (uri, handle) = stateful_tier2::start().await;
        let config = Config::for_test(&uri);
        let state = AppState::new(
            config,
            Client::new(&uri, Credentials::none()).unwrap(),
        );
        let token = token("responder", "rescue-1");
        // The double enforces the real Tier-2 product policy: a user bearer
        // is rejected for product data, while the configured machine key is
        // accepted. SOS must use the latter.
        let bearer_probe = reqwest::Client::new()
            .get(format!(
                "{uri}/v1/capabilities/datasets/sos-operational-tickets"
            ))
            .header("authorization", format!("Bearer {token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(bearer_probe.status(), StatusCode::FORBIDDEN);
        let machine_probe = reqwest::Client::new()
            .get(format!(
                "{uri}/v1/capabilities/datasets/sos-operational-tickets"
            ))
            .header("x-api-key", "test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(machine_probe.status(), StatusCode::OK);
        let app = app(state);
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets",
            Some(&token),
            Some(json!({
                "emergency_event_id": "event-1",
                "title": "Stateful ticket",
                "client_request_id": "stateful-1"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let ticket_id = body["id"].as_str().expect("ticket id");
        let (status, _, fetched) = call(
            app,
            axum::http::Method::GET,
            &format!("/v1/emergency/tickets/{ticket_id}"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{fetched}");
        assert_eq!(fetched["organization_id"], "org-a");
        handle.abort();
    }

    #[tokio::test]
    async fn forced_event_resolution_stores_reason_and_evidence_without_closing_tickets() {
        let (uri, handle) = stateful_tier2::start().await;
        let app = app(state(&uri));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/event-1/resolve",
            Some(&token),
            Some(json!({
                "force": true,
                "reason": "Life-safety handover; unresolved ticket assigned to the next operational period.",
                "evidence": [{ "type": "handover", "id": "handover-1" }],
                "resolution_note": "Forced for handover"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["resolution_override"]["reason"],
            "Life-safety handover; unresolved ticket assigned to the next operational period."
        );
        assert_eq!(
            body["resolution_override"]["evidence"][0]["id"],
            "handover-1"
        );
        assert!(
            body["resolution_override"]["unresolved"]["tickets"]
                .as_array()
                .unwrap()
                .iter()
                .any(|ticket| ticket["id"] == "ticket-1"),
            "{body}"
        );
        let (status, _, ticket) = call(
            app.clone(),
            axum::http::Method::GET,
            "/v1/emergency/tickets/ticket-1",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ticket}");
        assert_eq!(ticket["status"], "in_progress");
        handle.abort();
    }

    #[tokio::test]
    async fn concurrent_opposite_dependencies_cannot_both_commit_a_cycle() {
        let (uri, handle) = stateful_tier2::start().await;
        let app = app(state(&uri));
        let token = token("operator", "dispatch-1");
        let left = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/a/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "b",
                "kind": "depends_on",
                "expected_version": 1
            })),
        );
        let right = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/b/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "a",
                "kind": "depends_on",
                "expected_version": 1
            })),
        );
        let ((left_status, _, left_body), (right_status, _, right_body)) =
            tokio::join!(left, right);
        assert!(
            (left_status == StatusCode::OK && right_status == StatusCode::CONFLICT)
                || (right_status == StatusCode::OK && left_status == StatusCode::CONFLICT),
            "left={left_status} {left_body}; right={right_status} {right_body}"
        );
        let (_, _, a) = call(
            app.clone(),
            axum::http::Method::GET,
            "/v1/emergency/tickets/a",
            Some(&token),
            None,
        )
        .await;
        let (_, _, b) = call(
            app.clone(),
            axum::http::Method::GET,
            "/v1/emergency/tickets/b",
            Some(&token),
            None,
        )
        .await;
        let edge_count = |ticket: &Value| {
            ticket["relationships"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter(|relation| {
                            relation.get("kind").and_then(Value::as_str)
                                == Some("depends_on")
                        })
                        .count()
                })
                .unwrap_or(0)
        };
        assert!(
            edge_count(&a) + edge_count(&b) <= 1,
            "a={a}; b={b}"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn a_three_node_cycle_is_rejected_by_the_authoritative_graph() {
        let (uri, handle) = stateful_tier2::start().await;
        let app = app(state(&uri));
        let token = token("operator", "dispatch-1");
        let add = |from: &str, to: &str, version: i64| {
            let app = app.clone();
            let token = token.clone();
            let path = format!("/v1/emergency/tickets/{from}/dependencies");
            let body = json!({
                "target_id": to,
                "kind": "depends_on",
                "expected_version": version
            });
            async move {
                call(
                    app,
                    axum::http::Method::POST,
                    &path,
                    Some(&token),
                    Some(body),
                )
                .await
            }
        };
        let (status, _, body) = add("a", "b", 1).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, body) = add("b", "c", 1).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, body) = add("c", "a", 1).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_dependency_cycle");
        handle.abort();
    }

    fn delegation_token(
        config: &Config,
        resource: &str,
        action: &str,
        role: &str,
        username: &str,
        expires_in: i64,
    ) -> String {
        let now = chrono::Utc::now().timestamp();
        let claims = crate::auth::DelegationClaims {
            iss: crate::auth::DELEGATION_ISSUER.into(),
            aud: crate::auth::DELEGATION_AUDIENCE.into(),
            sub: username.into(),
            username: username.into(),
            email: format!("{username}@example.test"),
            org: "org-a".into(),
            role: role.into(),
            resource: resource.into(),
            action: action.into(),
            iat: now,
            exp: now + expires_in,
            jti: uuid::Uuid::new_v4().to_string(),
            plugin_id: Some("sos-responder-board".into()),
            widget_id: Some("accept-form".into()),
        };
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(
                config.delegation_secret.as_deref().unwrap().as_bytes(),
            ),
        )
        .unwrap()
    }

    fn delegated_state(uri: &str, secret: Option<&str>) -> AppState {
        let mut config = Config::for_test(uri);
        config.delegation_secret = secret.map(str::to_string);
        AppState::new(
            config,
            Client::new(uri, Credentials::none()).unwrap(),
        )
    }

    #[tokio::test]
    async fn a_signed_dx_delegation_can_execute_a_ticket_domain_action() {
        let (uri, handle) = stateful_tier2::start().await;
        let state = delegated_state(&uri, Some("test-delegation-secret-at-least-32-bytes"));
        let token = delegation_token(
            &state.config,
            "tickets",
            "accept",
            "responder",
            "dispatch-1",
            60,
        );
        let app = app(state);
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/domain/actions",
            Some(&token),
            Some(json!({
                "resource": "tickets",
                "action": "accept",
                "target_id": "a",
                "expected_version": 1,
                "input": { "note": "taking this" }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "accepted");
        assert_eq!(body["owner"]["id"], "dispatch-1");
        handle.abort();
    }

    #[tokio::test]
    async fn a_delegation_token_cannot_be_reused_for_a_different_action() {
        let (uri, handle) = stateful_tier2::start().await;
        let state = delegated_state(&uri, Some("test-delegation-secret-at-least-32-bytes"));
        let token = delegation_token(
            &state.config,
            "tickets",
            "close",
            "operator",
            "dispatch-1",
            60,
        );
        let app = app(state);
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/domain/actions",
            Some(&token),
            Some(json!({
                "resource": "tickets",
                "action": "accept",
                "target_id": "a",
                "expected_version": 1,
                "input": {}
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "delegation_scope_mismatch");
        handle.abort();
    }

    #[tokio::test]
    async fn an_expired_delegation_token_is_rejected() {
        let (uri, handle) = stateful_tier2::start().await;
        let state = delegated_state(&uri, Some("test-delegation-secret-at-least-32-bytes"));
        let token = delegation_token(
            &state.config,
            "tickets",
            "accept",
            "responder",
            "dispatch-1",
            -60,
        );
        let app = app(state);
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/domain/actions",
            Some(&token),
            Some(json!({
                "resource": "tickets",
                "action": "accept",
                "target_id": "a",
                "expected_version": 1,
                "input": {}
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["error"], "delegation_invalid");
        handle.abort();
    }

    #[tokio::test]
    async fn a_delegated_read_only_role_cannot_mutate() {
        let (uri, handle) = stateful_tier2::start().await;
        let state = delegated_state(&uri, Some("test-delegation-secret-at-least-32-bytes"));
        let token = delegation_token(
            &state.config,
            "tickets",
            "accept",
            "volunteer",
            "dispatch-1",
            60,
        );
        let app = app(state);
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/domain/actions",
            Some(&token),
            Some(json!({
                "resource": "tickets",
                "action": "accept",
                "target_id": "a",
                "expected_version": 1,
                "input": {}
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "ticket_write_required");
        handle.abort();
    }

    #[tokio::test]
    async fn the_decentralized_ticket_network_preserves_ownership_and_dependencies() {
        let (uri, handle) = stateful_tier2::start().await;
        let app = app(state(&uri));
        let operator = token("operator", "dispatch-1");
        let responder = token("responder", "rescue-1");
        let team_b = token("responder", "team-b");

        let (status, _, parent) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets",
            Some(&operator),
            Some(json!({
                "emergency_event_id": "event-1",
                "title": "Medical assistance",
                "client_request_id": "med-1"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{parent}");
        let parent_id = parent["id"].as_str().unwrap().to_string();
        let mut parent_version = parent["record_version"].as_i64().unwrap();

        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/children"),
            Some(&operator),
            Some(json!({
                "expected_version": parent_version,
                "relation": "delegate",
                "children": [{
                    "title": "Transport to hospital",
                    "owner": { "kind": "unit", "id": "logistics", "members": ["logistics-1"] },
                    "client_request_id": "transport-1"
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let child = body["created"][0].clone();
        let child_id = child["id"].as_str().unwrap().to_string();
        let mut child_version = child["record_version"].as_i64().unwrap();

        let (status, _, current) = call(
            app.clone(),
            axum::http::Method::GET,
            &format!("/v1/emergency/tickets/{parent_id}"),
            Some(&operator),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{current}");
        parent_version = current["record_version"].as_i64().unwrap();

        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/assign"),
            Some(&operator),
            Some(json!({
                "expected_version": parent_version,
                "owner": { "kind": "person", "id": "dispatch-1", "members": [] }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();

        // Transfer request and acceptance move ownership exactly once.
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/transfer"),
            Some(&operator),
            Some(json!({
                "expected_version": parent_version,
                "to_owner": { "kind": "person", "id": "rescue-1", "members": [] },
                "reason": "medical handoff"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/transfer/accept"),
            Some(&responder),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["owner"]["id"], "rescue-1");
        parent_version = body["record_version"].as_i64().unwrap();

        // A declined transfer leaves the current owner accountable.
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/transfer"),
            Some(&responder),
            Some(json!({
                "expected_version": parent_version,
                "to_owner": { "kind": "person", "id": "team-b", "members": [] },
                "reason": "specialty handoff"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/transfer/decline"),
            Some(&team_b),
            Some(json!({
                "expected_version": parent_version,
                "reason": "not available"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["owner"]["id"], "rescue-1");
        parent_version = body["record_version"].as_i64().unwrap();

        // The child may depend on the parent, while the reverse edge is a cycle.
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{child_id}/dependencies"),
            Some(&operator),
            Some(json!({
                "expected_version": child_version,
                "target_id": parent_id,
                "kind": "depends_on"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        child_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/dependencies"),
            Some(&operator),
            Some(json!({
                "expected_version": parent_version,
                "target_id": child_id,
                "kind": "depends_on"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_dependency_cycle");

        // Move the parent to verified, but a mandatory open child blocks close.
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/accept"),
            Some(&responder),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/start"),
            Some(&responder),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/resolve"),
            Some(&responder),
            Some(json!({
                "expected_version": parent_version,
                "resolution": "patient handed over",
                "evidence": [{ "type": "handover", "id": "handover-1" }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/verify"),
            Some(&operator),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        parent_version = body["record_version"].as_i64().unwrap();
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/close"),
            Some(&operator),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_children_unresolved");

        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{child_id}/actions/cancel"),
            Some(&operator),
            Some(json!({
                "expected_version": child_version,
                "reason": "transport no longer required"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        child_version = body["record_version"].as_i64().unwrap();
        assert_eq!(child_version >= 2, true);

        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            &format!("/v1/emergency/tickets/{parent_id}/actions/close"),
            Some(&operator),
            Some(json!({ "expected_version": parent_version })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "closed");
        handle.abort();
    }

    #[tokio::test]
    async fn a_ticket_action_stores_a_submitted_business_audit_obligation() {
        let (uri, handle, store) = stateful_tier2::start_with_fault(None).await;
        let mut config = Config::for_test(&uri);
        config.audit_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&uri, Credentials::none()).unwrap(),
        ));
        let token = token("responder", "dispatch-1");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/a/actions/accept",
            Some(&token),
            Some(json!({ "expected_version": 1, "reason": "taking ownership" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, ticket) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/a",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ticket}");
        assert_eq!(ticket["audit_obligations"][0]["state"], "submitted");
        let events = store.lock().unwrap().audit_events.clone();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["eventId"], "audit-a-1-accept");
        assert_eq!(events[0]["entityId"], "a");
        assert_eq!(events[0]["before"]["status"], "assigned");
        assert_eq!(events[0]["after"]["status"], "accepted");
        handle.abort();
    }

    #[tokio::test]
    async fn notification_and_audit_statuses_can_both_commit_after_one_action() {
        let (uri, handle, store) = stateful_tier2::start_with_fault(None).await;
        let mut config = Config::for_test(&uri);
        config.notifications_enabled = true;
        config.audit_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&uri, Credentials::none()).unwrap(),
        ));
        let token = token("responder", "rescue@example.com");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-notify/actions/accept",
            Some(&token),
            Some(json!({ "expected_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, ticket) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/ticket-notify",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ticket}");
        let notification = ticket["notification_intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|intent| intent["id"] == "notification-ticket-notify-1-accept")
            .unwrap();
        assert_eq!(notification["state"], "submitted");
        assert_eq!(ticket["audit_obligations"][0]["state"], "submitted");
        assert_eq!(store.lock().unwrap().audit_events.len(), 1);
        handle.abort();
    }

    #[tokio::test]
    async fn a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action() {
        let (uri, handle, store) = stateful_tier2::start_with_fault(None).await;
        store.lock().unwrap().fail_audit = true;
        let mut config = Config::for_test(&uri);
        config.audit_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&uri, Credentials::none()).unwrap(),
        ));
        let token = token("responder", "dispatch-1");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/a/actions/accept",
            Some(&token),
            Some(json!({ "expected_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, ticket) = call(
            app.clone(),
            axum::http::Method::GET,
            "/v1/emergency/tickets/a",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ticket}");
        assert_eq!(ticket["audit_obligations"][0]["state"], "failed");
        store.lock().unwrap().fail_audit = false;
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/a/audit/audit-a-1-accept/retry",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["audit_obligations"][0]["state"], "submitted");
        assert_eq!(store.lock().unwrap().audit_events.len(), 1);
        handle.abort();
    }

    #[tokio::test]
    async fn pending_notification_intents_are_discoverable_and_retryable() {
        let (uri, handle) = stateful_tier2::start().await;
        let mut config = Config::for_test(&uri);
        config.notifications_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&uri, Credentials::none()).unwrap(),
        ));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::GET,
            "/v1/emergency/tickets/notifications/pending",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(
            body["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["ticket_id"] == "ticket-notify"),
            "{body}"
        );
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-notify/notifications/notification-ticket-notify-1-accept/retry",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["notification_intents"][0]["state"], "submitted");
        assert_eq!(
            body["notification_intents"][0]["notification_id"],
            "notification-platform-1"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn reconciler_claims_and_delivers_a_pending_notification_once() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        let pending = json!({
            "id": "ticket-1",
            "organization_id": "org-a",
            "emergency_event_id": "event-1",
            "ticket_number": "TKT-1",
            "title": "Deliver water",
            "status": "assigned",
            "priority": "high",
            "owner": { "kind": "person", "id": "rescue@example.com", "members": [] },
            "notification_intents": [
                { "id": "intent-1", "action": "accept", "state": "pending", "recipient": "rescue@example.com" }
            ]
        });
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [record("ticket-1", 2, pending)],
                "total": 1, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(wiremock::matchers::path_regex(r"^/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record("ticket-1", 3, json!({
                "id":"ticket-1","organization_id":"org-a","emergency_event_id":"event-1",
                "ticket_number":"TKT-1","title":"Deliver water","status":"assigned","priority":"high",
                "owner":{"kind":"person","id":"rescue@example.com","members":[]},
                "notification_intents":[{"id":"intent-1","action":"accept","state":"applying","auto_attempts":1}]
            }))))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/notifications/send"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"notifications":[{"id":"notification-1"}]})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record("ticket-1", 3, json!({
                "id":"ticket-1","organization_id":"org-a","emergency_event_id":"event-1",
                "ticket_number":"TKT-1","title":"Deliver water","status":"assigned","priority":"high",
                "owner":{"kind":"person","id":"rescue@example.com","members":[]},
                "notification_intents":[{"id":"intent-1","action":"accept","state":"submitted","notification_id":"notification-1","auto_attempts":1}]
            }))))
            .mount(&server)
            .await;
        let mut config = Config::for_test(&server.uri());
        config.notifications_enabled = true;
        let state = AppState::new(config, Client::new(&server.uri(), Credentials::none()).unwrap());
        let report = reconcile_once(&state).await.unwrap();
        assert_eq!(report.claims, 1);
        assert_eq!(report.notifications_submitted, 1);
        assert_eq!(report.conflicts, 0);
    }

    #[tokio::test]
    async fn ticket_assignment_can_queue_a_notification_without_treating_it_as_acceptance() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-notify",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-notify",
                2,
                json!({
                    "id": "ticket-notify",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "ticket_number": "TKT-NOTIFY",
                    "title": "Notify responder",
                    "status": "assigned",
                    "priority": "high",
                    "owner": {
                        "kind": "person",
                        "id": "rescue@example.com",
                        "members": []
                    }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-notify",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-notify",
                3,
                json!({
                    "id": "ticket-notify",
                    "organization_id": "org-a",
                    "status": "assigned",
                    "notification_intents": []
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/notifications/send"))
            .respond_with(ResponseTemplate::new(202).set_body_json(json!({
                "notifications": [{ "id": "notification-1", "status": "queued" }]
            })))
            .expect(1)
            .mount(&server)
            .await;
        let mut config = Config::for_test(&server.uri());
        config.notifications_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let token = token("responder", "rescue@example.com");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-notify/actions/accept",
            Some(&token),
            Some(json!({ "expected_version": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[tokio::test]
    async fn a_notification_failure_is_stored_as_a_failed_intent_without_failing_the_ticket_action() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-notify-fail",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-notify-fail",
                2,
                json!({
                    "id": "ticket-notify-fail",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "ticket_number": "TKT-NOTIFY-FAIL",
                    "title": "Notify failure",
                    "status": "assigned",
                    "priority": "high",
                    "owner": {
                        "kind": "person",
                        "id": "rescue@example.com",
                        "members": []
                    }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-notify-fail",
            ))
            .and(wiremock::matchers::body_string_contains("\"state\":\"pending\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-notify-fail",
                3,
                json!({
                    "id": "ticket-notify-fail",
                    "organization_id": "org-a",
                    "status": "assigned",
                    "notification_intents": [{ "id": "notification-ticket-notify-fail-2-accept", "state": "pending" }]
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-notify-fail",
            ))
            .and(wiremock::matchers::body_string_contains("\"state\":\"failed\""))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-notify-fail",
                4,
                json!({
                    "id": "ticket-notify-fail",
                    "organization_id": "org-a",
                    "status": "assigned",
                    "notification_intents": [{ "id": "notification-ticket-notify-fail-2-accept", "state": "failed" }]
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/notifications/send"))
            .respond_with(ResponseTemplate::new(500).set_body_json(json!({
                "error": "provider_unavailable"
            })))
            .expect(1)
            .mount(&server)
            .await;
        let mut config = Config::for_test(&server.uri());
        config.notifications_enabled = true;
        let app = app(AppState::new(
            config,
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let token = token("responder", "rescue@example.com");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-notify-fail/actions/accept",
            Some(&token),
            Some(json!({ "expected_version": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        server.verify().await;
    }

    #[tokio::test]
    async fn volunteers_cannot_read_the_internal_ticket_network() {
        let app = app(state("http://127.0.0.1:1"));
        let token = token("volunteer", "volunteer-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"], "ticket_read_forbidden");
    }

    #[tokio::test]
    async fn mutations_require_an_explicit_record_version() {
        let app = app(state("http://127.0.0.1:1"));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-1/actions/accept",
            Some(&token),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::PRECONDITION_REQUIRED);
        assert_eq!(body["error"], "ticket_version_required");
    }

    #[tokio::test]
    async fn responder_cannot_verify_a_ticket() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-1",
                2,
                json!({
                    "id": "ticket-1",
                    "emergency_event_id": "event-1",
                    "title": "Medical",
                    "status": "resolved",
                    "owner": { "kind": "person", "id": "rescue-1", "members": [] },
                    "resolved_by": "rescue-1"
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-1/actions/verify",
            Some(&token),
            Some(json!({ "expected_version": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"], "ticket_dispatch_required");
    }

    #[tokio::test]
    async fn stale_transfer_acceptance_cannot_steal_ownership() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-1",
                2,
                pending_ticket(),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "responder");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-1/transfer/accept",
            Some(&token),
            Some(json!({ "expected_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "record_version_conflict");
    }

    #[tokio::test]
    async fn accepting_a_pending_transfer_changes_owner_once() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-1",
                2,
                pending_ticket(),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/ticket-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "ticket-1",
                3,
                json!({
                    "id": "ticket-1",
                    "status": "accepted",
                    "owner": { "kind": "person", "id": "responder", "label": "responder", "members": [] },
                    "previous_owner": { "kind": "person", "id": "team-a", "members": [] },
                    "pending_transfer": null
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "responder");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/ticket-1/transfer/accept",
            Some(&token),
            Some(json!({ "expected_version": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["owner"]["id"], "responder");
        assert_eq!(body["previous_owner"]["id"], "team-a");
        assert_eq!(body["pending_transfer"], Value::Null);
    }

    #[tokio::test]
    async fn closing_a_parent_with_open_mandatory_children_is_rejected() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "parent-1",
                3,
                json!({
                    "id": "parent-1",
                    "emergency_event_id": "event-1",
                    "title": "Parent",
                    "status": "verified",
                    "owner": { "kind": "person", "id": "dispatch-1", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [
                    record("parent-1", 3, json!({
                        "id": "parent-1", "status": "verified", "mandatory": true,
                        "owner": { "kind": "person", "id": "dispatch-1", "members": [] }
                    })),
                    record("child-1", 1, json!({
                        "id": "child-1", "parent_id": "parent-1", "status": "in_progress",
                        "mandatory": true, "owner": { "kind": "person", "id": "team-a", "members": [] }
                    }))
                ],
                "total": 2, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/parent-1/actions/close",
            Some(&token),
            Some(json!({ "expected_version": 3 })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_children_unresolved");
    }

    #[tokio::test]
    async fn closing_a_parent_with_a_pending_child_batch_is_refused() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "parent-1",
                4,
                json!({
                    "id": "parent-1",
                    "emergency_event_id": "event-1",
                    "title": "Parent",
                    "status": "verified",
                    "child_creation_pending": true,
                    "owner": { "kind": "person", "id": "dispatch-1", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/parent-1/actions/close",
            Some(&token),
            Some(json!({ "expected_version": 4 })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_child_creation_incomplete");
    }

    #[tokio::test]
    async fn dependency_cycles_are_rejected_before_any_write() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "graph-event-1",
                2,
                json!({
                    "id": "graph-event-1",
                    "event_id": "event-1",
                    "edges": { "target-1": ["source-1"] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "source-1",
                1,
                json!({
                    "id": "source-1", "emergency_event_id": "event-1", "status": "in_progress",
                    "owner": { "kind": "person", "id": "team-a", "members": [] },
                    "relationships": []
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/target-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "target-1",
                1,
                json!({
                    "id": "target-1", "emergency_event_id": "event-1", "status": "in_progress",
                    "owner": { "kind": "person", "id": "team-b", "members": [] },
                    "relationships": [
                        { "kind": "depends_on", "target_id": "source-1" }
                    ]
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({ "target_id": "target-1", "kind": "depends_on", "expected_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_dependency_cycle");
    }

    #[tokio::test]
    async fn a_stale_graph_version_rejects_the_dependency_instead_of_committing_it() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "graph-event-1",
                2,
                json!({ "id": "graph-event-1", "event_id": "event-1", "edges": {} }),
            )))
            .mount(&server)
            .await;
        for (id, event) in [
            ("source-1", true),
            ("target-1", true),
        ] {
            let mut data = json!({
                "id": id,
                "status": "assigned",
                "owner": { "kind": "person", "id": "team-a", "members": [] },
                "relationships": []
            });
            if event {
                data["emergency_event_id"] = json!("event-1");
            }
            Mock::given(method("GET"))
                .and(path(format!(
                    "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(record(id, 1, data)))
                .mount(&server)
                .await;
        }
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(409).set_body_json(json!({
                "error": "version_conflict"
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "target-1",
                "kind": "depends_on",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_graph_conflict");
    }

    #[tokio::test]
    async fn dependencies_cannot_cross_emergency_events() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        for (id, event) in [("source-1", "event-1"), ("target-1", "event-2")] {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(record(
                    id,
                    1,
                    json!({
                        "id": id,
                        "emergency_event_id": event,
                        "status": "assigned",
                        "owner": { "kind": "person", "id": "dispatch-1", "members": [] },
                        "relationships": []
                    }),
                )))
                .mount(&server)
                .await;
        }
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "target-1",
                "kind": "depends_on",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_dependency_cross_event");
        assert_eq!(body["details"]["source_event_id"], "event-1");
        assert_eq!(body["details"]["target_event_id"], "event-2");
    }

    #[tokio::test]
    async fn graph_creation_fails_closed_when_the_seed_scan_is_truncated() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        for id in ["source-1", "target-1"] {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(record(
                    id,
                    1,
                    json!({
                        "id": id,
                        "emergency_event_id": "event-1",
                        "status": "assigned",
                        "owner": { "kind": "person", "id": "dispatch-1", "members": [] },
                        "relationships": []
                    }),
                )))
                .mount(&server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [record("source-1", 1, json!({ "id": "source-1" }))],
                "total": 2,
                "limit": 1,
                "offset": 0,
                "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let mut config = Config::for_test(&server.uri());
        config.max_scan_records = 1;
        let app = app(AppState::new(
            config,
            Client::new(&server.uri(), Credentials::none()).unwrap(),
        ));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "target-1",
                "kind": "depends_on",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "ticket_graph_seed_truncated");
    }

    #[tokio::test]
    async fn graph_creation_fails_closed_when_the_seed_scan_fails() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        for id in ["source-1", "target-1"] {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(record(
                    id,
                    1,
                    json!({
                        "id": id,
                        "emergency_event_id": "event-1",
                        "status": "assigned",
                        "owner": { "kind": "person", "id": "dispatch-1", "members": [] },
                        "relationships": []
                    }),
                )))
                .mount(&server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(500).set_body_json(json!({
                "error": "upstream_failure"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "target-1",
                "kind": "depends_on",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert_eq!(body["error"], "ticket_graph_seed_failed");
    }

    #[tokio::test]
    async fn a_failed_ticket_write_after_a_graph_write_reports_compensation_failure() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-ticket-graphs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-ticket-graphs",
                "slug": "sos-ticket-graphs",
                "name": "SynapseCitySOS ticket dependency graphs",
                "entityType": "TicketDependencyGraph",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Bounded per-event dependency graph used for serialized cycle validation",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "graph-event-1",
                2,
                json!({ "id": "graph-event-1", "event_id": "event-1", "edges": {} }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-ticket-graphs/records/graph-event-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "graph-event-1",
                3,
                json!({
                    "id": "graph-event-1",
                    "event_id": "event-1",
                    "edges": { "source-1": ["target-1"] }
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        for id in ["source-1", "target-1"] {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(record(
                    id,
                    1,
                    json!({
                        "id": id,
                        "emergency_event_id": "event-1",
                        "status": "assigned",
                        "owner": { "kind": "person", "id": "dispatch-1", "members": [] },
                        "relationships": []
                    }),
                )))
                .mount(&server)
                .await;
        }
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/source-1",
            ))
            .respond_with(ResponseTemplate::new(500).set_body_json(json!({
                "error": "upstream_failure"
            })))
            .expect(1)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/source-1/dependencies",
            Some(&token),
            Some(json!({
                "target_id": "target-1",
                "kind": "depends_on",
                "expected_version": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert_eq!(body["error"], "ticket_graph_compensation_failed");
    }

    #[tokio::test]
    async fn approved_eop_actions_seed_tickets_idempotently() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-eop-plans"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-eop-plans",
                "slug": "sos-eop-plans",
                "name": "SynapseCitySOS EOP plans",
                "entityType": "EmergencyOperationsPlan",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Emergency operations plans",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-11-01T00:00:00.000Z",
                "updatedAt": "2026-11-01T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-eop-plans/records/eop-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "eop-1",
                4,
                json!({
                    "id": "eop-1",
                    "emergency_event_id": "event-1",
                    "status": "approved",
                    "priority": "high",
                    "actions": [
                        { "action_id": "evacuate", "title": "Evacuate ward 1", "phase": "respond", "owner_role": "operations" },
                        { "action_id": "inspect", "title": "Inspect levee", "phase": "recover", "owner_role": "recovery_lead" }
                    ]
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-strategy-activations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-strategy-activations",
                "slug": "sos-strategy-activations",
                "name": "SynapseCitySOS strategy activations",
                "entityType": "StrategyActivation",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Durable activation state for an exact approved EOP version",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-12-03T00:00:00.000Z",
                "updatedAt": "2026-12-03T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/capabilities/datasets/sos-strategy-activations/records"))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "activation-eop-1-v4",
                1,
                json!({
                    "id": "activation-eop-1-v4",
                    "organization_id": "org-a",
                    "eop_plan_id": "eop-1",
                    "plan_version": 4,
                    "event_id": "event-1",
                    "state": "PENDING",
                    "ticket_ids": []
                }),
            )))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/v1/capabilities/datasets/sos-strategy-activations/records/activation-eop-1-v4"))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "activation-eop-1-v4",
                2,
                json!({
                    "id": "activation-eop-1-v4",
                    "organization_id": "org-a",
                    "eop_plan_id": "eop-1",
                    "plan_version": 4,
                    "event_id": "event-1",
                    "state": "COMPLETED",
                    "ticket_ids": ["ticket-eop"]
                }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "ticket-eop",
                1,
                json!({ "id": "ticket-eop", "status": "received" }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("manager", "manager-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/from-eop",
            Some(&token),
            Some(json!({ "eop_plan_id": "eop-1" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["created"].as_array().unwrap().len(), 2);
        assert_eq!(body["existing"].as_array().unwrap().len(), 0);
        assert_eq!(body["idempotent"], false);
    }

    #[tokio::test]
    async fn a_partial_eop_activation_is_recoverable_without_duplicate_tickets() {
        let (uri, handle, store) = stateful_tier2::start_with_fault(Some(2)).await;
        let app = app(state(&uri));
        let token = token("manager", "manager-1");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/from-eop",
            Some(&token),
            Some(json!({ "eop_plan_id": "eop-1" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
        assert_eq!(body["details"]["state"], "RECONCILIATION_REQUIRED");
        stateful_tier2::clear_fault(&store);
        let (status, _, body) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets/from-eop",
            Some(&token),
            Some(json!({ "eop_plan_id": "eop-1" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["created"].as_array().unwrap().len(), 2);
        assert_eq!(body["existing"].as_array().unwrap().len(), 1);
        assert_eq!(body["idempotent"], false);
        assert_eq!(body["state"], "COMPLETED");
        assert_eq!(body["activation_id"], "activation-eop-1-v1");
        handle.abort();
    }

    #[tokio::test]
    async fn a_parent_can_delegate_and_split_work_without_losing_ownership() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "parent-1",
                2,
                json!({
                    "id": "parent-1",
                    "emergency_event_id": "event-1",
                    "title": "Medical response",
                    "status": "in_progress",
                    "phase": "respond",
                    "owner": { "kind": "person", "id": "team-a", "label": "team-a", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records/parent-1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                "parent-1",
                3,
                json!({
                    "id": "parent-1",
                    "organization_id": "org-a",
                    "emergency_event_id": "event-1",
                    "status": "in_progress",
                    "owner": { "kind": "person", "id": "team-a", "members": [] },
                    "child_creation_pending": false
                }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(record(
                "ticket-child",
                1,
                json!({ "id": "ticket-child", "status": "received", "parent_id": "parent-1" }),
            )))
            .expect(2)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "team-a");
        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/parent-1/children",
            Some(&token),
            Some(json!({
                "expected_version": 2,
                "relation": "split",
                "children": [
                    { "title": "Treat patient A", "kind": "medical" },
                    { "title": "Treat patient B", "kind": "medical" }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["parent_id"], "parent-1");
        assert_eq!(body["created"].as_array().unwrap().len(), 2);

        let (status, _, body) = call(
            app.clone(),
            axum::http::Method::POST,
            "/v1/emergency/tickets/parent-1/children",
            Some(&token),
            Some(json!({
                "expected_version": 1,
                "relation": "split",
                "children": [{ "title": "Stale child", "kind": "medical" }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "record_version_conflict");
    }

    #[tokio::test]
    async fn routing_suggestions_apply_hard_capability_filters_before_distance() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-resource-units"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "sos-resource-units",
                "slug": "sos-resource-units",
                "name": "SynapseCitySOS resource units",
                "entityType": "ResourceUnit",
                "license": "CC-BY-4.0",
                "public": false,
                "status": "created",
                "description": "Emergency response resources",
                "schemaVersion": "1.0.0",
                "createdAt": "2026-11-01T00:00:00.000Z",
                "updatedAt": "2026-11-01T00:00:00.000Z"
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-resource-units/records"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [
                    record("near-unqualified", 1, json!({
                        "id": "near-unqualified", "name": "Near general team",
                        "resource_type": "personnel", "status": "available",
                        "capabilities": ["general"],
                        "current_location": {"lat": 10.0, "lng": 106.0}
                    })),
                    record("far-medical", 1, json!({
                        "id": "far-medical", "name": "Medical team",
                        "resource_type": "medical", "status": "available",
                        "capabilities": ["medical"],
                        "current_location": {"lat": 10.5, "lng": 106.5}
                    }))
                ],
                "total": 2, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [], "total": 0, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/routing/suggest?kind=medical&lat=10.0&lng=106.0",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["candidates"][0]["id"], "far-medical");
        assert_eq!(body["candidates"][0]["eligible"], true);
        assert_eq!(body["candidates"][1]["eligible"], false);
    }

    #[tokio::test]
    async fn summary_counts_only_supplied_ticket_records() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [
                    record("t1", 1, json!({
                        "id": "t1", "emergency_event_id": "event-1", "status": "assigned",
                        "priority": "high", "owner": {"kind": "queue", "id": "event-command", "members": []}
                    })),
                    record("t2", 1, json!({
                        "id": "t2", "emergency_event_id": "event-1", "status": "blocked",
                        "priority": "critical", "owner": {"kind": "person", "id": "team-a", "members": []}
                    }))
                ],
                "total": 2, "limit": 500, "offset": 0, "nextCursor": null
            })))
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("operator", "dispatch-1");
        let (status, _, body) = call(
            app,
            axum::http::Method::GET,
            "/v1/emergency/tickets/summary?event_id=event-1",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["total"], 2);
        assert_eq!(body["blocked"], 1);
        assert_eq!(body["critical_active"], 1);
        assert_eq!(body["by_status"]["assigned"], 1);
    }

    #[tokio::test]
    async fn duplicate_create_with_the_same_client_request_id_is_a_replay() {
        let server = MockServer::start().await;
        mount_dataset(&server).await;
        mount_event_dataset(&server).await;
        let body = json!({
            "emergency_event_id": "event-1",
            "title": "Already here",
            "client_request_id": "req-9"
        });
        let fingerprint = ticket_create_fingerprint(body.as_object().unwrap());
        let id = deterministic_ticket_id("org-a", "event-1", "req-9");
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
            .and(path(format!(
                "/v1/capabilities/datasets/sos-operational-tickets/records/{id}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(
                &id,
                4,
                json!({
                    "id": id,
                    "organization_id": "org-a",
                    "client_request_id": "req-9",
                    "client_request_hash": fingerprint,
                    "emergency_event_id": "event-1",
                    "title": "Already here",
                    "status": "in_progress",
                    "owner": { "kind": "person", "id": "team-a", "members": [] }
                }),
            )))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-operational-tickets/records",
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
            .expect(0)
            .mount(&server)
            .await;
        let app = app(state(&server.uri()));
        let token = token("responder", "rescue-1");
        let (status, headers, response) = call(
            app,
            axum::http::Method::POST,
            "/v1/emergency/tickets",
            Some(&token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert_eq!(response["idempotent"], true);
        assert_eq!(response["ticket"]["id"], id);
        assert_eq!(headers.get("x-idempotent-replay").unwrap(), "true");
    }
}
