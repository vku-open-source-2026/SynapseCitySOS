// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Thin Tier-2 data-access layer shared by every SOS route.

use std::sync::Arc;

use axum::http::HeaderMap;
use chrono::Utc;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use synapsedx::{Client, Dataset, DatasetInput, RecordItem, RecordListQuery, RequestOptions};

use crate::auth::{self, Claims};
use crate::config::Config;
use crate::error::ApiError;

pub const MAX_PAGE_SIZE: i64 = 500;

#[derive(Clone, Copy, Debug)]
pub struct DatasetSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub entity_type: &'static str,
    pub description: &'static str,
    pub public: bool,
}

pub const EVENTS: DatasetSpec = DatasetSpec {
    id: "sos-emergency-events",
    name: "SynapseCitySOS emergency events",
    entity_type: "EmergencyEvent",
    description: "Emergency event command records",
    public: true,
};
pub const EOP: DatasetSpec = DatasetSpec {
    id: "sos-eop-plans",
    name: "SynapseCitySOS EOP plans",
    entity_type: "EmergencyOperationsPlan",
    description: "Emergency operations plans",
    public: false,
};
pub const DISPATCH: DatasetSpec = DatasetSpec {
    id: "sos-dispatch-orders",
    name: "SynapseCitySOS dispatch orders",
    entity_type: "DispatchOrder",
    description: "Emergency dispatch orders",
    public: false,
};
pub const RESOURCES: DatasetSpec = DatasetSpec {
    id: "sos-resource-units",
    name: "SynapseCitySOS resource units",
    entity_type: "ResourceUnit",
    description: "Emergency response resources",
    public: false,
};
pub const SITREP: DatasetSpec = DatasetSpec {
    id: "sos-sitreps",
    name: "SynapseCitySOS situation reports",
    entity_type: "SituationReport",
    description: "Emergency situation reports",
    public: false,
};
pub const HAZARDS: DatasetSpec = DatasetSpec {
    id: "sos-hazard-layers",
    name: "SynapseCitySOS hazard layers",
    entity_type: "HazardLayer",
    description: "Flood, storm and other hazard observations",
    public: true,
};
pub const AFTER_ACTION: DatasetSpec = DatasetSpec {
    id: "sos-after-action-reports",
    name: "SynapseCitySOS after action reports",
    entity_type: "AfterActionReport",
    description: "Emergency after action reports",
    public: false,
};
pub const HAZARD_RUNS: DatasetSpec = DatasetSpec {
    id: "sos-hazard-ingest-runs",
    name: "SynapseCitySOS hazard ingest runs",
    entity_type: "HazardIngestRun",
    description: "VNDMS ingest run history",
    public: false,
};
pub const MUTUAL_AID: DatasetSpec = DatasetSpec {
    id: "sos-mutual-aid-requests",
    name: "SynapseCitySOS mutual aid requests",
    entity_type: "MutualAidRequest",
    description: "Cross-agency resource requests, accepts and handoffs",
    public: false,
};
pub const TICKETS: DatasetSpec = DatasetSpec {
    id: "sos-operational-tickets",
    name: "SynapseCitySOS operational tickets",
    entity_type: "OperationalTicket",
    description: "Event-linked operational work, ownership and handoff history",
    public: false,
};
pub const DAMAGE: DatasetSpec = DatasetSpec {
    id: "sos-damage-assessments",
    name: "SynapseCitySOS damage assessments",
    entity_type: "DamageAssessment",
    description: "Versioned provisional, verified and disputed damage assessments",
    public: false,
};
pub const TICKET_GRAPHS: DatasetSpec = DatasetSpec {
    id: "sos-ticket-graphs",
    name: "SynapseCitySOS ticket dependency graphs",
    entity_type: "TicketDependencyGraph",
    description: "Bounded per-event dependency graph used for serialized cycle validation",
    public: false,
};
pub const STRATEGY_ACTIVATIONS: DatasetSpec = DatasetSpec {
    id: "sos-strategy-activations",
    name: "SynapseCitySOS strategy activations",
    entity_type: "StrategyActivation",
    description: "Durable activation state for an exact approved EOP version",
    public: false,
};
pub const RECOVERY_PROJECTS: DatasetSpec = DatasetSpec {
    id: "sos-recovery-projects",
    name: "SynapseCitySOS recovery projects",
    entity_type: "RecoveryProject",
    description: "Recovery objectives, restoration dependencies, linked operational work and status",
    public: false,
};
pub const READINESS: DatasetSpec = DatasetSpec {
    id: "sos-readiness-items",
    name: "SynapseCitySOS preparedness readiness items",
    entity_type: "ReadinessItem",
    description: "Four-on-the-spot preparedness requirements, gaps and verification",
    public: false,
};
pub const NEEDS: DatasetSpec = DatasetSpec {
    id: "sos-needs-assessments",
    name: "SynapseCitySOS needs assessments",
    entity_type: "NeedsAssessment",
    description: "Recovery needs linked to verified damage, affected populations and assistance gaps",
    public: false,
};
pub const RECOVERY_ACTIVATIONS: DatasetSpec = DatasetSpec {
    id: "sos-recovery-activations",
    name: "SynapseCitySOS recovery strategy activations",
    entity_type: "RecoveryActivation",
    description: "Durable activation of an exact approved recovery strategy version",
    public: false,
};
pub const COMMUNICATION_GROUPS: DatasetSpec = DatasetSpec {
    id: "sos-communication-groups",
    name: "SynapseCitySOS communication groups",
    entity_type: "CommunicationGroup",
    description: "Event-scoped operational communication groups and membership",
    public: false,
};
pub const OPERATIONAL_MESSAGES: DatasetSpec = DatasetSpec {
    id: "sos-operational-messages",
    name: "SynapseCitySOS operational messages",
    entity_type: "OperationalMessage",
    description: "Event-scoped messages, announcements, structured decisions and acknowledgments",
    public: false,
};
pub const OPERATIONAL_PERIODS: DatasetSpec = DatasetSpec {
    id: "sos-operational-periods",
    name: "SynapseCitySOS operational periods",
    entity_type: "OperationalPeriod",
    description: "Shift periods, handover obligations and command instructions",
    public: false,
};
pub const ALERTS: DatasetSpec = DatasetSpec {
    id: "sos-alerts",
    name: "SynapseCitySOS alerts",
    entity_type: "Alert",
    description: "Independent urgency, severity, certainty, exposure and verification state",
    public: false,
};
pub const INCIDENT_CLUSTERS: DatasetSpec = DatasetSpec {
    id: "sos-incident-clusters",
    name: "SynapseCitySOS incident clusters",
    entity_type: "IncidentCluster",
    description: "Deterministic fusion proposals linking related observations without destroying originals",
    public: false,
};

