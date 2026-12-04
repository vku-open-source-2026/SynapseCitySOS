# Proposed next implementation order

No upstream change is authorized by this report. The sequence separates
SOS-only work from changes that require operator approval for Tier‑1/Tier‑2.

## Phase 0 — Freeze and establish a real test Tier‑2

1. Preserve the current worktree and commit the checkpoint on
   `audit/ticket-collab-20261203` after review (no push).
2. Add a **stateful fake Tier‑2** to the SOS tests that enforces the real
   product policy:
   - `sos-*` private dataset reads/writes require machine credential or org
     admin;
   - org A cannot see org B;
   - 404 for hidden product datasets, 403 for product writes by members;
   - `Idempotency-Key`, CAS, dataset tenancy and audit behavior.
3. Add a live **staging** integration target with test organizations and a
   dedicated machine key; do not use production. Required before any release.

Exit: the current 164 tests still pass; new fake-policy tests fail against the
current user-bearer implementation, proving the defect.

## Phase 1 — SOS-only identity and credential correction (P0)

1. Add `organization_id` to `VerifiedIdentity` and `Claims`; read
   `user.org_id` from `/auth/me`; reject missing org.
2. Split Tier‑2 credential selection:
   - identity exchange: user bearer;
   - data operations: account-level machine credential (single-org) or
     per-org machine credential.
3. Store `organization_id` on ticket/damage records; enforce it on read/write.
4. Bind bootstrap admin to verified `(user_id, organization_id)`, optionally
   require `is_org_admin`; never email alone.
5. Change `SOS_AUTH_DEFAULT_ROLE` to `volunteer` or refuse boot with the
   `responder` default unless explicitly acknowledged.
6. Add a startup warning/refusal if the machine key is user-bound or missing.

Exit: staged user A cannot read/write org B; a normal responder can create and
read their own tickets through real Tier‑2 (machine data path); audit actor in
SOS is the user; no machine key reaches a browser.

## Phase 2 — Ticket/damage concurrency and idempotency (P0/P1)

1. Pass `Idempotency-Key` through `tier2::write`/`update` or derive deterministic
   IDs from `(org, event, client_request_id)`.
2. Add a `ticket-batch` intent/reconciliation record for child creation and
   damage correction; retries read-or-create and finish the old CAS.
3. Store the event dependency graph in one CAS record (or equivalent), so
   concurrent A→B/B→A cannot both commit.
4. Add failure-injection tests:
   - duplicate create concurrently;
   - child write fails mid-loop then retry;
   - damage new write succeeds/old CAS fails then retry;
   - concurrent cycle edges;
   - concurrent transfer accept (already covered).
5. Add a resource-reservation reconciliation endpoint/runbook.

Exit: exactly one ticket/correction; explicit `pending|committed|partial`;
no cycle under concurrency; no duplicate child on retry.

## Phase 3 — Notification integration (P1, SOS-only)

1. Add notification fields to ticket (`notification_refs`, delivery status,
   last error) and a transition outbox.
2. Send assignment, transfer request, assistance, escalation and approval
   notifications through `client.notifications().send` with a stable
   idempotency key.
3. Resolve team/role recipients via SOS resource units/roster or DX
   people/org-units; use email/userId recipients.
4. Configure `SYNAPSEDX_NOTIFICATION_RECIPIENT_DOMAINS` for agency domains;
   never send to arbitrary recipients.
5. Keep acknowledgment a separate SOS transition; poll delivery status.
6. Failure tests: provider 500/429, duplicate send, suppressed recipient,
   notification succeeds but ticket update fails (outbox reconciliation).

Exit: a ticket transition is never duplicated by notification retry; pending/
failed delivery is visible; no real citizen/responder is contacted in tests.

## Phase 4 — Business audit (requires Tier‑2, possibly Tier‑1)

Operator authorization required before source changes.

1. Prefer P2 `POST /capabilities/audit/events` with verified actor/tenant,
   idempotency and bounded before/after.
2. Until P2 is available, keep embedded history and add Tier‑2 `audit().list`
   verification; do not call it append-only.
3. If strict atomicity is required, authorize the Tier‑1 Base transaction
   extension; otherwise use intent/commit + reconciliation and document the
   window.
4. Add `audit:read`/entity policy so SOS does not expose cross-tenant audit.

Exit: every ticket/damage mutation has an immutable event with actor, reason,
correlation, approval and a reconstructable diff; tamper-evident chain if
claimed.

## Phase 5 — Ticket work surface (requires Tier‑2 generic extension)

1. Authorize P3 generic resource registration + Tier‑3 action bridge.
2. Add a `tickets` read resource with no direct write; all mutations are
   declared actions.
3. Bridge the verified `submittedBy`/org to SOS with a service credential or
   delegated token; SOS validates and applies its state machine.
4. Build DX pages for commander/dispatcher/responder/recovery/auditor views.
5. Test: forged actor/org rejected; direct dataset write blocked; table reads
   respect SOS authorization; revision/checksum pins unchanged.

Exit: none of the ticket invariants can be bypassed through the UI path.

## Phase 6 — Remaining lifecycle capabilities

Order by business dependency:

1. Operational periods, SITREP handover, strategy revision/impact analysis.
2. Readiness checklists (four-on-the-spot) and resource qualifications.
3. CAP 1.2 alert lifecycle and observation/incident fusion.
4. Recovery projects/dependencies/demobilization.
5. AAR actual-vs-plan and historical memory/replay.
6. Knowledge base/RAG with trust separation and prompt-injection tests.
7. Ingestion source registry/health, forecasting scenario model.

Each item requires its own acceptance tests; do not add UI before the server
contract/invariants.

## Phase 7 — Validation and release

1. Isolated browser E2E target (host Chromium/Playwright) for public console and
   ticket UI after Phase 5.
2. Multi-service staging simulation A–I, synthetic data only, no real
   notifications.
3. Load/resource measurements at 5k tickets; confirm bounded memory/disk.
4. Legal/operator review of Decision 02 mapping and Vietnamese localization.
5. Release readiness with rollback, dataset creation/migration, credentials,
   operator authorization.
6. Deploy only after explicit operator approval; do not push/merge/deploy from
   this audit.

## Authorization checkpoints

| Change | Repository | Authorization |
| --- | --- | --- |
| Org claim, machine credential split, role defaults | SynapseCitySOS | SOS maintainer; operator role-policy decision |
| Idempotency/batch/graph/reconciliation | SynapseCitySOS | SOS maintainer |
| Notification integration | SynapseCitySOS + configuration | SOS maintainer + operator domain allowlist |
| P2 audit append | SynapseDX (+ SynapseOne for atomicity) | Tier‑2/Tier‑1 owners; operator |
| P1 product write grant | SynapseDX | Tier‑2 owner; security review |
| P3 resource/action bridge | SynapseDX | Tier‑2 owner; security review |
| Deployment/production credentials | Infrastructure | Operator only |

## Definition of done for the next stage

- [ ] 164 existing SOS tests still pass.
- [ ] A real Tier‑2 staging test proves normal responder ticket create/read/
      action via the chosen credential path.
- [ ] Org A/Org B isolation tests pass.
- [ ] Concurrent create/child/correction/cycle tests pass.
- [ ] Ticket/damage mutation has an explicit audit event or a documented
      accepted limitation.
- [ ] Notification delivery is observable and cannot duplicate ticket effects.
- [ ] No direct product dataset writes are reachable from the UI.
- [ ] Production remains untouched.
