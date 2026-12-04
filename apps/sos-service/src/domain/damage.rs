// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Versioned damage assessments for the recovery phase.
//!
//! Recovery decisions need quantities that are explicitly known, provisional,
//! disputed or unknown. This module never converts a missing quantity or value
//! into zero: `quantity_state`/`value_state` make the difference machine
//! readable. Corrections create a new assessment linked by `supersedes`; the
//! previous record is marked `superseded` instead of being deleted.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::domain::error::{bad_request, conflict, forbidden, DomainError};
use crate::domain::filters::{parse_timestamp, Data};

pub const CATEGORIES: &[&str] = &[
    "human",
    "housing",
    "health",
    "education",
    "transport",
    "energy",
    "communications",
    "water",
    "agriculture",
    "economy",
    "environment",
    "other",
];
pub const CONFIDENCE: &[&str] = &["unknown", "low", "medium", "high"];
pub const MAX_EVIDENCE: usize = 50;
pub const MAX_HISTORY: usize = 1_000;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct DamageAssessment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub assessment_code: String,
    #[serde(default)]
    pub organization_id: String,
    #[serde(default)]
    pub emergency_event_id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub subcategory: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub quantity: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub quantity_state: String,
    #[serde(default)]
    pub estimated_value_vnd: Option<f64>,
    #[serde(default)]
    pub value_state: String,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub location: Option<Value>,
    #[serde(default)]
    pub jurisdiction: Data,
    #[serde(default)]
    pub reported_at: Option<String>,
    #[serde(default)]
    pub assessed_at: Option<String>,
    #[serde(default)]
    pub source: Option<Value>,
    #[serde(default)]
    pub assessor: Data,
    #[serde(default)]
    pub evidence: Vec<Value>,
    #[serde(default)]
    pub supersedes: Option<String>,
    #[serde(default)]
    pub superseded_by: Option<String>,
    #[serde(default)]
    pub duplicate_of: Option<String>,
    /// Bounded durable marker for an in-flight correction. It serializes
    /// concurrent corrections on the same source assessment; a stale marker
    /// (older than the configured recovery window) may be taken over.
    #[serde(default)]
    pub correction_pending: Option<Value>,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub verification: Option<Value>,
    #[serde(default)]
    pub history: Vec<Value>,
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
    pub metadata: Data,
}

pub struct Actor<'a> {
    pub username: &'a str,
    pub role: &'a str,
    pub id: &'a str,
    pub admin: bool,
}

