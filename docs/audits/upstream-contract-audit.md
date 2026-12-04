# Upstream contract audit — identity, audit, notifications, plugins, consistency

Status: read-only audit of SynapseOne `3ebde6e` and SynapseDX `74d5130`,
against the uncommitted SOS worktree on `audit/ticket-collab-20261203`.
No Tier‑1/Tier‑2 source was modified. No production write, deploy or container
was created for this audit.

Source/runtime caveat: the SynapseOne working tree had **39 uncommitted
entries** during the audit (including IAM schema/index/db/gateway/notifications
files); these are operator/other-agent changes and were not touched. The audit
read the working tree, so a citation may include those changes, not only
`3ebde6e`. SynapseDX was clean at `74d5130`. The production
`synapsedx-capabilities-1` container was recreated externally at
`2026-12-03T19:45:19Z` during the audit; the production SOS/gateway/console
containers retained their earlier start times. All conclusions here are
source-based and must be rechecked against the deployed images before release.

> Correction notice: this report supersedes several conclusions in
> `2026-12-03-capability-reuse.md`, `2026-12-03-security-code-audit.md` and
> `2026-12-03-release-readiness.md`. The earlier reports correctly identified
> missing ticket UI/audit integration, but incorrectly implied that the
> platform did not expose audit/notification/identity contracts.

## 1. Executive findings

1. **Authoritative organization identity exists.** Tier‑1 IAM access tokens
   carry `org` (`apps/iam-service/src/tokens.ts`, `AccessClaims.org`), and
   `GET /v1/auth/me` returns `publicUser(user)` including `user.org_id`
   (`apps/iam-service/src/index.ts`, `apps/iam-service/src/db.ts`). Tier‑2
   `/v1/capabilities/auth/me` proxies that user object unchanged except for
   password fields (`apps/capabilities-service/src/routes/auth.ts`).
2. **SOS discards the organization id.** `auth::identity_from_me` reads only
   id/email/display-name/scopes. `VerifiedIdentity` and `Claims` have no
   organization field. This is an SOS-only fix.
3. **The larger blocker is credential selection, not identity metadata.**
   SOS sends the user bearer to Tier‑2 for record operations. Tier‑2 product
   data policy rejects private `sos-*`/`city-*` reads and writes from ordinary
   user tokens; only an organization administrator or a machine credential may
   touch product datasets (`routes/shared.ts:110-121,193-214`;
   `auth.ts:576-614`). Tests prove this: `common-workspace.test.ts` (4/4) and
   `records-security.test.ts` (3/3) pass, including a member write returning
   `403 workspace_action_required` and a product read returning `404`.
4. **Audit exists but is not a business audit ledger.** `/v1/capabilities/audit`
   and `synapsedx::audit().list(...)` are present in SDK `0.7.0` (byte-identical
   to the local DX SDK). Audit rows contain actor, tenant, action, datasetId,
   recordId, correlationId and optional details; record audit details currently
   contain only `{published}`. Writes are best-effort and not atomic with the
   record mutation (`platform.ts:602-628`). This is insufficient for full
   business history, but the API is not missing.
5. **A stronger raw history primitive exists at Tier‑1.** SynapseBase writes a
   transactional outbox row in the same Postgres transaction as each document
   mutation, and `GET /v1/base/collections/:collection/changes` exposes full
   post-mutation data, version, operation and event id
   (`apps/base-service/src/schema.ts:101-128`,
   `apps/base-service/src/store.rs:2188-2235,2794-2859`). It has no actor,
   reason or approval reference, and Tier‑2 does not expose it.
6. **Notification delivery exists and is usable.** Tier‑1 has a durable
   outbox, retries, idempotency per tenant/channel, delivery status/attempts,
   preferences and templates (`docs/notifications.md`; notifications service
   routes). Tier‑2 exposes send/list/get/cancel/templates/preferences and the
   Rust SDK `0.7.0` exposes `notifications.send/list/get/cancel`. SOS simply
   does not use it. Team/role targeting is not a platform field; SOS must
   resolve recipients, and non-admin sends need the configured recipient-domain
   allowlist (`SYNAPSEDX_NOTIFICATION_RECIPIENT_DOMAINS`) or a tenant admin.
