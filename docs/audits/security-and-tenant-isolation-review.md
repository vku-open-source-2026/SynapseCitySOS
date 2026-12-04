# Security and tenant-isolation review

Scope: SOS identity/session, Tier‑2 records access, ticket/damage authorization,
notification and audit boundaries. Tier‑1/Tier‑2 were read-only.

## 1. Identity flow, end to end

```text
SynapseOne IAM
  user row: id, email, email_verified, org_id, is_org_admin, auth_version
  access JWT: sub, email, org, account?, scopes, kind, ver
        |
        v
SynapseDX
  /v1/capabilities/auth/me -> IAM /v1/auth/me -> {user: publicUser, kind}
  publicUser keeps org_id/is_org_admin (only password_hash removed)
  principalFromVerify derives tenantKey = org || account || subject
        |
        v
SynapseCitySOS
  POST /v1/auth/exchange (Tier-2 bearer)
  identity_from_me reads id/email/display/scopes — discards org_id
  Claims has no organization field
  tier2::request_options sends user bearer + configured API key
  SDK sends Authorization first; Tier-2 readCredential chooses bearer
        |
        v
SynapseDX records
  product `sos-*` dataset: ordinary user bearer is not a machine credential and
  not an org admin -> read visibility/write authority denied
```

### 1.1 Does SynapseOne provide authoritative organization identity?

Yes. The access token has `org`; `/v1/auth/me` reloads the user row and returns
`org_id`. `/v1/auth/contexts` lists membership; `/v1/auth/contexts/switch`
requires the target identity's password and issues a session for the target
row. `publicUser` does not remove `org_id` (`apps/iam-service/src/db.ts:215-220`).
`GET /v1/auth/me` checks `auth_version` and org suspension
(`apps/iam-service/src/index.ts:2545-2558`).

### 1.2 Does SynapseDX preserve and expose it?

Yes for a user bearer: `/v1/capabilities/auth/me` proxies `iam.me()` and only
redacts credential fields (`routes/auth.ts:326-338`). The SDK `auth().me()`
returns the full `Value`. `principalFromVerify` keeps `org` and uses an
org-first tenant key (`auth.ts:131-174`).

The API-key branch of `/capabilities/auth/me` returns only
`{kind, account, scopes, user:{id}}` and does not include `org_id`
(`routes/auth.ts:340-346`). That is why a **user bearer**, not a machine key,
must be used for the identity exchange. SOS already does this.

### 1.3 Is SOS discarding it?

Yes. `identity_from_me` reads only id/email/display/scopes
(`apps/sos-service/src/auth.rs:517-565`), and `Claims` has no org field
(`auth.rs:29-48`). `user_from_identity` builds the user without org
(`routes.rs:590-621`). This is **FIXABLE_IN_SOS_ONLY**.

### 1.4 The credential-selection problem

This is the critical finding that was missing from the earlier report.

- `tier2::request_options` sets the session Tier‑2 token and the configured API
  key. The SDK sends both; Tier‑2 `readCredential` chooses the bearer.
- Tier‑2 product datasets (`sos-*`, `city-*`) are writable only by an
  organization administrator or a machine credential
  (`routes/shared.ts:110-121`). A normal user with an SOS app grant gets
  `403 workspace_action_required` on a write and the product read path is
  hidden (`404`) because `canAccessDataset` requires `workspaceProducts` or
  admin/machine (`auth.ts:576-594`).
- DX workspace widgets intentionally use the **server-side service credential**
  after their own membership check;
  `canReadPrivateDatasetData` comment states this explicitly
  (`auth.ts:596-614`).

Consequently, the current SOS data path is not merely under-isolated; it is
likely non-functional for ordinary responders in a real Tier‑2 deployment.
The wiremock tests cannot detect this because they do not implement Tier‑2's
product policy.

**Correct target:**

1. Use the user bearer only for `/v1/capabilities/auth/me` and SOS session
   issuance.
2. Use the configured account-level machine credential (or an org-scoped
   service token) for `sos-*` data operations.
3. Enforce SOS authorization server-side: verified org id, role, event,
   jurisdiction, owner/unit, action.
4. Persist `organization_id` on ticket/damage records and reject a mismatch
   before any Tier‑2 call.
5. Never accept an organization id from the request body as authoritative.

This is safe for the current single-org deployment (`SYNAPSEDX_AUTH_ORG_SLUG`
is required in production). For multi-org SOS, use per-org service credentials
or the Tier‑2 generic product-write grant in `minimal-upstream-change-proposals.md`.

