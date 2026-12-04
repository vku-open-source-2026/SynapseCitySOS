// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Authoritative resource reservation, release and compensation.
//!
//! Every state change here goes through the Tier-2 protected mutation
//! capability, which commits the record and its reconstructable audit row
//! atomically in Tier 1. Resource status is the single linearization point for
//! contention: a reservation is a compare-and-set on `status=available`, so two
//! concurrent requests cannot both reserve the same unit.

use axum::response::Response;
use serde_json::{json, Map, Value};

use crate::auth;
use crate::error::{ApiError, ApiResult};
use crate::routes::Ctx;
use crate::tier2;
use crate::web;

fn required_string(body: &Map<String, Value>, key: &str, max: usize) -> ApiResult<String> {
    let value = body
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("field_required", format!("{key} is required")))?;
    if value.chars().count() > max {
        return Err(ApiError::bad_request(
            "field_too_long",
            format!("{key} exceeds {max} characters"),
        ));
    }
    Ok(value.to_string())
}

fn required_version(ctx: &Ctx<'_>) -> ApiResult<i64> {
    tier2::requested_version(ctx.headers, Some(ctx.body))?.ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::PRECONDITION_REQUIRED,
            "resource_version_required",
            "Send If-Match or expected_version for an authoritative resource mutation.",
        )
    })
}

fn apply_patch(record: &Map<String, Value>, patch: Map<String, Value>) -> Map<String, Value> {
    let mut merged = record.clone();
    for (key, value) in patch {
        merged.insert(key, value);
    }
    merged
}

fn status_history(
    record: &Map<String, Value>,
    from: &str,
    to: &str,
    action: &str,
    actor: &str,
    reason: &str,
) -> Value {
    let mut history = record
        .get("status_history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    history.push(json!({
        "from": from,
        "to": to,
        "action": action,
        "at": crate::now_iso(),
        "by": actor,
        "reason": reason,
    }));
    Value::Array(history)
}

