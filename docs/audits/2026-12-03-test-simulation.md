# Test and simulation report — 2026-12-03

Result categories follow the directive: PASS, FAIL, BLOCKED, SKIPPED, NOT
IMPLEMENTED. Mocked Tier-2 route tests are labelled as mocked; they are not
reported as live cross-tier integration.

## Environment and commands

| Item | Value |
| --- | --- |
| Worktree | `SynapseCitySOS-worktrees/ticket-collab` |
| Branch | `audit/ticket-collab-20261203` |
| SOS test command | `cd apps/sos-service && CARGO_BUILD_JOBS=1 cargo test --offline -- --test-threads=1` |
| Gateway test command | `cd apps/gateway && CARGO_BUILD_JOBS=1 cargo test --offline` |
| Tier-2 mode in route tests | `wiremock` HTTP doubles |
| Live Tier-2 | not contacted; production read-only boundary |

## Aggregate results

| Suite | Baseline | Final | Result |
| --- | --- | --- | --- |
| SOS Rust unit/route tests | 128 passed, 1 ignored | 164 passed, 1 ignored | PASS |
| Gateway Rust tests | 9 previously documented | 10 passed | PASS |
| Portable plugin validator | existing | 15 bundles valid, 30 validator tests passed | PASS |
| Public-only console tests | existing | 6 passed | PASS |
| New SOS tests | — | 36 | PASS |
| Live Tier-2 trace | 1 ignored | 1 ignored | SKIPPED (requires live credentials; not run against production) |
| Browser E2E | — | not run | BLOCKED (would need a browser container; one-container policy and production load) |
| Docker integration | — | not run | BLOCKED (multi-service integration would exceed the one-container policy) |

The ignored test is `tier2::tests::live_tier2_records_trace`; it remains
explicitly ignored, not reported as passing.

## New test coverage

### Ticket domain — PASS (10)

- create validation (event, title, kind, priority, owner default)
- documented state path and invalid transition
- responder cannot verify/close; critical independent verification
- transfer keeps original owner until acceptance
- transfer acceptance changes owner exactly once
- transitive dependency cycle detection
- parent close waits for mandatory children and dependencies
- qualified routing outranks nearby unqualified resources
- summary counts derived from records
- C01–C27 direct-collaboration simulation

### Ticket HTTP adapter — PASS (15)

- create verifies the event and persists `received`
- duplicate `client_request_id` is an idempotent replay
- all mutations require `If-Match`/`expected_version`
- volunteer cannot read the internal ticket network
- responder cannot verify
- stale transfer acceptance is rejected
- successful transfer acceptance changes owner once
- parent close with open mandatory child is rejected
- dependency cycle rejected before write
- approved EOP seeds two tickets idempotently
- parent delegation/split creates children
- routing hard-filters capability before distance
- summary counts supplied records only
- stable bounded ids
- actor-to-owner roster mapping

### Damage domain and adapter — PASS (8)

- unknown quantity/value is not zero
- assessor cannot verify their own record
- correction creates a new version and marks the old superseded
- summary excludes superseded/duplicate records and separates verified/provisional
- create API preserves `quantity:null` with `quantity_state:"unknown"`
- responder cannot verify
- unrelated responder cannot correct another assessor's record
- correction API writes the new version and CAS-marks the old record

### Shared route behavior — PASS (3)

- responders cannot enumerate or decide the HITL queue
- event resolution refuses open tickets without a forced, reasoned override
- AAR ticket metrics count each reopen once and derive transfer counts from
  routing history

### Gateway — PASS (1 new)

- `/v1/ai/*` uses the AI budget rather than the general 10 s API timeout

## Master scenario coverage

The full "Operation Three Horizons" scenario requires several services and a
browser. It was not run as a live exercise. The table below records what was
actually exercised and what remains blocked.

| Scenario | Coverage | Result |
| --- | --- | --- |
| A. Preparedness | Event/EOP/resource/ticket domain support; no crawler or full readiness checklist | PARTIAL |
| B. Sudden disaster | Event creation, resource CAS, direct ticket assignment exist; no live multi-event run | PARTIAL |
| C. Direct ticket collaboration | Domain C01–C27 chain plus HTTP transfer/close/dependency tests | PASS (domain + mocked adapter) |
| D. Alert classification | Existing hazard tests were not re-run as a labelled classification study | NOT IMPLEMENTED for this pass |
| E. Resource contention | Existing dispatch CAS tests plus ticket routing eligibility | PARTIAL |
| F. Governance and manager mistakes | HITL gate, independent verification, CAS stale-write tests | PASS for covered cases |
| G. Connectivity/service failures | CAS conflict, AI timeout, failed partial writes surfaced; no fault-injection proxy | PARTIAL |
| H. Multi-event operations | No multi-service live run; one-container/multi-service test is blocked | BLOCKED |
| I. Recovery and learning | Damage assessment tests, AAR ticket metrics, existing AAR tests | PARTIAL |

## C01–C27 simulation details

Test:
`domain::tickets::tests::direct_collaboration_chain_preserves_accountable_ownership`.

It reconstructs the direct-collaboration chain with an in-memory CAS store:

- rescue creates a medical ticket; medical accepts;
- medical delegates transport; logistics creates route clearance;
- transport is blocked by an unresolved route dependency;
- route clearance is accepted, started, resolved, verified and closed;
- the medical parent remains owned by medical after delegation;
- a transfer request keeps the original owner; a decline keeps it;
- a second transfer is accepted and ownership moves once;
- two acceptances from the same version cannot both commit;
- a dependency cycle is rejected;
- repeated forwarding to the same team is rejected after the configured limit;
- a parent with an open mandatory child cannot close;
- reopening preserves the closed period in history;
- every committed ticket has exactly one owner.

This is a domain simulation with a test-local store, not production
persistence. The HTTP adapter is covered separately by the wiremock tests.

## Missing/blocked evidence

- No live Tier-2 dataset creation or record write was performed.
- No real notification, SMS, email or responder device was contacted.
- No browser was launched and no container was created.
- No performance/load test was run against production.
- No field exercise or HSEEP evaluation was conducted.

## Resource measurements

| Measurement | Value |
| --- | --- |
| Baseline compile+test peak RSS | 715,268 KiB |
| Baseline wall clock | 2m02s |
| Final suite runtime after compile | 0.51s (60,164 KiB peak RSS) |
| Gateway suite runtime after compile | 0.18s (51,084 KiB peak RSS) |
| Task-created containers | 0 |
| tmpfs / `/dev/shm` task data | none |