pub const INFORMATION_SOURCES: DatasetSpec = DatasetSpec {
    id: "sos-information-sources",
    name: "SynapseCitySOS information sources",
    entity_type: "InformationSource",
    description: "Official sources, cadence, health and rate-limit state",
    public: false,
};
pub const OBSERVATIONS: DatasetSpec = DatasetSpec {
    id: "sos-observations",
    name: "SynapseCitySOS observations",
    entity_type: "Observation",
    description: "Normalized observations with provenance, dedupe and out-of-order state",
    public: false,
};

pub const CORRECTIVE_ACTIONS: DatasetSpec = DatasetSpec {
    id: "sos-corrective-actions",
    name: "SynapseCitySOS corrective actions",
    entity_type: "CorrectiveAction",
    description: "Accepted lessons, owners, deadlines and verification evidence",
    public: false,
};

pub const IMPACT_SCENARIOS: DatasetSpec = DatasetSpec {
    id: "sos-impact-scenarios",
    name: "SynapseCitySOS impact scenarios",
    entity_type: "ImpactScenario",
    description: "Structured expected, adverse and cascading impact scenarios with explicit uncertainty",
    public: false,
};

pub const RESOURCE_RECONCILIATIONS: DatasetSpec = DatasetSpec {
    id: "sos-resource-reconciliations",
    name: "SynapseCitySOS resource reconciliation obligations",
    entity_type: "ResourceReconciliation",
    description: "Durable repair obligations for failed resource compensation or stale allocation cleanup",
    public: false,
};

pub const DATASETS: [DatasetSpec; 27] = [
    EVENTS,
    EOP,
    DISPATCH,
    RESOURCES,
    SITREP,
    HAZARDS,
    AFTER_ACTION,
    HAZARD_RUNS,
    MUTUAL_AID,
    TICKETS,
    DAMAGE,
    TICKET_GRAPHS,
    STRATEGY_ACTIVATIONS,
    RECOVERY_PROJECTS,
    READINESS,
    NEEDS,
    RECOVERY_ACTIVATIONS,
    COMMUNICATION_GROUPS,
    OPERATIONAL_MESSAGES,
    OPERATIONAL_PERIODS,
    ALERTS,
    INCIDENT_CLUSTERS,
    INFORMATION_SOURCES,
    OBSERVATIONS,
    CORRECTIVE_ACTIONS,
    IMPACT_SCENARIOS,
    RESOURCE_RECONCILIATIONS,
];

/// Product-boundary invariant: SOS may only ever touch `sos-*` datasets. A
/// `city-*` dataset belongs to the separate SynapseCity product and must never
/// be read or written from this service. Fail startup on a foreign prefix
/// instead of running with a misconfigured dataset.
pub fn assert_dataset_prefixes() -> Result<(), String> {
    for spec in DATASETS {
        if !spec.id.starts_with("sos-") {
            return Err(format!(
                "SynapseCitySOS dataset must use the sos- prefix: {}",
                spec.id
            ));
        }
    }
    Ok(())
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Credentials for Tier-2 product-data operations. A browser-supplied
/// `X-API-Key` is never trusted here. Exactly one server-side credential is
/// selected: the configured API key, or the configured service token.
pub fn data_request_options(config: &Config) -> RequestOptions {
    let mut opts = RequestOptions::new();
    if let Some(key) = config
        .tier2_api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        opts = opts.api_key(key);
    } else if let Some(token) = config
        .tier2_token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        opts = opts.token(token);
    }
    opts
}

/// Data credentials plus the trusted actor/org context used by the generic
/// protected mutation path. Modules that do not have a `Ctx` can use this to
/// keep their writes on the same protected contract.
pub fn protected_request_options(
    config: &Config,
    headers: &HeaderMap,
    session: Option<&Claims>,
    action: &str,
) -> RequestOptions {
    let mut opts = data_request_options(config);
    if !config.protected_mutations {
        return opts;
    }
    let Some(session) = session else {
        return opts;
    };
    let Some(organization) = session
        .organization_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return opts;
    };
    for (name, value) in [
        ("x-sos-protected-actor", session.sub.as_str()),
        ("x-sos-protected-org", organization),
        ("x-sos-protected-action", action),
    ] {
        if let Ok(value) = axum::http::HeaderValue::from_str(value) {
            opts = opts.header(axum::http::HeaderName::from_static(name), value);
        }
    }
    let _ = headers;
    opts
}

