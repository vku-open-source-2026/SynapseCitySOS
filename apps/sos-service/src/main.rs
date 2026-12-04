// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! SynapseCitySOS emergency domain service (Rust/Axum).
//!
//! Route-compatible replacement for the former Express service. The service is
//! stateless: all persistent state lives in Tier-2 capabilities, while sessions
//! are signed locally and the metrics/rate-limit state is process-local.

mod ai;
mod alerts_api;
mod auth;
mod comms_api;
mod config;
mod corrective_api;
mod damage_api;
mod demobilization_api;
mod domain;
mod eop_revision_api;
mod error;
mod readiness_api;
mod recovery_api;
mod replay_api;
mod resources_api;
mod routes;
mod scenarios_api;
mod sources_api;
mod state;
mod tier2;
mod tickets_api;
mod web;

use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::header::{HeaderValue, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use chrono::Utc;
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

use crate::config::Config;
use crate::state::AppState;

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn check_health(port: u16) -> bool {
    use std::io::{Read, Write};
    let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buffer = String::new();
    if stream.read_to_string(&mut buffer).is_err() {
        return false;
    }
    buffer.starts_with("HTTP/1.1 200") || buffer.starts_with("HTTP/1.0 200")
}

#[tokio::main]
async fn main() {
    if std::env::args().any(|argument| argument == "--healthcheck") {
        let port = std::env::var("PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(8084);
        std::process::exit(if check_health(port) { 0 } else { 1 });
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,synapsecity_sos_service=info")),
        )
        .init();

    if let Err(error) = run().await {
        tracing::error!(error = %error, "startup failed");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    tier2::assert_dataset_prefixes().map_err(|message| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
    })?;
    let config = Config::from_env()?;
    let client = config.tier2_client()?;
    let state = AppState::new(config.clone(), client);
    // Explicit, bounded provisioning. Ordinary reads and writes never create
    // datasets implicitly; a deployment may initialize them here or through an
    // authorized migration job. Failure is logged, not hidden, and does not
    // take an otherwise healthy service offline.
    let provision_opts = tier2::data_request_options(&config);
    let mut provisioned = 0usize;
    for spec in tier2::DATASETS {
        match tier2::ensure_dataset(&state.tier2, &provision_opts, spec).await {
            Ok(_) => provisioned += 1,
            Err(error) => tracing::warn!(
                dataset = spec.id,
                error = %error.message,
                "explicit dataset provisioning failed; dependent operations will fail closed"
            ),
        }
    }
    tracing::info!(provisioned, total = tier2::DATASETS.len(), "dataset provisioning pass complete");
    tracing::info!(
        port = config.port,
        tier2 = %config.tier2_url,
        auth_mode = %config.auth_mode,
        reconcile_interval_seconds = config.reconcile_interval_seconds,
        "starting SynapseCitySOS Rust service"
    );
    if config.reconcile_interval_seconds > 0 {
        let task_state = state.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(
                task_state.config.reconcile_interval_seconds,
            ));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await;
            loop {
                interval.tick().await;
                match tickets_api::reconcile_once(&task_state).await {
                    Ok(report) if report.claims > 0 => tracing::info!(
                        scanned = report.tickets_scanned,
                        claims = report.claims,
                        notifications_submitted = report.notifications_submitted,
                        notifications_failed = report.notifications_failed,
                        audit_submitted = report.audit_submitted,
                        audit_failed = report.audit_failed,
                        conflicts = report.conflicts,
                        "reconciled durable ticket obligations"
                    ),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(
                        error = %error.message,
                        "ticket obligation reconciliation cycle failed; durable obligations remain"
                    ),
                }
                match recovery_api::reconcile_pending_activations(&task_state).await {
                    Ok(count) if count > 0 => tracing::info!(count, "reconciled stale recovery activations"),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(
                        error = %error.message,
                        "recovery activation reconciliation cycle failed; durable state remains"
                    ),
                }
                match resources_api::reconcile_obligations(&task_state).await {
                    Ok(count) if count > 0 => tracing::info!(count, "resolved durable resource compensation obligations"),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(
                        error = %error.message,
                        "resource compensation reconciliation cycle failed; durable obligations remain"
                    ),
                }
            }
        });
    }
    if config.source_crawl_interval_seconds > 0 {
        let task_state = state.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(
                task_state.config.source_crawl_interval_seconds,
            ));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await;
            loop {
                interval.tick().await;
                match sources_api::crawl_due(&task_state).await {
                    Ok(count) if count > 0 => tracing::info!(count, "crawled due official information sources"),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(
                        error = %error.message,
                        "official source crawl cycle failed; the next cycle will retry"
                    ),
                }
            }
        });
    }
    let app = Router::new()
        .fallback(routes::dispatch)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            headers_middleware,
        ))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", config.port)).await?;
    tracing::info!("[synapsecity-sos] listening on :{}", config.port);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn headers_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let started = std::time::Instant::now();
    let path = routes::route_label(req.uri().path());
    let correlation = req
        .headers()
        .get("x-correlation-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    if req.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        add_security_headers(response.headers_mut(), &state, &correlation);
        return response;
    }

    let is_stream = req.uri().path() == "/v1/emergency/stream/hazards";
    let mut response = next.run(req).await;
    if !is_stream && !response.headers().contains_key(CONTENT_TYPE) {
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
    }
    add_security_headers(response.headers_mut(), &state, &correlation);
    let duration = started.elapsed().as_secs_f64() * 1000.0;
    state
        .metrics
        .observe(&path, duration, response.status().as_u16());
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request as HttpRequest;
    use axum::routing::get;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn app() -> Router {
        let config = Config::for_test("http://127.0.0.1:1");
        let client =
            synapsedx::Client::new("http://127.0.0.1:1", synapsedx::Credentials::none()).unwrap();
        let state = AppState::new(config, client);
        Router::new()
            .route(
                "/metrics",
                get(|| async { ([(CONTENT_TYPE, "text/plain; version=0.0.4")], "ok") }),
            )
            .route(
                "/tile",
                get(|| async { ([(CONTENT_TYPE, "image/png")], vec![0x89u8]) }),
            )
            .route("/plain", get(|| async { StatusCode::OK }))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                headers_middleware,
            ))
            .with_state(state)
    }

    #[tokio::test]
    async fn middleware_preserves_non_json_content_types_and_defaults_only_missing_ones() {
        for (path, expected) in [
            ("/metrics", "text/plain; version=0.0.4"),
            ("/tile", "image/png"),
            ("/plain", "application/json; charset=utf-8"),
        ] {
            let response = app()
                .oneshot(
                    HttpRequest::builder()
                        .uri(path)
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.headers().get(CONTENT_TYPE).unwrap(),
                expected,
                "{path}"
            );
            let _ = response.into_body().collect().await;
        }
    }
}

fn add_security_headers(headers: &mut axum::http::HeaderMap, state: &AppState, correlation: &str) {
    if let Ok(value) = HeaderValue::from_str(&state.config.cors_origin) {
        headers.insert("access-control-allow-origin", value);
    }
    headers.insert(
        "access-control-allow-headers",
        HeaderValue::from_static("authorization,content-type,x-api-key,x-correlation-id"),
    );
    headers.insert(
        "access-control-allow-methods",
        HeaderValue::from_static("GET,HEAD,POST,PUT,PATCH,DELETE,OPTIONS"),
    );
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "strict-transport-security",
        HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
    if let Ok(value) = HeaderValue::from_str(correlation) {
        headers.insert("x-correlation-id", value);
    }
}