### 1.5 Does the SOS SDK support organization retrieval?

Yes: `client.auth().me()` returns the raw object. No SDK change is required.
`sdks/capabilities-rust` and the crates.io `synapsedx 0.7.0` source are
byte-identical for `audit.rs`/`notifications.rs`; the crate includes `auth.rs`.

## 2. Tenant isolation test matrix (source-level expectations)

| Caller | Credential | Dataset | Expected |
| --- | --- | --- | --- |
| Org A user, SOS app member, not org admin | user bearer | `sos-operational-tickets` | product read hidden (`404`) and write `403` under current Tier‑2 policy |
| Org A user, SOS app member, not org admin | machine key | `sos-*` | allowed only if SOS enforces the user’s org/role; Tier‑2 sees machine tenant |
| Org A org admin | user bearer | `sos-*` | tenant read/write allowed by Tier‑2, but SOS owner/role still applies |
| Org B user | user bearer | Org A `sos-*` | `404`, dataset tenant mismatch |
| Org B machine key | machine key | Org A `sos-*` | only if key is the deployment service credential; otherwise tenant scoped |
| Org A user with forged `org_id` body | user bearer | `sos-*` | body org ignored; only verified session org is authoritative |
| Volunteer/citizen | user bearer | ticket/damage API | SOS `403 ticket_read_forbidden` / `damage_read_forbidden`; Tier‑2 also hides |
| Service principal | `SOS_INGEST_SERVICE_TOKEN` | hazards ingest only | accepted only on `POST /v1/hazards/ingest`, not tickets |

Executed supporting tests (Tier‑2 compiled `dist`):
`common-workspace.test.js` 4 pass, `records-security.test.js` 3 pass. They
include member product read `404` and write `403`; this is the policy SOS is
currently ignoring by sending a user bearer for data.

## 3. SOS authorization review

### 3.1 Current server-side checks

- `required_permission` maps GET to `emergency:read`, ticket writes to
  `emergency:write` (except `from-eop` → `emergency:eop`), HITL to
  `emergency:dispatch`, dispatch/resource to `emergency:dispatch`, EOP
  approve/publish/submit to `emergency:eop`.
- ticket `verify`/`close`/`reopen`/`cancel`/`assign` require dispatch in the
  handler; critical verify rejects self-verification unless admin.
- ticket/damage reads require `emergency:write`; volunteers/citizens denied.
- owner checks use person id/email/members; dispatchers override but the actor
  is recorded.
- damage verify/dispute require dispatch and independent assessor; correction
  requires original assessor or dispatcher.

### 3.2 Gaps

1. **No organization predicate.** The session has no org, and records have no
   org. Tenant isolation is delegated to Tier‑2. If the data path is switched
   to a machine key, this becomes an SOS-level tenant leak.
2. **Bootstrap admin by email.** `role_for_identity` matches
   `SOS_BOOTSTRAP_ADMIN_EMAILS` against the email only
   (`auth.rs:178-195`). It does not bind to `user_id` and `org_id`, nor check
   `email_verified`. With the current org-bound DX auth and invite-only
   membership this is partly mitigated, but it is not a least-privilege
   contract.
3. **Default role is responder.** `SOS_AUTH_DEFAULT_ROLE` defaults to
   `responder` (`config.rs:265-269`); every exchanged user gets
   `emergency:write` (`auth.rs:130-142`). This is unsafe once writes work.
4. **Ticket/damage reads are all-or-nothing.** Any writer in the same tenant
   can list all tickets; owner/unit checks apply to actions, not to read
   filtering. There is no jurisdiction/team read policy.
5. **No notification authorization.** Not implemented, so no send path exists;
   when added it must use the recipient allowlist and not send to arbitrary
   addresses.
6. **JWT carries `tier2_token`.** The unused refresh claim was removed, but the
   access claim remains readable by the token holder. Use a token vault or a
   short TTL; do not log JWTs.

## 4. Proposed least-privilege policy

### 4.1 Session

- Require a verified `organization_id` from `/auth/me`; reject missing/unknown.
- Bind bootstrap admin to a verified `(user_id, organization_id)` pair, not
  email alone; optionally require `is_org_admin`.
- Default exchanged role: `volunteer` (read-only). Grant `responder`,
  `operator`, `manager`, `admin` only through explicit configuration or a
  verified app membership mapping.