7. **The plugin catalog is hardcoded, not dynamically extensible.**
   `PRODUCT_RESOURCES` in `apps/capabilities-service/src/workspace-plugins.ts`
   is a static allowlist. No API registers a new resource key. Adding only a
   `tickets` entry would let table widgets read raw records but would not let
   forms invoke the SOS state machine. The generic missing contract is a
   resource/action registration plus a verified Tier‑3 action bridge, not a
   disaster-specific module in DX.
8. **Cross-record atomicity is genuinely absent.** Base batch is per-operation
   and not all-or-nothing; Tier‑2 records bulk create is per-item; Tier‑2 audit
   is a separate best-effort write; notifications are a separate call. There is
   no multi-collection transaction or generic transactional outbox exposed to
   SOS. Some operations can be made idempotent/reconcilable in SOS; true
   atomicity requires a Tier‑1/Tier‑2 contract.
9. **The previous “browser E2E is blocked by the one-container policy” is too
   broad.** Host Chromium `1255` and Playwright are installed; a headless
   `chrome --dump-dom` run succeeded with no container. The real limitation is
   an isolated dev-server/dependency target and the absence of a ticket UI, not
   Docker.

## 2. Identity and organization flow

### 2.1 Tier‑1 IAM

- `AccessClaims.org` is an organization id and `signAccess` includes it in the
  bearer (`apps/iam-service/src/tokens.ts:53-75,100-130`).
- `issueSession` signs `org: user.org_id` (`apps/iam-service/src/index.ts:802-814`).
- `GET /v1/auth/me` verifies the bearer, reloads the user, checks
  `auth_version`, org suspension, and returns `{user: publicUser(user), kind}`
  (`apps/iam-service/src/index.ts:2545-2558`).
- `publicUser` strips only `password_hash`; `org_id`, `is_org_admin`,
  `email_verified` and the rest of the user row remain
  (`apps/iam-service/src/db.ts:213-220`).
- `GET /v1/auth/contexts` lists tenant contexts for the same verified email;
  `POST /v1/auth/contexts/switch` requires the target identity's password and
  issues a fresh token for the target user row
  (`apps/iam-service/src/index.ts:2567-2624`). A switched token therefore has
  the target row's `org_id`.
- Tier‑1 tests: compiled `dist/contexts.test.js` (1 suite, 1 test) and
  `dist/tokens.test.js` (15 tests) pass in this checkout.

### 2.2 Tier‑2 identity surface

- `GET /v1/capabilities/auth/me` calls `credentialClient(...).iam.me()` for a
  bearer and returns the redacted IAM result unchanged
  (`apps/capabilities-service/src/routes/auth.ts:326-338`). The `user.org_id`
  is therefore present.
- The Rust SDK `synapsedx` 0.7.0 exposes `auth().me()` returning raw `Value`
  (`sdks/capabilities-rust/src/auth.rs` and the crates.io registry copy are
  byte-identical for audit/notifications). SOS already calls this in
  `routes::auth_exchange`.
- Tier‑2 `principalFromVerify` also derives `tenantKey` org-first from the
  verified claim (`apps/capabilities-service/src/auth.ts:131-174`), so the
  verified credential itself carries the tenant.

### 2.3 SOS exchange and session

- `routes::auth_exchange` calls Tier‑2 `auth/me` with the user's bearer
  (`apps/sos-service/src/routes.rs:640-679`).
- `auth::identity_from_me` extracts id/email/display name/scopes only
  (`apps/sos-service/src/auth.rs:517-565`).
- `Claims` has no organization field (`apps/sos-service/src/auth.rs:29-48`).
- `user_from_identity` builds the SOS user without org (`routes.rs:590-621`).
- `tier2::request_options` sets the session Tier‑2 token **and** the configured
  API key; the SDK sends both, and Tier‑2 chooses `Authorization: Bearer`
  first (`tier2.rs:139-176`; `synapsedx` `client.rs` headers;
  `capabilities-service/src/auth.ts:101-109`).

### 2.4 Tier‑2 product-data policy

The relevant checks are:

- `accessibleDataset(..., mode='write')`: for a `sos-*`/`city-*` product and a
  non-machine, non-tenant-admin caller, it checks the app grant and then throws
  `403 workspace_action_required` for writes
  (`apps/capabilities-service/src/routes/shared.ts:193-210`).
- `canWriteDataset`: product datasets are denied unless `isTenantAdmin` or
  `isMachineCredential` (`shared.ts:110-121`).
