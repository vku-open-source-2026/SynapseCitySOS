// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC

use std::sync::LazyLock;

use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub const FIELD: &str = "cap_alert";
pub const TERM: &str = "capAlert";
pub const SCHEMA_URL: &str =
    "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/cap-alert.schema.json";
pub const CONTEXT_URL: &str = "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld";
pub const IRI: &str = "https://sos.synapsecity.sbs/vocab/capAlert";
pub const SCHEMA: &str = include_str!("cap-alert.schema.json");

static VALIDATOR: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let schema = serde_json::from_str(SCHEMA).expect("bundled CAP JSON Schema is valid JSON");
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("bundled CAP JSON Schema compiles")
});

static FORWARD_WINDOW: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)^\s*(?:🚨\s*)?(?:\[cảnh báo nguy cơ\]\s*:\s*)?trong\s+([0-9]{1,2})\s+giờ\s+tới\b",
    )
    .expect("forecast prefix pattern is valid")
});

fn text<'a>(data: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    data.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn date(value: Option<&Value>) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(value?.as_str()?).ok()
}

fn fields<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn geo_pair(value: &str) -> Option<(f64, f64)> {
    let (lat, lon) = value.split_once(',')?;
    let lat = lat.parse().ok()?;
    let lon = lon.parse().ok()?;
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

pub fn validate(alert: &Value) -> Result<(), String> {
    VALIDATOR
        .validate(alert)
        .map_err(|error| format!("CAP schema violation at {}", error.instance_path))?;
    let sent = date(alert.get("sent"));
    for reference in fields(alert, "references") {
        if reference.get("sender") == alert.get("sender")
            && reference.get("identifier") == alert.get("identifier")
        {
            return Err("A CAP message cannot reference itself.".into());
        }
        if date(reference.get("sent"))
            .zip(sent)
            .is_some_and(|(reference_sent, sent)| reference_sent > sent)
        {
            return Err("CAP references cannot point to future messages.".into());
        }
    }
    for info in fields(alert, "info") {
        let effective = date(info.get("effective")).or(sent);
        if date(info.get("expires"))
            .zip(effective)
            .is_some_and(|(expiry, start)| expiry <= start)
        {
            return Err("CAP expires must follow effective.".into());
        }
        for area in fields(info, "area") {
            for polygon in fields(area, "polygon").filter_map(Value::as_str) {
                let points = polygon
                    .split_whitespace()
                    .map(geo_pair)
                    .collect::<Option<Vec<_>>>();
                if !points
                    .is_some_and(|points| points.len() >= 4 && points.first() == points.last())
                {
                    return Err(
                        "A CAP polygon requires at least four valid coordinates and a closed ring."
                            .into(),
                    );
                }
            }
            for circle in fields(area, "circle").filter_map(Value::as_str) {
                let parts: Vec<_> = circle.split_whitespace().collect();
                if !matches!(parts.as_slice(), [point, radius] if geo_pair(point).is_some()
                    && radius.parse::<f64>().is_ok_and(|radius| radius.is_finite() && radius >= 0.0))
                {
                    return Err(
                        "A CAP circle requires valid coordinates and a radius in kilometers."
                            .into(),
                    );
                }
            }
            if area
                .get("altitude")
                .and_then(Value::as_f64)
                .zip(area.get("ceiling").and_then(Value::as_f64))
                .is_some_and(|(altitude, ceiling)| ceiling < altitude)
            {
                return Err("CAP ceiling must be at or above altitude.".into());
            }
        }
    }
    Ok(())
}

fn legacy_expiry(row: &Map<String, Value>) -> Option<DateTime<FixedOffset>> {
    date(row.get("expires_at")).or_else(|| {
        if text(row, "source") != Some("nchmf") {
            return None;
        }
        let hours = FORWARD_WINDOW
            .captures(text(row, "description")?)?
            .get(1)?
            .as_str()
            .parse::<i64>()
            .ok()
            .filter(|hours| *hours > 0)?;
        date(row.get("published_at"))?.checked_add_signed(Duration::hours(hours))
    })
}

/// Apply proven expiry to the read model without changing source records.
pub fn apply_expiry(row: &mut Map<String, Value>, now: DateTime<Utc>) {
    let expiry = row
        .get(FIELD)
        .and_then(|alert| {
            if alert.get("status").and_then(Value::as_str) != Some("Actual")
                || validate(alert).is_err()
            {
                return None;
            }
            // Different CAP info blocks can expire at different times. An alert
            // stays active while any block remains valid or has no stated end.
            let mut latest = None;
            for info in fields(alert, "info") {
                let expiry = date(info.get("expires"))?;
                latest = Some(latest.map_or(expiry, |previous: DateTime<FixedOffset>| {
                    previous.max(expiry)
                }));
            }
            latest
        })
        .or_else(|| legacy_expiry(row));
    if let Some(expiry) = expiry {
        row.insert("expires_at".into(), json!(expiry.to_rfc3339()));
        let status = row.get("status").and_then(Value::as_str);
        if expiry <= now
            && !matches!(
                status,
                Some("canceled" | "cancelled" | "resolved" | "archived")
            )
        {
            row.insert("status".into(), json!("expired"));
            row.insert("is_active".into(), json!(false));
        }
    }
}

pub fn alert_for(row: &Map<String, Value>, id: &str) -> Value {
    if let Some(alert) = row.get(FIELD).filter(|alert| validate(alert).is_ok()) {
        return alert.clone();
    }

    let source = text(row, "source");
    let event_type = text(row, "event_type");
    let category = match event_type {
        Some("landslide" | "earthquake") => "Geo",
        Some("flood" | "storm" | "rain" | "drought" | "heat" | "cold") => "Met",
        Some("fire") => "Fire",
        Some("pollution") => "Env",
        Some("epidemic") => "Health",
        Some("traffic") => "Transport",
        Some("outage") => "Infra",
        _ => "Other",
    };
    let identifier = Sha256::digest(id.as_bytes());
    let published_at = date(row.get("published_at"));
    let mut info = json!({
        "category": [category],
        "event": text(row, "title").or(event_type).unwrap_or("HazardAlert"),
        "urgency": "Unknown",
        "severity": "Unknown",
        "certainty": "Unknown",
    });
    if let Some(headline) = text(row, "title") {
        info["headline"] = json!(headline);
    }
    if matches!(source, Some("nchmf" | "vndms")) {
        info["language"] = json!("vi-VN");
    }
    // A legacy list of provinces or a point used for map display does not
    // establish the warning area of an official alert.
    if let Some(expiry) =
        legacy_expiry(row).filter(|expiry| published_at.is_none_or(|start| *expiry > start))
    {
        info["expires"] = json!(expiry.to_rfc3339());
    }
    if let Some(url) = text(row, "url")
        .and_then(|value| url::Url::parse(value).ok())
        .filter(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
    {
        info["web"] = json!(url.as_str());
    }

    let mut alert = json!({
        "identifier": format!("sos-{identifier:x}"),
        "sender": "sos.synapsecity.sbs",
        "status": "Draft",
        "msgType": "Alert",
        "scope": "Public",
        "info": [info],
    });
    if let Some(source) = source {
        alert["source"] = json!(source);
    }
    if let Some(sent) = published_at {
        alert["sent"] = json!(sent.to_rfc3339());
    }
    alert
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_legacy_nchmf_as_draft_with_source_window_and_no_inferred_area() {
        let record = json!({
            "source": "nchmf",
            "url": "https://kttv.gov.vn/example",
            "published_at": "2026-12-07T12:20:00Z",
            "title": "Cảnh báo lũ quét tại Gia Lai",
            "event_type": "landslide",
            "description": "🚨 [Cảnh báo nguy cơ]: Trong 6 giờ tới, cảnh báo tại Gia Lai.",
            "provinces": ["Hà Nội", "Gia Lai", "Sơn La"],
            "geometry": { "type": "Point", "coordinates": [108.2, 14.1] },
            "severity": "medium",
        });
        let alert = alert_for(record.as_object().unwrap(), "nchmf-1");
        assert_eq!(alert["status"], "Draft");
        assert_eq!(alert["info"][0]["category"], json!(["Geo"]));
        assert_eq!(alert["info"][0]["severity"], "Unknown");
        assert_eq!(alert["info"][0]["urgency"], "Unknown");
        assert_eq!(alert["info"][0]["certainty"], "Unknown");
        assert_eq!(alert["info"][0]["expires"], "2026-12-07T18:20:00+00:00");
        assert!(!alert["info"][0].as_object().unwrap().contains_key("area"));
        assert!(validate(&alert).is_ok());
    }

    #[test]
    fn read_projection_expires_legacy_nchmf_without_changing_a_future_warning() {
        let mut row = json!({
            "source": "nchmf",
            "published_at": "2026-12-08T06:00:00Z",
            "description": "[Cảnh báo nguy cơ]: Trong 6 giờ tới, cảnh báo tại Gia Lai.",
            "status": "active",
            "is_active": true,
        })
        .as_object()
        .unwrap()
        .clone();
        let before = "2026-12-08T11:59:59Z".parse().unwrap();
        let expires = "2026-12-08T12:00:00Z".parse().unwrap();
        apply_expiry(&mut row, before);
        assert_eq!(row["status"], "active");
        assert_eq!(row["expires_at"], "2026-12-08T12:00:00+00:00");
        apply_expiry(&mut row, expires);
        assert_eq!(row["status"], "expired");
        assert_eq!(row["is_active"], false);
    }

    #[test]
    fn projects_a_sparse_legacy_row_without_inventing_sent_or_expires() {
        let record = json!({
            "title": "Flood",
            "observed_at": "2026-12-08T10:00:00Z",
            "geometry": { "type": "Point", "coordinates": [108.2, 14.1] }
        });
        let alert = alert_for(record.as_object().unwrap(), "sample");
        assert!(alert.get("sent").is_none());
        assert!(alert["info"][0].get("expires").is_none());
        assert!(validate(&alert).is_ok());
    }

    #[test]
    fn validates_structured_alerts_and_does_not_expose_private_or_invalid_input() {
        let mut input = json!({
            "identifier": "sos-update-2",
            "sender": "alerts.example.org",
            "sent": "2026-12-08T12:00:00Z",
            "status": "Test",
            "msgType": "Update",
            "scope": "Public",
            "references": [{"identifier":"sos-update-1","sender":"alerts.example.org","sent":"2026-12-08T11:00:00Z"}],
            "info": [{
                "category": ["Geo"], "event": "Flood",
                "urgency": "Immediate", "severity": "Severe", "certainty": "Observed",
                "expires": "2026-12-08T14:00:00Z",
                "area": [{
                    "areaDesc": "Trial area",
                    "polygon": ["14,108 14,108.2 14.2,108 14,108"]
                }]
            }]
        });
        assert!(validate(&input).is_ok());
        let with = |alert: &Value| {
            alert_for(
                json!({"cap_alert": alert}).as_object().unwrap(),
                "test-hazard",
            )
        };
        assert_eq!(with(&input), input);
        let mut invalid = input.clone();
        invalid.as_object_mut().unwrap().remove("references");
        assert!(validate(&invalid).is_err());
        invalid = input.clone();
        invalid["info"][0]["area"][0]["polygon"][0] = json!("14,108 14,108.2 14.2,108 14,109");
        assert!(validate(&invalid).is_err());
        input["scope"] = json!("Private");
        assert_eq!(with(&input)["status"], "Draft");
        assert_ne!(with(&input)["sender"], input["sender"]);
    }
}
