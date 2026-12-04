# Identity and credential contract — Stage 2

## Authoritative identity

SOS now preserves the verified organization returned by
`GET /v1/capabilities/auth/me`:

```json
{
  "user": {
    "id": "user-1",
    "email": "responder@example.org",
    "org_id": "org-a",
    "email_verified": true,
    "auth_version": 4
  },
  "kind": "user"
}
```

- `client.auth().me()` uses the user bearer only; no machine key is attached.
- `identity_from_me` requires a non-empty `org_id` and returns
  `identity_organization_missing` otherwise.
- `Claims` and `AuthUser` carry `organization_id`, `email_verified` and
  `auth_version`.
- `auth_exchange` rejects an organization different from
  `SOS_ORGANIZATION_ID`.
- The SOS session cannot be created for an identity without an organization.
- `IMMEDIATE` organization context is the user row selected by the Tier‑1
  token. `/v1/auth/contexts/switch` reissues a token for the target user row;
  SOS therefore receives the active row's `org_id`, not an arbitrary email
  domain or request header.

`SOS_ORGANIZATION_ID` is required in production. In a test configuration it is
`org-a`.

## Credential separation

| Purpose | Credential | Code |
| --- | --- | --- |
| Identity exchange | user Tier‑2 bearer only | `identity_request_options`, `identity_tier2` |
| SOS session | locally signed JWT | `issue_session` |
| Product data (`sos-*`) | configured account/service machine credential only | `data_request_options` |
| Approvals / four-eyes | user Tier‑2 bearer | `user_request_options` |
| Notifications | product machine credential (opt-in) | `deliver_notification` |

`data_request_options` never accepts a browser `X-API-Key`; it selects exactly
one configured server credential. The SDK base client is credential-free, so
a request cannot accidentally send both a bearer and a machine key.

## Dataset organization binding

`Ticket` and `DamageAssessment` now have `organization_id`.

- creation always uses the session organization; a body field cannot override
  it;
- list/summary/children/routing scans filter by the session organization;
- direct GET/action/transfer/dependency/relationship/correction/history reject
  a record from another organization as not found;
- relationship and dependency targets are checked on both sides;
- records without an organization binding are **not exposed**; the response is
  `ticket_organization_missing` / `damage_organization_missing`. This is a
  fail-closed migration state, not global access.

## Session revocation and revalidation

`SOS_SESSION_REVALIDATE_SECONDS` (default 60, test default 0) controls a
bounded in-process cache keyed by session `jti`.

On cache miss/expiry SOS calls `auth/me` again and rejects the session if:

- the organization changed (`session_organization_changed`);
- the upstream `auth_version` changed (`session_revoked`);
- the locally derived role changed (`session_role_changed`);
- the upstream identity cannot be verified (`*` from identity error mapping).

Maximum revocation/role-change latency is therefore bounded by the configured
interval plus the identity call. A stale signed SOS JWT is not accepted for its
full natural lifetime when revalidation is enabled. Service principals are not
revalidated through `/auth/me`; the ingest principal remains route-scoped.

## Bootstrap and least privilege

- `SOS_BOOTSTRAP_ADMIN_SUBJECTS` contains verified `org_id:user_id` pairs.
  Email alone never grants admin. `email_verified` must be true and the
  organization must equal `SOS_ORGANIZATION_ID`.
- `SOS_BOOTSTRAP_ADMIN_EMAILS` is deprecated and ignored; it only emits a
  warning.
- Default role is now `volunteer` (read-only). `responder`, `operator`,
  `manager` and `admin` require explicit configuration; `admin` is never
  accepted as a default.
- An ordinary exchanged identity is therefore not automatically a writer.

## Required operator configuration

```dotenv
SOS_ORGANIZATION_ID=<verified org id>
SOS_BOOTSTRAP_ADMIN_SUBJECTS=<org id>:<verified user id>
SOS_AUTH_DEFAULT_ROLE=volunteer
SOS_SESSION_REVALIDATE_SECONDS=60
SOS_NOTIFICATIONS_ENABLED=false
SYNAPSEDX_API_KEY=<account-level machine key with product dataset access>
```

The machine key must be account-level (not user-bound). SOS does not claim
multi-organization support in this stage; one SOS deployment is bound to one
organization. A per-org credential/generic grant remains the upstream proposal
for multi-org deployments.
