// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Deterministic alert classification and incident-fusion helpers.
//!
//! These functions are intentionally free of model calls. An uncertain but
//! severe report stays visible: certainty lowers confidence, it never erases
//! the safety signal. Incident fusion is conservative and always explains why
//! observations were grouped or left apart.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::domain::filters::parse_timestamp;

pub const URGENCIES: &[&str] = &["low", "medium", "high", "critical"];
pub const SEVERITIES: &[&str] = &["minor", "moderate", "severe", "catastrophic"];
pub const CERTAINTIES: &[&str] = &["unknown", "low", "medium", "high", "confirmed"];
pub const ACTIONABILITY: &[&str] = &["monitor", "assess", "respond", "evacuate"];

fn text(input: &Value, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or("").trim().to_lowercase()
}

fn number(input: &Value, key: &str) -> Option<f64> {
    input.get(key).and_then(Value::as_f64).filter(|value| value.is_finite() && *value >= 0.0)
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// Severity score from structured hints and hazard language. Vietnamese and
/// English terms are both recognized because operational reports arrive in
/// either language; the score never depends on an LLM.
pub fn severity_score(input: &Value) -> (u8, Vec<String>) {
    let mut score = 1u8;
    let mut reasons = Vec::new();
    if let Some(hint) = input.get("severity").and_then(Value::as_str) {
        match hint.to_lowercase().as_str() {
            "catastrophic" => { score = score.max(4); reasons.push("severity:catastrophic".into()); }
            "severe" => { score = score.max(3); reasons.push("severity:severe".into()); }
            "moderate" => { score = score.max(2); reasons.push("severity:moderate".into()); }
            "minor" => { score = score.max(1); reasons.push("severity:minor".into()); }
            _ => {}
        }
    }
    let body = format!("{} {}", text(input, "description"), text(input, "title"));
    let critical_terms = [
        "casualt", "fatal", "dead", "death", "collapse", "trapped", "missing",
        "thương vong", "tử vong", "thiệt mạng", "sập", "mắc kẹt", "mất tích",
        "hospital", "bệnh viện", "school collapse", "trường học sập",
    ];
    let severe_terms = [
        "evacuat", "flood", "landslide", "storm", "fire", "dam break", "rescue",
        "sơ tán", "lũ", "lụt", "ngập", "sạt lở", "bão", "cháy", "vỡ đập", "cứu hộ",
        "road cut", "chia cắt", "mất điện", "power outage", "water supply",
    ];
    if contains_any(&body, &critical_terms) {
        score = score.max(4);
        reasons.push("keyword:life_safety".into());
    } else if contains_any(&body, &severe_terms) {
        score = score.max(3);
        reasons.push("keyword:hazard_impact".into());
    }
    let exposure = number(input, "population_exposure").unwrap_or(0.0);
    if exposure >= 1_000.0 {
        score = score.max(3);
        reasons.push("exposure:1000+".into());
    }
    if exposure >= 10_000.0 {
        score = score.max(4);
        reasons.push("exposure:10000+".into());
    }
    (score, reasons)
}

pub fn severity_name(score: u8) -> &'static str {
    match score {
        score if score >= 4 => "catastrophic",
        3 => "severe",
        2 => "moderate",
        _ => "minor",
    }
}

pub fn certainty_score(input: &Value) -> (u8, Vec<String>) {
    let mut score = 2u8;
    let mut reasons = Vec::new();
    if let Some(hint) = input.get("certainty").and_then(Value::as_str) {
        match hint.to_lowercase().as_str() {
            "confirmed" => { score = 5; reasons.push("certainty:confirmed".into()); }
            "high" => { score = 4; reasons.push("certainty:high".into()); }
            "medium" => { score = 3; reasons.push("certainty:medium".into()); }
            "low" => { score = 2; reasons.push("certainty:low".into()); }
            "unknown" => { score = 1; reasons.push("certainty:unknown".into()); }
            _ => {}
        }
    } else {
        let source_type = text(input, "source_type");
        match source_type.as_str() {
            "official" | "authoritative" | "verified" => { score = 4; reasons.push("source:official".into()); }
            "sensor" | "iot" => { score = 3; reasons.push("source:sensor".into()); }
            "social" | "unofficial" | "citizen" => { score = 2; reasons.push("source:unofficial".into()); }
            _ => { score = 1; reasons.push("source:unknown".into()); }
        }
    }
    if input.get("corroborating_sources").and_then(Value::as_u64).unwrap_or(0) >= 2 {
        score = (score + 1).min(5);
        reasons.push("corroboration:multiple".into());
    }
    (score, reasons)
}