/// Credentials for user-scoped Tier-2 operations such as approvals and audit
/// attribution. The bearer is the SOS session's verified Tier-2 token; no
/// machine key is attached.
pub fn user_request_options(session: Option<&Claims>) -> RequestOptions {
    let mut opts = RequestOptions::new();
    if let Some(token) = session
        .and_then(|claims| claims.tier2_token.as_deref())
        .filter(|value| !value.is_empty())
    {
        opts = opts.token(token);
    }
    opts
}

/// Identity-only credential for `/auth/me`. The caller is a user bearer; no
/// machine key is attached.
pub fn identity_request_options(token: &str) -> RequestOptions {
    RequestOptions::new().token(token)
}

/// Backwards-compatible alias for product data. Do not use it for identity or
/// approvals; those have explicit selectors above.
pub fn request_options(
    config: &Config,
    _headers: &HeaderMap,
    _session: Option<&Claims>,
) -> RequestOptions {
    data_request_options(config)
}

pub fn client_for(
    config: &Config,
    headers: &HeaderMap,
    session: Option<&Claims>,
) -> (Arc<Client>, RequestOptions) {
    // The base client is built once in AppState; callers get a clone through
    // the state instead. This helper exists for routes that only have config.
    let client = config
        .tier2_client()
        .expect("Tier-2 client configuration was validated at startup");
    (Arc::new(client), request_options(config, headers, session))
}

pub async fn ensure_dataset(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
) -> Result<Dataset, ApiError> {
    match client.datasets().get(spec.id, opts).await {
        Ok(existing) => {
            let desired_public = spec.public;
            let needs_reconcile = existing.license != "CC-BY-4.0"
                || existing.public != desired_public
                || existing.name != spec.name
                || existing.entity_type != spec.entity_type
                || existing.description.as_deref().unwrap_or("") != spec.description;
            if !needs_reconcile {
                return Ok(existing);
            }
            if existing.public && !desired_public && existing.status == "published" {
                let _ = client.datasets().revoke(existing.id.as_str(), opts).await;
            }
            let patch = json!({
                "name": spec.name,
                "entityType": spec.entity_type,
                "license": "CC-BY-4.0",
                "description": spec.description,
                "public": desired_public,
                "schemaVersion": existing.schema_version.clone().unwrap_or_else(|| "1.0.0".into()),
            });
            client
                .datasets()
                .update(existing.id.as_str(), patch, opts)
                .await
                .map_err(ApiError::from)
        }
        Err(error) if error.is_not_found() => {
            let input = DatasetInput {
                slug: spec.id.to_string(),
                name: spec.name.to_string(),
                entity_type: spec.entity_type.to_string(),
                license: "CC-BY-4.0".into(),
                description: Some(spec.description.to_string()),
                public: Some(spec.public),
                schema_version: Some("1.0.0".into()),
                ..Default::default()
            };
            match client.datasets().create(input, opts).await {
                Ok(created) => {
                    if spec.public {
                        match client.datasets().publish(created.id.as_str(), opts).await {
                            Ok(published) => Ok(published),
                            Err(_) => Ok(created),
                        }
                    } else {
                        Ok(created)
                    }
                }
                Err(create_error) => {
                    if matches!(create_error.status(), Some(400 | 409)) {
                        client
                            .datasets()
                            .get(spec.id, opts)
                            .await
                            .map_err(ApiError::from)
                    } else {
                        Err(ApiError::from(create_error))
                    }
                }
            }
        }
        Err(error) => Err(ApiError::from(error)),
    }
}

