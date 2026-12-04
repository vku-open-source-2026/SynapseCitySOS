// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
//! Stateless SOS auth shell: HS256 JWT access/refresh sessions plus the
//! Tier-2 identity boundary.

use std::collections::HashSet;

use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::config::Config;
use crate::error::ApiError;

pub const ACCESS_TOKEN_TTL_SECONDS: i64 = 60 * 60;
pub const REFRESH_TOKEN_TTL_SECONDS: i64 = 60 * 60 * 24 * 30;

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_MANAGER: &str = "manager";
pub const ROLE_OPERATOR: &str = "operator";
pub const ROLE_RESPONDER: &str = "responder";
pub const ROLE_VOLUNTEER: &str = "volunteer";
pub const ROLE_CITIZEN: &str = "citizen";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub email: String,
    pub full_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub role: String,
    pub status: String,
    pub permissions: Vec<String>,
    pub typ: String,
    pub iat: i64,
    pub exp: i64,
    pub jti: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier2_token: Option<String>,
}

/// Short-lived actor assertion minted by SynapseDX for a verified workspace
/// user. The token is scoped to one product resource/action pair; SOS still
/// applies its own role mapping and domain validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub email: String,
    pub org: String,
    pub role: String,
    pub resource: String,
    pub action: String,
    pub iat: i64,
    pub exp: i64,
    pub jti: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget_id: Option<String>,
}

pub const DELEGATION_ISSUER: &str = "synapsedx";
pub const DELEGATION_AUDIENCE: &str = "synapsecity-sos";

/// Verify a delegated workspace action token. The token carries the actor,
/// organization, role and the exact resource/action it may invoke. It never
/// carries a Tier-2 bearer or a machine credential.
pub fn verify_delegation(config: &Config, token: &str) -> Result<(Claims, DelegationClaims), ApiError> {
    let secret = config.delegation_secret.as_deref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "delegated_actions_disabled",
            "Delegated workspace actions are not configured for this SOS deployment.",
        )
    })?;
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_audience(&[DELEGATION_AUDIENCE]);
    validation.set_issuer(&[DELEGATION_ISSUER]);
    validation.leeway = 5;
    validation.validate_exp = true;
    validation.required_spec_claims = ["exp", "iss", "aud", "sub"]
        .iter()
        .map(|value| value.to_string())
        .collect();
    let decoded = decode::<DelegationClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .map_err(|_| {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "delegation_invalid",
            "The delegated workspace action token is invalid or expired.",
        )
    })?;
    let token = decoded.claims;
    let now = Utc::now().timestamp();
    if token.exp <= now
        || token.iat > now + 30
        || token.exp.saturating_sub(token.iat) > config.delegation_max_ttl_seconds
    {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "delegation_invalid",
            "The delegated workspace action token is expired or exceeds the accepted lifetime.",
        ));
    }
    if token.org.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "delegation_organization_missing",
            "The delegated workspace action token has no verified organization.",
        ));
    }
    if let Some(expected) = config.organization_id.as_deref() {
        if token.org != expected {
            return Err(ApiError::forbidden(
                "delegation_organization_mismatch",
                "The delegated workspace action belongs to another organization.",
            ));
        }
    }
    if !is_auth_role(&token.role) {
        return Err(ApiError::forbidden(
            "delegation_role_invalid",
            "The delegated workspace action carries an unsupported SOS role.",
        ));
    }
    if token.resource.trim().is_empty() || token.action.trim().is_empty() {
        return Err(ApiError::forbidden(
            "delegation_scope_missing",
            "The delegated workspace action token has no resource/action scope.",
        ));
    }
    let username = if token.username.trim().is_empty() {
        token.sub.clone()
    } else {
        token.username.clone()
    };
    let claims = Claims {
        sub: token.sub.clone(),
        username,
        email: token.email.clone(),
        full_name: token.email.clone(),
        phone: None,
        role: token.role.clone(),
        status: "active".into(),
        permissions: role_permissions(&token.role),
        typ: "access".into(),
        iat: token.iat,
        exp: token.exp,
        jti: token.jti.clone(),
        organization_id: Some(token.org.clone()),
        email_verified: true,
        auth_version: None,
        auth_source: Some("dx-delegation".into()),
        tier2_token: None,
    };
    Ok((claims, token))
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub username: String,
    pub email: String,
    pub full_name: String,
    pub phone: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
    pub status: String,
    pub language: String,
    pub organization_id: Option<String>,
    pub email_verified: bool,
    pub auth_version: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct SessionExtras {
    pub auth_source: Option<String>,
    pub tier2_token: Option<String>,
    pub organization_id: Option<String>,
}

