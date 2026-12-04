// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Preparedness readiness records for the four-on-the-spot principle.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::error::DomainError;

fn bad_request(code: impl Into<String>, message: impl Into<String>) -> DomainError {
    DomainError::bad_request(code, message, None)
}

fn conflict(code: impl Into<String>, message: impl Into<String>) -> DomainError {
    DomainError::conflict(code, message, None)
}

fn forbidden(code: impl Into<String>, message: impl Into<String>) -> DomainError {
    DomainError::forbidden(code, message, None)
}

pub const PILLARS: &[&str] = &["command", "forces", "equipment", "logistics"];
pub const STATUSES: &[&str] = &["gap", "in_progress", "ready", "verified", "waived"];
const MAX_HISTORY: usize = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadinessItem {
    pub id: String,
    pub organization_id: String,
    pub emergency_event_id: String,
    pub jurisdiction: String,
    pub pillar: String,
    pub requirement: String,
    pub owner: String,
    pub target_quantity: Option<f64>,
    pub actual_quantity: Option<f64>,
    pub unit: Option<String>,
    pub status: String,
    pub due_at: Option<String>,
    pub evidence: Vec<Value>,
    pub corrective_ticket_id: Option<String>,
    pub notes: String,
    #[serde(default)]
    pub history: Vec<Value>,
    pub created_by: String,
    pub created_at: String,
    pub updated_by: String,
    pub updated_at: String,
    pub client_request_id: Option<String>,
    pub client_request_hash: Option<String>,
}

pub struct Actor<'a> {
    pub username: &'a str,
    pub role: &'a str,
    pub id: &'a str,
    pub organization_id: &'a str,
}