pub fn record_data(item: &RecordItem) -> Map<String, Value> {
    let mut data = match &item.data {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    data.entry("id".to_string())
        .or_insert_with(|| Value::String(item.id.clone()));
    if !item.created_at.is_empty() {
        data.entry("created_at".to_string())
            .or_insert_with(|| Value::String(item.created_at.clone()));
    }
    if !item.updated_at.is_empty() {
        data.entry("updated_at".to_string())
            .or_insert_with(|| Value::String(item.updated_at.clone()));
    }
    data.insert("record_version".into(), json!(item.version));
    data
}

pub fn record_value(item: &RecordItem) -> Value {
    Value::Object(record_data(item))
}

pub fn stored_payload(input: &Map<String, Value>) -> Map<String, Value> {
    let mut data = input.clone();
    for key in [
        "record_version",
        "if_version",
        "ifVersion",
        "if_match",
        "expected_version",
        "expectedVersion",
    ] {
        data.remove(key);
    }
    data
}


/// A trusted, product-scoped envelope for an authoritative protected write.
/// The actor and organization come from the verified SOS session, never from
/// a browser-supplied request field.
#[derive(Clone, Debug)]
pub struct ProtectedMutation {
    pub operation_id: String,
    pub request_fingerprint: String,
    pub action: String,
    pub reason: Option<String>,
    pub actor: String,
    pub organization: String,
    pub product: String,
}

fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map
                .iter()
                .map(|(key, value)| (key.clone(), canonical_json(value)))
                .collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            let mut sorted = Map::new();
            for (key, value) in entries {
                sorted.insert(key, value);
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

pub fn protected_fingerprint(
    action: &str,
    target: &str,
    expected_version: i64,
    body: &Map<String, Value>,
) -> String {
    let mut material = body.clone();
    for key in [
        "operation_id",
        "operationId",
        "idempotency_key",
        "idempotencyKey",
        "expected_version",
        "expectedVersion",
        "ifVersion",
        "if_version",
    ] {
        material.remove(key);
    }
    let canonical = canonical_json(&json!({
        "action": action,
        "target": target,
        "expected_version": expected_version,
        "body": material,
    }));
    let digest = Sha256::digest(serde_json::to_vec(&canonical).unwrap_or_default());
    let mut encoded = String::with_capacity(digest.len() * 2);
    for byte in digest {
        encoded.push_str(&format!("{byte:02x}"));
    }
    format!("sha256:{encoded}")
}

pub fn protected_mutation(
    session: &Claims,
    headers: &HeaderMap,
    action: &str,
    target: &str,
    expected_version: i64,
    body: &Map<String, Value>,
) -> Result<ProtectedMutation, ApiError> {
    let organization = session
        .organization_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::forbidden(
                "organization_context_required",
                "This session has no verified organization context.",
            )
        })?
        .to_string();
    let explicit = [
        body.get("operation_id").and_then(Value::as_str),
        body.get("operationId").and_then(Value::as_str),
        body.get("idempotency_key").and_then(Value::as_str),
        body.get("idempotencyKey").and_then(Value::as_str),
        headers.get("idempotency-key").and_then(|value| value.to_str().ok()),
        headers
            .get("x-idempotency-key")
            .and_then(|value| value.to_str().ok()),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|value| !value.is_empty() && value.len() <= 200);
    let fingerprint = protected_fingerprint(action, target, expected_version, body);
    let operation_id = explicit
        .map(str::to_string)
        .unwrap_or_else(|| format!("{action}:{target}:{expected_version}:{}:{fingerprint}", session.sub));
    if operation_id.len() > 200 || operation_id.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "operation_id_invalid",
            "operation_id must be at most 200 characters and contain no control characters.",
        ));
    }
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .or_else(|| body.get("note").and_then(Value::as_str))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(2_000).collect());
    Ok(ProtectedMutation {
        operation_id,
        request_fingerprint: fingerprint,
        action: action.to_string(),
        reason,
        actor: session.sub.clone(),
        organization,
        product: "synapsecitysos".into(),
    })
}

fn map_protected_error(error: synapsedx::Error) -> ApiError {
    if error.status() == Some(409) {
        ApiError::conflict(
            "record_version_conflict",
            "The protected record was modified by another request or operation.",
        )
    } else {
        ApiError::from(error)
    }
}

/// Create a product record through the protected create-only path. The
/// caller supplies a deterministic id and the operation envelope; Tier-1
/// commits the document and its audit row together.
pub async fn protected_create(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
    record: Map<String, Value>,
    envelope: &ProtectedMutation,
) -> Result<Map<String, Value>, ApiError> {
    let mut data = stored_payload(&record);
    data.insert("id".into(), Value::String(id.to_string()));
    data.insert("created_at".into(), Value::String(now_iso()));
    data.insert("updated_at".into(), Value::String(now_iso()));
    data.remove("record_version");
    let body = json!({
        "data": Value::Object(data.clone()),
        "ifVersion": 0,
        "operation_id": envelope.operation_id,
        "request_fingerprint": envelope.request_fingerprint,
        "audit_action": envelope.action,
        "reason": envelope.reason,
        "product_metadata": {
            "product": envelope.product,
            "dataset_id": spec.id,
            "record_id": id,
            "organization_id": envelope.organization,
        },
    });
    let mut protected_opts = opts.clone();
    protected_opts = protected_opts
        .product(envelope.product.clone())
        .correlation_id(envelope.operation_id.clone());
    for (name, value) in [
        ("x-synapseone-product", envelope.product.as_str()),
        ("x-synapseone-actor", envelope.actor.as_str()),
        ("x-synapseone-org", envelope.organization.as_str()),
    ] {
        let name = axum::http::HeaderName::from_static(name);
        let value = axum::http::HeaderValue::from_str(value).map_err(|_| {
            ApiError::bad_request("protected_header_invalid", "A protected header value is invalid.")
        })?;
        protected_opts = protected_opts.header(name, value);
    }
    let path = format!(
        "/v1/capabilities/datasets/{}/records/{}/protected",
        spec.id, id
    );
    let response = client
        .put(&path, Some(body), &protected_opts)
        .await
        .map_err(map_protected_error)?;
    let mut output = data;
    output.insert(
        "record_version".into(),
        response
            .get("version")
            .and_then(Value::as_i64)
            .map(Value::from)
            .unwrap_or(Value::from(1)),
    );
    output.insert(
        "replayed".into(),
        response.get("replayed").cloned().unwrap_or(Value::Bool(false)),
    );
    output.insert(
        "audit".into(),
        response.get("audit").cloned().unwrap_or(Value::Null),
    );
    Ok(output)
}