fn text(body: &Data, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn bounded(body: &Data, key: &str, max: usize) -> Result<Option<String>, DomainError> {
    match text(body, key) {
        Some(value) if value.len() > max => Err(bad_request(
            "damage_field_too_long",
            format!("{key} must be at most {max} characters"),
            Some(json!({ "field": key, "max": max })),
        )),
        value => Ok(value),
    }
}

fn non_negative(body: &Data, key: &str) -> Result<Option<f64>, DomainError> {
    let Some(value) = body.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let number = value.as_f64().ok_or_else(|| {
        bad_request(
            "damage_number_invalid",
            format!("{key} must be a number or null"),
            Some(json!({ "field": key })),
        )
    })?;
    if !number.is_finite() || number < 0.0 {
        return Err(bad_request(
            "damage_number_invalid",
            format!("{key} must be a finite non-negative number"),
            Some(json!({ "field": key })),
        ));
    }
    Ok(Some(number))
}

fn iso(body: &Data, key: &str) -> Result<Option<String>, DomainError> {
    match text(body, key) {
        Some(value) => {
            if parse_timestamp(&value).is_none() {
                return Err(bad_request(
                    "damage_timestamp_invalid",
                    format!("{key} must be an ISO-8601 timestamp"),
                    Some(json!({ "field": key })),
                ));
            }
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

fn location(body: &Data) -> Result<Option<Value>, DomainError> {
    let Some(value) = body.get("location") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(object) = value.as_object() else {
        return Err(bad_request(
            "damage_location_invalid",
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
    if lat.is_some() || lng.is_some() {
        match (lat, lng) {
            (Some(lat), Some(lng))
                if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng) => {}
            _ => {
                return Err(bad_request(
                    "damage_location_invalid",
                    "location needs finite lat/lng within valid ranges",
                    None,
                ))
            }
        }
    }
    Ok(Some(value.clone()))
}

fn evidence(body: &Data) -> Result<Vec<Value>, DomainError> {
    let Some(value) = body.get("evidence") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(bad_request(
            "damage_evidence_invalid",
            "evidence must be an array",
            None,
        ));
    };
    if items.len() > MAX_EVIDENCE {
        return Err(bad_request(
            "damage_evidence_too_large",
            format!("evidence must contain at most {MAX_EVIDENCE} entries"),
            None,
        ));
    }
    Ok(items.clone())
}

pub fn new_assessment(
    id: &str,
    organization_id: &str,
    body: &Data,
    actor: &Actor<'_>,
    now: &str,
) -> Result<DamageAssessment, DomainError> {
    if organization_id.trim().is_empty() {
        return Err(bad_request(
            "damage_organization_required",
            "a damage assessment requires an authoritative organization id",
            None,
        ));
    }
    let event_id = bounded(body, "emergency_event_id", 128)?.ok_or_else(|| {
        bad_request(
            "emergency_event_id_required",
            "emergency_event_id is required",
            None,
        )
    })?;
    let category = text(body, "category")
        .ok_or_else(|| bad_request("damage_category_required", "category is required", None))?;
    if !CATEGORIES.contains(&category.as_str()) {
        return Err(bad_request(
            "damage_category_invalid",
            format!("category must be one of {CATEGORIES:?}"),
            Some(json!({ "allowed": CATEGORIES })),
        ));
    }
    let description = bounded(body, "description", 4_000)?.ok_or_else(|| {
        bad_request(
            "damage_description_required",
            "description is required",
            None,
        )
    })?;
    let confidence = text(body, "confidence").unwrap_or_else(|| "unknown".into());
    if !CONFIDENCE.contains(&confidence.as_str()) {
        return Err(bad_request(
            "damage_confidence_invalid",
            format!("confidence must be one of {CONFIDENCE:?}"),
            None,
        ));
    }
    let quantity = non_negative(body, "quantity")?;
    let estimated_value_vnd = non_negative(body, "estimated_value_vnd")?;
    let unit = bounded(body, "unit", 40)?;
    let reported_at = iso(body, "reported_at")?.or_else(|| Some(now.to_string()));
    let assessed_at = iso(body, "assessed_at")?.or_else(|| Some(now.to_string()));
    let source = body.get("source").cloned();
    if let Some(source) = source.as_ref() {
        if !source.is_object() {
            return Err(bad_request(
                "damage_source_invalid",
                "source must be an object",
                None,
            ));
        }
    }
    // The assessor identity is server-owned. Body-supplied assessor metadata
    // may add an organization/contact label, but it cannot impersonate a
    // different username.
    let mut assessor = body
        .get("assessor")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    assessor.insert("username".into(), json!(actor.username));
    assessor.insert("role".into(), json!(actor.role));
    assessor.insert("actor_id".into(), json!(actor.id));
    let jurisdiction = body
        .get("jurisdiction")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let assessment = DamageAssessment {
        id: id.to_string(),
        organization_id: organization_id.to_string(),
        assessment_code: format!(
            "DMG-{}",
            id.chars()
                .filter(|ch| ch.is_ascii_alphanumeric())
                .rev()
                .take(8)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        ),
        emergency_event_id: event_id,
        category,
        subcategory: bounded(body, "subcategory", 80)?,
        description,
        status: "provisional".into(),
        confidence,
        quantity,
        unit,
        quantity_state: if quantity.is_some() {
            "known".into()
        } else {
            "unknown".into()
        },
        estimated_value_vnd,
        value_state: if estimated_value_vnd.is_some() {
            "known".into()
        } else {
            "unknown".into()
        },
        currency: "VND".into(),
        location: location(body)?,
        jurisdiction,
        reported_at,
        assessed_at,
        source,
        assessor,
        evidence: evidence(body)?,
        supersedes: bounded(body, "supersedes", 128)?,
        superseded_by: None,
        duplicate_of: bounded(body, "duplicate_of", 128)?,
        correction_pending: None,
        version: 1,
        verification: None,
        history: vec![json!({
            "action": "created",
            "at": now,
            "by": actor.username,
            "role": actor.role,
            "quantity_state": if quantity.is_some() { "known" } else { "unknown" },
            "value_state": if estimated_value_vnd.is_some() { "known" } else { "unknown" },
        })],
        created_by: actor.username.to_string(),
        created_by_role: actor.role.to_string(),
        created_at: now.to_string(),
        updated_by: actor.username.to_string(),
        updated_at: now.to_string(),
        metadata: body
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    };
    Ok(assessment)
}

fn require_independent(
    assessment: &DamageAssessment,
    actor: &Actor<'_>,
) -> Result<(), DomainError> {
    if assessment.created_by.eq_ignore_ascii_case(actor.username) && !actor.admin {
        return Err(forbidden(
            "damage_independent_verification_required",
            "the assessor cannot verify or dispute their own assessment",
            Some(json!({ "created_by": assessment.created_by })),
        ));
    }
    Ok(())
}

pub fn verify(
    assessment: &DamageAssessment,
    body: &Data,
    actor: &Actor<'_>,
    now: &str,
) -> Result<DamageAssessment, DomainError> {
    if !matches!(assessment.status.as_str(), "provisional" | "disputed") {
        return Err(conflict(
            "damage_not_verifiable",
            format!("assessment is {}", assessment.status),
            None,
        ));
    }
    require_independent(assessment, actor)?;
    let mut updated = assessment.clone();
    updated.status = "verified".into();
    if updated.history.len() >= MAX_HISTORY {
        return Err(conflict(
            "damage_history_limit",
            "the assessment history limit has been reached",
            Some(json!({ "limit": MAX_HISTORY })),
        ));
    }
    updated.verification = Some(json!({
        "state": "verified",
        "by": actor.username,
        "actor_id": actor.id,
        "role": actor.role,
        "at": now,
        "note": body.get("note").cloned().unwrap_or(Value::Null),
    }));
    updated.history.push(json!({
        "action": "verified",
        "from": assessment.status,
        "to": "verified",
        "at": now,
        "by": actor.username,
        "role": actor.role,
    }));
    updated.updated_by = actor.username.to_string();
    updated.updated_at = now.to_string();
    Ok(updated)
}

pub fn dispute(
    assessment: &DamageAssessment,
    body: &Data,
    actor: &Actor<'_>,
    now: &str,
) -> Result<DamageAssessment, DomainError> {
    if !matches!(assessment.status.as_str(), "provisional" | "verified") {
        return Err(conflict(
            "damage_not_disputable",
            format!("assessment is {}", assessment.status),
            None,
        ));
    }
    require_independent(assessment, actor)?;
    let reason = bounded(body, "reason", 2_000)?.ok_or_else(|| {
        bad_request(
            "damage_dispute_reason_required",
            "disputing an assessment requires a reason",
            None,
        )
    })?;
    let mut updated = assessment.clone();
    updated.status = "disputed".into();
    if updated.history.len() >= MAX_HISTORY {
        return Err(conflict(
            "damage_history_limit",
            "the assessment history limit has been reached",
            Some(json!({ "limit": MAX_HISTORY })),
        ));
    }
    updated.verification = Some(json!({
        "state": "disputed",
        "by": actor.username,
        "actor_id": actor.id,
        "role": actor.role,
        "at": now,
        "reason": reason,
    }));
    updated.history.push(json!({
        "action": "disputed",
        "from": assessment.status,
        "to": "disputed",
        "at": now,
        "by": actor.username,
        "role": actor.role,
        "reason": reason,
    }));
    updated.updated_by = actor.username.to_string();
    updated.updated_at = now.to_string();
    Ok(updated)
}

/// Create a corrected version and return both records: the new assessment and
/// the old record marked `superseded`. The HTTP adapter must write the new
/// record first, then CAS the old one; neither record is deleted.
pub fn correct(
    assessment: &DamageAssessment,
    new_id: &str,
    body: &Data,
    actor: &Actor<'_>,
    now: &str,
) -> Result<(DamageAssessment, DamageAssessment), DomainError> {
    if matches!(assessment.status.as_str(), "superseded" | "archived") {
        return Err(conflict(
            "damage_correction_forbidden",
            format!("assessment is {}", assessment.status),
            None,
        ));
    }
    let reason = bounded(body, "reason", 2_000)?.ok_or_else(|| {
        bad_request(
            "damage_correction_reason_required",
            "a correction requires a reason",
            None,
        )
    })?;
    let mut next = assessment.clone();
    next.id = new_id.to_string();
    next.assessment_code = format!(
        "DMG-{}",
        new_id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .rev()
            .take(8)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    );
    next.version = assessment.version.saturating_add(1);
    next.status = "provisional".into();
    next.supersedes = Some(assessment.id.clone());
    next.superseded_by = None;
    next.correction_pending = None;
    next.duplicate_of = assessment.duplicate_of.clone();
    next.verification = None;
    if let Some(category) = text(body, "category") {
        if !CATEGORIES.contains(&category.as_str()) {
            return Err(bad_request(
                "damage_category_invalid",
                format!("category must be one of {CATEGORIES:?}"),
                None,
            ));
        }
        next.category = category;
    }
    if let Some(description) = bounded(body, "description", 4_000)? {
        next.description = description;
    }
    if body.contains_key("quantity") {
        next.quantity = non_negative(body, "quantity")?;
        next.quantity_state = if next.quantity.is_some() {
            "known".into()
        } else {
            "unknown".into()
        };
    }
    if let Some(unit) = bounded(body, "unit", 40)? {
        next.unit = Some(unit);
    }
    if body.contains_key("estimated_value_vnd") {
        next.estimated_value_vnd = non_negative(body, "estimated_value_vnd")?;
        next.value_state = if next.estimated_value_vnd.is_some() {
            "known".into()
        } else {
            "unknown".into()
        };
    }
    if let Some(confidence) = text(body, "confidence") {
        if !CONFIDENCE.contains(&confidence.as_str()) {
            return Err(bad_request(
                "damage_confidence_invalid",
                format!("confidence must be one of {CONFIDENCE:?}"),
                None,
            ));
        }
        next.confidence = confidence;
    }
    if body.contains_key("location") {
        next.location = location(body)?;
    }
    if let Some(source) = body.get("source") {
        if !source.is_object() {
            return Err(bad_request(
                "damage_source_invalid",
                "source must be an object",
                None,
            ));
        }
        next.source = Some(source.clone());
    }
    if body.contains_key("evidence") {
        next.evidence = evidence(body)?;
    }
    next.reported_at = iso(body, "reported_at")?.or(next.reported_at);
    next.assessed_at = iso(body, "assessed_at")?.or_else(|| Some(now.to_string()));
    next.assessor
        .insert("username".into(), json!(actor.username));
    next.assessor.insert("role".into(), json!(actor.role));
    next.assessor.insert("actor_id".into(), json!(actor.id));
    next.created_by = actor.username.to_string();
    next.created_by_role = actor.role.to_string();
    next.created_at = now.to_string();
    next.updated_by = actor.username.to_string();
    next.updated_at = now.to_string();
    next.history = vec![json!({
        "action": "corrected",
        "supersedes": assessment.id,
        "reason": reason,
        "at": now,
        "by": actor.username,
        "role": actor.role,
        "previous_version": assessment.version,
        "new_version": next.version,
    })];

    let mut previous = assessment.clone();
    previous.status = "superseded".into();
    previous.superseded_by = Some(new_id.to_string());
    previous.history.push(json!({
        "action": "superseded",
        "superseded_by": new_id,
        "reason": reason,
        "at": now,
        "by": actor.username,
        "role": actor.role,
    }));
    previous.updated_by = actor.username.to_string();
    previous.updated_at = now.to_string();
    Ok((next, previous))
}

fn bump(map: &mut Data, field: &str) {
    let value = map.get(field).and_then(Value::as_u64).unwrap_or(0);
    map.insert(field.to_string(), json!(value + 1));
}

fn add(map: &mut Data, field: &str, amount: f64) {
    let value = map.get(field).and_then(Value::as_f64).unwrap_or(0.0);
    map.insert(field.to_string(), json!(value + amount));
}

/// Aggregation over a bounded set of assessments. Superseded, archived and
/// duplicate copies are excluded from the totals; unknown quantities/values
/// are counted separately and never added as zero.
pub fn summary(assessments: &[DamageAssessment], now: &str) -> Value {
    let duplicate_ids: std::collections::HashSet<&str> = assessments
        .iter()
        .filter_map(|assessment| assessment.duplicate_of.as_deref())
        .collect();
    let active: Vec<&DamageAssessment> = assessments
        .iter()
        .filter(|assessment| !matches!(assessment.status.as_str(), "superseded" | "archived"))
        .filter(|assessment| !duplicate_ids.contains(assessment.id.as_str()))
        .collect();
    let mut by_status = Map::new();
    let mut verified_by_category = Map::new();
    let mut provisional_by_category = Map::new();
    let mut disputed = Vec::new();
    let mut unknown_quantity = 0usize;
    let mut unknown_value = 0usize;
    let mut verified_quantity = 0.0f64;
    let mut provisional_quantity = 0.0f64;
    let mut verified_value = 0.0f64;
    let mut provisional_value = 0.0f64;
    for assessment in &active {
        let status_count = by_status
            .get(assessment.status.as_str())
            .and_then(Value::as_u64)
            .unwrap_or(0);
        by_status.insert(assessment.status.clone(), json!(status_count + 1));
        let category = verified_by_category
            .entry(assessment.category.clone())
            .or_insert_with(|| json!({"records": 0, "quantity": 0.0, "value_vnd": 0.0}));
        let provisional = provisional_by_category
            .entry(assessment.category.clone())
            .or_insert_with(|| json!({"records": 0, "quantity": 0.0, "value_vnd": 0.0}));
        match assessment.status.as_str() {
            "verified" => {
                if let Some(map) = category.as_object_mut() {
                    bump(map, "records");
                }
                if let Some(quantity) = assessment.quantity {
                    verified_quantity += quantity;
                    if let Some(map) = category.as_object_mut() {
                        add(map, "quantity", quantity);
                    }
                } else {
                    unknown_quantity += 1;
                }
                if let Some(value) = assessment.estimated_value_vnd {
                    verified_value += value;
                    if let Some(map) = category.as_object_mut() {
                        add(map, "value_vnd", value);
                    }
                } else {
                    unknown_value += 1;
                }
            }
            "provisional" => {
                if let Some(map) = provisional.as_object_mut() {
                    bump(map, "records");
                }
                if let Some(quantity) = assessment.quantity {
                    provisional_quantity += quantity;
                    if let Some(map) = provisional.as_object_mut() {
                        add(map, "quantity", quantity);
                    }
                } else {
                    unknown_quantity += 1;
                }
                if let Some(value) = assessment.estimated_value_vnd {
                    provisional_value += value;
                    if let Some(map) = provisional.as_object_mut() {
                        add(map, "value_vnd", value);
                    }
                } else {
                    unknown_value += 1;
                }
            }
            "disputed" => disputed.push(json!({
                "id": assessment.id,
                "category": assessment.category,
                "quantity": assessment.quantity,
                "estimated_value_vnd": assessment.estimated_value_vnd,
            })),
            _ => {}
        }
    }
    json!({
        "total_active": active.len(),
        "by_status": by_status,
        "verified": {
            "records": active.iter().filter(|assessment| assessment.status == "verified").count(),
            "quantity": verified_quantity,
            "value_vnd": verified_value,
            "by_category": verified_by_category,
        },
        "provisional": {
            "records": active.iter().filter(|assessment| assessment.status == "provisional").count(),
            "quantity": provisional_quantity,
            "value_vnd": provisional_value,
            "by_category": provisional_by_category,
        },
        "disputed": disputed,
        "unknown_quantity_records": unknown_quantity,
        "unknown_value_records": unknown_value,
        "excluded_duplicates": duplicate_ids.len(),
        "computed_at": now,
        "note": "unknown values are not zero and verified/provisional totals are never mixed",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(name: &str, admin: bool) -> Actor<'_> {
        Actor {
            username: name,
            role: if admin { "admin" } else { "operator" },
            id: name,
            admin,
        }
    }

    fn body(value: Value) -> Data {
        value.as_object().cloned().unwrap()
    }

    fn assessment(value: Value) -> DamageAssessment {
        new_assessment(
            "d1",
            "org-a",
            &body(value),
            &actor("assessor-1", false),
            "2026-12-03T00:00:00Z",
        )
        .unwrap()
    }

    #[test]
    fn unknown_quantity_and_value_are_not_zero() {
        let record = assessment(json!({
            "emergency_event_id": "e1",
            "category": "housing",
            "description": "Flooded houses",
            "quantity": null,
            "estimated_value_vnd": null
        }));
        assert_eq!(record.quantity, None);
        assert_eq!(record.quantity_state, "unknown");
        assert_eq!(record.value_state, "unknown");
        let mut known = record.clone();
        known.quantity = Some(0.0);
        known.quantity_state = "known".into();
        assert_ne!(known.quantity, record.quantity);
    }

    #[test]
    fn assessor_cannot_verify_their_own_record_without_admin() {
        let record = assessment(json!({
            "emergency_event_id": "e1",
            "category": "transport",
            "description": "Bridge damage"
        }));
        let err = verify(
            &record,
            &Data::new(),
            &actor("assessor-1", false),
            "2026-12-03T01:00:00Z",
        )
        .unwrap_err();
        assert_eq!(err.code, "damage_independent_verification_required");
        let verified = verify(
            &record,
            &body(json!({ "note": "site checked" })),
            &actor("verifier-1", false),
            "2026-12-03T01:00:00Z",
        )
        .unwrap();
        assert_eq!(verified.status, "verified");
    }

    #[test]
    fn correction_creates_a_new_version_and_marks_the_old_one_superseded() {
        let first = assessment(json!({
            "emergency_event_id": "e1",
            "category": "housing",
            "description": "Ten houses damaged",
            "quantity": 10,
            "unit": "houses"
        }));
        let verified = verify(
            &first,
            &Data::new(),
            &actor("verifier-1", false),
            "2026-12-03T01:00:00Z",
        )
        .unwrap();
        let (next, previous) = correct(
            &verified,
            "d2",
            &body(json!({
                "quantity": 7,
                "description": "Seven houses damaged after re-survey",
                "reason": "duplicate structure counted twice"
            })),
            &actor("assessor-1", false),
            "2026-12-03T02:00:00Z",
        )
        .unwrap();
        assert_eq!(next.id, "d2");
        assert_eq!(next.version, 2);
        assert_eq!(next.supersedes.as_deref(), Some("d1"));
        assert_eq!(next.quantity, Some(7.0));
        assert_eq!(next.status, "provisional");
        assert_eq!(previous.status, "superseded");
        assert_eq!(previous.superseded_by.as_deref(), Some("d2"));
        assert_eq!(previous.quantity, Some(10.0));
        assert!(previous
            .history
            .iter()
            .any(|entry| entry["action"] == "superseded"));
    }

    #[test]
    fn summary_excludes_superseded_and_duplicate_records() {
        let mut first = assessment(json!({
            "emergency_event_id": "e1",
            "category": "housing",
            "description": "Ten houses",
            "quantity": 10,
            "estimated_value_vnd": 1000
        }));
        first.status = "verified".into();
        let mut duplicate = first.clone();
        duplicate.id = "dup".into();
        duplicate.duplicate_of = Some("d1".into());
        duplicate.quantity = Some(10.0);
        let mut superseded = first.clone();
        superseded.id = "old".into();
        superseded.status = "superseded".into();
        superseded.quantity = Some(100.0);
        let mut unknown = assessment(json!({
            "emergency_event_id": "e1",
            "category": "housing",
            "description": "Unknown houses",
            "quantity": null
        }));
        unknown.id = "unknown".into();
        let value = summary(
            &[first, duplicate, superseded, unknown],
            "2026-12-03T00:00:00Z",
        );
        assert_eq!(value["total_active"], 2);
        assert_eq!(value["verified"]["records"], 1);
        assert_eq!(value["verified"]["quantity"], 10.0);
        assert_eq!(value["verified"]["value_vnd"], 1000.0);
        assert_eq!(value["unknown_quantity_records"], 1);
        assert_eq!(value["excluded_duplicates"], 1);
    }
}
