# Minimal upstream change proposals

These are proposals only. No Tier‑1/Tier‑2 source was modified. Each proposal is
generic and reusable by any Tier‑3 product; none contains disaster/ticket
semantics.

## P1 — Generic product write grant (optional, for multi-org user-scoped writes)

### Problem

Tier‑2 intentionally rejects `sos-*`/`city-*` writes from ordinary user tokens.
SOS can use its machine credential in a single-org deployment, but then all
users share the service tenant. Multi-org SOS needs either per-org service
credentials or a user-scoped product write grant.

### Proposed contract (Tier‑2)

Add to the dataset document a generic field:

```json
{
  "managedBy": "app",
  "product": "sos",
  "writeRoles": ["operator", "manager", "admin"],
  "readRoles": ["responder", "operator", "manager", "admin"]
}
```

- The product is derived from the dataset prefix (`sos-`/`city-`) or the
  `product` field; no SOS-specific branch.
- `workspaceAccess(org, subject)` supplies the caller's app roles.
- `canWriteDataset` allows a product write when:
  1. the caller is a verified user in the dataset tenant,
  2. the dataset is `managedBy: app`,
  3. the caller's app role is in `writeRoles`,
  4. the caller presents an explicit write-capable credential (not the
     wildcard-only member token),
  5. all existing tenant checks pass.
- All other product-write paths remain denied.
- The machine credential path remains for service/background operations.
- Dataset creation/updating of `writeRoles` remains admin-only.

### Why generic

It is a policy field on any product dataset, usable by City and SOS without
importing product code. It does not create a new service.

### Security

- The role list must be server-validated against the existing product role
  catalog.
- A user-bound self-minted API key must not gain authority from this policy;
  the existing `hasWriteScope` restrictions remain.
- Explicit Deny/tenant checks stay first.

### Compatibility/migration

Additive; existing datasets default to current behavior. Migration is optional:
set `managedBy: app` and roles only for datasets that need it. Rollback is
setting `managedBy: service`/removing roles.

### Tests

- member with app role writes only allowed product dataset;
- member without role gets 403/404;
- foreign tenant gets 404;
- user-bound API key still denied;
- machine credential still works;
- dataset policy change audited.

## P2 — Generic append-only business audit event

### Problem

Tier‑2 audit is operation-level, best-effort and lacks reason/approval/before/
after. Base change feed has full post-state but no actor/reason and no Tier‑2
proxy. SOS cannot preserve a complete business audit through a supported API.

### Proposed contract (Tier‑2)

`POST /v1/capabilities/audit/events` (write scope; tenant from principal):

```json
{
  "eventId": "client-generated-uuid-or-key",
  "entityType": "ticket",
  "entityId": "ticket-123",
  "datasetId": "sos-operational-tickets",
  "recordId": "ticket-123",
  "recordVersion": 7,
  "action": "ticket.transfer_accepted",
  "actorId": "verified-principal-subject",
  "reason": "specialist handoff",
  "approvalRef": "approval-...",
  "correlationId": "request-id",
  "before": { "...": "material subset or diff" },
  "after": { "...": "material subset or diff" },
  "evidence": [{"type": "file", "id": "..."}],
  "at": "2026-12-03T..."
}
```

- `actorId` and `tenant` are overwritten/derived from the verified principal;
  the body cannot choose another actor or tenant.
- `eventId` is unique per tenant; retries return the existing event.
- The stored record is create-only; no update/delete route.
- Query reuses `GET /v1/capabilities/audit` with `eventId/entity/action/
  correlationId` filters; add `audit:read` or a stricter entity policy.
- Optional `before/after` values must be bounded and must not contain secrets.
- For high-assurance, the API can store a hash of `before`/`after` and an
  event-chain hash; this makes tampering detectable for consumers that know the
  chain head.

### Atomicity

This endpoint alone is **not** atomic with the record write. Two options:

1. **Pragmatic:** SOS writes an audit intent before the mutation, then the
   mutation, then a commit event; intent/commit are append-only and reconcile
   by `eventId`. A partial state is visible, not silently lost.
2. **Strict:** Tier‑1 Base adds a generic `transaction`/`batch` endpoint that
   writes one document change plus one audit document in the same Postgres
   transaction. That is a **Tier‑1 platform change**, not a distributed
   transaction.

Do not describe the pragmatic option as atomic.

### Compatibility/migration

