# Ticket and damage consistency review

Scope: the uncommitted SOS ticket/damage implementation from the previous
checkpoint. Read-only review; no implementation change was made in this pass.
Existing tests: SOS **164 passed, 1 ignored**; gateway **10 passed**. Those
tests use wiremock Tier‑2 doubles unless stated otherwise.

## 1. Summary of correctness

| Operation | Required guarantee | Current implementation | Platform support | Failure mode | Classification |
| --- | --- | --- | --- | --- | --- |
| Child ticket creation | One logical split/delegate produces a known set; retry does not duplicate | Validate all children, then sequential `records.create`; deterministic id only when `client_request_id` supplied; partial 502 body | per-record CAS/create; bulk is per-item; no transaction | mid-loop failure leaves some children; retry with deterministic id gets `record_exists` error rather than replay | **PARTIAL / needs fix** |
| Damage correction | New version + old superseded exactly once; retry safe | Write new record, then CAS old; 502 with created id on old failure | no multi-record transaction | new exists, old still verified; retry creates a second new record (random id) | **PARTIAL / needs fix** |
| Strategy activation (EOP→tickets) | Each approved action becomes one ticket; retry safe | deterministic `ticket-eop-<plan>-<action>` ids; loop create; existing detected on retry | per-record create; no batch transaction | mid-loop failure leaves suffix missing; retry fills from deterministic IDs; no activation marker | **PARTIAL / acceptable with reconciliation** |
| Resource reservation | No double booking; rollback on order failure | CAS resource → CAS order; compensation release | single-record CAS | compensation failure leaves unit stranded; logged, no automatic repair | **PARTIAL / existing risk** |
| Cross-event resource allocation | One unit cannot serve two events | resource `status=assigned` + `assigned_dispatch_order_id`; second assignment rejected | single-record CAS | conservative; quantity-based resources not modeled per dispatch | **PASS for single units; PARTIAL for quantities** |
| Ticket mutation + audit | Actor/reason/approval/old/new durable | history embedded in the same ticket update | ticket record CAS; Tier‑2 audit separate | direct record writer can alter history; no append-only business audit | **PARTIAL / platform gap** |
| Ticket mutation + notification | No notification storm; delivery failure visible; action not duplicated | not implemented | Tier‑1 notification outbox + idempotency; separate write | future failure window if added naively after commit | **NOT IMPLEMENTED; platform capability exists** |

## 2. Ticket creation idempotency

### Finding T-C01 — Scan-then-create is not concurrency-safe (HIGH)

`tickets_api::create_ticket` scans the ticket dataset for
`client_request_id`, then generates a random `ticket-<uuid>` and creates it
(`tickets_api.rs:548-645`). Two concurrent requests with the same key can both
observe no match and both create. The test
`duplicate_create_with_the_same_client_request_id_is_a_replay` is sequential
and does not cover this race.

Tier‑2 record create supports `Idempotency-Key`
(`routes/records.ts:405-411`, `platform.ts:522-596`) but SOS never sets
`RequestOptions.idempotency_key`; `tier2::write` takes only fixed `opts` and a
random id. The `client_request_id` is only stored in the record payload.

**Required correction (SOS-only):**
- derive a deterministic record id from `(tenant/org, event, client_request_id)`
  or pass the key as `Idempotency-Key` and handle `record_already_exists` as a
  replay;
- add a concurrent test using a stateful fake that serializes create;
- make the idempotency scan fail closed on truncation (already done for the
  scan itself, but not for the race) or remove the scan in favor of the
  deterministic write.

**Acceptance:** two concurrent identical creates return one id and one record;
different bodies with the same key return `409`.

## 3. Dependency-cycle detection

### Finding T-C02 — Read-validate-write is not serializable (HIGH)

`add_dependency` reads the source ticket, reads the target, walks the target's
dependency graph (`dependency_graph`, up to 64 nodes), validates, then CAS-updates
only the source ticket (`tickets_api.rs:838-911`). Two concurrent requests
`A depends_on B` and `B depends_on A` can each read the pre-write graph and both
commit, yielding a cycle. The existing test
`dependency_cycles_are_rejected_before_any_write` is single-threaded.

The graph itself is not stored as a single authoritative record. A local mutex
would not help across replicas. The platform does not expose a multi-record
transaction.

**Required correction:** store the dependency graph for an event in one
`ticket-graph:<event>` record and CAS that record together with the edge (or
make the graph record the authority and project edges), then validate the
post-merge graph. Alternatively, a Tier‑1 transaction/lock contract is needed.
Add a concurrent cycle test.

**Acceptance:** concurrent A→B and B→A produce one success and one `409`; the
graph never contains a cycle.