fn resource_org(record: &Map<String, Value>) -> Option<&str> {
    record
        .get("organization_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

fn ensure_org(record: &Map<String, Value>, organization: &str) -> ApiResult<()> {
    if let Some(owner) = resource_org(record) {
        if owner != organization {
            return Err(ApiError::not_found(
                "resource_unit_not_found",
                "No resource unit with that id.",
            ));
        }
    }
    Ok(())
}

fn session_actor(ctx: &Ctx<'_>) -> ApiResult<String> {
    ctx.session
        .map(|session| session.sub.clone())
        .ok_or_else(|| ApiError::unauthorized("A session is required."))
}

/// Reserve an available resource for one event and optional dispatch order.
/// The order reservation is a second protected mutation; if it fails, the
/// resource reservation is compensated instead of being left stranded.
pub async fn reserve(ctx: Ctx<'_>, id: &str) -> ApiResult<Response> {
    let session = ctx
        .session
        .ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(session, "emergency:dispatch")
        && !auth::has_permission(session, "emergency:resources")
    {
        return Err(ApiError::forbidden(
            "resource_reserve_forbidden",
            "Reserving a resource requires emergency:dispatch or emergency:resources.",
        ));
    }
    let organization = ctx.require_organization()?.to_string();
    let actor = session_actor(&ctx)?;
    let expected = required_version(&ctx)?;
    let event_id = required_string(ctx.body, "emergency_event_id", 200)?;
    let order_id = ctx
        .body
        .get("dispatch_order_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let reason = ctx
        .body
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Resource reservation")
        .chars()
        .take(2_000)
        .collect::<String>();

    let opts = ctx.opts();
    let current = tier2::get(ctx.client(), &opts, tier2::RESOURCES, id).await?;
    ensure_org(&current, &organization)?;
    let status = current
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("available");
    if status == "reserved" || status == "assigned" {
        let same_event = current
            .get("reserved_for_event_id")
            .and_then(Value::as_str)
            == Some(event_id.as_str());
        let same_order = current
            .get("assigned_dispatch_order_id")
            .and_then(Value::as_str)
            == order_id.as_deref();
        if same_event && (order_id.is_none() || same_order) {
            let mut response = current;
            response.insert("idempotent".into(), json!(true));
            return Ok(web::json_response(Value::Object(response)));
        }
        return Err(ApiError::conflict(
            "resource_unit_unavailable",
            format!("resource unit {id} is {status}"),
        )
        .with_details(json!({"current": status, "expected": "available"})));
    }
    if status != "available" {
        return Err(ApiError::conflict(
            "resource_unit_unavailable",
            format!("resource unit {id} is {status}"),
        )
        .with_details(json!({"current": status, "expected": "available"})));
    }

    let envelope = tier2::protected_mutation(
        session,
        ctx.headers,
        "resource.reserve",
        id,
        expected,
        ctx.body,
    )?;
    let now = crate::now_iso();
    let mut patch = Map::new();
    patch.insert("status".into(), json!("reserved"));
    patch.insert("reserved_for_event_id".into(), json!(event_id));
    patch.insert("reserved_at".into(), json!(now));
    patch.insert("reserved_by".into(), json!(actor));
    patch.insert("reservation".into(), json!({
        "operation_id": envelope.operation_id,
        "emergency_event_id": event_id,
        "dispatch_order_id": order_id,
        "reserved_at": now,
        "reserved_by": actor,
        "reason": reason,
    }));
    if let Some(order_id) = order_id.as_deref() {
        patch.insert("assigned_dispatch_order_id".into(), json!(order_id));
    }
    patch.insert(
        "status_history".into(),
        status_history(&current, status, "reserved", "reserve", &actor, &reason),
    );
    let merged = apply_patch(&current, patch);
    let resource = tier2::protected_update(
        ctx.client(),
        &opts,
        tier2::RESOURCES,
        id,
        merged,
        expected,
        &envelope,
    )
    .await?;

    let mut order_result = Value::Null;
    if let Some(order_id) = order_id.as_deref() {
        let order = tier2::get(ctx.client(), &opts, tier2::DISPATCH, order_id).await?;
        if let Some(owner) = resource_org(&order) {
            if owner != organization {
                let _ = compensate(
                    &ctx,
                    id,
                    &organization,
                    &actor,
                    "dispatch reservation was not accessible",
                    None,
                )
                .await;
                return Err(ApiError::not_found(
                    "dispatch_order_not_found",
                    format!("No dispatch order {order_id}."),
                ));
            }
        }
        let order_status = order
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending");
        if ["completed", "canceled", "rejected"].contains(&order_status) {
            let _ = compensate(
                &ctx,
                id,
                &organization,
                &actor,
                "dispatch order is terminal",
                None,
            )
            .await;
            return Err(ApiError::conflict(
                "order_terminal",
                format!("dispatch order {order_id} is {order_status}"),
            ));
        }
        if order
            .get("assigned_resource_unit_id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .is_some_and(|value| value != id)
        {
            let _ = compensate(
                &ctx,
                id,
                &organization,
                &actor,
                "dispatch order already has another resource",
                None,
            )
            .await;
            return Err(ApiError::conflict(
                "order_already_assigned",
                format!("dispatch order {order_id} is already assigned to another resource"),
            ));
        }
        let order_version = order
            .get("record_version")
            .and_then(Value::as_i64)
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                ApiError::unavailable(
                    "dispatch_version_missing",
                    "The dispatch order has no authoritative version.",
                )
            })?;
        let order_envelope = tier2::protected_mutation(
            session,
            ctx.headers,
            "dispatch.reserve",
            order_id,
            order_version,
            ctx.body,
        )?;
        let mut order_patch = Map::new();
        order_patch.insert("reserved_resource_unit_id".into(), json!(id));
        order_patch.insert("reservation".into(), json!({
            "operation_id": order_envelope.operation_id,
            "resource_unit_id": id,
            "emergency_event_id": event_id,
            "reserved_at": now,
            "reserved_by": actor,
        }));
        let order_merged = apply_patch(&order, order_patch);
        match tier2::protected_update(
            ctx.client(),
            &opts,
            tier2::DISPATCH,
            order_id,
            order_merged,
            order_version,
            &order_envelope,
        )
        .await
        {
            Ok(updated) => order_result = Value::Object(updated),
            Err(mut error) => {
                if let Err(compensation) =
                    compensate(
                        &ctx,
                        id,
                        &organization,
                        &actor,
                        "dispatch reservation failed",
                        None,
                    )
                    .await
                {
                    error.message = format!(
                        "{} (compensation_failed: {}; manual reconciliation needed)",
                        error.message, compensation.message
                    );
                }
                return Err(error);
            }
        }
    }

    Ok(web::json_response(json!({
        "resource": resource,
        "dispatch_order": order_result,
        "status": "reserved",
        "operation_id": envelope.operation_id,
    })))
}

/// Release a reserved resource. Active assignments are protected by default;
/// a caller must explicitly detach the order in a separate operation first.
pub async fn release(ctx: Ctx<'_>, id: &str) -> ApiResult<Response> {
    let session = ctx
        .session
        .ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(session, "emergency:dispatch")
        && !auth::has_permission(session, "emergency:resources")
    {
        return Err(ApiError::forbidden(
            "resource_release_forbidden",
            "Releasing a resource requires emergency:dispatch or emergency:resources.",
        ));
    }
    let organization = ctx.require_organization()?.to_string();
    let actor = session_actor(&ctx)?;
    let expected = required_version(&ctx)?;
    let reason = required_string(ctx.body, "reason", 2_000)?;
    let opts = ctx.opts();
    let current = tier2::get(ctx.client(), &opts, tier2::RESOURCES, id).await?;
    ensure_org(&current, &organization)?;
    let status = current
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("available");
    if status == "available" {
        let mut response = current;
        response.insert("idempotent".into(), json!(true));
        return Ok(web::json_response(Value::Object(response)));
    }
    if status == "assigned" || status == "deployed" {
        let force = ctx
            .body
            .get("force")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !force {
            return Err(ApiError::conflict(
                "resource_still_assigned",
                "The resource is assigned. Complete or cancel the dispatch order first, or use compensate for a stale reservation.",
            ));
        }
    }
    if status == "retired" {
        return Err(ApiError::conflict(
            "record_immutable",
            "A retired resource cannot be released.",
        ));
    }
    let envelope =
        tier2::protected_mutation(session, ctx.headers, "resource.release", id, expected, ctx.body)?;
    let now = crate::now_iso();
    let mut patch = Map::new();
    patch.insert("status".into(), json!("available"));
    patch.insert("released_at".into(), json!(now));
    patch.insert("released_by".into(), json!(actor));
    patch.insert("release".into(), json!({
        "operation_id": envelope.operation_id,
        "reason": reason,
        "released_at": now,
        "released_by": actor,
    }));
    patch.insert("reservation".into(), Value::Null);
    patch.insert("reserved_for_event_id".into(), Value::Null);
    patch.insert("assigned_dispatch_order_id".into(), Value::Null);
    patch.insert("assigned_at".into(), Value::Null);
    patch.insert("assigned_by".into(), Value::Null);
    patch.insert(
        "status_history".into(),
        status_history(&current, status, "available", "release", &actor, &reason),
    );
    let merged = apply_patch(&current, patch);
    let row = tier2::protected_update(
        ctx.client(),
        &opts,
        tier2::RESOURCES,
        id,
        merged,
        expected,
        &envelope,
    )
    .await?;
    Ok(web::json_response(json!({
        "resource": row,
        "status": "available",
        "operation_id": envelope.operation_id,
    })))
}

/// Compensate a stale reservation or failed allocation. Idempotent: an
/// already-available unit is returned unchanged.
pub async fn compensate(
    ctx: &Ctx<'_>,
    id: &str,
    organization: &str,
    actor: &str,
    reason: &str,
    expected_reservation_operation: Option<&str>,
) -> ApiResult<Response> {
    let opts = ctx.opts();
    let current = tier2::get(ctx.client(), &opts, tier2::RESOURCES, id).await?;
    if let Some(owner) = resource_org(&current) {
        if owner != organization {
            return Err(ApiError::not_found(
                "resource_unit_not_found",
                "No resource unit with that id.",
            ));
        }
    }
    let status = current
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("available");
    if status == "available" {
        let mut response = current;
        response.insert("replayed".into(), json!(true));
        response.insert("idempotent".into(), json!(true));
        return Ok(web::json_response(json!({
            "resource": response,
            "status": "available",
            "operation_id": Value::Null,
        })));
    }
    if let Some(expected) = expected_reservation_operation {
        let current_operation = current
            .get("reservation")
            .and_then(|value| value.get("operation_id"))
            .and_then(Value::as_str);
        if current_operation != Some(expected) {
            return Err(ApiError::conflict(
                "stale_compensation",
                "The reservation changed after this compensation intent; refusing to release the current holder.",
            )
            .with_details(json!({
                "expected_operation_id": expected,
                "current_operation_id": current_operation,
            })));
        }
    }
    let version = current
        .get("record_version")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            ApiError::unavailable(
                "resource_version_missing",
                "The resource has no authoritative version.",
            )
        })?;
    let session = ctx
        .session
        .ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    let mut body = ctx.body.clone();
    body.insert("reason".into(), json!(reason));
    let envelope = tier2::protected_mutation(
        session,
        ctx.headers,
        "resource.compensate",
        id,
        version,
        &body,
    )?;
    let now = crate::now_iso();
    let mut patch = Map::new();
    patch.insert("status".into(), json!("available"));
    patch.insert("compensated_at".into(), json!(now));
    patch.insert("compensated_by".into(), json!(actor));
    patch.insert("compensation".into(), json!({
        "operation_id": envelope.operation_id,
        "reason": reason,
        "compensated_at": now,
        "compensated_by": actor,
    }));
    patch.insert("reservation".into(), Value::Null);
    patch.insert("reserved_for_event_id".into(), Value::Null);
    patch.insert("assigned_dispatch_order_id".into(), Value::Null);
    patch.insert("assigned_at".into(), Value::Null);
    patch.insert("assigned_by".into(), Value::Null);
    patch.insert(
        "status_history".into(),
        status_history(&current, status, "available", "compensate", actor, reason),
    );
    let merged = apply_patch(&current, patch);
    let row = tier2::protected_update(
        ctx.client(),
        &opts,
        tier2::RESOURCES,
        id,
        merged,
        version,
        &envelope,
    )
    .await?;
    Ok(web::json_response(json!({
        "resource": row,
        "status": "available",
        "operation_id": envelope.operation_id,
    })))
}