- `canAccessDataset`: a product dataset is not visible to a non-admin,
  non-machine caller unless `principal.workspaceProducts` contains the product
  (`auth.ts:576-594`). Dataset record routes do not set `workspaceProducts`;
  DX workspace widgets use a server-side service client after their own
  membership check.
- `hasWriteScope`: user tokens carrying `*` are member authority, not
  capability write authority (`auth.ts:505-532`).

Executed evidence (compiled `dist` suite from the same checkout):

- `node --test dist/src/common-workspace.test.js`: **4 passed**. The suite
  includes a member token with a City app grant; it gets `404` for
  `sos-dispatch-orders` and `403` for a City product write.
- `node --test dist/src/records-security.test.js`: **3 passed**; foreign
  tenant writes are 404 and product-write rules are exercised.
- `node --test dist/src/notifications.test.js`: **2 passed**.

### 2.5 Answers to the mandatory questions

1. **Does SynapseOne provide authoritative organization identity?** Yes:
   `org` in the access JWT and `user.org_id` in `/v1/auth/me`, backed by the
   user row and org status checks. Context switching requires the target
   password and reissues the token for the target row.
2. **Does SynapseDX preserve it?** Yes: `/capabilities/auth/me` proxies
   `iam.me()`; `principalFromVerify` derives an org-first tenant. The record
   authorization layer uses that tenant.
3. **Does DX expose it through an existing API?** Yes: `/capabilities/auth/me`
   and the `auth().me()` SDK call. It is not a dedicated membership endpoint,
   but the user object includes `org_id` and `is_org_admin`.
4. **Does the SOS SDK support retrieving it?** Yes: `auth().me()` returns the
   full `Value`; SOS reads it but drops `org_id`.
5. **Is SOS discarding available organization information?** Yes.
6. **Can organization isolation be implemented entirely inside SOS?** For the
   single-organization deployment enforced by `SYNAPSEDX_AUTH_ORG_SLUG`, yes:
   persist `org_id`, require it in the SOS session, bind ticket records to it,
   and reject mismatch. For user-scoped Tier‑2 product writes, no: Tier‑2
   currently blocks ordinary user tokens. SOS can instead use its configured
   machine credential after enforcing user/org authorization itself (single
   org), or Tier‑2 needs a generic product-write grant (multi-org).
7. **Is a lower-tier API modification necessary?** Not to read the org id.
   Yes, if the target design requires per-user Tier‑2 product writes or
   user-scoped Tier‑2 audit attribution without a service credential.

## 3. Append-only audit and business history

### 3.1 What exists

| Mechanism | Actor | Before/after values | Durable / atomic | Query surface |
| --- | --- | --- | --- | --- |
| Tier‑1 IAM `audit_log` | actor type/id, org, context | no request bodies; no business before/after | Postgres row; best-effort data-plane ingest; privileged IAM uses strict retries | `GET /v1/audit`, org-admin only |
| Tier‑1 Base transactional outbox / change feed | no actor/reason | full post-mutation `data`, version, operation, event id | same Postgres transaction as document mutation; best-effort relay; rows retained for feed | `GET /v1/base/.../changes`; no Tier‑2 proxy |
| Tier‑2 capability audit | `actor`, `tenant`, action, dataset/record/correlation, sparse details | record update details only `{published}` | separate Base create after the record write; failures are swallowed | `GET /v1/capabilities/audit`, SDK `audit().list` |
| Workflow execution history | principal, input/output, status | operation input/output, not a generic business event | Postgres execution row; retained | `/v1/executions`; no generic append contract |
| SOS embedded `history` | actor/role/reason/owner/status/priority | yes, reconstructable | same ticket record update; mutable record | SOS history route |

### 3.2 Classification

- **A. Application-level version history:** SOS `history` arrays. Present and
  detailed, but mutable by a record writer.
- **B. Append-only audit history:** IAM audit and Base change feed provide
  append-only *events*, but neither carries the complete SOS business envelope
  (actor + reason + approval + before/after). Tier‑2 audit carries actor and
  correlation but not full changes. No single business audit stream exists.
- **C. Tamper-evident storage:** not established. There is no hash chain,
  signature or independent anchor exposed to SOS.
- **D. Tamper-resistant storage:** partially. Tenant-scoped APIs and no public
  delete route for audit help, but a service credential or database operator
  can mutate/delete rows. This is not a cryptographic guarantee.

### 3.3 Consistency

