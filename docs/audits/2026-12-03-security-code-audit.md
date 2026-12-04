# Security and code audit — 2026-12-03

Scope: `apps/sos-service`, `apps/gateway`, the new ticket/damage adapters, and
their interaction with the Tier-2 records/approval contracts. Tier 1 and Tier 2
were reviewed read-only. No production attack, load or exploitation was run.

## Findings

### SOS-SEC-001 — HITL queue and decisions were writable by any writer (HIGH, fixed)

- **Component:** `apps/sos-service/src/routes.rs`, `required_permission`.
- **Description:** `GET /v1/emergency/hitl/*` fell through to `emergency:read`,
  and `POST /v1/emergency/hitl/approvals/:id/decide` fell through to
  `emergency:write`. A responder or volunteer-style writer could enumerate the
  command approval queue and attempt to decide an approval.
- **Business impact:** Four-eyes authority for dispatch/EOP could be exposed to
  a role that is not command staff.
- **Root cause:** The permission switch handled path families, and `/hitl` had
  no family rule.
- **Fix:** `/v1/emergency/hitl*` now requires `emergency:dispatch` for every
  method, including reads. Evidence:
  `routes::route_tests::responders_cannot_enumerate_or_decide_the_hitl_queue`.
- **Residual risk:** Tier-2 may independently enforce approver roles; SOS no
  longer relies on that assumption.

### SOS-SEC-002 — Gateway cut AI requests before the SOS AI budget (HIGH, fixed)

- **Component:** `apps/gateway/src/main.rs`, `proxy_to_sos`.
- **Description:** All non-SSE API requests used `GATEWAY_TIMEOUT_MS=10000`.
  SOS may wait `SYNAPSEDX_AI_TIMEOUT_MS=45000` for Tier-2 AI. A valid AI draft
  could therefore be reported as `504 upstream_timeout` at 10 s.
- **Business impact:** EOP drafting and AI assistance appear unavailable even
  when the upstream eventually succeeds; operators may retry and amplify load.
- **Fix:** Added `GATEWAY_AI_TIMEOUT_MS` (default 60000) and route-family
  selection for `/v1/ai`. Test:
  `tests::ai_routes_use_the_ai_budget_not_the_general_api_timeout`.
- **Residual risk:** The upstream AI provider can still exceed 60 s; that is a
  real timeout, not a silent truncation.

### SOS-SEC-003 — Tier-2 refresh token embedded in SOS JWT (MEDIUM, mitigated)

- **Component:** `apps/sos-service/src/auth.rs`.
- **Description:** The signed (not encrypted) SOS JWT carried
  `tier2_refresh_token`. The production Rust service has no refresh endpoint
  that uses it, so the extra credential served no runtime purpose while
  extending the blast radius of a captured SOS token.
- **Fix:** Removed `tier2_refresh_token` from `Claims`/`SessionExtras` and the
  exchange path. The access claim still carries `tier2_token` because Tier-2
  calls are made on behalf of the user; that is a documented residual.
- **Residual risk:** A bearer in a JWT payload is readable by anyone who
  possesses the JWT. Mitigations are short access TTL, TLS-only transport, no
  token logging, and a future server-side token vault or encrypted claim.

### SOS-SEC-004 — No organization-membership claim in the SOS session (MEDIUM, open)

- **Component:** `auth::identity_from_me`, `tickets_api`.
- **Description:** Tier-2 `auth/me` exposes user identity and scopes, but the
  SOS session carries role/email only. Ticket owner rosters are explicit
  (`owner.members`) and the server enforces them; there is no tenant id to
  prove that a responder belongs to the ticket's organization/jurisdiction.
- **Impact:** Within one SOS deployment, any responder can read the internal
  ticket list. Cross-organization isolation of ticket records is not proven.
- **Mitigation applied:** ticket/damage reads require `emergency:write`, so
  volunteers and citizens cannot enumerate them; routing summary requires
  `emergency:dispatch`.