/// Write a product record through the Tier-2 protected mutation capability.
/// The mutation is committed atomically with its reconstructable audit row in
/// Tier 1. Retries with the same operation identity return the committed
/// outcome instead of applying a second mutation.
pub async fn protected_update(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
    record: Map<String, Value>,
    if_version: i64,
    envelope: &ProtectedMutation,
) -> Result<Map<String, Value>, ApiError> {
    if if_version <= 0 {
        return Err(ApiError::new(
            axum::http::StatusCode::PRECONDITION_REQUIRED,
            "record_version_required",
            "A protected mutation requires a positive authoritative record version.",
        ));
    }
    let mut data = stored_payload(&record);
    data.insert("id".into(), Value::String(id.to_string()));
    data.insert("updated_at".into(), Value::String(now_iso()));
    data.remove("record_version");
    let body = json!({
        "data": Value::Object(data.clone()),
        "ifVersion": if_version,
        "operation_id": envelope.operation_id,
        "request_fingerprint": envelope.request_fingerprint,
        "audit_action": envelope.action,
        "reason": envelope.reason,
        "product_metadata": {
            "product": envelope.product,
            "dataset_id": spec.id,
            "record_id": id,
            "organization_id": envelope.organization,
        },
    });
    let mut protected_opts = opts.clone();
    protected_opts = protected_opts
        .product(envelope.product.clone())
        .correlation_id(envelope.operation_id.clone());
    let header = |name: &'static str, value: &str| -> Result<(axum::http::HeaderName, axum::http::HeaderValue), ApiError> {
        let name = axum::http::HeaderName::from_static(name);
        let value = axum::http::HeaderValue::from_str(value).map_err(|_| {
            ApiError::bad_request("protected_header_invalid", "A protected header value is invalid.")
        })?;
        Ok((name, value))
    };
    let (product_name, product_value) = header("x-synapseone-product", &envelope.product)?;
    protected_opts = protected_opts.header(product_name, product_value);
    let (actor_name, actor_value) = header("x-synapseone-actor", &envelope.actor)?;
    protected_opts = protected_opts.header(actor_name, actor_value);
    let (org_name, org_value) = header("x-synapseone-org", &envelope.organization)?;
    protected_opts = protected_opts.header(org_name, org_value);
    let path = format!(
        "/v1/capabilities/datasets/{}/records/{}/protected",
        spec.id, id
    );
    let response = client
        .put(&path, Some(body), &protected_opts)
        .await
        .map_err(map_protected_error)?;
    let mut output = data;
    output.insert(
        "record_version".into(),
        response
            .get("version")
            .and_then(Value::as_i64)
            .map(Value::from)
            .unwrap_or(Value::from(if_version + 1)),
    );
    output.insert(
        "replayed".into(),
        response
            .get("replayed")
            .cloned()
            .unwrap_or(Value::Bool(false)),
    );
    output.insert(
        "audit".into(),
        response.get("audit").cloned().unwrap_or(Value::Null),
    );
    Ok(output)
}

pub async fn list_page(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    limit: i64,
    offset: i64,
) -> Result<Vec<Map<String, Value>>, ApiError> {
    let page = client
        .records()
        .list(
            spec.id,
            RecordListQuery::new()
                .limit(limit.clamp(1, MAX_PAGE_SIZE))
                .offset(offset.max(0)),
            opts,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(page.items.iter().map(record_data).collect())
}

pub struct AllRows {
    pub items: Vec<Map<String, Value>>,
    pub scanned: usize,
    pub truncated: bool,
}

pub async fn list_all(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    max_records: usize,
) -> Result<AllRows, ApiError> {
    let max_records = max_records.max(1);
    let mut items = Vec::new();
    let mut offset = 0i64;
    let mut scanned = 0usize;
    let mut truncated = false;
    loop {
        let take = (max_records.saturating_sub(scanned)).min(MAX_PAGE_SIZE as usize) as i64;
        if take <= 0 {
            break;
        }
        let page = client
            .records()
            .list(
                spec.id,
                RecordListQuery::new().limit(take).offset(offset),
                opts,
            )
            .await
            .map_err(ApiError::from)?;
        let batch_len = page.items.len();
        for item in &page.items {
            items.push(record_data(item));
            scanned += 1;
        }
        offset += batch_len as i64;
        if batch_len == 0 {
            break;
        }
        if page.total > 0 && offset >= page.total {
            break;
        }
        if batch_len < take as usize {
            break;
        }
        if scanned >= max_records {
            truncated = page.total < 0 || offset < page.total;
            break;
        }
    }
    Ok(AllRows {
        items,
        scanned,
        truncated,
    })
}

/// Read-only record fetch. Ordinary queries never provision or reconcile a
/// dataset; provisioning is an explicit startup/migration operation.
pub async fn get(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
) -> Result<Map<String, Value>, ApiError> {
    let item = client
        .records()
        .get(spec.id, id, opts)
        .await
        .map_err(ApiError::from)?;
    Ok(record_data(&item))
}

fn protected_from_opts(
    opts: &RequestOptions,
    default_action: &str,
    target: &str,
    expected_version: i64,
    payload: &Map<String, Value>,
) -> Option<ProtectedMutation> {
    let actor = opts
        .headers
        .get("x-sos-protected-actor")?
        .to_str()
        .ok()?
        .trim()
        .to_string();
    let organization = opts
        .headers
        .get("x-sos-protected-org")?
        .to_str()
        .ok()?
        .trim()
        .to_string();
    if actor.is_empty() || organization.is_empty() {
        return None;
    }
    let action = opts
        .headers
        .get("x-sos-protected-action")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default_action)
        .to_string();
    let fingerprint = protected_fingerprint(&action, target, expected_version, payload);
    let operation_id = opts
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .or_else(|| {
            if !default_action.contains("create") {
                return None;
            }
            payload
                .get("client_request_id")
                .or_else(|| payload.get("idempotency_key"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty() && value.len() <= 200)
        })
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "{action}:{target}:{expected_version}:{actor}:{}:{fingerprint}",
                uuid::Uuid::new_v4()
            )
        });
    Some(ProtectedMutation {
        operation_id,
        request_fingerprint: fingerprint,
        action,
        reason: None,
        actor,
        organization,
        product: "synapsecitysos".into(),
    })
}