impl Default for SessionExtras {
    fn default() -> Self {
        Self {
            auth_source: None,
            tier2_token: None,
            organization_id: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuthResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub user: AuthUser,
}

impl AuthResponse {
    pub fn json(&self) -> Value {
        json!({
            "access_token": self.access_token,
            "refresh_token": self.refresh_token,
            "token_type": "Bearer",
            "expires_in": ACCESS_TOKEN_TTL_SECONDS,
            "user": user_json(&self.user),
        })
    }
}

pub fn user_json(user: &AuthUser) -> Value {
    json!({
        "id": user.id,
        "username": user.username,
        "email": user.email,
        "full_name": user.full_name,
        "phone": user.phone,
        "role": user.role,
        "status": user.status,
        "permissions": user.permissions,
        "language": user.language,
        "organization_id": user.organization_id,
        "email_verified": user.email_verified,
        "created_at": user.created_at,
        "updated_at": user.updated_at,
    })
}

pub fn is_auth_role(value: &str) -> bool {
    matches!(
        value,
        ROLE_ADMIN | ROLE_MANAGER | ROLE_OPERATOR | ROLE_RESPONDER | ROLE_VOLUNTEER | ROLE_CITIZEN
    )
}

pub fn role_permissions(role: &str) -> Vec<String> {
    let values: &[&str] = match role {
        ROLE_ADMIN => &[
            "emergency:read",
            "emergency:write",
            "emergency:dispatch",
            "emergency:eop",
            "emergency:admin",
        ],
        ROLE_MANAGER => &[
            "emergency:read",
            "emergency:write",
            "emergency:dispatch",
            "emergency:eop",
        ],
        ROLE_OPERATOR => &["emergency:read", "emergency:write", "emergency:dispatch"],
        ROLE_RESPONDER => &["emergency:read", "emergency:write"],
        ROLE_VOLUNTEER | ROLE_CITIZEN => &["emergency:read"],
        _ => &["emergency:read"],
    };
    values.iter().map(|value| value.to_string()).collect()
}

pub fn has_permission(claims: &Claims, permission: &str) -> bool {
    let permissions = if claims.permissions.is_empty() {
        role_permissions(&claims.role)
    } else {
        claims.permissions.clone()
    };
    permissions
        .iter()
        .any(|value| value == permission || value == "emergency:admin")
}

pub fn demo_session_role(kind: &str) -> String {
    let requested = std::env::var("SOS_DEMO_AUTH_ROLE")
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let safe = if kind == "register" {
        ROLE_VOLUNTEER
    } else {
        ROLE_RESPONDER
    };
    if requested.is_empty() || !is_auth_role(&requested) {
        return safe.into();
    }
    if matches!(
        requested.as_str(),
        ROLE_ADMIN | ROLE_MANAGER | ROLE_OPERATOR
    ) {
        return safe.into();
    }
    requested
}

pub fn role_for_identity(config: &Config, identity: &VerifiedIdentity) -> String {
    // Administrative bootstrap is bound to a verified subject and the
    // deployment's authoritative organization. An email address alone is not
    // proof of identity and never grants admin.
    if identity.email_verified {
        if let Some(org) = identity.organization_id.as_deref() {
            if config.organization_id.as_deref() == Some(org)
                && config
                    .bootstrap_admin_subjects
                    .contains(&format!("{org}:{}", identity.user_id))
            {
                return ROLE_ADMIN.into();
            }
        }
    }
    let allowed = [
        ROLE_RESPONDER,
        ROLE_VOLUNTEER,
        ROLE_CITIZEN,
        ROLE_OPERATOR,
        ROLE_MANAGER,
    ];
    if allowed.contains(&config.default_role.as_str()) {
        config.default_role.clone()
    } else {
        ROLE_VOLUNTEER.into()
    }
}

pub fn shell_user(
    username: &str,
    email: Option<&str>,
    full_name: Option<&str>,
    phone: Option<&str>,
    role: &str,
) -> AuthUser {
    let role = if is_auth_role(role) {
        role
    } else {
        ROLE_RESPONDER
    };
    let timestamp = crate::now_iso();
    let email = email
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            if username.contains('@') {
                username.to_string()
            } else {
                format!("{username}@sos.synapsecity.sbs")
            }
        });
    AuthUser {
        id: format!("sos-session-{}", Uuid::new_v4()),
        username: username.to_string(),
        email,
        full_name: full_name
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| username.to_string()),
        phone: phone.map(|value| value.to_string()),
        role: role.to_string(),
        permissions: role_permissions(role),
        status: "active".into(),
        language: "vi".into(),
        organization_id: None,
        email_verified: false,
        auth_version: None,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    }
}