- Shorten the SOS access TTL and do not put upstream refresh tokens in it.

### 4.2 Role matrix

| Role | Ticket reads | Ticket create | Own work | Dispatch | Verify/close | EOP approve | Damage verify |
| --- | --- | --- | --- | --- | --- | --- | --- |
| volunteer | public only | no | no | no | no | no | no |
| responder | own/unit + event public context | yes | accept/start/resolve own | no | no | no | no |
| operator | event tickets | yes | override | yes | yes | no | yes |
| manager | org tickets | yes | override | yes | yes | yes | yes |
| admin | org tickets | yes | override | yes | yes | yes | yes |

A responder should not list every ticket in the organization; list by
`owner=me`, `unit in my units`, `event in my assignment`, or dispatcher scope.

### 4.3 Data credential

- Use a machine credential for `sos-*` records only.
- Do not expose it to browsers or DX plugins.
- Scope it to dataset read/write and the minimum operations; do not use a
  wildcard platform key.
- If the machine credential is per-org, bind it to the org id and never use a
  key from another org.
- Keep the user bearer only for identity exchange and (optionally) user-scoped
  Tier‑2 reads if Tier‑2 later supports product-member reads.

## 5. Security findings

| ID | Severity | Finding | Status |
| --- | --- | --- | --- |
| S-T1 | HIGH | SOS uses user bearer for product datasets; Tier‑2 denies ordinary members, so the real write path is broken; the mocks conceal it. | Open; fix in SOS |
| S-T2 | HIGH | Bootstrap admin is email-only, not subject+org+verified email. | Open; fix in SOS |
| S-T3 | MEDIUM | Default role responder gives every exchanged user write authority. | Open; config/policy |
| S-T4 | MEDIUM | Ticket/damage reads expose all same-tenant records to any writer; no jurisdiction/unit read filter. | Open; design |
| S-T5 | HIGH | Embedded history is mutable and not append-only/tamper-evident. | Open; platform + SOS |
| S-T6 | MEDIUM | No organization id in SOS session; tenant isolation relies entirely on Tier‑2 dataset policy. | Open; fix in SOS |
| S-T7 | MEDIUM | SOS JWT still contains `tier2_token`; token exposure/logging risk. | Mitigated only by removing refresh claim |
| S-T8 | MEDIUM | Tier‑2 `/capabilities/audit` lacks `audit:read`; any same-tenant member can read audit rows. | Upstream finding; do not proxy to users |
| S-T9 | LOW | `SOS_BOOTSTRAP_ADMIN_EMAILS` and `SOS_AUTH_DEFAULT_ROLE` are deployment policy; no startup warning when defaults are unsafe. | Open; add validation |
| S-T10 | LOW | `force:true` event resolution is powerful; it is dispatch-gated and stores a reason, but no second approver. | Accepted with review |

## 6. What can be fixed in SOS only

- Add org id to session/records and enforce it.
- Add a verified-subject/org bootstrap policy.
- Change default role / add startup safety validation.
- Use the machine credential for data operations.
- Add ticket/damage read filters by owner/unit/jurisdiction.
- Add notification pending/failed state and idempotency once integrated.
- Add audit query calls for verification (read-only) without pretending they
  are the business ledger.

## 7. What genuinely needs Tier‑2/Tier‑1

- Per-user product dataset writes without a service credential
  (`TIER2_GENERIC_EXTENSION_REQUIRED`).
- Complete business audit append (and true atomicity with the record write)
  (`TIER2_GENERIC_EXTENSION_REQUIRED` / `TIER1_PLATFORM_FIX_REQUIRED`).
- Generic plugin resource/action registration and a Tier‑3 action bridge
  (`TIER2_GENERIC_EXTENSION_REQUIRED`).
- Team/role notification targeting if desired; SOS can first resolve
  recipients itself, so this is optional.
- An audit read permission or stricter audit projection in Tier‑2 (security
  hardening).

## 8. Verification limits

- No cross-tenant live request was made; the conclusions use source and the
  compiled focused tests.
- No live notification was sent.
- No audit mutation test was attempted against production.
- The runtime Tier‑2 container was externally recreated at 19:45Z during this
  audit; source conclusions are at `74d5130`.
- SynapseOne had 39 uncommitted working-tree entries during this audit,
  including IAM schema/db/index files. Those operator/other-agent changes were
  not modified; citations may include them in addition to `3ebde6e`.