pub async fn write(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    input: Map<String, Value>,
    id: Option<&str>,
) -> Result<Map<String, Value>, ApiError> {
    let record_id = id
        .map(str::to_string)
        .or_else(|| input.get("id").and_then(serde_json::Value::as_str).map(str::to_string))
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let timestamp = now_iso();
    let mut data = stored_payload(&input);
    data.insert("id".into(), Value::String(record_id.clone()));
    data.entry("created_at".to_string())
        .or_insert_with(|| Value::String(timestamp.clone()));
    data.insert("updated_at".into(), Value::String(timestamp));
    if let Some(envelope) = protected_from_opts(
        opts,
        "sos.record.create",
        &record_id,
        0,
        &data,
    ) {
        return protected_create(client, opts, spec, &record_id, data, &envelope).await;
    }
    match client
        .records()
        .create(
            spec.id,
            Value::Object(data.clone()),
            Some(record_id.as_str()),
            Some(spec.public),
            opts,
        )
        .await
    {
        Ok(created) => Ok(record_data(&created)),
        // Creates are deliberately create-only. A client-supplied id that
        // already exists is a conflict; lifecycle writes must use the explicit
        // update endpoint and conditional versions.
        Err(error) if error.is_conflict() => Err(ApiError::conflict(
            "record_exists",
            format!("record {record_id} already exists"),
        )
        .with_details(json!({ "id": record_id }))),
        Err(error) => Err(ApiError::from(error)),
    }
}

pub async fn update(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
    patch: Map<String, Value>,
    if_version: Option<i64>,
) -> Result<Map<String, Value>, ApiError> {
    let current = get(client, opts, spec, id).await?;
    let current_version = current
        .get("record_version")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if let Some(expected) = if_version {
        if expected <= 0 {
            return Err(ApiError::bad_request(
                "record_version_invalid",
                "A conditional mutation requires a positive record version.",
            ));
        }
        if current_version > 0 && expected != current_version {
            return Err(ApiError::conflict(
                "record_version_conflict",
                format!("expected version {expected}, found {current_version}"),
            )
            .with_details(json!({ "current_version": current_version })));
        }
    }
    let expected = if_version.unwrap_or(current_version);
    if let Some(envelope) = protected_from_opts(
        opts,
        "sos.record.update",
        id,
        expected,
        &patch,
    ) {
        if expected <= 0 {
            return Err(ApiError::new(
                axum::http::StatusCode::PRECONDITION_REQUIRED,
                "record_version_required",
                "A protected mutation requires a positive authoritative record version.",
            ));
        }
        let mut protected_record = current.clone();
        for (key, value) in stored_payload(&patch) {
            protected_record.insert(key, value);
        }
        return protected_update(
            client,
            opts,
            spec,
            id,
            protected_record,
            expected,
            &envelope,
        )
        .await;
    }
    let mut merged = current;
    for (key, value) in stored_payload(&patch) {
        merged.insert(key, value);
    }
    merged.insert("id".into(), Value::String(id.to_string()));
    merged.insert("updated_at".into(), Value::String(now_iso()));
    merged.remove("record_version");
    let mut update_opts = opts.clone();
    if expected > 0 {
        update_opts = update_opts.if_version(expected);
    }
    match client
        .records()
        .update(
            spec.id,
            id,
            Value::Object(merged),
            Some(spec.public),
            &update_opts,
        )
        .await
    {
        Ok(updated) => Ok(record_data(&updated)),
        Err(error) if error.is_conflict() => Err(ApiError::conflict(
            "record_version_conflict",
            format!("record {id} was modified by another request"),
        )
        .with_details(json!({ "current_version": current_version }))),
        Err(error) => Err(ApiError::from(error)),
    }
}

/// CAS update when the caller already holds the full merged record and the
/// authoritative version. This avoids the pre-read in [`update`], which would
/// otherwise observe a version that is stale relative to the caller's own
/// durable intent/lock write in a two-step operation.
pub async fn update_known(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    id: &str,
    record: Map<String, Value>,
    if_version: i64,
) -> Result<Map<String, Value>, ApiError> {
    if if_version <= 0 {
        return Err(ApiError::new(
            axum::http::StatusCode::PRECONDITION_REQUIRED,
            "record_version_required",
            "A conditional mutation requires a positive authoritative record version.",
        ));
    }
    let mut merged = stored_payload(&record);
    merged.insert("id".into(), Value::String(id.to_string()));
    merged.insert("updated_at".into(), Value::String(now_iso()));
    merged.remove("record_version");
    let mut update_opts = opts.clone();
    if if_version > 0 {
        update_opts = update_opts.if_version(if_version);
    }
    match client
        .records()
        .update(
            spec.id,
            id,
            Value::Object(merged),
            Some(spec.public),
            &update_opts,
        )
        .await
    {
        Ok(updated) => Ok(record_data(&updated)),
        Err(error) if error.is_conflict() => Err(ApiError::conflict(
            "record_version_conflict",
            format!("record {id} was modified by another request"),
        )
        .with_details(json!({ "current_version": if_version }))),
        Err(error) => Err(ApiError::from(error)),
    }
}

pub struct PublicRows {
    pub items: Vec<Map<String, Value>>,
    pub truncated: bool,
}

pub async fn list_all_public(
    client: &Client,
    opts: &RequestOptions,
    spec: DatasetSpec,
    max_records: usize,
) -> Result<PublicRows, ApiError> {
    let max = max_records.max(1);
    let mut items = Vec::new();
    let mut offset = 0i64;
    let mut truncated = false;
    loop {
        if items.len() >= max {
            break;
        }
        let limit = ((max - items.len()).min(MAX_PAGE_SIZE as usize)) as i64;
        let entities = client
            .datasets()
            .entities(spec.id, Some(limit), Some(offset), opts)
            .await
            .map_err(ApiError::from)?;
        let batch: Vec<Map<String, Value>> = entities.iter().filter_map(from_ngsi_ld).collect();
        let batch_len = batch.len();
        items.extend(batch);
        offset += batch_len as i64;
        if batch_len < limit as usize {
            break;
        }
        if items.len() >= max {
            truncated = true;
        }
    }
    items.truncate(max);
    Ok(PublicRows { items, truncated })
}