fn claims_for(user: &AuthUser, typ: &str, extras: &SessionExtras) -> Claims {
    let now = Utc::now().timestamp();
    let ttl = if typ == "access" {
        ACCESS_TOKEN_TTL_SECONDS
    } else {
        REFRESH_TOKEN_TTL_SECONDS
    };
    Claims {
        sub: user.id.clone(),
        username: user.username.clone(),
        email: user.email.clone(),
        full_name: user.full_name.clone(),
        phone: user.phone.clone(),
        role: user.role.clone(),
        status: user.status.clone(),
        permissions: user.permissions.clone(),
        typ: typ.to_string(),
        iat: now,
        exp: now + ttl,
        jti: Uuid::new_v4().to_string(),
        organization_id: extras
            .organization_id
            .clone()
            .or_else(|| user.organization_id.clone()),
        email_verified: user.email_verified,
        auth_version: user.auth_version,
        auth_source: extras.auth_source.clone(),
        tier2_token: extras.tier2_token.clone(),
    }
}

fn encode_token(config: &Config, claims: &Claims) -> Result<String, ApiError> {
    encode(
        &Header::new(Algorithm::HS256),
        claims,
        &EncodingKey::from_secret(config.auth_secret.as_bytes()),
    )
    .map_err(|error| ApiError::internal(error))
}

pub fn issue_session(
    config: &Config,
    user: &AuthUser,
    mut extras: SessionExtras,
) -> Result<AuthResponse, ApiError> {
    if extras.organization_id.is_none() {
        extras.organization_id = user
            .organization_id
            .clone()
            .or_else(|| config.organization_id.clone());
    }
    let access = claims_for(user, "access", &extras);
    let refresh = claims_for(user, "refresh", &extras);
    Ok(AuthResponse {
        access_token: encode_token(config, &access)?,
        refresh_token: encode_token(config, &refresh)?,
        user: user.clone(),
    })
}

pub fn verify_token(config: &Config, token: &str, expected_type: &str) -> Option<Claims> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    validation.leeway = 0;
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(config.auth_secret.as_bytes()),
        &validation,
    )
    .ok()?;
    let claims = data.claims;
    if claims.typ != expected_type {
        return None;
    }
    if claims.sub.is_empty() || claims.username.is_empty() {
        return None;
    }
    if claims.auth_source.as_deref() != Some("tier2") && !config.demo_auth_allowed() {
        return None;
    }
    if claims.auth_source.as_deref() != Some("service")
        && claims
            .organization_id
            .as_deref()
            .unwrap_or("")
            .is_empty()
    {
        return None;
    }
    Some(claims)
}

pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("authorization")?.to_str().ok()?.trim();
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

