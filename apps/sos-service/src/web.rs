// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Axum request/response helpers shared by all SOS handlers.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{Map, Value};

use crate::domain::cap_profile::{CONTEXT_URL, SCHEMA_URL};
use crate::error::{ApiError, ApiResult};

pub const DEFAULT_BODY_LIMIT: usize = 4 * 1024 * 1024;
pub const PDDL_LICENSE_ID: &str = "PDDL-1.0";
pub const PDDL_LICENSE_URL: &str = "https://opendatacommons.org/licenses/pddl/1.0/";
pub const NGSI_LD_CORE_CONTEXT: &str =
    "https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.9.jsonld";

pub fn with_pddl_headers(mut response: Response, include_jsonld_context_link: bool) -> Response {
    let headers = response.headers_mut();
    headers.insert("x-data-license", HeaderValue::from_static(PDDL_LICENSE_ID));
    headers.insert("x-lds-license", HeaderValue::from_static(PDDL_LICENSE_ID));
    let link = if include_jsonld_context_link {
        format!(
            "<{PDDL_LICENSE_URL}>; rel=\"license\", <{CONTEXT_URL}>; rel=\"http://www.w3.org/ns/json-ld#context\"; type=\"application/ld+json\""
        )
    } else {
        format!("<{PDDL_LICENSE_URL}>; rel=\"license\"")
    };
    let link = format!("{link}, <{SCHEMA_URL}>; rel=\"describedby\"; type=\"application/schema+json\"");
    if let Ok(value) = HeaderValue::from_str(&link) {
        headers.insert(header::LINK, value);
    }
    response
}

fn parse_accept_q(accept: &str, target: &str) -> Option<f64> {
    let mut best: Option<f64> = None;
    for part in accept.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut segments = part.split(';').map(str::trim);
        let media = segments.next().unwrap_or("").to_ascii_lowercase();
        let matches = media == target || media == "*/*";
        if !matches {
            continue;
        }
        let mut q = 1.0_f64;
        for seg in segments {
            if let Some(raw_q) = seg.strip_prefix("q=") {
                if let Ok(parsed) = raw_q.trim().parse::<f64>() {
                    if parsed.is_finite() {
                        q = parsed;
                    }
                }
            }
        }
        if media == target {
            best = Some(best.map_or(q, |prev| prev.max(q)));
        } else if best.is_none() {
            best = Some(q * 0.5);
        }
    }
    best
}

pub fn prefers_plain_json(accept: Option<&str>) -> bool {
    let Some(raw) = accept.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let q_ld = parse_accept_q(raw, "application/ld+json").unwrap_or(0.0);
    let q_json = parse_accept_q(raw, "application/json").unwrap_or(0.0);
    q_json > q_ld
}

fn strip_context_recursive(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("@context");
        }
        Value::Array(items) => {
            for item in items {
                strip_context_recursive(item);
            }
        }
        _ => {}
    }
}

pub fn ngsi_ld_response(
    mut value: Value,
    accept: Option<&str>,
    total: Option<i64>,
    cache: bool,
) -> Response {
    let plain_json = prefers_plain_json(accept);
    if plain_json {
        strip_context_recursive(&mut value);
    }
    let body = serde_json::to_vec(&value).unwrap_or_else(|_| b"[]".to_vec());
    let mut response = Response::new(axum::body::Body::from(body));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(if plain_json {
            "application/json; charset=utf-8"
        } else {
            "application/ld+json; charset=utf-8"
        }),
    );
    headers.insert("x-lds-context", HeaderValue::from_static(CONTEXT_URL));
    if let Some(count) = total {
        let count_str = count.max(0).to_string();
        if let Ok(v) = HeaderValue::from_str(&count_str) {
            headers.insert("ngsild-results-count", v.clone());
            headers.insert("x-total-count", v);
        }
    }
    if cache {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=30, stale-while-revalidate=120"),
        );
    }
    with_pddl_headers(response, true)
}

pub fn ngsi_ld_problem(status: StatusCode, error_type: &str, title: &str, detail: &str) -> Response {
    let body = serde_json::to_vec(&serde_json::json!({
        "type": format!("https://uri.etsi.org/ngsi-ld/errors/{error_type}"),
        "title": title,
        "status": status.as_u16(),
        "detail": detail,
    }))
    .unwrap_or_else(|_| b"{}".to_vec());
    let mut response = Response::new(axum::body::Body::from(body));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json; charset=utf-8"),
    );
    response
}

pub async fn raw_body(req: Request, limit: usize) -> ApiResult<(Bytes, axum::http::HeaderMap, axum::http::Uri)> {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, limit)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", "The request body is too large."))?;
    Ok((bytes, parts.headers, parts.uri))
}

pub async fn json_body(req: Request, limit: usize) -> ApiResult<(Map<String, Value>, axum::http::HeaderMap, axum::http::Uri)> {
    let (bytes, headers, uri) = raw_body(req, limit).await?;
    if bytes.is_empty() {
        return Ok((Map::new(), headers, uri));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        ApiError::bad_request(
            "invalid_json",
            "The request body must be a JSON object.",
        )
    })?;
    match value {
        Value::Object(map) => Ok((map, headers, uri)),
        _ => Err(ApiError::bad_request(
            "request_body_must_be_an_object",
            "The request body must be a JSON object.",
        )),
    }
}

pub fn query_map(uri: &axum::http::Uri) -> HashMap<String, String> {
    let mut values = HashMap::new();
    if let Some(query) = uri.query() {
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            values.insert(key.into_owned(), value.into_owned());
        }
    }
    values
}

pub fn json_response(value: Value) -> Response {
    (StatusCode::OK, Json(value)).into_response()
}

pub fn status_json(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

pub fn created(value: Value) -> Response {
    status_json(StatusCode::CREATED, value)
}

pub fn accepted(value: Value) -> Response {
    status_json(StatusCode::ACCEPTED, value)
}

pub fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub fn text_response(content_type: &str, body: String) -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, content_type.to_string())],
        body,
    )
        .into_response()
}

pub fn send_record(data: Map<String, Value>) -> Response {
    let version = data.get("record_version").and_then(Value::as_i64);
    let mut response = json_response(Value::Object(data));
    if let Some(version) = version {
        if let Ok(value) = HeaderValue::from_str(&format!("\"{version}\"")) {
            response.headers_mut().insert(header::ETAG, value);
        }
        if let Ok(value) = HeaderValue::from_str(&version.to_string()) {
            response.headers_mut().insert("x-record-version", value);
        }
    }
    response
}

pub fn bool_value(value: Option<&Value>) -> Option<bool> {
    let value = value?;
    if let Some(value) = value.as_bool() {
        return Some(value);
    }
    match value.as_str()?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub fn string_value(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() {
                None
            } else {
                Some(text.to_string())
            }
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(boolean) => Some(boolean.to_string()),
        _ => None,
    }
}

pub fn required_string(body: &Map<String, Value>, field: &str) -> Result<String, ApiError> {
    string_value(body.get(field)).ok_or_else(|| {
        ApiError::bad_request(
            format!("field_required:{field}"),
            format!("{field} is required."),
        )
    })
}

pub fn as_object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

pub fn ensure_object(value: Value, code: &str) -> Result<Map<String, Value>, ApiError> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(ApiError::bad_request(code, "Expected a JSON object.")),
    }
}