- **Required upstream capability:** expose organization/jurisdiction claims to
  SOS or a scoped membership lookup through Tier-2. Until then this is a
  documented blocker, not a claimed guarantee.

### SOS-SEC-005 — History is application history, not tamper-proof audit (MEDIUM, open)

- **Component:** `sos-operational-tickets`, `sos-damage-assessments`,
  `tier2::update`.
- **Description:** History is an array inside the same mutable record. Tier-2
  records support hard delete and updates by a credential holder. There is no
  append-only event dataset or independent hash chain in SOS.
- **Impact:** An actor with the Tier-2 write credential could rewrite history
  without SOS detecting it. The application prevents ordinary API callers from
  doing so and records actor/role/reason/version on every mutation, but that is
  not a cryptographic guarantee.
- **Mitigation:** every mutation requires CAS, history entries include actor,
  role, timestamps, previous owner/status and reason; no ticket/damage delete
  route exists. A production hardening step is an append-only audit dataset or
  a Tier-1 protected audit sink with an independent verifier.

### SOS-SEC-006 — Duplicate critical work on retry (LOW, fixed for tickets)

- **Component:** `tickets_api::create_ticket`.
- **Description:** A retried create could produce two tickets for one field
  request.
- **Fix:** `client_request_id`/`Idempotency-Key` is checked against existing
  event tickets; a replay returns the existing ticket with
  `x-idempotent-replay: true`. Evidence:
  `duplicate_create_with_the_same_client_request_id_is_a_replay`.

### SOS-SEC-007 — Default exchanged role is a writer (MEDIUM, deployment policy)

- **Component:** `Config::default_role`, `.env.example`.
- **Description:** `SOS_AUTH_DEFAULT_ROLE=responder` means every successfully
  exchanged Tier-2 user receives `emergency:write` and can create tickets,
  damage assessments and ordinary writes. This is an operator policy, not a
  code bug, but it is dangerous for a multi-tenant identity provider.
- **Recommendation:** use `volunteer` as the default, grant responder/operator
  through explicit organization membership, and keep admin bootstrap emails
  narrow. This was not changed because it would alter production access
  semantics without an operator decision.

### SOS-SEC-008 — Bounded scans must remain visible (INFORMATIONAL, controlled)

- Ticket/damage list and summary scans use `max_scan_records` (5,000) and return
  `truncated`. Ticket close refuses a truncated child scan. Dependency graphs
  over 64 nodes fail closed. Ticket history is capped at 2,000 entries;
  comments at 500; relationships at 200. Damage history is capped at 1,000.
  These are explicit limits, not silent truncation.

## Code audit notes

- `routes.rs` remains a large dispatcher (now ~8k lines). New ticket/damage
  logic was placed in dedicated modules (`tickets_api.rs`, `damage_api.rs`,
  `domain/tickets.rs`, `domain/damage.rs`) rather than growing it further.
- No blocking filesystem/network I/O was introduced inside async handlers.
- No new crate dependency was added for tickets/damage. The existing
  `synapsedx`, `axum`, `serde`, `chrono`, `uuid` stack is reused.
- Every new persistent record goes through `tier2.rs`; there is no direct
  database, queue or Tier-1 call.
- Public route classification is unchanged; ticket/damage namespaces are
  internal and require a session plus a permission.
- Error envelopes use stable codes and do not echo upstream bodies or secrets.

## Verification status

| Finding | Severity | Status | Evidence |
| --- | --- | --- | --- |
| SOS-SEC-001 | HIGH | fixed | HITL route test |
| SOS-SEC-002 | HIGH | fixed | gateway AI-budget test |
| SOS-SEC-003 | MEDIUM | mitigated | auth source review; no refresh claim in Rust |
| SOS-SEC-004 | MEDIUM | open/blocked | no org claim in `identity_from_me` |
| SOS-SEC-005 | MEDIUM | open/accepted limitation | history model review |
| SOS-SEC-006 | LOW | fixed | idempotent create test |
| SOS-SEC-007 | MEDIUM | open/policy | `.env.example` review |
| SOS-SEC-008 | INFO | controlled | code review and tests |