pub fn session_from_headers(config: &Config, headers: &HeaderMap) -> Option<Claims> {
    bearer_token(headers).and_then(|token| verify_token(config, &token, "access"))
}

/// Verify the scoped service principal used by the scheduled Tier-2 hazard
/// ingest. The secret is compared in constant time and is never accepted for
/// any other route.
pub fn service_principal_from_headers(config: &Config, headers: &HeaderMap) -> Option<Claims> {
    let expected = config.ingest_service_token.as_deref()?;
    let presented = bearer_token(headers)?;
    if presented.as_bytes().ct_eq(expected.as_bytes()).unwrap_u8() != 1 {
        return None;
    }
    let now = Utc::now().timestamp();
    Some(Claims {
        sub: "service:vndms-ingest".into(),
        username: "service:vndms-ingest".into(),
        email: "vndms-ingest@sos.synapsecity.sbs".into(),
        full_name: "VNDMS ingest service".into(),
        phone: None,
        role: ROLE_OPERATOR.into(),
        status: "active".into(),
        permissions: vec![
            "emergency:read".into(),
            "emergency:write".into(),
            "emergency:dispatch".into(),
        ],
        typ: "access".into(),
        iat: now,
        exp: now + 60,
        jti: Uuid::new_v4().to_string(),
        organization_id: config.organization_id.clone(),
        email_verified: false,
        auth_version: None,
        auth_source: Some("service".into()),
        tier2_token: None,
    })
}

pub fn require_session(config: &Config, headers: &HeaderMap) -> Result<Claims, ApiError> {
    session_from_headers(config, headers).ok_or_else(|| {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "A valid SOS session is required.",
        )
    })
}

pub fn require_permission(
    config: &Config,
    headers: &HeaderMap,
    permission: &str,
) -> Result<Claims, ApiError> {
    let claims = require_session(config, headers)?;
    if has_permission(&claims, permission) {
        Ok(claims)
    } else {
        Err(ApiError::forbidden(
            "forbidden",
            format!("The session does not grant {permission}."),
        ))
    }
}

pub fn user_from_claims(claims: &Claims) -> AuthUser {
    AuthUser {
        id: claims.sub.clone(),
        username: claims.username.clone(),
        email: claims.email.clone(),
        full_name: claims.full_name.clone(),
        phone: claims.phone.clone(),
        role: claims.role.clone(),
        permissions: claims.permissions.clone(),
        status: claims.status.clone(),
        language: "vi".into(),
        organization_id: claims.organization_id.clone(),
        email_verified: claims.email_verified,
        auth_version: claims.auth_version,
        created_at: crate::now_iso(),
        updated_at: crate::now_iso(),
    }
}