- Tier‑1 Base outbox rows are committed in the same transaction as the
  document mutation (`schema.ts:101-102`), so Base change events are durable
  for committed writes. Delivery is at-least-once, best-effort order; consumers
  dedupe by event id.
- Tier‑2 `recordAudit` creates a Base document after the record write and
  catches errors (no failure returned) (`platform.ts:602-628`). It is not
  atomic with the mutation.
- Tier‑2 record audit details omit prior/new values. A business audit cannot be
  reconstructed from that row alone.
- No Tier‑2 route exposes Base `changes`; the SDK has no `datasets().changes`.
  The DX SDK `events` feed is a lightweight queue event
  (`eventId,type,datasetId,recordId,version,at,correlationId,payload`) and does
  not carry full record data.
- Tier‑2 audit read has no `audit:read` gate; any authenticated same-tenant
  caller can query it (`routes/audit.ts:35-46`). That is a confidentiality
  issue if it is used as a full business audit store.

**Conclusion:** an existing platform capability is sufficient for **raw
post-state history** (Base change feed), and an existing read API is sufficient
for **operation-level audit** (Tier‑2 audit), but no supported API provides a
complete, atomic, append-only business audit envelope. The smallest generic
contract is described in `minimal-upstream-change-proposals.md`.

## 4. Notification delivery and acknowledgment

### 4.1 Existing capability

- Tier‑1 `/v1/notifications` queues one record per channel, accepts recipient
  `{email,phone,pushToken,url,webhookUrl,userId}`, idempotency keys, templates,
  preferences and unsubscribe. It records status/attempts/errors/dead reason;
  delivery is durable outbox + queue with retries
  (`docs/notifications.md:10-90`).
- Tier‑2 `/v1/capabilities/notifications/*` provides send/list/get/cancel,
  templates and preferences; it forwards to Tier‑1
  (`apps/capabilities-service/src/routes/notifications.ts:380-520`).
- Rust SDK `0.7.0` exposes `notifications.send`, `get`, `list`, `cancel`,
  templates and preferences; the crates.io copy matches the local DX SDK.
- Recipient binding: non-admin callers may only address themselves or an
  allowlisted email domain; phone/webhook/push requires a tenant admin
  (`notifications.ts:87-114`). The allowlist is
  `SYNAPSEDX_NOTIFICATION_RECIPIENT_DOMAINS`.
- There is no team/role recipient field. SOS must resolve team/role to
  user/email recipients (potentially via DX `people`/`org-units`, which are
  generic capabilities).
- Tier‑1 has no read/acknowledgment API; it reports delivery status only.
  Operational acceptance must remain an SOS ticket transition.

### 4.2 Consequence

Notification integration is **not blocked by a missing platform primitive**.
It is an SOS implementation gap plus a configuration decision:
- machine credential sends to agency domains require the domain allowlist;
- if per-user self-send is used, only the recipient can be addressed;
- delivery status can be fetched, but it never proves the responder accepted
  the ticket.
- A ticket mutation followed by a notification send is two independent writes;
  the notification id must be stored on the ticket/outbox and reconciled.

## 5. DX workspace plugin catalog

### 5.1 Actual registration

`PRODUCT_RESOURCES` is a static object in
`apps/capabilities-service/src/workspace-plugins.ts:128-212`. `ProductResource`
has only `key`, `path` and `dataset`; `resourceFor` is a lookup in that static
list (`workspace-plugins.ts:651-656`). The catalog route at
`routes/workspace-plugins.ts:1787-1794` emits that list. There is no resource
registration endpoint, no dataset-backed dynamic key and no custom-resource
manifest in the route.

`commonTasks`, `commonProjects`, `commonForms`, `commonInbox` etc. are generic
DX capabilities with their own storage and workflows. They are not SOS ticket
storage and cannot preserve SOS ownership/dependency/verification invariants.

### 5.2 What a `tickets` entry would and would not solve

Adding `{key:"tickets", path:"/v1/emergency/tickets", dataset:"sos-operational-tickets"}`
to the static list would:
- let table/list widgets read raw ticket records through the DX service-side
  query path (if the SOS app grant and dataset tenancy allow it);
- **not** make forms call the SOS state machine. A form is bound to a workflow
  artifact (`workflowRef`), executed with the caller's credential; HTTP nodes
  use the organization `X-API-Key` credential (`workflow-artifacts.ts:44-45,
  638-713`), not an SOS session. SOS currently accepts only SOS sessions (and
  a scoped ingest service token).