pub async fn compensate_endpoint(ctx: Ctx<'_>, id: &str) -> ApiResult<Response> {
    let session = ctx
        .session
        .ok_or_else(|| ApiError::unauthorized("A session is required."))?;
    if !auth::has_permission(session, "emergency:dispatch")
        && !auth::has_permission(session, "emergency:resources")
    {
        return Err(ApiError::forbidden(
            "resource_compensate_forbidden",
            "Compensating a resource requires emergency:dispatch or emergency:resources.",
        ));
    }
    let organization = ctx.require_organization()?.to_string();
    let actor = session_actor(&ctx)?;
    let reason = required_string(ctx.body, "reason", 2_000)?;
    let expected_reservation = ctx
        .body
        .get("reservation_operation_id")
        .or_else(|| ctx.body.get("allocation_operation_id"))
        .or_else(|| ctx.body.get("operation_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if expected_reservation.is_none() {
        let current = tier2::get(
            ctx.client(),
            &ctx.opts(),
            tier2::RESOURCES,
            id,
        )
        .await?;
        let status = current
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("available");
        if status != "available" {
            return Err(ApiError::bad_request(
                "reservation_operation_required",
                "A compensation of a reserved or assigned unit must identify the reservation operation it intends to revert.",
            ));
        }
    }
    compensate(
        &ctx,
        id,
        &organization,
        &actor,
        &reason,
        expected_reservation.as_deref(),
    )
    .await
}