fn text(body: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, DomainError> {
    let Some(value) = body.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(value) = value.as_str() else {
        return Err(bad_request("readiness_field_invalid", format!("{key} must be a string")));
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(Some(String::new()));
    }
    if value.len() > max {
        return Err(bad_request("readiness_field_too_long", format!("{key} exceeds {max} characters")));
    }
    Ok(Some(value.to_string()))
}

fn required_text(body: &Map<String, Value>, key: &str, max: usize) -> Result<String, DomainError> {
    text(body, key, max)?.filter(|value| !value.is_empty()).ok_or_else(|| {
        bad_request("readiness_field_required", format!("{key} is required"))
    })
}

fn quantity(body: &Map<String, Value>, key: &str) -> Result<Option<f64>, DomainError> {
    let Some(value) = body.get(key) else { return Ok(None) };
    if value.is_null() {
        return Ok(None);
    }
    let Some(value) = value.as_f64() else {
        return Err(bad_request("readiness_quantity_invalid", format!("{key} must be a number")));
    };
    if !value.is_finite() || value < 0.0 {
        return Err(bad_request("readiness_quantity_invalid", format!("{key} must be finite and non-negative")));
    }
    Ok(Some(value))
}

fn evidence(body: &Map<String, Value>) -> Result<Vec<Value>, DomainError> {
    let Some(value) = body.get("evidence") else { return Ok(Vec::new()) };
    let Some(items) = value.as_array() else {
        return Err(bad_request("readiness_evidence_invalid", "evidence must be an array"));
    };
    if items.len() > 50 {
        return Err(bad_request("readiness_evidence_invalid", "evidence supports at most 50 entries"));
    }
    Ok(items.iter().take(50).cloned().collect())
}

fn history(item: &ReadinessItem, action: &str, actor: &Actor<'_>, now: &str, reason: Option<&str>) -> Vec<Value> {
    let mut history = item.history.clone();
    history.push(json!({
        "action": action,
        "at": now,
        "by": actor.username,
        "role": actor.role,
        "actor_id": actor.id,
        "reason": reason,
        "status": item.status,
        "actual_quantity": item.actual_quantity,
    }));
    if history.len() > MAX_HISTORY {
        history.drain(0..history.len() - MAX_HISTORY);
    }
    history
}

pub fn new_item(
    id: &str,
    organization_id: &str,
    body: &Map<String, Value>,
    actor: &Actor<'_>,
    now: &str,
) -> Result<ReadinessItem, DomainError> {
    let pillar = required_text(body, "pillar", 40)?;
    if !PILLARS.contains(&pillar.as_str()) {
        return Err(bad_request(
            "readiness_pillar_invalid",
            format!("pillar must be one of {PILLARS:?}"),
        ));
    }
    let status = text(body, "status", 40)?.unwrap_or_else(|| "gap".into());
    if !STATUSES.contains(&status.as_str()) || status == "verified" || status == "waived" {
        return Err(bad_request(
            "readiness_status_invalid",
            "new readiness records must start as gap, in_progress or ready",
        ));
    }
    let target_quantity = quantity(body, "target_quantity")?;
    let actual_quantity = quantity(body, "actual_quantity")?;
    if actual_quantity.is_some() && target_quantity.is_none() {
        return Err(bad_request(
            "readiness_target_required",
            "actual_quantity requires target_quantity",
        ));
    }
    let mut item = ReadinessItem {
        id: id.to_string(),
        organization_id: organization_id.to_string(),
        emergency_event_id: required_text(body, "emergency_event_id", 160)?,
        jurisdiction: text(body, "jurisdiction", 200)?.unwrap_or_default(),
        pillar,
        requirement: required_text(body, "requirement", 1_000)?,
        owner: required_text(body, "owner", 200)?,
        target_quantity,
        actual_quantity,
        unit: text(body, "unit", 40)?,
        status,
        due_at: text(body, "due_at", 80)?,
        evidence: evidence(body)?,
        corrective_ticket_id: text(body, "corrective_ticket_id", 200)?,
        notes: text(body, "notes", 2_000)?.unwrap_or_default(),
        history: Vec::new(),
        created_by: actor.username.to_string(),
        created_at: now.to_string(),
        updated_by: actor.username.to_string(),
        updated_at: now.to_string(),
        client_request_id: text(body, "client_request_id", 200)?,
        client_request_hash: None,
    };
    item.history = history(&item, "created", actor, now, None);
    Ok(item)
}

pub fn update_item(
    item: &ReadinessItem,
    body: &Map<String, Value>,
    actor: &Actor<'_>,
    now: &str,
) -> Result<ReadinessItem, DomainError> {
    if matches!(item.status.as_str(), "verified" | "waived") {
        return Err(conflict(
            "readiness_terminal",
            "verified or waived readiness records cannot be edited",
        ));
    }
    let mut updated = item.clone();
    if let Some(value) = text(body, "requirement", 1_000)? {
        if value.is_empty() {
            return Err(bad_request("readiness_field_required", "requirement cannot be empty"));
        }
        updated.requirement = value;
    }
    if let Some(value) = text(body, "owner", 200)? {
        if value.is_empty() {
            return Err(bad_request("readiness_field_required", "owner cannot be empty"));
        }
        updated.owner = value;
    }
    if let Some(value) = text(body, "jurisdiction", 200)? {
        updated.jurisdiction = value;
    }
    if let Some(value) = text(body, "unit", 40)? {
        updated.unit = Some(value).filter(|value| !value.is_empty());
    }
    if let Some(value) = text(body, "notes", 2_000)? {
        updated.notes = value;
    }
    if let Some(value) = text(body, "due_at", 80)? {
        updated.due_at = Some(value).filter(|value| !value.is_empty());
    }
    if body.contains_key("target_quantity") {
        updated.target_quantity = quantity(body, "target_quantity")?;
    }
    if body.contains_key("actual_quantity") {
        updated.actual_quantity = quantity(body, "actual_quantity")?;
    }
    if body.contains_key("evidence") {
        updated.evidence = evidence(body)?;
    }
    if let Some(value) = text(body, "status", 40)? {
        if !STATUSES.contains(&value.as_str()) || matches!(value.as_str(), "verified" | "waived") {
            return Err(bad_request(
                "readiness_status_invalid",
                "use verify or waive for terminal readiness states",
            ));
        }
        updated.status = value;
    }
    updated.updated_by = actor.username.to_string();
    updated.updated_at = now.to_string();
    updated.history = history(&updated, "updated", actor, now, None);
    Ok(updated)
}

pub fn verify_item(item: &ReadinessItem, actor: &Actor<'_>, now: &str) -> Result<ReadinessItem, DomainError> {
    if actor.role != "operator" && actor.role != "manager" && actor.role != "admin" {
        return Err(forbidden(
            "readiness_verify_forbidden",
            "verifying readiness requires dispatch authority",
        ));
    }
    if item.status == "verified" {
        return Err(conflict("readiness_already_verified", "readiness is already verified"));
    }
    if item.status == "waived" {
        return Err(conflict("readiness_waived", "a waived readiness item cannot be verified"));
    }
    let mut updated = item.clone();
    updated.status = "verified".into();
    updated.updated_by = actor.username.into();
    updated.updated_at = now.into();
    updated.history = history(&updated, "verified", actor, now, None);
    Ok(updated)
}

pub fn waive_item(
    item: &ReadinessItem,
    body: &Map<String, Value>,
    actor: &Actor<'_>,
    now: &str,
) -> Result<ReadinessItem, DomainError> {
    if actor.role != "operator" && actor.role != "manager" && actor.role != "admin" {
        return Err(forbidden(
            "readiness_waive_forbidden",
            "waiving readiness requires dispatch authority",
        ));
    }
    let reason = required_text(body, "reason", 2_000)?;
    if item.status == "verified" {
        return Err(conflict("readiness_verified", "verified readiness cannot be waived"));
    }
    let mut updated = item.clone();
    updated.status = "waived".into();
    updated.updated_by = actor.username.into();
    updated.updated_at = now.into();
    updated.history = history(&updated, "waived", actor, now, Some(&reason));
    Ok(updated)
}

pub fn summary(items: &[ReadinessItem]) -> Value {
    let mut pillars = Map::new();
    for pillar in PILLARS {
        let rows: Vec<&ReadinessItem> = items.iter().filter(|item| item.pillar == *pillar).collect();
        let gaps = rows.iter().filter(|item| matches!(item.status.as_str(), "gap" | "in_progress")).count();
        pillars.insert(
            (*pillar).to_string(),
            json!({
                "total": rows.len(),
                "gaps": gaps,
                "verified": rows.iter().filter(|item| item.status == "verified").count(),
                "waived": rows.iter().filter(|item| item.status == "waived").count(),
            }),
        );
    }
    json!({
        "total": items.len(),
        "gaps": items.iter().filter(|item| matches!(item.status.as_str(), "gap" | "in_progress")).count(),
        "verified": items.iter().filter(|item| item.status == "verified").count(),
        "waived": items.iter().filter(|item| item.status == "waived").count(),
        "pillars": Value::Object(pillars),
    })
}

pub fn filters_match(item: &ReadinessItem, query: &std::collections::HashMap<String, String>) -> bool {
    for (key, value) in query {
        let matches = match key.as_str() {
            "event_id" | "emergency_event_id" => item.emergency_event_id == *value,
            "pillar" => item.pillar == *value,
            "status" => item.status == *value,
            "jurisdiction" => item.jurisdiction == *value,
            "owner" => item.owner == *value,
            _ => true,
        };
        if !matches {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role: &str) -> Actor<'_> {
        Actor { username: "dispatch-1", role, id: "dispatch-1", organization_id: "org-a" }
    }

    fn body() -> Map<String, Value> {
        Map::from_iter([
            ("emergency_event_id".to_string(), json!("event-1")),
            ("pillar".to_string(), json!("forces")),
            ("requirement".to_string(), json!("12 rescue personnel")),
            ("owner".to_string(), json!("rescue")),
            ("target_quantity".to_string(), json!(12)),
            ("actual_quantity".to_string(), json!(8)),
        ])
    }

    #[test]
    fn summary_counts_gaps_and_verified_items() {
        let mut item = new_item("readiness-1", "org-a", &body(), &actor("responder"), "2026-12-03T00:00:00Z").unwrap();
        let mut verified = item.clone();
        verified.id = "readiness-2".into();
        verified.status = "verified".into();
        item.status = "gap".into();
        let value = summary(&[item, verified]);
        assert_eq!(value["gaps"], 1);
        assert_eq!(value["verified"], 1);
        assert_eq!(value["pillars"]["forces"]["total"], 2);
    }

    #[test]
    fn unknown_pillar_is_rejected() {
        let mut input = body();
        input.insert("pillar".into(), json!("unknown"));
        assert!(new_item("readiness-1", "org-a", &input, &actor("responder"), "now").is_err());
    }

    #[test]
    fn verify_requires_dispatch_authority() {
        let item = new_item("readiness-1", "org-a", &body(), &actor("responder"), "now").unwrap();
        assert!(verify_item(&item, &actor("responder"), "now").is_err());
        assert_eq!(verify_item(&item, &actor("operator"), "now").unwrap().status, "verified");
    }

    #[test]
    fn waive_requires_a_reason() {
        let item = new_item("readiness-1", "org-a", &body(), &actor("responder"), "now").unwrap();
        assert!(waive_item(&item, &Map::new(), &actor("operator"), "now").is_err());
        let mut input = Map::new();
        input.insert("reason".into(), json!("capability retired"));
        assert_eq!(waive_item(&item, &input, &actor("operator"), "now").unwrap().status, "waived");
    }
}