pub fn from_ngsi_ld(entity: &Value) -> Option<Map<String, Value>> {
    let source = entity.as_object()?;
    let id = source
        .get("id")
        .or_else(|| source.get("entityId"))
        .and_then(serde_json::Value::as_str)?;
    let mut output = Map::new();
    output.insert("id".into(), Value::String(id.to_string()));
    for (key, value) in source {
        if key == "@context" || key == "id" || key == "type" {
            continue;
        }
        let mapped = match value {
            Value::Object(descriptor)
                if descriptor.get("type").and_then(serde_json::Value::as_str).is_some()
                    && (descriptor.contains_key("value") || descriptor.contains_key("object")) =>
            {
                match descriptor.get("type").and_then(serde_json::Value::as_str) {
                    Some("GeoProperty") => descriptor.get("value").cloned().unwrap_or(Value::Null),
                    Some("Relationship") => descriptor
                        .get("object")
                        .or_else(|| descriptor.get("value"))
                        .cloned()
                        .unwrap_or(Value::Null),
                    _ => descriptor.get("value").cloned().unwrap_or(Value::Null),
                }
            }
            other => other.clone(),
        };
        output.insert(key.clone(), mapped);
    }
    if let Some(entity_type) = source.get("type").and_then(serde_json::Value::as_str) {
        output
            .entry("entity_type".to_string())
            .or_insert_with(|| Value::String(entity_type.to_string()));
    }
    Some(output)
}

pub async fn dependency_health(client: &Client, opts: &RequestOptions) -> Value {
    let started = std::time::Instant::now();
    let checked_at = now_iso();
    match client.health(opts).await {
        Ok(_) => {
            let mut checks = Vec::new();
            for spec in DATASETS {
                match client.datasets().get(spec.id, opts).await {
                    Ok(dataset) => checks.push(json!({
                        "id": spec.id,
                        "reachable": true,
                        "status": dataset.status,
                        "public": spec.public,
                        "checked_at": checked_at,
                    })),
                    Err(error) if error.is_not_found() => checks.push(json!({
                        "id": spec.id,
                        "reachable": true,
                        "status": "missing",
                        "public": spec.public,
                        "checked_at": checked_at,
                    })),
                    Err(_) => checks.push(json!({
                        "id": spec.id,
                        "reachable": false,
                        "status": "error",
                        "public": spec.public,
                        "checked_at": checked_at,
                    })),
                }
            }
            let degraded = checks
                .iter()
                .any(|check| check.get("reachable").and_then(Value::as_bool) != Some(true));
            json!({
                "name": "synapsedx",
                "reachable": true,
                "status": if degraded { "degraded" } else { "ok" },
                "checked_at": checked_at,
                "latency_ms": started.elapsed().as_millis() as u64,
                "datasets": checks,
            })
        }
        Err(error) => json!({
            "name": "synapsedx",
            "reachable": false,
            "status": "unreachable",
            "checked_at": checked_at,
            "latency_ms": started.elapsed().as_millis() as u64,
            "detail": if error.status() == Some(404) { "Tier-2 health endpoint is not published" } else { "Tier-2 capabilities API did not respond" },
            "datasets": [],
        }),
    }
}

pub fn limit_of(query: &std::collections::HashMap<String, String>, fallback: i64) -> i64 {
    query
        .get("limit")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .map(|value| (value.floor() as i64).clamp(1, 500))
        .unwrap_or(fallback)
}

pub fn offset_of(query: &std::collections::HashMap<String, String>) -> i64 {
    query
        .get("skip")
        .or_else(|| query.get("offset"))
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .map(|value| (value.floor() as i64).max(0))
        .unwrap_or(0)
}

pub fn requested_version(
    headers: &HeaderMap,
    body: Option<&Map<String, Value>>,
) -> Result<Option<i64>, ApiError> {
    let from_header = match headers
        .get("if-match")
        .and_then(|value| value.to_str().ok())
    {
        Some(raw) => {
            let raw = raw.trim();
            if raw == "*" {
                None
            } else {
                let cleaned = raw.trim_start_matches("W/").trim_matches('"');
                match cleaned.parse::<i64>() {
                    Ok(value) => Some(value),
                    Err(_) => {
                        return Err(ApiError::bad_request(
                            "invalid_if_match",
                            "If-Match must be a numeric record version",
                        ))
                    }
                }
            }
        }
        None => None,
    };
    let from_body = body
        .and_then(|value| {
            value
                .get("if_version")
                .or_else(|| value.get("ifVersion"))
                .or_else(|| value.get("expected_version"))
                .or_else(|| value.get("expectedVersion"))
        })
        .and_then(|value| {
            if value.is_null() || value.as_str() == Some("") {
                None
            } else {
                value.as_i64()
            }
        });
    match (from_header, from_body) {
        (Some(a), Some(b)) if a != b => Err(ApiError::bad_request(
            "version_precondition_mismatch",
            "If-Match and if_version disagree",
        )),
        (Some(value), _) | (_, Some(value)) => Ok(Some(value)),
        _ => Ok(None),
    }
}