## 4. Child creation partial failure

### Finding T-C03 — Partial writes are visible but retry is not a clean replay (MEDIUM)

`create_children` validates all children, then writes them sequentially
(`tickets_api.rs:951-1095`). A failure returns
`502 ticket_child_partial` with the created list. If a child has a
`client_request_id`, its ID is deterministic; otherwise it is random.

On retry:
- deterministic children that already exist produce `record_exists` and the
  loop treats that as a failure, returning another partial error;
- random children are duplicated if the client retries without the same
  `client_request_id`;
- there is no parent-side record of the intended batch, so an operator cannot
  distinguish "intended 3, created 2" from "intended 2" after the response is
  lost.

**Required correction:** create a `ticket-batch`/intent record (or parent
`child_batches[]`) with deterministic child ids; on retry, read-or-create each
child and return the same batch result; record a batch status
(`pending|committed|partial`) and a reconciliation endpoint.

**Acceptance:** inject a failure after the first child; retry returns all
children once, with no duplicate and a committed batch.

## 5. Transfer ownership

### Finding T-C04 — Single-record ownership is correct (PASS)

`request_transfer` stores `pending_transfer` while leaving `owner` unchanged
(`domain/tickets.rs`), `accept_transfer` replaces the owner in one record update,
and `decline_transfer` clears the pending field while preserving the owner. The
adapter requires `If-Match`/`expected_version`, and `tier2::update` re-reads the
current version and rejects a stale expected version.

Tests:
- `transfer_keeps_the_original_owner_until_acceptance` (domain)
- `accepting_a_pending_transfer_changes_owner_once` (HTTP)
- `stale_transfer_acceptance_cannot_steal_ownership` (HTTP)
- `transfer_acceptance_changes_owner_exactly_once` (domain)

**Remaining race:** two concurrent accepts with the same expected version are
serialized by the final CAS; one wins. This is correct for one record. It does
not grant atomicity for any accompanying audit/notification write (not
implemented).

**Acceptance already met:** no ownerless interval; one durable owner; stale
accept rejected.

## 6. Cross-organization isolation

### Finding T-C05 — Relies on Tier‑2 dataset tenancy; SOS has no org filter (MEDIUM/HIGH)

SOS does not store `organization_id` on tickets or in the session. Tier‑2
datasets are tenant-scoped, and the current user bearer is tenant-scoped, so a
foreign-tenant request should fail closed. However:
- SOS's own list/scan has no org predicate; it trusts the dataset view;
- if SOS switches to a machine credential for product writes (the likely fix
  for the Tier‑2 policy), the machine credential would expose the service
  tenant to every SOS user unless SOS adds an org check;
- the previous report incorrectly treated "no org claim" as the only issue; the
  org id is available in `/auth/me` but discarded.

See `security-and-tenant-isolation-review.md` for the full trace and policy.

**Required correction:** add org id to the session, require it, store it on
records, and reject mismatches before any Tier‑2 call. Do not trust
client-supplied org ids.

## 7. Damage correction

### Finding T-C06 — New-before-old write is not idempotent (MEDIUM/HIGH)

`damage_api::correct` creates a new assessment with a random `damage-<uuid>`,
then CAS-marks the old one superseded (`damage_api.rs:476-531`). If the old CAS
fails, the response is `502 damage_correction_partial` with the created id. The
new record is valid but the old record is not superseded. A retry creates
another new record because the ID is random and there is no correction
idempotency key. The old record's history is not updated to point at the orphan.

**Required correction:** derive the new id from a client correction key or use
an idempotency key; create an intent/reconciliation record; on retry detect the
existing new version by `supersedes` + correction key and finish the old CAS;
expose a reconciliation operation for partial corrections.

**Acceptance:** inject failure on the old CAS; retry converges to exactly one
new version and one superseded old version.

## 8. Embedded history mutation

### Finding T-C07 — History is atomic with the ticket but not append-only (HIGH)

Embedded history gives a useful, reconstructable record and is updated in the
same CAS as the ticket. It is not protected from a direct Tier‑2 record update
by a machine key or an org admin, and Tier‑2 supports record deletion. The SOS
API does not expose a delete/rewrite route, but the storage boundary does not
enforce immutability.

This is **application-level version history (A)**, not append-only audit (B),
tamper-evident (C), or fully tamper-resistant (D). See
`upstream-contract-audit.md` for the available Base change feed and Tier‑2
audit.

**Required correction:** retain embedded history for fast reads, and add an
append-only business audit event for every mutation. Until a generic append API
exists, do not describe the history as tamper-proof.