- leave direct dataset writes possible only through a workflow, which would
  bypass SOS invariants if pointed at the records API.

### 5.3 Workflow execution context

- The plugin form payload includes `submittedBy: context.principal.subject`
  verified by DX (`routes/workspace-plugins.ts:3840-3850`). That is a useful
  trusted user subject.
- The workflow executes with the caller's credential for the engine, but HTTP
  nodes use the bound org `X-API-Key`; the accepted credential ref is exactly
  `synapsedx-organization` with header `X-API-Key`
  (`workflow-artifacts.ts:44-45,617-625,777-831`).
- Therefore a workflow can produce a trusted actor id, but there is no existing
  binding that lets it call the SOS API with a verified SOS session. A
  generic Tier‑3 action bridge (or SOS accepting a service credential with a
  signed actor assertion) is required. This is described in the proposals.

## 6. Cross-record consistency

| Capability | What is actually available | What is not |
| --- | --- | --- |
| Base documents | per-document `version`, `ifVersion` CAS | no multi-document transaction exposed to products |
| Base batch | 1..100 ops, per-op results; `ok` true only if all succeed | not all-or-nothing; only `delete` honors `ifVersion` |
| Tier‑2 records | create/update/delete, per-record CAS, bulk create 1..100 with per-item results | no cross-record transaction |
| Idempotency | Tier‑2 Faststore `Idempotency-Key` for record create/update; Tier‑1 notification tenant/channel key | SOS does not pass an idempotency key to record writes |
| Audit | separate Base create; failures swallowed | not atomic with record mutation |
| Events | queue publish with dataset pending-events fallback; at-least-once | no ordering or exactly-once guarantee |
| Notifications | durable Tier‑1 outbox + retry | not atomic with ticket mutation |
| Workflow | execution rows, retries, human pause; graph executes HTTP nodes | not a general multi-record transaction |

These facts drive the per-operation review in
`ticket-consistency-review.md`.

## 7. Corrections to the previous reports

| Previous statement | Corrected finding |
| --- | --- |
| “SOS sessions have no org claim, so cross-org isolation cannot be enforced.” | Org id is available in `/auth/me`; SOS discards it. Tier‑2 also enforces dataset tenancy. The real write blocker is product-dataset credential policy. |
| “No supported audit API exists.” | `GET /v1/capabilities/audit` and SDK `audit().list` exist. They are insufficient for a complete business audit, not absent. |
| “No append-only mechanism exists.” | Base has a transactional outbox/change feed with full post-state. It lacks actor/reason and is not exposed to SOS. |
| “Notification delivery is missing.” | Tier‑1/Tier‑2/SDK notification delivery exists. SOS has not integrated it. |
| “The DX plugin catalog has no tickets resource.” | True, but the root cause is a static catalog; no resource registration mechanism exists. A catalog entry alone would still not call SOS invariants. |
| “Browser E2E is blocked by the container policy.” | Host Chromium/Playwright exist; a headless browser ran without a container. Isolation/dev-server setup is the actual blocker. |
| “SOS tests demonstrate ticket writes work.” | They use wiremock Tier‑2 doubles. Real Tier‑2 rejects ordinary user-token product dataset reads/writes. |
| “The Cargo cache is inside the authorized worktree.” | The builds used `SynapseCitySOS/apps/*/target` in the production checkout, outside the worktree. This is a process-boundary deviation, although no source or runtime changed. |

## 8. Evidence index

### SynapseOne

- `apps/iam-service/src/tokens.ts` — `AccessClaims.org`, `signAccess`,
  `signDelegated`, `verifyAccess`.
- `apps/iam-service/src/index.ts` — `/v1/auth/me` (2545-2558),
  `/v1/auth/contexts` (2567-2588), `/v1/auth/contexts/switch` (2591-2624),
  `/v1/auth/exchange` (2401-2481), `/v1/audit` (3470-3513).
- `apps/iam-service/src/db.ts` — `publicUser` (213-220), `queryAudit` (887-942).
- `apps/iam-service/src/schema.ts` — `audit_log` (340-365).
- `apps/base-service/src/schema.ts` — `synapseone_base_outbox` (101-128).
- `apps/base-service/src/store.rs` — `list_changes` (2188-2235),
  `outbox_payload` (2794-2859).