// ---------------------------------------------------------------------------
// Tier-2 identity
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct VerifiedIdentity {
    pub user_id: String,
    pub email: String,
    pub display_name: String,
    pub organization_id: Option<String>,
    pub email_verified: bool,
    pub auth_version: Option<i64>,
    pub kind: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Tier2Session {
    pub identity: VerifiedIdentity,
    pub token: Option<String>,
    pub refresh_token: Option<String>,
    pub exchanged: bool,
}

fn string_value(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn first_string(values: &[Option<&Value>]) -> String {
    values
        .iter()
        .filter_map(|value| value.and_then(|entry| entry.as_str()))
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

fn scopes_of(raw: &Value) -> Vec<String> {
    raw.get("scopes")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn identity_from_session(session: &Value) -> Result<VerifiedIdentity, ApiError> {
    let access_token = first_string(&[session.get("accessToken"), session.get("access_token")]);
    let refresh_token = first_string(&[session.get("refreshToken"), session.get("refresh_token")]);
    let user = session.get("user").cloned().unwrap_or_else(|| json!({}));
    let email = first_string(&[user.get("email"), session.get("email")]).to_ascii_lowercase();
    let user_id = first_string(&[
        user.get("id"),
        user.get("sub"),
        session.get("userId"),
        session.get("sub"),
    ]);
    if user_id.is_empty() && email.is_empty() {
        return Err(ApiError::bad_gateway(
            "identity_missing_subject",
            "The identity provider returned no subject.",
        ));
    }
    let display_name = first_string(&[
        user.get("display_name"),
        user.get("displayName"),
        user.get("full_name"),
    ]);
    let display_name = if display_name.is_empty() {
        if email.is_empty() {
            user_id.clone()
        } else {
            email.clone()
        }
    } else {
        display_name
    };
    let expires_in = session
        .get("expiresIn")
        .or_else(|| session.get("expires_in"))
        .and_then(Value::as_i64);
    let mut scopes = scopes_of(session);
    scopes.extend(scopes_of(&user));
    let organization_id = first_string(&[
        user.get("org_id"),
        user.get("organization_id"),
        user.get("orgId"),
        session.get("org_id"),
        session.get("organization_id"),
        session.get("orgId"),
    ]);
    Ok(VerifiedIdentity {
        user_id: if user_id.is_empty() {
            format!("user-{email}")
        } else {
            user_id
        },
        email,
        display_name,
        organization_id: (!organization_id.is_empty()).then_some(organization_id),
        email_verified: user
            .get("email_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        auth_version: user.get("auth_version").and_then(Value::as_i64),
        kind: first_string(&[session.get("kind"), user.get("kind")]),
        access_token: (!access_token.is_empty()).then_some(access_token),
        refresh_token: (!refresh_token.is_empty()).then_some(refresh_token),
        expires_in,
        scopes,
    })
}

/// Accept either the Tier-1 `auth/me` user object or a nested `{user: ...}`
/// envelope. The bearer token itself is never copied into the returned claims
/// except as the upstream credential used for later Tier-2 reads.
pub fn identity_from_me(raw: &Value) -> Result<VerifiedIdentity, ApiError> {
    let user = raw.get("user").unwrap_or(raw);
    let email = first_string(&[user.get("email"), raw.get("email")]).to_ascii_lowercase();
    let user_id = first_string(&[
        user.get("id"),
        user.get("sub"),
        user.get("userId"),
        raw.get("userId"),
        raw.get("sub"),
    ]);
    if user_id.is_empty() && email.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_tier2_token",
            "The Tier-2 token did not resolve to a user.",
        ));
    }
    let display_name = first_string(&[
        user.get("display_name"),
        user.get("displayName"),
        user.get("full_name"),
        user.get("name"),
    ]);
    let display_name = if display_name.is_empty() {
        if email.is_empty() {
            user_id.clone()
        } else {
            email.clone()
        }
    } else {
        display_name
    };
    let organization_id = first_string(&[
        user.get("org_id"),
        user.get("organization_id"),
        user.get("orgId"),
        raw.get("org_id"),
        raw.get("organization_id"),
        raw.get("orgId"),
        raw.get("org"),
    ]);
    if organization_id.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "identity_organization_missing",
            "The identity provider did not return an authoritative organization id.",
        ));
    }
    let mut scopes = scopes_of(raw);
    scopes.extend(scopes_of(user));
    Ok(VerifiedIdentity {
        user_id: if user_id.is_empty() {
            format!("user-{email}")
        } else {
            user_id
        },
        email,
        display_name,
        organization_id: Some(organization_id),
        email_verified: user
            .get("email_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        auth_version: user.get("auth_version").and_then(Value::as_i64),
        kind: first_string(&[raw.get("kind"), user.get("kind")]),
        access_token: None,
        refresh_token: None,
        expires_in: None,
        scopes,
    })
}

