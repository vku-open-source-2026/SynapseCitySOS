# Release readiness and upstream blockers — 2026-12-03

## Status

**Source-complete for the ticket/damage API increment; not deployed.**
The worktree passes its test suite, but production release still requires
staging integration, an operator decision on role defaults, and a Tier-2/DX
work-surface contract for tickets.

## Completed in this increment

- Operational ticket dataset, state machine, accountable ownership, transfer
  request/accept/decline, delegation/split/assistance, dependencies, forwarding
  limits, escalation, routing suggestions and summary.
- Ticket HTTP API with `If-Match`/`expected_version`, idempotent create,
  owner/dispatcher authorization, history/comments/children/relationship reads.
- Approved-EOP to ticket seeding with deterministic ids.
- Versioned damage assessments with unknown-value preservation, independent
  verification, dispute, correction chain and summary.
- Event-resolution guard for open tickets/dispatch, with reasoned, audited
  dispatcher override.
- HITL queue/decision permission gate.
- Gateway AI timeout budget.
- Removal of the unused Tier-2 refresh token from SOS JWTs.
- AAR ticket routing/ownership metrics.
- Two new `sos-*` datasets.

## Partially completed or missing

| Requirement | Status | Reason |
| --- | --- | --- |
| Ticket work interface | BLOCKED | DX plugin catalog allow-list has no `tickets` resource; adding a bundle would query the wrong dataset or be rejected |
| Organization-scoped ticket isolation | BLOCKED | SOS session has no organization id; Tier-2 `auth/me` exposes no membership claim |
| Append-only audit ledger | PARTIAL | History is embedded in mutable records; Tier-2 hard delete exists |
| Notification delivery and acknowledgment deadlines | PARTIAL | Acknowledgment is explicit ticket state; no provider integration or delivery proof |
| Measurable four-on-the-spot readiness checklists | MISSING | Resource registry exists; checklist model is not implemented |
| Preparedness crawler/source health | PARTIAL | Existing hazard ingestion and status; no new source registry |
| CAP 1.2 alert lifecycle | PARTIAL | Existing hazard urgency/severity fields; no separate CAP update/cancel lifecycle |
| Full multi-event / HSEEP exercise | BLOCKED | Would require multi-service/browser test environment outside the one-container policy |
| Historical replay without side effects | NOT IMPLEMENTED | No replay endpoint was added |
| Quantity-aware dispatch optimization | PARTIAL | Dispatch reservation is conservative; mutual-aid capacity handles quantities |

## Upstream blockers (do not modify Tier 1/2)

1. **No ticket resource in the DX plugin catalog.**
   `scripts/lib/plugin-bundle.mjs` allows `events`, `dispatch`, `resources`,
   `sitrep`, `eop`, `afterAction` and common resources. A `tickets` resource
   cannot be installed without a Tier-2 catalog/widget contract change. Until
   then, any ticket bundle would be rejected or query the wrong dataset.
2. **No organization-membership claim in the SOS identity exchange.**
   `auth::identity_from_me` extracts id/email/display name/scopes only. SOS
   cannot prove tenant membership for ticket listing or cross-organization
   access. A scoped Tier-2 membership lookup or claims extension is required.
3. **No cross-record transaction.**
   Tier-2 records provide single-record CAS, not a multi-record transaction.
   Ticket transfer and correction are designed around one-record ownership
   updates; child creation and damage correction expose partial-failure bodies
   rather than pretending to be atomic.
4. **No append-only audit sink exposed to SOS.**
   Tier-1 audit/warehouse capabilities exist, but SOS has no verified
   append-only write contract through the Tier-2 SDK. Embedded history is the
   current implementation; this is explicitly not tamper-proof.

## Data schema and migration

- New private datasets:
  - `sos-operational-tickets` (`OperationalTicket`)
  - `sos-damage-assessments` (`DamageAssessment`)
- No SQL migration is required; the existing `ensure_dataset` path creates
  them on first use, and `/health` reports missing datasets.
- The service credential needs dataset-create and record-write permission for
  both datasets.
- Existing datasets are unchanged.

## Rollback

1. Revert the application image to the previous release tag.
2. Leave the two new datasets in place; they are additive and no existing
   dataset was modified.
3. Do not delete records as part of rollback. If retention policy requires
   removal, export first and use an operator-reviewed purge.
4. No production migration was executed, so no database rollback is required.

## Deployment prerequisites (not performed)

- Build and deploy through the operator's source-build process; do not pull
  GHCR as the deploy source.
- Set `GATEWAY_AI_TIMEOUT_MS` (default 60000) and keep
  `SYNAPSEDX_AI_TIMEOUT_MS` below it.
- Verify Tier-2 service credentials can create/read the two new datasets.
- Decide the default exchanged role. `responder` grants ticket/damage writes;
  `volunteer` is safer unless organization membership grants responder.
- Run the staging acceptance pass with real Tier-2 records and a second user
  for four-eyes/HITL.
- Do not expose ticket/damage routes publicly; they require an SOS session.
- Import/publish any DX bundle only after the catalog exposes a ticket
  resource; do not add local command pages to the Tier-3 console.

## Production safety verification

- Production checkout remained at `08a5e52` and clean.
- `https://sos.synapsecity.sbs/health` and `/ready` returned HTTP 200 at
  `2026-12-03T19:22Z`; the production SOS, gateway and console containers
  retained their pre-task start times (`2026-11-30`, `2026-11-26`,
  `2026-12-01`).
- No production container was created, stopped, restarted or rebuilt.
- No Compose command, database migration, synthetic production record,
  notification or alert was executed.
- No public port, proxy, certificate or credential was changed.
- All source changes are in the isolated worktree on
  `audit/ticket-collab-20261203`.
- Tier 1 and Tier 2 source was not modified.

## Remaining release blockers

1. DX ticket work-surface/catalog contract.
2. Organization membership claim for tenant isolation.
3. Append-only audit guarantee.
4. Real notification/acknowledgment delivery.
5. Staging acceptance and operator legal/policy review.