- `apps/base-service/src/audit.rs` — best-effort data-plane audit (1-9,
  138-150).
- `apps/notifications-service/src/index.ts` — notification enqueue/list/get/
  cancel (232-305).
- `docs/notifications.md` — durable outbox, retries, idempotency, no ack/read.
- Tests executed: `apps/iam-service/dist/tokens.test.js` 15 pass;
  `dist/contexts.test.js` 1 pass.

### SynapseDX

- `apps/capabilities-service/src/routes/auth.ts` — `/auth/me` 326-338.
- `apps/capabilities-service/src/auth.ts` — `principalFromVerify` 131-174,
  `isMachineCredential` 505-508, `hasWriteScope` 519-532, `canAccessDataset`
  576-594, `canReadPrivateDatasetData` 606-614.
- `apps/capabilities-service/src/routes/shared.ts` — `canWriteDataset`
  110-121, `accessibleDataset` 193-214.
- `apps/capabilities-service/src/routes/records.ts` — record audit calls
  377-383, 437-441, 522-526, 567-571.
- `apps/capabilities-service/src/platform.ts` — `AuditRecord` 183-193,
  `recordAudit` 602-628, `buildEvent`/`emitEvent` 396-458.
- `apps/capabilities-service/src/routes/audit.ts` — `/capabilities/audit`
  35-67.
- `apps/capabilities-service/src/routes/notifications.ts` — recipient binding
  87-114, send 380-458.
- `apps/capabilities-service/src/workspace-plugins.ts` — `ProductResource`
  128-134, `PRODUCT_RESOURCES` 140-212, `resourceFor` 651-656.
- `apps/capabilities-service/src/routes/workspace-plugins.ts` — catalog
  1787-1794, form execution payload 3840-3850.
- `apps/capabilities-service/src/routes/workflow-artifacts.ts` — credential
  refs/headers 44-45, 617-625, 777-831.
- `sdks/capabilities-rust/src/audit.rs`, `notifications.rs`, `auth.rs`.
- Tests executed: `dist/src/common-workspace.test.js` 4 pass;
  `dist/src/records-security.test.js` 3 pass;
  `dist/src/notifications.test.js` 2 pass.

### SynapseCitySOS

- `apps/sos-service/src/auth.rs` — `VerifiedIdentity`, `identity_from_me`,
  `Claims`, `role_for_identity`.
- `apps/sos-service/src/routes.rs` — `auth_exchange`, ticket/damage routing,
  event unresolved-work guard.
- `apps/sos-service/src/tier2.rs` — `request_options_from`,
  `request_options`, `ensure_dataset`, `write`, `update`.
- `apps/sos-service/src/tickets_api.rs` — create idempotency scan, dependency
  graph, child creation.
- `apps/sos-service/src/domain/tickets.rs` — state machine, transfer,
  dependency cycle, parent close.
- `apps/sos-service/src/damage_api.rs`, `domain/damage.rs` — correction chain.
- `apps/sos-service/Cargo.lock` — `synapsedx 0.7.0` checksum.
- Tests: SOS 164 pass, 1 ignored; gateway 10 pass; plugin validator 30 pass;
  public-only 6 pass.

## 9. Security observations from this audit

1. **Bootstrap admin matching is email-only.** `role_for_identity` compares
   `email` to `SOS_BOOTSTRAP_ADMIN_EMAILS`; it does not bind to the verified
   `user_id` or org, and does not check `email_verified`. With
   `SYNAPSEDX_AUTH_ORG_SLUG` set, joining an existing org still requires an
   invite, but the policy should bind to a verified subject and org.
2. **Default role is `responder`.** Every exchanged user receives
   `emergency:write` unless the operator changes `SOS_AUTH_DEFAULT_ROLE`. This
   is dangerous once the Tier‑2 machine-credential write path is enabled.
3. **Tier‑2 audit read has no `audit:read` gate.** Any authenticated same-tenant
   caller can query `/v1/capabilities/audit`. Do not expose that route directly
   to SOS users; if SOS uses it, filter to the caller's permitted records.
4. **SOS JWT still contains `tier2_token`.** The unused refresh claim was
   removed earlier, but the access claim remains readable by the token holder.
   A server-side token vault or encrypted claim is still a hardening item.
5. **The raw Base change feed is powerful.** Exposing it to SOS must be
   tenant-scoped and filtered; it includes full post-state data and could leak
   deleted or private fields if proxied carelessly.