## 9. Forced event resolution

### Finding T-C08 — Guard is correct, override is explicit (PASS with residual)

`event_resolve` scans open tickets and dispatch orders before creating the AAR;
a truncated scan is now `503 event_work_scan_truncated`; `force:true` requires
`emergency:dispatch` and a reason and writes `resolution_override` with the
unresolved snapshot on the event (`routes.rs`). Test:
`event_resolution_refuses_open_tickets_without_a_forced_override`.

Residual: the scan is bounded by `max_scan_records`; a >5,000-record dataset
fails closed, which is correct but may block legitimate closure until the
records are reduced. The override is a business decision, not a data repair;
unresolved tickets remain open in their own records.

**Acceptance already met:** normal resolution refuses open work; forced
resolution is authorized and audited in the event record.

## 10. Default responder write privileges

`role_permissions` gives `responder` `emergency:write`
(`apps/sos-service/src/auth.rs:130-142`), and `SOS_AUTH_DEFAULT_ROLE` defaults
to `responder` (`config.rs:265-269`). Every exchanged user is therefore a
writer unless the operator changes configuration. Once the Tier‑2 product-write
path is corrected, this becomes a real least-privilege issue.

**Correction:** default to `volunteer`/read-only; grant responder/operator via
verified org/app membership or explicit bootstrap subject; bind bootstrap admin
to user id + org, not email alone.

## 11. Gateway timeout

The AI-route timeout fix is correct: `GATEWAY_AI_TIMEOUT_MS` default 60s,
selected only for `/v1/ai`, and tested against a delayed upstream
(`apps/gateway/src/main.rs`; test
`ai_routes_use_the_ai_budget_not_the_general_api_timeout`). The ordinary 10s
budget remains for non-AI routes. No further change required from this review.

## 12. Notification side effects

No ticket notification side effects exist. When implemented:
- send after the ticket CAS commits;
- use a stable idempotency key derived from ticket id + transition + revision;
- store notification ids and delivery status on the ticket/history;
- a failed send must leave a visible `pending_notification`/`failed_notification`
  state, not fail the ticket transition or silently disappear;
- acknowledgment remains a separate ticket transition; delivery is not
  acceptance.

Tier‑1 guarantees at-least-once delivery; the consumer/UI must dedupe by
notification/event id.

## 13. Resource reservations across simultaneous events

The dispatch path reserves a resource by CAS and compensates if the order update
fails. Cross-event double booking is prevented for a single unit by
`status=assigned` + `assigned_dispatch_order_id`. Two residual issues:
- a compensation failure can strand a unit assigned to an order whose update
  failed; the code logs “manual reconciliation needed” but exposes no repair
  endpoint;
- quantity-based resources (e.g. 10 personnel) are treated conservatively as a
  single unit by dispatch; mutual-aid capacity accounting is separate. This is
  not oversubscription, but it underuses capacity.

**Required correction:** add an authorized reconciliation endpoint/runbook; do
not claim quantity-aware dispatch until it is modeled and tested.

## 14. Previous conclusions that were incorrect

1. **“Ticket writes work with mocked tests.”** Only against wiremock. Real
   Tier‑2 product policy rejects ordinary user-bearer reads/writes; the mocked
   tests do not exercise `canWriteDataset`/`accessibleDataset`.
2. **“No org identity is available.”** It is available in `/auth/me` and the
   access token; SOS drops it. The remaining problem is credential selection
   and product write policy.
3. **“No audit API exists.”** It exists (`/capabilities/audit`, SDK `audit`).
   It is not a complete business audit.
4. **“No append-only mechanism exists.”** Base has a transactional outbox and
   change feed; it is not exposed to SOS and lacks actor/reason.
5. **“Notifications are blocked.”** Delivery exists; integration is missing.
6. **“Browser E2E is blocked by Docker.”** Host Chromium/Playwright exist; the
   blocker is an isolated dev target/dependencies, and there is no ticket UI.
7. **“The Cargo cache is in the worktree.”** It is in the production checkout
   target directories; see B08.

## 15. Required correction order before release

1. Correct the Tier‑2 credential/tenant boundary (B01/B02) and add an integration
   test that uses a fake Tier‑2 enforcing product policy.
2. Make create/child/correction idempotent with deterministic IDs or
   Idempotency-Key; add concurrent tests.
3. Serialize or graph-record dependency writes; add concurrent cycle tests.
4. Add an append-only business audit (or explicitly accept the limitation and
   stop calling embedded history append-only).
5. Integrate notifications with pending/failed state and delivery lookup.
6. Only then expose a UI action surface; do not direct-write SOS datasets from
   DX forms.