Additive endpoint/collection; existing `/capabilities/audit` read data remains.
Retention policy and export must be defined. No SOS-specific fields in the
generic API; `entityType`/`action` are opaque strings.

### Tests

- actor/tenant cannot be spoofed by body;
- duplicate `eventId` returns the same event;
- no update/delete route;
- tenant isolation;
- before/after size limits;
- hash-chain verification if implemented.

## P3 — Generic workspace resource registration and Tier‑3 action bridge

### Problem

`PRODUCT_RESOURCES` is a static allowlist. A `tickets` entry alone would expose
raw records to table widgets and leave forms to either direct-write (breaking
invariants) or no-op. Workflows have a verified `submittedBy` but no supported
Tier‑3 API credential/action bridge.

### Proposed contract (Tier‑2)

Extend the catalog resource descriptor generically:

```json
{
  "key": "operational-tickets",
  "product": "sos",
  "dataset": "sos-operational-tickets",
  "readOnly": true,
  "actions": [
    {
      "id": "accept",
      "label": "Accept",
      "workflowRef": "sos-ticket-accept",
      "inputSchema": { "...": "..." }
    }
  ]
}
```

- `dataset` is a read allowlist; the catalog never returns a URL.
- Mutations are only `actions`, executed by the existing workflow artifact
  mechanism; no generic dataset write for product resources.
- A new generic **Tier‑3 API action** node/credential binding lets a workflow
  call a registered public HTTPS Tier‑3 endpoint with:
  - a service credential (server-side secret, never browser-visible),
  - the verified `submittedBy` subject and org id as signed/trusted headers,
  - a correlation id.
- SOS verifies the service credential and the signed actor context, then applies
  its own state machine. It must not trust a plain body `actor` field.
- Alternatively, use a Tier‑1 delegated token minted for `submittedBy` (already
  possible with an account-level key and `/v1/auth/exchange`) and have SOS
  accept the delegated token via `/auth/me`; this requires enabling
  `SYNAPSEDX_TRUST_DELEGATED_TOKENS` after the Tier‑1 fixes and a workflow
  credential allowed for the IAM origin.

### Why generic

Any product can register a resource with read dataset + action workflows. DX
does not learn SOS ticket rules; SOS owns them.

### Security

- no arbitrary URLs; the existing public-HTTPS allowlist applies;
- service credential scoped to the product action;
- actor context signed by DX or carried in a delegated token, not client body;
- SOS still enforces owner/role/CAS/history;
- table widgets are read-only for product state.

### Compatibility/migration

Additive catalog fields; existing static resources continue. Plugin schema
version bump; old bundles remain valid.

### Tests

- catalog rejects unknown products/URLs;
- a form cannot write the dataset directly;
- action reaches SOS with verified actor;
- SOS rejects a forged actor/tenant;
- read table is filtered by SOS authorization (or dataset tenancy);
- revision/checksum pinning remains.

## P4 — Optional Base change-feed proxy

### Contract

`GET /v1/capabilities/datasets/:id/changes?since=&after=&limit=`
(Tier‑2, tenant-scoped) forwards to Tier‑1 Base
`/v1/base/collections/:collection/changes` with the service credential and
maps dataset id to the internal collection.

### Use

- raw post-state history/reconstruction;
- export/audit verification;
- complement P2.

### Limits

- no actor/reason/approval;
- at-least-once/best-effort ordering;
- full data may contain sensitive fields; must be permissioned and redacted;
- do not substitute for P2.

This is smaller than a new audit service but not sufficient alone for business
audit.

## P5 — Optional notification team/role targeting

Not required for initial integration. SOS can resolve team/role recipients via
existing generic `people`/`org-units` and send to emails/userIds. If the
operator wants first-class targeting, add a generic recipient selector:

```json
{"recipient": {"teamId": "...", "role": "..."}}
```

Tier‑1 would resolve membership and fan out; delivery/ack semantics remain
unchanged. This is a convenience, not a blocker.

## Proposal order

1. **SOS-only first:** org claim, machine data credential, idempotency,
   dependency graph record, reconciliation, notification integration, read
   filtering.
2. **Tier‑2 generic P3** if a ticket UI is required.
3. **Tier‑2 generic P2** (and P1 if multi-org user-scoped writes are required).
4. **Tier‑1 transactional audit** only if strict atomicity is a hard acceptance
   criterion.