pub fn certainty_name(score: u8) -> &'static str {
    match score {
        5 => "confirmed",
        4 => "high",
        3 => "medium",
        2 => "low",
        _ => "unknown",
    }
}

pub fn urgency_for(severity: u8, certainty: u8, exposure: f64) -> &'static str {
    // A severe report with low certainty is still urgent enough to verify. It
    // is never silently downgraded to "low".
    if severity >= 4 || (severity >= 3 && certainty >= 3) || exposure >= 10_000.0 {
        return "critical";
    }
    if severity >= 3 || (severity >= 2 && certainty >= 3) || exposure >= 1_000.0 {
        return "high";
    }
    if severity >= 2 || certainty >= 3 {
        return "medium";
    }
    "low"
}

pub fn actionability_for(severity: u8, certainty: u8, urgency: &str) -> &'static str {
    if severity >= 4 && certainty >= 3 && urgency == "critical" {
        return "evacuate";
    }
    if urgency == "critical" || urgency == "high" {
        return "respond";
    }
    if certainty <= 2 {
        return "assess";
    }
    "monitor"
}

#[derive(Clone, Debug, Default)]
pub struct Classification {
    pub urgency: String,
    pub severity: String,
    pub certainty: String,
    pub actionability: String,
    pub requires_verification: bool,
    pub reasons: Vec<String>,
    pub official_risk_level: Option<String>,
}

/// Classify one report on independent dimensions. The official risk level is
/// copied, never overwritten, so an internal priority cannot masquerade as an
/// official warning.
pub fn classify(input: &Value) -> Classification {
    let (severity, mut reasons) = severity_score(input);
    let (certainty, certainty_reasons) = certainty_score(input);
    reasons.extend(certainty_reasons);
    let exposure = number(input, "population_exposure").unwrap_or(0.0);
    let urgency = urgency_for(severity, certainty, exposure).to_string();
    let actionability = actionability_for(severity, certainty, &urgency).to_string();
    let official_risk_level = input.get("official_risk_level").and_then(Value::as_str).map(str::to_string);
    if official_risk_level.is_some() {
        reasons.push("official_risk_level:preserved".into());
    }
    let requires_verification = certainty <= 2 || official_risk_level.is_none() && text(input, "source_type") != "official";
    Classification {
        urgency,
        severity: severity_name(severity).into(),
        certainty: certainty_name(certainty).into(),
        actionability,
        requires_verification,
        reasons,
        official_risk_level,
    }
}

fn tokens(input: &Value) -> HashSet<String> {
    let body = format!("{} {}", text(input, "title"), text(input, "description"));
    body.split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.chars().count() >= 3)
        .map(str::to_string)
        .collect()
}

fn jaccard(left: &HashSet<String>, right: &HashSet<String>) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(right).count() as f64;
    let union = left.union(right).count() as f64;
    intersection / union
}

fn lat_lng(input: &Value) -> Option<(f64, f64)> {
    let location = input.get("location")?;
    let lat = location.get("lat").or_else(|| location.get("latitude")).and_then(Value::as_f64)?;
    let lng = location.get("lng").or_else(|| location.get("longitude")).and_then(Value::as_f64)?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
        return None;
    }
    Some((lat, lng))
}