pub fn actor_of(session: Option<&Claims>) -> Option<String> {
    session.map(|claims| claims.username.clone())
}

pub fn session_of(headers: &HeaderMap, config: &Config) -> Option<Claims> {
    auth::session_from_headers(config, headers)
}

#[cfg(test)]
mod tests {
    use super::{assert_dataset_prefixes, data_request_options, request_options, DATASETS};
    use serde_json::json;
    use synapsedx::{Client, Credentials, RecordListQuery, RequestOptions};
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn sos_datasets_use_the_sos_prefix() {
        assert_dataset_prefixes().expect("SOS datasets must use the sos- prefix");
        for spec in DATASETS {
            assert!(spec.id.starts_with("sos-"), "foreign dataset: {}", spec.id);
            assert!(!spec.id.starts_with("city-"), "city dataset leaked: {}", spec.id);
        }
    }

    #[test]
    fn data_credentials_are_selected_explicitly_and_never_from_a_header() {
        let mut config = crate::config::Config::for_test("http://127.0.0.1:1");
        config.tier2_api_key = Some("config-key".into());
        config.tier2_token = Some("config-token".into());
        let opts = data_request_options(&config);
        assert_eq!(opts.api_key.as_deref(), Some("config-key"));
        assert!(opts.token.is_none());

        config.tier2_api_key = None;
        let opts = data_request_options(&config);
        assert_eq!(opts.token.as_deref(), Some("config-token"));
        assert!(opts.api_key.is_none());
    }

    #[tokio::test]
    async fn sdk_records_request_uses_expected_path_and_override_key() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/capabilities/datasets/sos-emergency-events/records",
            ))
            .and(query_param("limit", "10"))
            .and(query_param("offset", "0"))
            .and(header("x-api-key", "override-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items": [],
                "total": 0,
                "limit": 10,
                "offset": 0,
                "nextCursor": null
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = Client::new(server.uri(), Credentials::none()).unwrap();
        let opts = RequestOptions::new().api_key("override-key");
        let page = client
            .records()
            .list(
                "sos-emergency-events",
                RecordListQuery::new().limit(10).offset(0),
                &opts,
            )
            .await
            .unwrap();
        assert!(page.items.is_empty());
        assert_eq!(page.total, 0);
    }

    #[tokio::test]
    async fn create_with_an_existing_id_returns_conflict_without_overwriting() {
        let server = MockServer::start().await;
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
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(
                "/v1/capabilities/datasets/sos-emergency-events/records",
            ))
            .respond_with(ResponseTemplate::new(409).set_body_json(json!({
                "error": "record_exists"
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = Client::new(server.uri(), Credentials::none()).unwrap();
        let opts = RequestOptions::new().api_key("test-key");
        let mut input = serde_json::Map::new();
        input.insert("title".into(), json!("Attempted overwrite"));
        let error = super::write(&client, &opts, super::EVENTS, input, Some("existing-event"))
            .await
            .expect_err("create must not upsert");
        assert_eq!(error.status, axum::http::StatusCode::CONFLICT);
        assert_eq!(error.code, "record_exists");
    }

    /// Read-only diagnostic. Run only with explicit dev credentials:
    /// `cargo test -j1 live_tier2_records_trace -- --ignored --nocapture`
    /// It prints status/path/message only, never request headers or secrets.
    #[tokio::test]
    #[ignore]
    async fn live_tier2_records_trace() {
        let config = crate::config::Config::from_env().expect("valid Tier-2 config");
        let client = config.tier2_client().expect("Tier-2 client");
        let opts = request_options(&config, &axum::http::HeaderMap::new(), None);
        match client.datasets().get("sos-emergency-events", &opts).await {
            Ok(dataset) => eprintln!("dataset status={} id={}", dataset.status, dataset.id),
            Err(error) => eprintln!("dataset error={error}"),
        }
        match client
            .records()
            .list(
                "sos-emergency-events",
                RecordListQuery::new().limit(1).offset(0),
                &opts,
            )
            .await
        {
            Ok(page) => eprintln!("records total={} status=ok", page.total),
            Err(error) => panic!("records error={error}"),
        }
    }
    #[tokio::test]
    async fn read_only_helpers_never_provision_or_reconcile_datasets() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        // Any dataset metadata call is a provisioning side effect. It must not
        // happen on a read. The mock fails loudly if it is called.
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets"))
            .respond_with(ResponseTemplate::new(500).set_body_json(json!({"error":"must_not_call"})))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records/rec-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id":"rec-1","version":2,"data":{"id":"rec-1","title":"Read only"},"createdAt":"","updatedAt":""
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/capabilities/datasets/sos-operational-tickets/records"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "items":[{"id":"rec-1","version":2,"data":{"id":"rec-1"},"createdAt":"","updatedAt":""}],
                "total":1,"limit":500,"offset":0,"nextCursor":null
            })))
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), Credentials::none()).unwrap();
        let opts = RequestOptions::new();
        let item = super::get(&client, &opts, super::TICKETS, "rec-1").await.unwrap();
        assert_eq!(item.get("title").and_then(serde_json::Value::as_str), Some("Read only"));
        let rows = super::list_all(&client, &opts, super::TICKETS, 10).await.unwrap();
        assert_eq!(rows.items.len(), 1);
        let error = super::update_known(&client, &opts, super::TICKETS, "rec-1", json!({}).as_object().unwrap().clone(), 0).await.unwrap_err();
        assert_eq!(error.status, axum::http::StatusCode::PRECONDITION_REQUIRED);
        assert_eq!(error.code, "record_version_required");
    }

}