pub fn auth_error_status(error: &synapsedx::Error) -> (StatusCode, String, String) {
    match error.status() {
        Some(401) => (
            StatusCode::UNAUTHORIZED,
            "invalid_credentials".into(),
            "Email or password is incorrect.".into(),
        ),
        Some(400) | Some(422) => (
            StatusCode::BAD_REQUEST,
            "invalid_request".into(),
            "The identity provider rejected the request.".into(),
        ),
        Some(403) => (
            StatusCode::FORBIDDEN,
            "auth_rejected".into(),
            "The identity provider rejected this identity operation.".into(),
        ),
        Some(429) => (
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited".into(),
            "Too many authentication attempts.".into(),
        ),
        Some(409) => (
            StatusCode::CONFLICT,
            "identity_conflict".into(),
            "The identity already exists.".into(),
        ),
        Some(503) | Some(502) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_not_configured".into(),
            "The Tier-2 identity capability is unavailable.".into(),
        ),
        Some(404) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_not_configured".into(),
            "The Tier-2 identity capability is not published on this deployment.".into(),
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_not_configured".into(),
            "Identity verification is unavailable.".into(),
        ),
    }
}

pub fn identity_error(error: synapsedx::Error) -> ApiError {
    let (status, code, detail) = auth_error_status(&error);
    ApiError::new(status, code, detail)
}

pub fn bootstrap_admins_set(raw: &str) -> HashSet<String> {
    raw.split(',')
        .map(|entry| entry.trim().to_ascii_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use serde_json::json;

    #[test]
    fn scoped_service_principal_requires_the_exact_configured_secret() {
        let mut config = Config::for_test("http://127.0.0.1:1");
        config.ingest_service_token = Some("service-secret".into());
        let mut headers = HeaderMap::new();
        assert!(service_principal_from_headers(&config, &headers).is_none());
        headers.insert("authorization", HeaderValue::from_static("Bearer wrong"));
        assert!(service_principal_from_headers(&config, &headers).is_none());
        headers.insert(
            "authorization",
            HeaderValue::from_static("Bearer service-secret"),
        );
        let claims = service_principal_from_headers(&config, &headers).expect("service principal");
        assert_eq!(claims.auth_source.as_deref(), Some("service"));
        assert!(has_permission(&claims, "emergency:dispatch"));
        assert_eq!(claims.role, ROLE_OPERATOR);
    }

    #[test]
    fn bootstrap_admin_requires_verified_subject_and_matching_org() {
        let mut config = Config::for_test("http://127.0.0.1:1");
        config
            .bootstrap_admin_subjects
            .insert("org-a:user-1".into());
        let mut identity = VerifiedIdentity {
            user_id: "user-1".into(),
            email: "ops@example.com".into(),
            display_name: "Ops".into(),
            organization_id: Some("org-a".into()),
            email_verified: true,
            auth_version: Some(1),
            kind: "user".into(),
            access_token: None,
            refresh_token: None,
            expires_in: None,
            scopes: vec![],
        };
        assert_eq!(role_for_identity(&config, &identity), ROLE_ADMIN);
        identity.email_verified = false;
        assert_ne!(role_for_identity(&config, &identity), ROLE_ADMIN);
        identity.email_verified = true;
        identity.organization_id = Some("org-b".into());
        assert_ne!(role_for_identity(&config, &identity), ROLE_ADMIN);
        identity.organization_id = Some("org-a".into());
        identity.user_id = "different-user".into();
        assert_eq!(role_for_identity(&config, &identity), ROLE_VOLUNTEER);
        assert_eq!(config.default_role, ROLE_VOLUNTEER);
    }

    #[test]
    fn tier2_me_projection_accepts_nested_and_flat_user_objects() {
        let nested = identity_from_me(&json!({
            "user": { "id": "u1", "email": "Duty@Example.com", "displayName": "Duty", "org_id": "org-a", "email_verified": true, "auth_version": 1 }
        }))
        .expect("nested user");
        assert_eq!(nested.user_id, "u1");
        assert_eq!(nested.email, "duty@example.com");
        assert_eq!(nested.display_name, "Duty");
        let flat = identity_from_me(&json!({ "sub": "u2", "email": "ops@example.com", "org_id": "org-a" }))
            .expect("flat user");
        assert_eq!(flat.user_id, "u2");
        assert!(identity_from_me(&json!({})).is_err());
        assert_eq!(
            identity_from_me(&json!({ "user": { "id": "u3", "email": "x@example.com" } }))
                .unwrap_err()
                .code,
            "identity_organization_missing"
        );
    }
}