/// Great-circle distance in metres, bounded to avoid overflow during fusion.
pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let radius = 6_371_000.0;
    let lat1 = a.0.to_radians();
    let lat2 = b.0.to_radians();
    let delta_lat = (b.0 - a.0).to_radians();
    let delta_lng = (b.1 - a.1).to_radians();
    let h = (delta_lat / 2.0).sin().powi(2)
        + lat1.cos() * lat2.cos() * (delta_lng / 2.0).sin().powi(2);
    2.0 * radius * h.sqrt().min(1.0).asin()
}

fn timestamp(input: &Value) -> Option<i64> {
    ["observed_at", "reported_at", "created_at", "ingested_at"]
        .iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str).and_then(parse_timestamp))
}

/// Fuse observations into incident clusters.
///
/// Two observations join only when they share a hazard type and at least one
/// strong signal: the same source plus temporal/geographic proximity, or high
/// textual similarity within the time window. Proximity alone never merges two
/// incidents, because two distinct emergencies can occur on the same street.
pub fn fuse(observations: &[Value], window_minutes: i64, radius_m: f64) -> Value {
    let window_ms = window_minutes.max(1) * 60_000;
    let radius = radius_m.max(1.0);
    let mut parent: Vec<usize> = (0..observations.len()).collect();
    fn find(parent: &mut [usize], index: usize) -> usize {
        let mut root = index;
        while parent[root] != root {
            root = parent[root];
        }
        let mut current = index;
        while parent[current] != current {
            let next = parent[current];
            parent[current] = root;
            current = next;
        }
        root
    }
    let mut links: Vec<Value> = Vec::new();
    let token_sets: Vec<HashSet<String>> = observations.iter().map(tokens).collect();
    let mut distinct_nearby = Vec::new();
    for left in 0..observations.len() {
        for right in (left + 1)..observations.len() {
            let a = &observations[left];
            let b = &observations[right];
            let hazard_a = text(a, "hazard_type");
            let hazard_b = text(b, "hazard_type");
            if hazard_a.is_empty() || hazard_a != hazard_b {
                continue;
            }
            let time_gap = match (timestamp(a), timestamp(b)) {
                (Some(a_time), Some(b_time)) => (a_time - b_time).abs(),
                _ => i64::MAX,
            };
            let in_time = time_gap <= window_ms;
            let distance = match (lat_lng(a), lat_lng(b)) {
                (Some(a_point), Some(b_point)) => distance_m(a_point, b_point),
                _ => f64::MAX,
            };
            let in_distance = distance <= radius;
            let source_a = text(a, "source_id");
            let source_b = text(b, "source_id");
            let same_source = !source_a.is_empty() && source_a == source_b;
            let similarity = jaccard(&token_sets[left], &token_sets[right]);
            let same_incident_ref = match (a.get("incident_id").and_then(Value::as_str), b.get("incident_id").and_then(Value::as_str)) {
                (Some(a_id), Some(b_id)) => a_id == b_id,
                _ => false,
            };
            let merge = same_incident_ref
                || (in_time && same_source && in_distance)
                || (in_time && similarity >= 0.5)
                || (in_time && in_distance && similarity >= 0.35);
            if merge {
                let left_root = find(&mut parent, left);
                let right_root = find(&mut parent, right);
                if left_root != right_root {
                    parent[right_root] = left_root;
                }
                links.push(json!({
                    "left": a.get("id").cloned().unwrap_or(Value::Null),
                    "right": b.get("id").cloned().unwrap_or(Value::Null),
                    "reason": if same_incident_ref {"incident_reference"}
                        else if in_time && same_source && in_distance {"same_source_time_place"}
                        else if in_time && similarity >= 0.5 {"content_similarity"}
                        else {"proximity_and_similarity"},
                    "time_gap_minutes": if time_gap == i64::MAX { Value::Null } else { json!(time_gap / 60_000) },
                    "distance_m": if distance == f64::MAX { Value::Null } else { json!(distance.round() as i64) },
                    "similarity": (similarity * 100.0).round() / 100.0,
                }));
            } else if in_time && in_distance && hazard_a == hazard_b {
                distinct_nearby.push(json!({
                    "left": a.get("id").cloned().unwrap_or(Value::Null),
                    "right": b.get("id").cloned().unwrap_or(Value::Null),
                    "reason": "nearby_but_distinct",
                    "distance_m": if distance == f64::MAX { Value::Null } else { json!(distance.round() as i64) },
                    "similarity": (similarity * 100.0).round() / 100.0,
                }));
            }
        }
    }
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..observations.len() {
        let root = find(&mut parent, index);
        clusters.entry(root).or_default().push(index);
    }
    let mut cluster_values: Vec<Value> = clusters.into_values().map(|members| {
        let ids: Vec<Value> = members.iter().filter_map(|index| observations[*index].get("id").cloned()).collect();
        let hazard_types: HashSet<String> = members.iter().map(|index| text(&observations[*index], "hazard_type")).filter(|v| !v.is_empty()).collect();
        let has_verified = members.iter().any(|index| text(&observations[*index], "status") == "verified" || text(&observations[*index], "certainty") == "confirmed");
        json!({
            "observation_ids": ids,
            "size": members.len(),
            "hazard_types": hazard_types,
            "contains_verified_observation": has_verified,
        })
    }).collect();
    cluster_values.sort_by(|left, right| right["size"].as_u64().unwrap_or(0).cmp(&left["size"].as_u64().unwrap_or(0)));
    json!({
        "clusters": cluster_values,
        "links": links,
        "nearby_distinct": distinct_nearby,
        "window_minutes": window_minutes,
        "radius_m": radius_m,
        "note": "deterministic fusion proposal; a human can correct any association",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn severe_low_certainty_report_stays_visible() {
        let classification = classify(&json!({
            "description": "Có thương vong, nhiều người mắc kẹt sau sạt lở",
            "source_type": "social",
            "certainty": "low"
        }));
        assert_eq!(classification.severity, "catastrophic");
        assert_eq!(classification.certainty, "low");
        assert_eq!(classification.urgency, "critical");
        assert!(classification.requires_verification);
    }

    #[test]
    fn official_risk_level_is_preserved_separately() {
        let classification = classify(&json!({
            "description": "Bão mạnh",
            "source_type": "official",
            "official_risk_level": "level-3",
            "severity": "severe"
        }));
        assert_eq!(classification.official_risk_level.as_deref(), Some("level-3"));
        assert!(!classification.requires_verification);
    }

    #[test]
    fn duplicate_observations_fuse_but_nearby_distinct_events_do_not() {
        let observations = vec![
            json!({"id":"a","hazard_type":"flood","title":"Ngập đường Nguyễn Trãi","description":"Nước ngập sâu trên đường Nguyễn Trãi","source_id":"social-1","observed_at":"2026-12-03T10:00:00.000Z","location":{"lat":10.0,"lng":106.0}}),
            json!({"id":"b","hazard_type":"flood","title":"Ngập đường Nguyễn Trãi","description":"Nước ngập sâu trên đường Nguyễn Trãi","source_id":"social-2","observed_at":"2026-12-03T10:05:00.000Z","location":{"lat":10.0001,"lng":106.0001}}),
            json!({"id":"c","hazard_type":"flood","title":"Cháy nhà dân","description":"Cháy nhà dân gần đó","source_id":"social-3","observed_at":"2026-12-03T10:06:00.000Z","location":{"lat":10.0002,"lng":106.0002}}),
        ];
        let fused = fuse(&observations, 30, 500.0);
        assert_eq!(fused["clusters"].as_array().unwrap().len(), 2, "{fused}");
        assert!(fused["nearby_distinct"].as_array().unwrap().len() >= 1);
        assert!(fused["links"].as_array().unwrap().len() >= 1);
    }

    #[test]
    fn distance_is_bounded_and_reasonable() {
        let distance = distance_m((10.0, 106.0), (10.0, 106.0));
        assert!(distance < 0.001);
        let one_km = distance_m((10.0, 106.0), (10.009, 106.0));
        assert!((one_km - 1000.0).abs() < 20.0, "{one_km}");
    }
}
