// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Operational ticket collaboration.
//!
//! A ticket is a unit of operational work, not an incident and not a chat
//! message. The module owns the state machine, accountable-ownership rules,
//! handoff semantics, dependency/forwarding guards and deterministic routing
//! eligibility. Persistence is deliberately absent: the HTTP adapter loads and
//! conditionally writes Tier-2 records and passes plain JSON in and out.
//!
//! The important invariant is that a committed ticket always has exactly one
//! [`Owner`]. A transfer request is a pending field, not a second owner, so a
//! declined or unanswered handoff can never leave work ownerless.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::domain::error::{bad_request, conflict, forbidden, DomainError};
use crate::domain::filters::{parse_timestamp, Data};

pub const MAX_HISTORY_ENTRIES: usize = 2_000;
pub const MAX_COMMENTS: usize = 500;
pub const MAX_RELATIONSHIPS: usize = 200;
pub const MAX_FORWARD_HOPS: usize = 4;
pub const MAX_FORWARD_LIMIT: usize = 10;
pub const MAX_ROUTING_HISTORY: usize = 100;

pub const TERMINAL_STATUSES: &[&str] = &["closed", "cancelled"];
pub const ACTIVE_STATUSES: &[&str] = &[
    "received",
    "triaged",
    "assigned",
    "acknowledged",
    "accepted",
    "in_progress",
    "blocked",
    "resolved",
    "verified",
    "reopened",
];

pub const PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
pub const PHASES: &[&str] = &["prepare", "respond", "recover"];
pub const KINDS: &[&str] = &[
    "medical",
    "rescue",
    "logistics",
    "readiness",
    "infrastructure",
    "evacuation",
    "shelter",
    "assessment",
    "recovery",
    "communication",
    "other",
];
pub const OWNER_KINDS: &[&str] = &["queue", "person", "unit"];
pub const RELATIONSHIP_KINDS: &[&str] = &[
    "parent_of",
    "child_of",
    "depends_on",
    "blocked_by",
    "assists",
    "related_to",
    "duplicate_of",
    "transferred_to",
    "caused_by",
];

/// One accountable owner. `members` is the explicit roster that may act for a
/// queue/unit until DX organization membership is exposed to SOS. An empty
/// roster on a `queue` is an open role queue; an empty roster on a `unit` is
/// dispatcher-only, never "everyone".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
}

impl Owner {
    pub fn queue(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            kind: "queue".into(),
            label: id.clone(),
            id,
            role: None,
            members: Vec::new(),
        }
    }

    pub fn person(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            kind: "person".into(),
            label: id.clone(),
            id,
            role: None,
            members: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if !OWNER_KINDS.contains(&self.kind.as_str()) {
            return Err(bad_request(
                "invalid_ticket_owner",
                format!("owner.kind must be one of {OWNER_KINDS:?}"),
                Some(json!({ "allowed": OWNER_KINDS })),
            ));
        }
        if self.id.trim().is_empty() || self.id.len() > 128 {
            return Err(bad_request(
                "invalid_ticket_owner",
                "owner.id is required and must be at most 128 characters",
                None,
            ));
        }
        if self.members.len() > 50 {
            return Err(bad_request(
                "invalid_ticket_owner",
                "owner.members must contain at most 50 entries",
                None,
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PendingTransfer {
    pub to: Owner,
    pub requested_by: String,
    pub requested_at: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub request_id: Option<String>,
}

/// The persisted ticket record. Unknown fields written by a future version are
/// ignored here and preserved by the HTTP adapter because it merges into the
/// stored object rather than replacing it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Ticket {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub ticket_number: String,
    #[serde(default)]
    pub organization_id: String,
    #[serde(default)]
    pub emergency_event_id: String,
    #[serde(default)]
    pub incident_id: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub urgency: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub owner: Owner,
    #[serde(default)]
    pub previous_owner: Option<Owner>,
    #[serde(default)]
    pub pending_transfer: Option<PendingTransfer>,
    #[serde(default = "default_true")]
    pub mandatory: bool,
    #[serde(default)]
    pub child_creation_pending: bool,
    #[serde(default)]
    pub child_creation_count: u64,
    #[serde(default)]
    pub required_capability: Option<String>,
    #[serde(default)]
    pub jurisdiction: Data,
    #[serde(default)]
    pub location: Option<Value>,
    #[serde(default)]
    pub source: Option<Value>,
    #[serde(default)]
    pub required_by: Option<String>,
    #[serde(default)]
    pub acknowledge_by: Option<String>,
    #[serde(default)]
    pub assigned_at: Option<String>,
    #[serde(default)]
    pub assigned_by: Option<String>,
    #[serde(default)]
    pub acknowledged_at: Option<String>,
    #[serde(default)]
    pub acknowledged_by: Option<String>,
    #[serde(default)]
    pub accepted_at: Option<String>,
    #[serde(default)]
    pub accepted_by: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub resolved_at: Option<String>,
    #[serde(default)]
    pub resolved_by: Option<String>,
    #[serde(default)]
    pub verified_at: Option<String>,
    #[serde(default)]
    pub verified_by: Option<String>,
    #[serde(default)]
    pub closed_at: Option<String>,
    #[serde(default)]
    pub closed_by: Option<String>,
    #[serde(default)]
    pub cancelled_at: Option<String>,
    #[serde(default)]
    pub cancelled_by: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub resolution_evidence: Vec<Value>,
    #[serde(default)]
    pub blocked_reason: Option<String>,
    #[serde(default)]
    pub blocked_at: Option<String>,
    #[serde(default)]
    pub escalated_at: Option<String>,
    #[serde(default)]
    pub escalated_to: Option<String>,
    #[serde(default)]
    pub escalation_reason: Option<String>,
    #[serde(default)]
    pub client_request_id: Option<String>,
    #[serde(default)]
    pub client_request_hash: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub metadata: Data,
    #[serde(default)]
    pub relationships: Vec<Value>,
    #[serde(default)]
    pub routing_history: Vec<Value>,
    #[serde(default)]
    pub history: Vec<Value>,
    #[serde(default)]
    pub comments: Vec<Value>,
    #[serde(default)]
    pub notification_intents: Vec<Value>,
    #[serde(default)]
    pub audit_obligations: Vec<Value>,
    #[serde(default)]
    pub created_by: String,
    #[serde(default)]
    pub created_by_role: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_by: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub forward_limit: Option<usize>,
}

fn default_true() -> bool {
    true
}

impl Default for Ticket {
    fn default() -> Self {
        Self {
            id: String::new(),
            ticket_number: String::new(),
            organization_id: String::new(),
            emergency_event_id: String::new(),
            incident_id: None,
            parent_id: None,
            phase: "respond".into(),
            kind: "other".into(),
            title: String::new(),
            description: String::new(),
            priority: "medium".into(),
            urgency: "medium".into(),
            status: "received".into(),
            owner: Owner::default(),
            previous_owner: None,
            pending_transfer: None,
            mandatory: true,
            child_creation_pending: false,
            child_creation_count: 0,
            required_capability: None,
            jurisdiction: Data::new(),
            location: None,
            source: None,
            required_by: None,
            acknowledge_by: None,
            assigned_at: None,
            assigned_by: None,
            acknowledged_at: None,
            acknowledged_by: None,
            accepted_at: None,
            accepted_by: None,
            started_at: None,
            resolved_at: None,
            resolved_by: None,
            verified_at: None,
            verified_by: None,
            closed_at: None,
            closed_by: None,
            cancelled_at: None,
            cancelled_by: None,
            resolution: None,
            resolution_evidence: Vec::new(),
            blocked_reason: None,
            blocked_at: None,
            escalated_at: None,
            escalated_to: None,
            escalation_reason: None,
            client_request_id: None,
            client_request_hash: None,
            tags: Vec::new(),
            metadata: Data::new(),
            relationships: Vec::new(),
            routing_history: Vec::new(),
            history: Vec::new(),
            comments: Vec::new(),
            notification_intents: Vec::new(),
            audit_obligations: Vec::new(),
            created_by: String::new(),
            created_by_role: String::new(),
            created_at: String::new(),
            updated_by: String::new(),
            updated_at: String::new(),
            forward_limit: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub id: String,
    pub username: String,
    pub email: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub organization_id: String,
}

impl Actor {
    pub fn service() -> Self {
        Self {
            id: "service:sos".into(),
            username: "service:sos".into(),
            email: "service@sos.synapsecity.sbs".into(),
            role: "operator".into(),
            permissions: vec![
                "emergency:read".into(),
                "emergency:write".into(),
                "emergency:dispatch".into(),
            ],
            organization_id: String::new(),
        }
    }

    pub fn has(&self, permission: &str) -> bool {
        self.permissions
            .iter()
            .any(|value| value == permission || value == "emergency:admin")
            || self.role == "admin"
    }

    pub fn writer(&self) -> bool {
        self.has("emergency:write") || self.has("emergency:dispatch")
    }

    pub fn dispatcher(&self) -> bool {
        self.has("emergency:dispatch")
            || self.has("emergency:eop")
            || matches!(self.role.as_str(), "operator" | "manager" | "admin")
    }

    pub fn manager(&self) -> bool {
        self.has("emergency:eop") || matches!(self.role.as_str(), "manager" | "admin")
    }

    /// True when the actor may act for the ticket owner. Dispatchers have an
    /// operational override for routing, but that is recorded as the actor in
    /// history and never silently changes ownership.
    pub fn owns(&self, owner: &Owner) -> bool {
        if self.dispatcher() {
            return true;
        }
        let mut identities = vec![
            self.id.to_ascii_lowercase(),
            self.username.to_ascii_lowercase(),
            self.email.to_ascii_lowercase(),
        ];
        identities.retain(|value| !value.is_empty());
        let owner_id = owner.id.to_ascii_lowercase();
        match owner.kind.as_str() {
            "person" => identities.iter().any(|value| value == &owner_id),
            "queue" => {
                if owner.members.is_empty() {
                    return self.writer();
                }
                owner.members.iter().any(|member| {
                    let member = member.to_ascii_lowercase();
                    identities.iter().any(|value| value == &member)
                })
            }
            "unit" => owner.members.iter().any(|member| {
                let member = member.to_ascii_lowercase();
                identities.iter().any(|value| value == &member)
            }),
            _ => false,
        }
    }

    pub fn audit_json(&self) -> Value {
        json!({
            "id": self.id,
            "username": self.username,
            "role": self.role,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ActionSpec {
    pub allowed_from: &'static [&'static str],
    pub to: Option<&'static str>,
    pub owner_only: bool,
    pub dispatcher_only: bool,
    pub reason_required: bool,
    pub note_required: bool,
}

pub fn action_spec(action: &str) -> Option<ActionSpec> {
    let spec = match action {
        "triage" => ActionSpec {
            allowed_from: &["received", "reopened"],
            to: Some("triaged"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: false,
        },
        "assign" => ActionSpec {
            allowed_from: &["received", "triaged", "reopened"],
            to: Some("assigned"),
            owner_only: false,
            dispatcher_only: true,
            reason_required: false,
            note_required: false,
        },
        "acknowledge" => ActionSpec {
            allowed_from: &["assigned"],
            to: Some("acknowledged"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: false,
        },
        "accept" => ActionSpec {
            allowed_from: &["assigned", "acknowledged", "reopened"],
            to: Some("accepted"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: false,
        },
        "decline" => ActionSpec {
            allowed_from: &["assigned", "acknowledged"],
            to: Some("triaged"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: true,
            note_required: false,
        },
        "start" => ActionSpec {
            allowed_from: &["accepted"],
            to: Some("in_progress"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: false,
        },
        "block" => ActionSpec {
            allowed_from: &["in_progress", "accepted"],
            to: Some("blocked"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: true,
            note_required: false,
        },
        "unblock" => ActionSpec {
            allowed_from: &["blocked"],
            to: Some("in_progress"),
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: false,
        },
        "progress" => ActionSpec {
            allowed_from: &["in_progress", "blocked"],
            to: None,
            owner_only: true,
            dispatcher_only: false,
            reason_required: false,
            note_required: true,
        },
        "resolve" => ActionSpec {
            allowed_from: &["in_progress", "blocked"],
            to: Some("resolved"),
            owner_only: true,
            dispatcher_only: false,
            // The resolve branch requires either `resolution` or `reason`.
            reason_required: false,
            note_required: false,
        },
        "verify" => ActionSpec {
            allowed_from: &["resolved"],
            to: Some("verified"),
            owner_only: false,
            dispatcher_only: true,
            reason_required: false,
            note_required: false,
        },
        "close" => ActionSpec {
            allowed_from: &["verified"],
            to: Some("closed"),
            owner_only: false,
            dispatcher_only: true,
            reason_required: false,
            note_required: false,
        },
        "reopen" => ActionSpec {
            allowed_from: &["closed", "cancelled"],
            to: Some("reopened"),
            owner_only: false,
            dispatcher_only: true,
            reason_required: true,
            note_required: false,
        },
        "cancel" => ActionSpec {
            allowed_from: ACTIVE_STATUSES,
            to: Some("cancelled"),
            owner_only: false,
            dispatcher_only: true,
            reason_required: true,
            note_required: false,
        },
        "escalate" => ActionSpec {
            allowed_from: ACTIVE_STATUSES,
            to: None,
            owner_only: true,
            dispatcher_only: false,
            reason_required: true,
            note_required: false,
        },
        "comment" => ActionSpec {
            allowed_from: &[],
            to: None,
            owner_only: false,
            dispatcher_only: false,
            reason_required: false,
            note_required: true,
        },
        _ => return None,
    };
    Some(spec)
}

pub fn is_terminal(ticket: &Ticket) -> bool {
    TERMINAL_STATUSES.contains(&ticket.status.as_str())
}

fn text(body: &Data, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn bounded_text(body: &Data, key: &str, max: usize) -> Result<Option<String>, DomainError> {
    match text(body, key) {
        Some(value) if value.len() > max => Err(bad_request(
            "ticket_field_too_long",
            format!("{key} must be at most {max} characters"),
            Some(json!({ "field": key, "max": max })),
        )),
        value => Ok(value),
    }
}

fn string_list(
    body: &Data,
    key: &str,
    max_items: usize,
    max_len: usize,
) -> Result<Vec<String>, DomainError> {
    let Some(value) = body.get(key) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(bad_request(
            "invalid_ticket_field",
            format!("{key} must be an array of strings"),
            Some(json!({ "field": key })),
        ));
    };
    if items.len() > max_items {
        return Err(bad_request(
            "ticket_field_too_large",
            format!("{key} must contain at most {max_items} entries"),
            Some(json!({ "field": key, "max": max_items })),
        ));
    }
    let mut output = Vec::new();
    for item in items {
        let Some(value) = item
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Err(bad_request(
                "invalid_ticket_field",
                format!("{key} must contain only non-empty strings"),
                Some(json!({ "field": key })),
            ));
        };
        if value.len() > max_len {
            return Err(bad_request(
                "ticket_field_too_long",
                format!("{key} entries must be at most {max_len} characters"),
                Some(json!({ "field": key, "max": max_len })),
            ));
        }
        output.push(value.to_string());
    }
    Ok(output)
}

fn owner_from(body: &Data, fallback: Owner) -> Result<Owner, DomainError> {
    let Some(value) = body.get("owner") else {
        return Ok(fallback);
    };
    let owner: Owner = serde_json::from_value(value.clone()).map_err(|_| {
        bad_request(
            "invalid_ticket_owner",
            "owner must be {kind,id,label?,role?,members?}",
            None,
        )
    })?;
    owner.validate()?;
    Ok(owner)
}

fn transfer_target_from(body: &Data) -> Result<Owner, DomainError> {
    let Some(value) = body.get("to_owner").or_else(|| body.get("owner")) else {
        return Err(bad_request(
            "ticket_transfer_target_required",
            "to_owner {kind,id} is required",
            None,
        ));
    };
    let owner: Owner = serde_json::from_value(value.clone()).map_err(|_| {
        bad_request(
            "invalid_ticket_owner",
            "to_owner must be {kind,id,label?,role?,members?}",
            None,
        )
    })?;
    owner.validate()?;
    Ok(owner)
}

fn iso_or_none(body: &Data, key: &str) -> Result<Option<String>, DomainError> {
    match text(body, key) {
        Some(value) => {
            if parse_timestamp(&value).is_none() {
                return Err(bad_request(
                    "invalid_ticket_timestamp",
                    format!("{key} must be an ISO-8601 timestamp"),
                    Some(json!({ "field": key })),
                ));
            }
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

fn push_capped(
    target: &mut Vec<Value>,
    value: Value,
    max: usize,
    what: &str,
) -> Result<(), DomainError> {
    if target.len() >= max {
        return Err(conflict(
            "ticket_history_limit",
            format!(
                "{what} has reached the {max}-entry limit; archive the ticket before adding more"
            ),
            Some(json!({ "limit": max })),
        ));
    }
    target.push(value);
    Ok(())
}

fn history_entry(
    action: &str,
    from: &str,
    to: &str,
    actor: &Actor,
    now: &str,
    body: &Data,
    owner_before: &Owner,
    owner_after: &Owner,
) -> Value {
    json!({
        "action": action,
        "from_status": from,
        "to_status": to,
        "at": now,
        "by": actor.username,
        "actor": actor.audit_json(),
        "role": actor.role,
        "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        "note": body.get("note").cloned().or_else(|| body.get("message").cloned()).unwrap_or(Value::Null),
        "resolution": body.get("resolution").cloned().or_else(|| body.get("reason").cloned()).unwrap_or(Value::Null),
        "evidence": body.get("evidence").cloned().unwrap_or(Value::Null),
        "request_id": body.get("request_id").cloned().or_else(|| body.get("correlation_id").cloned()).unwrap_or(Value::Null),
        "owner_before": owner_before,
        "owner_after": owner_after,
    })
}

/// Build a new ticket from a validated create body. The HTTP adapter must have
/// already checked that `emergency_event_id` exists.
pub fn new_ticket(
    id: &str,
    organization_id: &str,
    body: &Data,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    if organization_id.trim().is_empty() {
        return Err(bad_request(
            "ticket_organization_required",
            "a ticket requires an authoritative organization id",
            None,
        ));
    }
    let title = bounded_text(body, "title", 200)?
        .ok_or_else(|| bad_request("ticket_title_required", "title is required", None))?;
    if title.chars().any(char::is_control) {
        return Err(bad_request(
            "ticket_title_invalid",
            "title must not contain control characters",
            None,
        ));
    }
    let description = bounded_text(body, "description", 4_000)?.unwrap_or_default();
    let event_id = bounded_text(body, "emergency_event_id", 128)?.ok_or_else(|| {
        bad_request(
            "emergency_event_id_required",
            "emergency_event_id is required; a ticket must stay connected to an event",
            None,
        )
    })?;
    let phase = text(body, "phase").unwrap_or_else(|| "respond".into());
    if !PHASES.contains(&phase.as_str()) {
        return Err(bad_request(
            "invalid_ticket_phase",
            format!("phase must be one of {PHASES:?}"),
            Some(json!({ "allowed": PHASES })),
        ));
    }
    let kind = text(body, "kind").unwrap_or_else(|| "other".into());
    if !KINDS.contains(&kind.as_str()) {
        return Err(bad_request(
            "invalid_ticket_kind",
            format!("kind must be one of {KINDS:?}"),
            Some(json!({ "allowed": KINDS })),
        ));
    }
    let priority = text(body, "priority").unwrap_or_else(|| "medium".into());
    if !PRIORITIES.contains(&priority.as_str()) {
        return Err(bad_request(
            "invalid_ticket_priority",
            format!("priority must be one of {PRIORITIES:?}"),
            Some(json!({ "allowed": PRIORITIES })),
        ));
    }
    let urgency = text(body, "urgency").unwrap_or_else(|| priority.clone());
    if !PRIORITIES.contains(&urgency.as_str()) {
        return Err(bad_request(
            "invalid_ticket_urgency",
            format!("urgency must be one of {PRIORITIES:?}"),
            Some(json!({ "allowed": PRIORITIES })),
        ));
    }
    let owner = owner_from(body, Owner::queue("event-command"))?;
    if owner.kind == "person" && owner.id.eq_ignore_ascii_case("") {
        return Err(bad_request(
            "invalid_ticket_owner",
            "person owner id is empty",
            None,
        ));
    }
    let location = body.get("location").cloned();
    if let Some(location) = location.as_ref() {
        validate_location(location)?;
    }
    let source = body.get("source").cloned();
    if let Some(source) = source.as_ref() {
        if !source.is_object() {
            return Err(bad_request(
                "invalid_ticket_source",
                "source must be an object such as {type,id,excerpt}",
                None,
            ));
        }
    }
    let required_by = iso_or_none(body, "required_by")?;
    let acknowledge_by = iso_or_none(body, "acknowledge_by")?;
    let client_request_id = bounded_text(body, "client_request_id", 128)?;
    let client_request_hash = bounded_text(body, "client_request_hash", 128)?;
    let required_capability = bounded_text(body, "required_capability", 80)?;
    let forward_limit = body
        .get("forward_limit")
        .and_then(Value::as_u64)
        .map(|value| (value as usize).clamp(1, MAX_FORWARD_LIMIT))
        .unwrap_or(MAX_FORWARD_HOPS);
    let jurisdiction = body
        .get("jurisdiction")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let tags = string_list(body, "tags", 20, 40)?;
    let mandatory = body
        .get("mandatory")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    // A ticket explicitly addressed to a person or unit is already assigned;
    // a queue ticket stays in the received queue until triaged. This is what
    // lets a responder create a medical request directly for the medical team
    // without a central dispatcher first re-routing it.
    let directly_assigned =
        owner.kind == "person" || (owner.kind == "unit" && !owner.members.is_empty());
    let initial_status = if directly_assigned {
        "assigned"
    } else {
        "received"
    };
    let mut ticket = Ticket {
        id: id.to_string(),
        ticket_number: ticket_number(id),
        organization_id: organization_id.to_string(),
        emergency_event_id: event_id,
        incident_id: bounded_text(body, "incident_id", 128)?,
        parent_id: bounded_text(body, "parent_id", 128)?,
        phase,
        kind,
        title,
        description,
        priority,
        urgency,
        status: initial_status.into(),
        owner: owner.clone(),
        assigned_at: directly_assigned.then(|| now.to_string()),
        assigned_by: directly_assigned.then(|| actor.username.clone()),
        required_capability,
        jurisdiction,
        location,
        source,
        required_by,
        acknowledge_by,
        client_request_id,
        client_request_hash,
        tags,
        mandatory,
        metadata: body
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        forward_limit: Some(forward_limit),
        created_by: actor.username.clone(),
        created_by_role: actor.role.clone(),
        created_at: now.to_string(),
        updated_by: actor.username.clone(),
        updated_at: now.to_string(),
        ..Default::default()
    };
    if ticket.parent_id.as_deref() == Some(id) {
        return Err(bad_request(
            "ticket_parent_cycle",
            "a ticket cannot be its own parent",
            None,
        ));
    }
    push_capped(
        &mut ticket.history,
        json!({
            "action": "created",
            "from_status": Value::Null,
            "to_status": initial_status,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
            "owner_after": owner,
            "request_id": body.get("request_id").cloned().unwrap_or(Value::Null),
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    Ok(ticket)
}

fn validate_location(value: &Value) -> Result<(), DomainError> {
    let Some(object) = value.as_object() else {
        return Err(bad_request(
            "invalid_ticket_location",
            "location must be an object",
            None,
        ));
    };
    let lat = object
        .get("lat")
        .or_else(|| object.get("latitude"))
        .and_then(Value::as_f64);
    let lng = object
        .get("lng")
        .or_else(|| object.get("lon"))
        .or_else(|| object.get("longitude"))
        .and_then(Value::as_f64);
    match (lat, lng) {
        (Some(lat), Some(lng))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng) =>
        {
            Ok(())
        }
        _ => Err(bad_request(
            "invalid_ticket_location",
            "location needs finite lat within [-90,90] and lng within [-180,180]",
            None,
        )),
    }
}

fn ticket_number(id: &str) -> String {
    let suffix: String = id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .rev()
        .take(8)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("TKT-{suffix}")
}

/// Apply a state-changing action. Missing `If-Match`/`expected_version` is a
/// transport concern; the adapter enforces it before calling this function.
pub fn apply_action(
    ticket: &Ticket,
    action: &str,
    body: &Data,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    let spec = action_spec(action).ok_or_else(|| {
        bad_request(
            "invalid_ticket_action",
            format!("unknown ticket action {action}"),
            Some(json!({
                "allowed": ["triage","assign","acknowledge","accept","decline","start","block","unblock","progress","resolve","verify","close","reopen","cancel","escalate","comment"]
            })),
        )
    })?;

    if action == "comment" {
        let message = bounded_text(body, "message", 4_000)?
            .or(bounded_text(body, "note", 4_000)?)
            .ok_or_else(|| bad_request("ticket_comment_required", "message is required", None))?;
        let mut updated = ticket.clone();
        push_capped(
            &mut updated.comments,
            json!({
                "id": format!("comment-{}", uuid::Uuid::new_v4()),
                "message": message,
                "at": now,
                "by": actor.username,
                "actor": actor.audit_json(),
                "role": actor.role,
                "visibility": "internal",
            }),
            MAX_COMMENTS,
            "ticket comments",
        )?;
        push_capped(
            &mut updated.history,
            history_entry(
                "comment",
                &ticket.status,
                &ticket.status,
                actor,
                now,
                body,
                &ticket.owner,
                &ticket.owner,
            ),
            MAX_HISTORY_ENTRIES,
            "ticket history",
        )?;
        updated.updated_at = now.to_string();
        updated.updated_by = actor.username.clone();
        return Ok(updated);
    }

    if is_terminal(ticket) && action != "reopen" {
        return Err(conflict(
            "ticket_terminal",
            format!(
                "ticket {} is {} and cannot accept {action}",
                ticket.id, ticket.status
            ),
            Some(json!({ "status": ticket.status })),
        ));
    }
    if !spec.allowed_from.is_empty() && !spec.allowed_from.contains(&ticket.status.as_str()) {
        return Err(conflict(
            "invalid_ticket_transition",
            format!("cannot {action} a ticket in status {}", ticket.status),
            Some(
                json!({ "action": action, "current": ticket.status, "allowedFrom": spec.allowed_from }),
            ),
        ));
    }
    if spec.dispatcher_only && !actor.dispatcher() {
        return Err(forbidden(
            "ticket_dispatch_required",
            format!("{action} requires emergency:dispatch authority"),
            Some(json!({ "action": action })),
        ));
    }
    if spec.owner_only && !actor.owns(&ticket.owner) {
        return Err(forbidden(
            "ticket_owner_required",
            format!("{action} requires the accountable owner or a dispatcher"),
            Some(json!({ "owner": ticket.owner })),
        ));
    }
    if spec.reason_required && bounded_text(body, "reason", 2_000)?.is_none() {
        return Err(bad_request(
            "ticket_reason_required",
            format!("{action} requires a reason"),
            Some(json!({ "action": action })),
        ));
    }
    if spec.note_required && bounded_text(body, "note", 4_000)?.is_none() {
        return Err(bad_request(
            "ticket_note_required",
            format!("{action} requires a note"),
            Some(json!({ "action": action })),
        ));
    }

    let mut updated = ticket.clone();
    let before_status = ticket.status.clone();
    let before_owner = ticket.owner.clone();
    let mut after_status = spec.to.unwrap_or(&ticket.status).to_string();

    match action {
        "triage" => {
            if let Some(priority) = text(body, "priority") {
                if !PRIORITIES.contains(&priority.as_str()) {
                    return Err(bad_request(
                        "invalid_ticket_priority",
                        format!("priority must be one of {PRIORITIES:?}"),
                        None,
                    ));
                }
                updated.priority = priority;
            }
            if let Some(kind) = text(body, "kind") {
                if !KINDS.contains(&kind.as_str()) {
                    return Err(bad_request(
                        "invalid_ticket_kind",
                        format!("kind must be one of {KINDS:?}"),
                        None,
                    ));
                }
                updated.kind = kind;
            }
            if body.get("owner").is_some() {
                updated.owner = owner_from(body, updated.owner.clone())?;
            }
        }
        "assign" => {
            let owner = owner_from(body, Owner::default())?;
            if owner.id.is_empty() {
                return Err(bad_request(
                    "ticket_owner_required",
                    "assign requires an owner {kind,id}",
                    None,
                ));
            }
            updated.owner = owner;
            updated.assigned_at = Some(now.to_string());
            updated.assigned_by = Some(actor.username.clone());
            updated.pending_transfer = None;
        }
        "acknowledge" => {
            updated.acknowledged_at = Some(now.to_string());
            updated.acknowledged_by = Some(actor.username.clone());
        }
        "accept" => {
            if updated.owner.kind == "queue" {
                updated.owner = Owner::person(actor.username.clone());
            }
            updated.accepted_at = Some(now.to_string());
            updated.accepted_by = Some(actor.username.clone());
            updated.assigned_at.get_or_insert_with(|| now.to_string());
            updated
                .assigned_by
                .get_or_insert_with(|| actor.username.clone());
        }
        "decline" => {
            let reason = text(body, "reason").unwrap_or_default();
            updated.previous_owner = Some(updated.owner.clone());
            updated.owner = Owner::queue("event-command");
            updated.pending_transfer = None;
            updated.assigned_at = None;
            updated.assigned_by = None;
            updated.acknowledged_at = None;
            updated.acknowledged_by = None;
            updated
                .metadata
                .insert("last_decline_reason".into(), json!(reason));
        }
        "start" => {
            updated.started_at = Some(now.to_string());
        }
        "block" => {
            updated.blocked_reason = text(body, "reason");
            updated.blocked_at = Some(now.to_string());
        }
        "unblock" => {
            updated.blocked_reason = None;
            updated.blocked_at = None;
        }
        "progress" => {
            updated.blocked_reason = None;
            updated.blocked_at = None;
        }
        "resolve" => {
            let resolution = text(body, "resolution")
                .or_else(|| text(body, "reason"))
                .ok_or_else(|| {
                    bad_request(
                        "ticket_resolution_required",
                        "resolve requires a resolution",
                        None,
                    )
                })?;
            updated.resolution = Some(resolution);
            updated.resolution_evidence = body
                .get("evidence")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            updated.resolved_at = Some(now.to_string());
            updated.resolved_by = Some(actor.username.clone());
            updated.blocked_reason = None;
            updated.blocked_at = None;
        }
        "verify" => {
            if updated.priority == "critical"
                && updated
                    .resolved_by
                    .as_deref()
                    .map(|value| value.eq_ignore_ascii_case(&actor.username))
                    .unwrap_or(false)
                && !actor.has("emergency:admin")
            {
                return Err(conflict(
                    "ticket_independent_verification_required",
                    "a critical ticket must be verified by someone other than its resolver",
                    Some(json!({ "resolved_by": updated.resolved_by })),
                ));
            }
            updated.verified_at = Some(now.to_string());
            updated.verified_by = Some(actor.username.clone());
        }
        "close" => {
            updated.closed_at = Some(now.to_string());
            updated.closed_by = Some(actor.username.clone());
        }
        "reopen" => {
            after_status = "reopened".into();
            updated.resolved_at = None;
            updated.resolved_by = None;
            updated.resolution = None;
            updated.resolution_evidence = Vec::new();
            updated.verified_at = None;
            updated.verified_by = None;
            updated.closed_at = None;
            updated.closed_by = None;
            updated.cancelled_at = None;
            updated.cancelled_by = None;
            updated.blocked_reason = None;
            updated.blocked_at = None;
        }
        "cancel" => {
            updated.cancelled_at = Some(now.to_string());
            updated.cancelled_by = Some(actor.username.clone());
        }
        "escalate" => {
            let requested = text(body, "priority").unwrap_or_else(|| updated.priority.clone());
            if !PRIORITIES.contains(&requested.as_str()) {
                return Err(bad_request(
                    "invalid_ticket_priority",
                    format!("priority must be one of {PRIORITIES:?}"),
                    None,
                ));
            }
            if priority_rank(&requested) < priority_rank(&updated.priority) {
                return Err(conflict(
                    "ticket_priority_downgrade",
                    "escalation may raise but never lower priority",
                    Some(json!({ "current": updated.priority, "requested": requested })),
                ));
            }
            updated.priority = requested;
            updated.escalated_at = Some(now.to_string());
            updated.escalated_to = text(body, "escalate_to");
            updated.escalation_reason = text(body, "reason");
        }
        _ => {}
    }

    updated.status = after_status.clone();
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    let mut entry = history_entry(
        action,
        &before_status,
        &after_status,
        actor,
        now,
        body,
        &before_owner,
        &updated.owner,
    );
    if let Some(object) = entry.as_object_mut() {
        object.insert("priority_before".into(), json!(ticket.priority));
        object.insert("priority_after".into(), json!(updated.priority));
    }
    push_capped(
        &mut updated.history,
        entry,
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    Ok(updated)
}

fn priority_rank(value: &str) -> u8 {
    match value {
        "critical" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

/// Request a handoff. The current owner stays accountable until the target
/// accepts; this function never asks the caller to clear ownership.
pub fn request_transfer(
    ticket: &Ticket,
    body: &Data,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    if is_terminal(ticket) {
        return Err(conflict(
            "ticket_terminal",
            "a terminal ticket cannot be transferred",
            None,
        ));
    }
    if !matches!(
        ticket.status.as_str(),
        "assigned" | "acknowledged" | "accepted" | "in_progress" | "blocked" | "reopened"
    ) {
        return Err(conflict(
            "ticket_transfer_status_forbidden",
            format!("a ticket in status {} cannot be transferred", ticket.status),
            None,
        ));
    }
    if ticket.pending_transfer.is_some() {
        return Err(conflict(
            "ticket_transfer_pending",
            "a transfer is already pending; accept, decline or cancel it first",
            Some(json!({ "pending_transfer": ticket.pending_transfer })),
        ));
    }
    if !actor.owns(&ticket.owner) {
        return Err(forbidden(
            "ticket_owner_required",
            "only the accountable owner or a dispatcher may request a transfer",
            None,
        ));
    }
    let to = transfer_target_from(body)?;
    if to.kind == ticket.owner.kind && to.id.eq_ignore_ascii_case(&ticket.owner.id) {
        return Err(conflict(
            "ticket_transfer_same_owner",
            "the target owner is already accountable for this ticket",
            None,
        ));
    }
    let reason = bounded_text(body, "reason", 2_000)?.ok_or_else(|| {
        bad_request(
            "ticket_transfer_reason_required",
            "a transfer requires a documented reason",
            None,
        )
    })?;
    let limit = ticket
        .forward_limit
        .unwrap_or(MAX_FORWARD_HOPS)
        .clamp(1, MAX_FORWARD_LIMIT);
    if let Some(loop_reason) = forwarding_loop(ticket, &to, limit) {
        return Err(conflict(
            "ticket_forwarding_loop",
            loop_reason,
            Some(json!({
                "to_owner": to,
                "forward_limit": limit,
                "routing_history": ticket.routing_history,
            })),
        ));
    }

    let mut updated = ticket.clone();
    updated.pending_transfer = Some(PendingTransfer {
        to: to.clone(),
        requested_by: actor.username.clone(),
        requested_at: now.to_string(),
        reason: reason.clone(),
        request_id: text(body, "request_id"),
    });
    let entry = json!({
        "event": "transfer_requested",
        "from_owner": ticket.owner,
        "to_owner": to,
        "at": now,
        "by": actor.username,
        "actor": actor.audit_json(),
        "role": actor.role,
        "reason": reason,
        "request_id": text(body, "request_id"),
    });
    push_capped(
        &mut updated.routing_history,
        entry.clone(),
        MAX_ROUTING_HISTORY,
        "ticket routing history",
    )?;
    push_capped(
        &mut updated.history,
        json!({
            "action": "transfer_requested",
            "from_status": ticket.status,
            "to_status": ticket.status,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
            "owner_before": ticket.owner,
            "owner_after": ticket.owner,
            "pending_transfer": updated.pending_transfer,
            "reason": reason,
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    Ok(updated)
}

/// Accept the pending handoff. Ownership moves exactly once in this single
/// record update; the caller's optimistic version check is the concurrency
/// barrier that prevents two acceptances from both committing.
pub fn accept_transfer(
    ticket: &Ticket,
    actor: &Actor,
    now: &str,
    request_id: Option<&str>,
) -> Result<Ticket, DomainError> {
    let Some(pending) = ticket.pending_transfer.clone() else {
        return Err(conflict(
            "ticket_transfer_not_pending",
            "there is no pending transfer to accept",
            None,
        ));
    };
    if !actor.owns(&pending.to) {
        return Err(forbidden(
            "ticket_transfer_target_required",
            "only the requested target owner or a dispatcher may accept this transfer",
            Some(json!({ "target": pending.to })),
        ));
    }
    if is_terminal(ticket) {
        return Err(conflict(
            "ticket_terminal",
            "a terminal ticket cannot change owner",
            None,
        ));
    }
    let mut updated = ticket.clone();
    updated.previous_owner = Some(ticket.owner.clone());
    updated.owner = pending.to.clone();
    updated.pending_transfer = None;
    updated.assigned_at = Some(now.to_string());
    updated.assigned_by = Some(actor.username.clone());
    updated.acknowledged_at = None;
    updated.acknowledged_by = None;
    updated.accepted_at = None;
    updated.accepted_by = None;
    updated.status = if matches!(
        ticket.status.as_str(),
        "accepted" | "in_progress" | "blocked"
    ) {
        ticket.status.clone()
    } else {
        "assigned".into()
    };
    let entry = json!({
        "event": "transfer_accepted",
        "from_owner": ticket.owner,
        "to_owner": updated.owner,
        "at": now,
        "by": actor.username,
        "actor": actor.audit_json(),
        "role": actor.role,
        "request_id": request_id,
    });
    push_capped(
        &mut updated.routing_history,
        entry,
        MAX_ROUTING_HISTORY,
        "ticket routing history",
    )?;
    push_capped(
        &mut updated.history,
        json!({
            "action": "transfer_accepted",
            "from_status": ticket.status,
            "to_status": updated.status,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
            "owner_before": ticket.owner,
            "owner_after": updated.owner,
            "request_id": request_id,
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    Ok(updated)
}

pub fn decline_transfer(
    ticket: &Ticket,
    body: &Data,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    let Some(pending) = ticket.pending_transfer.clone() else {
        return Err(conflict(
            "ticket_transfer_not_pending",
            "there is no pending transfer to decline",
            None,
        ));
    };
    if !actor.owns(&pending.to) && !actor.dispatcher() {
        return Err(forbidden(
            "ticket_transfer_target_required",
            "only the requested target owner or a dispatcher may decline this transfer",
            Some(json!({ "target": pending.to })),
        ));
    }
    let reason = bounded_text(body, "reason", 2_000)?.ok_or_else(|| {
        bad_request(
            "ticket_transfer_reason_required",
            "declining a transfer requires a reason",
            None,
        )
    })?;
    let mut updated = ticket.clone();
    updated.pending_transfer = None;
    push_capped(
        &mut updated.routing_history,
        json!({
            "event": "transfer_declined",
            "from_owner": ticket.owner,
            "to_owner": pending.to,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
            "reason": reason,
        }),
        MAX_ROUTING_HISTORY,
        "ticket routing history",
    )?;
    push_capped(
        &mut updated.history,
        json!({
            "action": "transfer_declined",
            "from_status": ticket.status,
            "to_status": ticket.status,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
            "owner_before": ticket.owner,
            "owner_after": ticket.owner,
            "reason": reason,
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    Ok(updated)
}

/// Detect a forwarding loop or an exhausted forwarding budget from the durable
/// routing history, not from in-memory retries.
pub fn forwarding_loop(ticket: &Ticket, target: &Owner, limit: usize) -> Option<String> {
    let requests = ticket
        .routing_history
        .iter()
        .filter(|entry| entry.get("event").and_then(Value::as_str) == Some("transfer_requested"))
        .count();
    if requests >= limit {
        return Some(format!(
            "ticket {} has reached its forwarding limit of {limit}",
            ticket.id
        ));
    }
    let repeats = ticket
        .routing_history
        .iter()
        .filter(|entry| entry.get("event").and_then(Value::as_str) == Some("transfer_requested"))
        .filter(|entry| {
            entry
                .get("to_owner")
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                .map(|value| value.eq_ignore_ascii_case(&target.id))
                .unwrap_or(false)
        })
        .count();
    if repeats >= 2 {
        return Some(format!(
            "ticket {} was already routed to {} twice; escalate instead of forwarding again",
            ticket.id, target.id
        ));
    }
    None
}

/// Add a graph relationship while rejecting execution-dependency cycles.
/// `graph` maps ticket id -> dependency ids and must include the target's
/// transitive closure as known to the caller.
pub fn add_dependency(
    ticket: &Ticket,
    target_id: &str,
    kind: &str,
    graph: &HashMap<String, Vec<String>>,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    if !["depends_on", "blocked_by"].contains(&kind) {
        return Err(bad_request(
            "invalid_ticket_relationship",
            "dependency kind must be depends_on or blocked_by",
            None,
        ));
    }
    if target_id == ticket.id {
        return Err(conflict(
            "ticket_dependency_self",
            "a ticket cannot depend on itself",
            None,
        ));
    }
    if ticket.relationships.len() >= MAX_RELATIONSHIPS {
        return Err(conflict(
            "ticket_relationship_limit",
            "the ticket relationship limit has been reached",
            Some(json!({ "limit": MAX_RELATIONSHIPS })),
        ));
    }
    if let Some(path) = dependency_cycle(&ticket.id, target_id, graph) {
        return Err(conflict(
            "ticket_dependency_cycle",
            "that dependency would create a cycle",
            Some(json!({ "path": path })),
        ));
    }
    let duplicate = ticket.relationships.iter().any(|entry| {
        entry.get("kind").and_then(Value::as_str) == Some(kind)
            && entry.get("target_id").and_then(Value::as_str) == Some(target_id)
    });
    if duplicate {
        return Err(conflict(
            "ticket_relationship_exists",
            "that relationship already exists",
            None,
        ));
    }
    let mut updated = ticket.clone();
    updated.relationships.push(json!({
        "kind": kind,
        "target_id": target_id,
        "created_at": now,
        "created_by": actor.username,
    }));
    push_capped(
        &mut updated.history,
        json!({
            "action": "relationship_added",
            "kind": kind,
            "target_id": target_id,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    Ok(updated)
}

/// Add a non-execution relationship (assistance, duplicate, cause, related).
/// Parent/child links use `parent_id`; execution dependencies use
/// [`add_dependency`].
pub fn add_relationship(
    ticket: &Ticket,
    target_id: &str,
    kind: &str,
    actor: &Actor,
    now: &str,
) -> Result<Ticket, DomainError> {
    if !RELATIONSHIP_KINDS.contains(&kind) {
        return Err(bad_request(
            "invalid_ticket_relationship",
            format!("kind must be one of {RELATIONSHIP_KINDS:?}"),
            Some(json!({ "allowed": RELATIONSHIP_KINDS })),
        ));
    }
    if ["depends_on", "blocked_by"].contains(&kind) {
        return Err(bad_request(
            "invalid_ticket_relationship",
            "use the dependency endpoint for execution dependencies",
            None,
        ));
    }
    if ["parent_of", "child_of"].contains(&kind) {
        return Err(bad_request(
            "invalid_ticket_relationship",
            "use parent_id/children for parent-child work",
            None,
        ));
    }
    if target_id == ticket.id {
        return Err(conflict(
            "ticket_relationship_self",
            "a ticket cannot relate to itself",
            None,
        ));
    }
    if ticket.relationships.len() >= MAX_RELATIONSHIPS {
        return Err(conflict(
            "ticket_relationship_limit",
            "the ticket relationship limit has been reached",
            Some(json!({ "limit": MAX_RELATIONSHIPS })),
        ));
    }
    if ticket.relationships.iter().any(|entry| {
        entry.get("kind").and_then(Value::as_str) == Some(kind)
            && entry.get("target_id").and_then(Value::as_str) == Some(target_id)
    }) {
        return Err(conflict(
            "ticket_relationship_exists",
            "that relationship already exists",
            None,
        ));
    }
    let mut updated = ticket.clone();
    updated.relationships.push(json!({
        "kind": kind,
        "target_id": target_id,
        "created_at": now,
        "created_by": actor.username,
    }));
    push_capped(
        &mut updated.history,
        json!({
            "action": "relationship_added",
            "kind": kind,
            "target_id": target_id,
            "at": now,
            "by": actor.username,
            "actor": actor.audit_json(),
            "role": actor.role,
        }),
        MAX_HISTORY_ENTRIES,
        "ticket history",
    )?;
    updated.updated_at = now.to_string();
    updated.updated_by = actor.username.clone();
    Ok(updated)
}

/// Depth-first search from `target` following `depends_on`/`blocked_by`
/// edges. Returns the cycle path when `source` is reachable.
pub fn dependency_cycle(
    source: &str,
    target: &str,
    graph: &HashMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    fn walk(
        node: &str,
        source: &str,
        graph: &HashMap<String, Vec<String>>,
        path: &mut Vec<String>,
        seen: &mut HashSet<String>,
    ) -> Option<Vec<String>> {
        if node == source {
            let mut cycle = path.clone();
            cycle.push(node.to_string());
            return Some(cycle);
        }
        if path.len() > 64 || !seen.insert(node.to_string()) {
            return None;
        }
        path.push(node.to_string());
        for next in graph.get(node).into_iter().flatten() {
            if let Some(cycle) = walk(next, source, graph, path, seen) {
                return Some(cycle);
            }
        }
        path.pop();
        None
    }
    let path = vec![target.to_string()];
    let mut seen = HashSet::new();
    for next in graph.get(target).into_iter().flatten() {
        if let Some(cycle) = walk(next, source, graph, &mut path.clone(), &mut seen) {
            return Some(cycle);
        }
    }
    None
}

/// A parent cannot close over unresolved mandatory child work. The caller
/// loads the children; this function only owns the policy.
pub fn unresolved_children(children: &[Ticket]) -> Vec<String> {
    children
        .iter()
        .filter(|child| child.mandatory && !TERMINAL_STATUSES.contains(&child.status.as_str()))
        .map(|child| child.id.clone())
        .collect()
}

/// Independently of children, a ticket cannot close while an execution
/// dependency is still active.
pub fn unresolved_dependencies(dependencies: &[Ticket]) -> Vec<String> {
    dependencies
        .iter()
        .filter(|dependency| !TERMINAL_STATUSES.contains(&dependency.status.as_str()))
        .map(|dependency| dependency.id.clone())
        .collect()
}

pub fn assert_can_close(
    ticket: &Ticket,
    children: &[Ticket],
    dependencies: &[Ticket],
) -> Result<(), DomainError> {
    let open_children = unresolved_children(children);
    if !open_children.is_empty() {
        return Err(conflict(
            "ticket_children_unresolved",
            "the parent cannot close while mandatory child work is unresolved",
            Some(json!({ "open_children": open_children })),
        ));
    }
    let open_dependencies = unresolved_dependencies(dependencies);
    if !open_dependencies.is_empty() {
        return Err(conflict(
            "ticket_dependencies_unresolved",
            "the ticket cannot close while an execution dependency is unresolved",
            Some(json!({ "open_dependencies": open_dependencies })),
        ));
    }
    if ticket.status != "verified" {
        return Err(conflict(
            "ticket_verification_required",
            "a ticket must be verified before it can close",
            Some(json!({ "status": ticket.status })),
        ));
    }
    Ok(())
}

/// Deterministic recipient eligibility. Hard constraints are applied before
/// ranking: availability, capability, capacity and existing assignment.
pub fn rank_candidates(
    resources: &[Data],
    open_tickets: &[Data],
    need: &Data,
    limit: usize,
) -> Vec<Value> {
    let required = need
        .get("capability")
        .and_then(Value::as_str)
        .or_else(|| need.get("required_capability").and_then(Value::as_str))
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = need
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let quantity = need.get("quantity").and_then(Value::as_f64).unwrap_or(1.0);
    let desired_lat = need.get("lat").and_then(Value::as_f64);
    let desired_lng = need.get("lng").and_then(Value::as_f64);
    let mut workload: HashMap<String, usize> = HashMap::new();
    for ticket in open_tickets {
        if let Some(owner) = ticket.get("owner").and_then(Value::as_object) {
            if let Some(id) = owner.get("id").and_then(Value::as_str) {
                *workload.entry(id.to_ascii_lowercase()).or_default() += 1;
            }
        }
    }

    let kind_hint = match kind.as_str() {
        "medical" => Some("medical"),
        "rescue" => Some("rescue"),
        "logistics" => Some("logistics"),
        "infrastructure" => Some("infrastructure"),
        "evacuation" => Some("transport"),
        "shelter" => Some("shelter"),
        "communication" => Some("communication"),
        _ => None,
    };

    let mut ranked: Vec<(f64, Value)> = Vec::new();
    for resource in resources {
        let id = resource.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let status = resource
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("available");
        let mut reasons: Vec<String> = Vec::new();
        let mut eligible = true;
        if status != "available" {
            eligible = false;
            reasons.push(format!("status:{status}"));
        }
        if resource
            .get("assigned_dispatch_order_id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .is_some()
        {
            eligible = false;
            reasons.push("already_assigned".into());
        }
        let available_quantity = resource
            .get("available_quantity")
            .or_else(|| resource.get("quantity"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        if available_quantity < quantity {
            eligible = false;
            reasons.push(format!("capacity:{available_quantity}<{quantity}"));
        }
        let mut capabilities: Vec<String> = Vec::new();
        for key in ["capabilities", "skills", "resource_type", "kind"] {
            match resource.get(key) {
                Some(Value::String(value)) => capabilities.push(value.to_ascii_lowercase()),
                Some(Value::Array(values)) => {
                    for value in values {
                        if let Some(value) = value.as_str() {
                            capabilities.push(value.to_ascii_lowercase());
                        }
                    }
                }
                _ => {}
            }
        }
        if !required.is_empty()
            && !capabilities.iter().any(|value| {
                value == &required || value.contains(&required) || required.contains(value)
            })
        {
            eligible = false;
            reasons.push(format!("missing_capability:{required}"));
        } else if required.is_empty() {
            if let Some(hint) = kind_hint {
                if !capabilities.iter().any(|value| value.contains(hint)) {
                    eligible = false;
                    reasons.push(format!("kind_mismatch:{hint}"));
                }
            }
        }
        let (distance, has_location) = match (
            desired_lat,
            desired_lng,
            resource
                .get("current_location")
                .and_then(Value::as_object)
                .and_then(|location| {
                    let lat = location
                        .get("lat")
                        .or_else(|| location.get("latitude"))
                        .and_then(Value::as_f64)?;
                    let lng = location
                        .get("lng")
                        .or_else(|| location.get("lon"))
                        .and_then(Value::as_f64)?;
                    Some((lat, lng))
                }),
        ) {
            (Some(lat), Some(lng), Some((rlat, rlng))) => {
                (Some(distance_meters(lat, lng, rlat, rlng)), true)
            }
            _ => (None, false),
        };
        let open_count = workload.get(&id.to_ascii_lowercase()).copied().unwrap_or(0);
        // Qualified candidates always outrank unqualified ones. Distance is
        // secondary and workload is the final deterministic tiebreaker.
        let score = if eligible { 0.0 } else { 1_000_000.0 };
        let score = score + distance.unwrap_or(50_000.0) + (open_count as f64) * 1_000.0;
        ranked.push((
            score,
            json!({
                "id": id,
                "name": resource.get("name"),
                "resource_type": resource.get("resource_type"),
                "status": status,
                "eligible": eligible,
                "reasons": reasons,
                "distance_m": distance.map(|value| value.round() as i64),
                "has_location": has_location,
                "open_ticket_count": open_count,
                "capabilities": capabilities,
                "district": resource.get("district"),
                "ward": resource.get("ward"),
            }),
        ));
    }
    ranked.sort_by(|left, right| {
        left.0
            .partial_cmp(&right.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ranked
        .into_iter()
        .take(limit.clamp(1, 100))
        .map(|(_, value)| value)
        .collect()
}

fn distance_meters(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let earth = 6_371_000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlng = (lng2 - lng1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlng / 2.0).sin().powi(2);
    2.0 * earth * a.sqrt().atan2((1.0 - a).sqrt())
}

/// Commander/dispatcher overview computed from bounded record scans. It never
/// invents metrics: every number is a count over the supplied tickets.
pub fn summary(tickets: &[Ticket], now: &str) -> Value {
    let mut by_status: HashMap<String, usize> = HashMap::new();
    let mut by_priority: HashMap<String, usize> = HashMap::new();
    let mut overdue_ack = 0usize;
    let mut overdue_resolution = 0usize;
    let mut pending_transfers = 0usize;
    let mut unassigned_queue = 0usize;
    let mut blocked = 0usize;
    let now_ms = parse_timestamp(now);
    for ticket in tickets {
        *by_status.entry(ticket.status.clone()).or_default() += 1;
        *by_priority.entry(ticket.priority.clone()).or_default() += 1;
        if ticket.pending_transfer.is_some() {
            pending_transfers += 1;
        }
        if ticket.status == "blocked" {
            blocked += 1;
        }
        if ticket.owner.kind == "queue"
            && matches!(ticket.status.as_str(), "received" | "triaged" | "assigned")
        {
            unassigned_queue += 1;
        }
        if matches!(ticket.status.as_str(), "assigned" | "acknowledged") {
            if let (Some(deadline), Some(now_ms)) = (
                ticket.acknowledge_by.as_deref().and_then(parse_timestamp),
                now_ms,
            ) {
                if deadline < now_ms {
                    overdue_ack += 1;
                }
            }
        }
        if matches!(
            ticket.status.as_str(),
            "accepted" | "in_progress" | "blocked"
        ) {
            if let (Some(deadline), Some(now_ms)) = (
                ticket.required_by.as_deref().and_then(parse_timestamp),
                now_ms,
            ) {
                if deadline < now_ms {
                    overdue_resolution += 1;
                }
            }
        }
    }
    json!({
        "total": tickets.len(),
        "active": tickets.iter().filter(|ticket| !is_terminal(ticket)).count(),
        "terminal": tickets.iter().filter(|ticket| is_terminal(ticket)).count(),
        "by_status": by_status,
        "by_priority": by_priority,
        "overdue_acknowledgment": overdue_ack,
        "overdue_resolution": overdue_resolution,
        "pending_transfers": pending_transfers,
        "blocked": blocked,
        "open_queue_work": unassigned_queue,
        "critical_active": tickets.iter().filter(|ticket| ticket.priority == "critical" && !is_terminal(ticket)).count(),
        "computed_at": now,
    })
}

/// Build the merge patch for a ticket update. The adapter keeps unknown stored
/// fields; this only replaces the domain-owned state.
pub fn to_patch(ticket: &Ticket) -> Data {
    let mut patch = Data::new();
    if let Ok(Value::Object(value)) = serde_json::to_value(ticket) {
        for (key, entry) in value {
            patch.insert(key, entry);
        }
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(role: &str, username: &str) -> Actor {
        let permissions = match role {
            "admin" => vec!["emergency:admin"],
            "manager" => vec!["emergency:eop", "emergency:dispatch", "emergency:write"],
            "operator" => vec!["emergency:dispatch", "emergency:write"],
            _ => vec!["emergency:write"],
        }
        .into_iter()
        .map(str::to_string)
        .collect();
        Actor {
            id: format!("id-{username}"),
            username: username.into(),
            email: format!("{username}@example.test"),
            role: role.into(),
            permissions,
            organization_id: "org-a".into(),
        }
    }

    fn ticket(status: &str, owner: Owner) -> Ticket {
        Ticket {
            id: "ticket-1".into(),
            emergency_event_id: "event-1".into(),
            status: status.into(),
            owner,
            ..Default::default()
        }
    }

    fn body(value: Value) -> Data {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn create_requires_event_title_and_valid_enums() {
        let user = actor("responder", "rescue-1");
        assert!(new_ticket("t1", "org-a", &Data::new(), &user, "2026-12-03T00:00:00Z").is_err());
        let missing_event = body(json!({ "title": "Need medical" }));
        assert_eq!(
            new_ticket("t1", "org-a", &missing_event, &user, "2026-12-03T00:00:00Z")
                .unwrap_err()
                .code,
            "emergency_event_id_required"
        );
        let invalid_kind = body(json!({
            "title": "Need medical", "emergency_event_id": "e1", "kind": "party"
        }));
        assert_eq!(
            new_ticket("t1", "org-a", &invalid_kind, &user, "2026-12-03T00:00:00Z")
                .unwrap_err()
                .code,
            "invalid_ticket_kind"
        );
        let valid = body(json!({
            "title": "Need medical", "emergency_event_id": "e1", "kind": "medical",
            "priority": "critical", "client_request_id": "req-1"
        }));
        let created = new_ticket("t1", "org-a", &valid, &user, "2026-12-03T00:00:00Z").unwrap();
        assert_eq!(created.status, "received");
        assert_eq!(created.owner.kind, "queue");
        assert_eq!(created.history.len(), 1);
        assert_eq!(created.ticket_number, "TKT-t1");
    }

    #[test]
    fn state_machine_rejects_skips_and_accepts_the_documented_path() {
        let user = actor("responder", "rescue-1");
        let mut current = ticket("received", Owner::person("rescue-1"));
        current.pending_transfer = None;
        let now = "2026-12-03T00:00:00Z";
        let triaged = apply_action(&current, "triage", &Data::new(), &user, now).unwrap();
        assert_eq!(triaged.status, "triaged");
        assert_eq!(
            apply_action(&triaged, "start", &Data::new(), &user, now)
                .unwrap_err()
                .code,
            "invalid_ticket_transition"
        );
        let assigned = apply_action(
            &triaged,
            "assign",
            &body(json!({ "owner": { "kind": "person", "id": "rescue-1" } })),
            &actor("operator", "dispatch-1"),
            now,
        )
        .unwrap();
        let ack = apply_action(&assigned, "acknowledge", &Data::new(), &user, now).unwrap();
        let accepted = apply_action(&ack, "accept", &Data::new(), &user, now).unwrap();
        let started = apply_action(&accepted, "start", &Data::new(), &user, now).unwrap();
        let resolved = apply_action(
            &started,
            "resolve",
            &body(json!({ "resolution": "Patient transported" })),
            &user,
            now,
        )
        .unwrap();
        assert_eq!(resolved.status, "resolved");
        assert_eq!(resolved.resolved_by.as_deref(), Some("rescue-1"));
        let verified = apply_action(
            &resolved,
            "verify",
            &Data::new(),
            &actor("operator", "dispatch-1"),
            now,
        )
        .unwrap();
        assert_eq!(verified.status, "verified");
        let closed = apply_action(
            &verified,
            "close",
            &Data::new(),
            &actor("operator", "dispatch-1"),
            now,
        )
        .unwrap();
        assert_eq!(closed.status, "closed");
        assert_eq!(closed.history.len(), 8);
    }

    #[test]
    fn responder_cannot_verify_or_close_and_critical_needs_independent_verifier() {
        let resolver = actor("responder", "rescue-1");
        let mut current = ticket("resolved", Owner::person("rescue-1"));
        current.priority = "critical".into();
        current.resolved_by = Some("dispatch-1".into());
        let err = apply_action(&current, "verify", &Data::new(), &resolver, "now").unwrap_err();
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "ticket_dispatch_required");

        let dispatcher = actor("operator", "dispatch-1");
        let err = apply_action(&current, "verify", &Data::new(), &dispatcher, "now").unwrap_err();
        assert_eq!(err.code, "ticket_independent_verification_required");

        let verifier = actor("operator", "dispatch-2");
        let verified = apply_action(&current, "verify", &Data::new(), &verifier, "now").unwrap();
        assert_eq!(verified.status, "verified");
        let err = apply_action(
            &verified,
            "close",
            &Data::new(),
            &actor("responder", "rescue-2"),
            "now",
        )
        .unwrap_err();
        assert_eq!(err.status, 403);
    }

    #[test]
    fn transfer_keeps_the_original_owner_until_acceptance() {
        let owner = actor("responder", "team-a");
        let target = actor("responder", "team-b");
        let current = ticket("accepted", Owner::person("team-a"));
        let pending = request_transfer(
            &current,
            &body(json!({
                "to_owner": { "kind": "person", "id": "team-b" },
                "reason": "Patient needs a different specialty"
            })),
            &owner,
            "t1",
        )
        .unwrap();
        assert_eq!(pending.owner.id, "team-a");
        assert_eq!(pending.pending_transfer.as_ref().unwrap().to.id, "team-b");
        assert_eq!(pending.status, "accepted");

        let declined = decline_transfer(
            &pending,
            &body(json!({ "reason": "No capacity" })),
            &target,
            "t2",
        )
        .unwrap();
        assert_eq!(declined.owner.id, "team-a");
        assert!(declined.pending_transfer.is_none());

        let retried = request_transfer(
            &declined,
            &body(json!({
                "to_owner": { "kind": "person", "id": "team-b" },
                "reason": "Retry after capacity check"
            })),
            &owner,
            "t3",
        )
        .unwrap();
        let declined_again = decline_transfer(
            &retried,
            &body(json!({ "reason": "Still no capacity" })),
            &target,
            "t4",
        )
        .unwrap();
        let looped = request_transfer(
            &declined_again,
            &body(json!({
                "to_owner": { "kind": "person", "id": "team-b" },
                "reason": "Third attempt"
            })),
            &owner,
            "t5",
        );
        assert_eq!(looped.unwrap_err().code, "ticket_forwarding_loop");
    }

    #[test]
    fn transfer_acceptance_changes_owner_exactly_once() {
        let target = actor("responder", "team-b");
        let current = ticket("accepted", Owner::person("team-a"));
        let pending = request_transfer(
            &current,
            &body(json!({
                "to_owner": { "kind": "person", "id": "team-b" },
                "reason": "Specialty handoff"
            })),
            &actor("responder", "team-a"),
            "t1",
        )
        .unwrap();
        let accepted = accept_transfer(&pending, &target, "t2", Some("req-2")).unwrap();
        assert_eq!(accepted.owner.id, "team-b");
        assert_eq!(accepted.previous_owner.as_ref().unwrap().id, "team-a");
        assert!(accepted.pending_transfer.is_none());
        assert_eq!(
            accept_transfer(&accepted, &target, "t3", None)
                .unwrap_err()
                .code,
            "ticket_transfer_not_pending"
        );
    }

    #[test]
    fn dependency_cycle_is_detected_transitively() {
        let mut graph = HashMap::new();
        graph.insert("a".to_string(), vec!["b".to_string()]);
        graph.insert("b".to_string(), vec!["c".to_string()]);
        graph.insert("c".to_string(), vec!["a".to_string()]);
        let cycle = dependency_cycle("a", "b", &graph).expect("cycle");
        assert!(cycle.contains(&"a".to_string()));
        graph.insert("c".to_string(), vec![]);
        assert!(dependency_cycle("a", "b", &graph).is_none());
    }

    #[test]
    fn parent_close_waits_for_mandatory_children_and_dependencies() {
        let parent = ticket("verified", Owner::person("lead"));
        let child = Ticket {
            id: "child-1".into(),
            status: "in_progress".into(),
            mandatory: true,
            ..Default::default()
        };
        let err = assert_can_close(&parent, &[child.clone()], &[]).unwrap_err();
        assert_eq!(err.code, "ticket_children_unresolved");
        let mut done = child;
        done.status = "closed".into();
        assert!(assert_can_close(&parent, &[done], &[]).is_ok());
        let dependency = Ticket {
            id: "dep-1".into(),
            status: "resolved".into(),
            ..Default::default()
        };
        let err = assert_can_close(&parent, &[], &[dependency]).unwrap_err();
        assert_eq!(err.code, "ticket_dependencies_unresolved");
    }

    #[test]
    fn routing_puts_qualified_candidates_before_near_unqualified_ones() {
        let resources = vec![
            body(json!({
                "id": "near-unqualified", "name": "Near", "resource_type": "personnel",
                "status": "available", "capabilities": ["general"],
                "current_location": { "lat": 10.0, "lng": 106.0 }
            })),
            body(json!({
                "id": "far-medical", "name": "Medical", "resource_type": "medical",
                "status": "available", "capabilities": ["medical"],
                "current_location": { "lat": 10.5, "lng": 106.5 }
            })),
        ];
        let ranked = rank_candidates(
            &resources,
            &[],
            &body(json!({ "kind": "medical", "lat": 10.0, "lng": 106.0 })),
            10,
        );
        assert_eq!(ranked[0]["id"], "far-medical");
        assert_eq!(ranked[0]["eligible"], true);
        assert_eq!(ranked[1]["eligible"], false);
    }

    #[derive(Default)]
    struct Store {
        tickets: HashMap<String, Ticket>,
        versions: HashMap<String, u32>,
        log: Vec<Value>,
    }

    impl Store {
        fn insert(&mut self, ticket: Ticket) {
            self.versions.insert(ticket.id.clone(), 1);
            self.tickets.insert(ticket.id.clone(), ticket);
        }

        fn version(&self, id: &str) -> u32 {
            self.versions.get(id).copied().unwrap_or(0)
        }

        fn commit(&mut self, next: &Ticket, expected: u32) -> Result<(), DomainError> {
            if self.version(&next.id) != expected {
                return Err(conflict(
                    "record_version_conflict",
                    "stale ticket version",
                    None,
                ));
            }
            self.versions.insert(next.id.clone(), expected + 1);
            self.tickets.insert(next.id.clone(), next.clone());
            self.log.push(json!({
                "id": next.id,
                "status": next.status,
                "owner": next.owner,
                "version": expected + 1,
            }));
            Ok(())
        }
    }

    fn event_ticket(id: &str, title: &str, kind: &str, owner: &str) -> Ticket {
        let user = actor("responder", "rescue-1");
        new_ticket(
            id,
            "org-a",
            &body(json!({
                "title": title,
                "emergency_event_id": "event-1",
                "kind": kind,
                "priority": "high",
                "owner": { "kind": "person", "id": owner }
            })),
            &user,
            "2026-12-03T00:00:00Z",
        )
        .unwrap()
    }

    fn drive_to_closed(
        store: &mut Store,
        ticket: &Ticket,
        owner: &Actor,
        dispatcher: &Actor,
        now: &str,
    ) -> Ticket {
        let mut current = ticket.clone();
        let version = store.version(&current.id);
        current = apply_action(&current, "accept", &Data::new(), owner, now).unwrap();
        store.commit(&current, version).unwrap();
        let version = store.version(&current.id);
        current = apply_action(&current, "start", &Data::new(), owner, now).unwrap();
        store.commit(&current, version).unwrap();
        let version = store.version(&current.id);
        current = apply_action(
            &current,
            "resolve",
            &body(json!({ "resolution": "work complete", "evidence": [{"type": "photo"}] })),
            owner,
            now,
        )
        .unwrap();
        store.commit(&current, version).unwrap();
        let version = store.version(&current.id);
        current = apply_action(&current, "verify", &Data::new(), dispatcher, now).unwrap();
        store.commit(&current, version).unwrap();
        let version = store.version(&current.id);
        assert_can_close(&current, &[], &[]).unwrap();
        current = apply_action(&current, "close", &Data::new(), dispatcher, now).unwrap();
        store.commit(&current, version).unwrap();
        current
    }

    /// Domain-level reconstruction of the direct-collaboration chain from the
    /// master scenario (C01-C27). This is not an HTTP integration test; the
    /// route tests cover persistence, auth and CAS. It exists to force the
    /// business relationships through one long interaction.
    #[test]
    fn direct_collaboration_chain_preserves_accountable_ownership() {
        let medical = actor("responder", "medical-1");
        let logistics = actor("responder", "logistics-1");
        let logistics_two = actor("responder", "logistics-2");
        let infrastructure = actor("responder", "infra-1");
        let dispatcher = actor("operator", "dispatch-1");
        let now = "2026-12-03T00:00:00Z";
        let mut store = Store::default();

        // C01-C03: rescue opens a medical ticket and the medical team accepts.
        let medical_ticket = event_ticket(
            "t-med",
            "Injured person needs medical support",
            "medical",
            "medical-1",
        );
        store.insert(medical_ticket.clone());
        let accepted =
            apply_action(&medical_ticket, "accept", &Data::new(), &medical, now).unwrap();
        store.commit(&accepted, 1).unwrap();
        assert_eq!(store.tickets["t-med"].owner.id, "medical-1");

        // C04-C06: medical creates transport; logistics creates route clearance.
        let transport = event_ticket(
            "t-transport",
            "Transport patient to hospital",
            "logistics",
            "logistics-1",
        );
        let mut transport = transport;
        transport.parent_id = Some("t-med".into());
        store.insert(transport.clone());
        let route = event_ticket(
            "t-route",
            "Clear flooded access road",
            "infrastructure",
            "infra-1",
        );
        let mut route = route;
        route.parent_id = Some("t-transport".into());
        store.insert(route.clone());

        // C07: transport cannot start before route clearance completes.
        let graph = HashMap::new();
        let version = store.version("t-transport");
        transport =
            add_dependency(&transport, "t-route", "depends_on", &graph, &logistics, now).unwrap();
        store.commit(&transport, version).unwrap();
        assert_eq!(
            unresolved_dependencies(&[route.clone()]),
            vec!["t-route".to_string()]
        );

        // C08: the medical ticket remains owned by medical after delegation.
        assert_eq!(store.tickets["t-med"].owner.id, "medical-1");

        // Route clearance completes and unblocks transport.
        let route_closed = drive_to_closed(&mut store, &route, &infrastructure, &dispatcher, now);
        assert_eq!(route_closed.status, "closed");
        assert!(unresolved_dependencies(&[store.tickets["t-route"].clone()]).is_empty());

        // C09-C12: transfer request stays with the original owner until the
        // target accepts; a decline leaves accountability unchanged.
        let mut transferable = event_ticket(
            "t-transfer",
            "Handoff logistics task",
            "logistics",
            "logistics-1",
        );
        store.insert(transferable.clone());
        let request = request_transfer(
            &transferable,
            &body(json!({
                "to_owner": { "kind": "person", "id": "logistics-2" },
                "reason": "closer to the route"
            })),
            &logistics,
            now,
        )
        .unwrap();
        assert_eq!(request.owner.id, "logistics-1");
        let declined = decline_transfer(
            &request,
            &body(json!({ "reason": "no capacity" })),
            &logistics_two,
            now,
        )
        .unwrap();
        assert_eq!(declined.owner.id, "logistics-1");
        let request = request_transfer(
            &declined,
            &body(json!({
                "to_owner": { "kind": "person", "id": "logistics-2" },
                "reason": "capacity is now available"
            })),
            &logistics,
            now,
        )
        .unwrap();
        store.tickets.insert("t-transfer".into(), request.clone());
        let version = store.version("t-transfer");

        // C13-C15: two acceptances from the same stale version cannot both
        // commit, and only one owner transition is durable.
        let first = accept_transfer(&request, &logistics_two, now, Some("accept-1")).unwrap();
        let second = accept_transfer(&request, &logistics_two, now, Some("accept-2")).unwrap();
        store.commit(&first, version).unwrap();
        assert_eq!(store.tickets["t-transfer"].owner.id, "logistics-2");
        assert_eq!(
            store.commit(&second, version).unwrap_err().code,
            "record_version_conflict"
        );
        assert_eq!(store.tickets["t-transfer"].owner.id, "logistics-2");

        // C16-C17: a cycle is rejected before it can be committed.
        let mut graph = HashMap::new();
        graph.insert("t-route".to_string(), vec!["t-transport".to_string()]);
        let err = add_dependency(&transport, "t-route", "depends_on", &graph, &logistics, now)
            .unwrap_err();
        assert_eq!(err.code, "ticket_dependency_cycle");

        // C18-C19: repeated forwarding is bounded and escalated instead.
        let mut looped = event_ticket("t-loop", "Bouncing request", "other", "team-a");
        store.insert(looped.clone());
        for _ in 0..2 {
            let request = request_transfer(
                &looped,
                &body(json!({
                    "to_owner": { "kind": "person", "id": "team-b" },
                    "reason": "try again"
                })),
                &actor("responder", "team-a"),
                now,
            )
            .unwrap();
            looped = decline_transfer(
                &request,
                &body(json!({ "reason": "still no" })),
                &actor("responder", "team-b"),
                now,
            )
            .unwrap();
        }
        let err = request_transfer(
            &looped,
            &body(json!({
                "to_owner": { "kind": "person", "id": "team-b" },
                "reason": "third time"
            })),
            &actor("responder", "team-a"),
            now,
        )
        .unwrap_err();
        assert_eq!(err.code, "ticket_forwarding_loop");

        // C20-C25: split work, verify mandatory children, close the parent.
        let parent = event_ticket("t-parent", "Shelter setup", "shelter", "team-lead");
        store.insert(parent.clone());
        let child_one = Ticket {
            id: "t-child-1".into(),
            parent_id: Some(parent.id.clone()),
            status: "in_progress".into(),
            mandatory: true,
            owner: Owner::person("team-a"),
            ..Default::default()
        };
        let child_two = Ticket {
            id: "t-child-2".into(),
            parent_id: Some(parent.id.clone()),
            status: "closed".into(),
            mandatory: true,
            owner: Owner::person("team-b"),
            ..Default::default()
        };
        let mut verified_parent = parent.clone();
        verified_parent.status = "verified".into();
        assert_eq!(
            assert_can_close(&verified_parent, &[child_one.clone(), child_two], &[])
                .unwrap_err()
                .code,
            "ticket_children_unresolved"
        );
        let mut done = child_one;
        done.status = "closed".into();
        assert_can_close(&verified_parent, &[done], &[]).unwrap();

        // C26-C27: reopening preserves history and never deletes the closed
        // period from the record.
        let history_before = store.tickets["t-route"].history.len();
        let reopened = apply_action(
            &store.tickets["t-route"].clone(),
            "reopen",
            &body(json!({ "reason": "new evidence of recurring flooding" })),
            &dispatcher,
            now,
        )
        .unwrap();
        assert_eq!(reopened.status, "reopened");
        assert!(reopened.closed_at.is_none());
        assert!(reopened.history.len() > history_before);
        assert!(reopened
            .history
            .iter()
            .any(|entry| entry.get("to_status").and_then(Value::as_str) == Some("closed")));

        // The durable store contains exactly one owner per ticket at every
        // committed point.
        for ticket in store.tickets.values() {
            assert!(
                !ticket.owner.kind.is_empty(),
                "ticket {} lost owner",
                ticket.id
            );
            assert!(
                !ticket.owner.id.is_empty(),
                "ticket {} lost owner id",
                ticket.id
            );
        }
        assert!(store.log.len() >= 8);
    }

    #[test]
    fn summary_counts_are_derived_from_records() {
        let tickets = vec![
            ticket("assigned", Owner::queue("event-command")),
            Ticket {
                id: "t2".into(),
                status: "blocked".into(),
                priority: "critical".into(),
                pending_transfer: Some(PendingTransfer {
                    to: Owner::person("x"),
                    requested_by: "y".into(),
                    requested_at: "now".into(),
                    reason: "z".into(),
                    request_id: None,
                }),
                ..Default::default()
            },
        ];
        let value = summary(&tickets, "2026-12-03T00:00:00Z");
        assert_eq!(value["total"], 2);
        assert_eq!(value["blocked"], 1);
        assert_eq!(value["pending_transfers"], 1);
        assert_eq!(value["critical_active"], 1);
        assert_eq!(value["by_status"]["assigned"], 1);
    }
}
