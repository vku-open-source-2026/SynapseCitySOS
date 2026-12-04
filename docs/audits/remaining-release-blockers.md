# Remaining release blockers — Stage 2

## Fixed in SOS

- Authoritative org id preserved and required for sessions/records.
- Machine data credential separated from user identity; browser API keys are
  not forwarded.
- Single-org tenant checks on ticket/damage list/get/action/relationship paths.
- Session revalidation with bounded revocation latency.
- Bootstrap admin bound to verified `(org, subject)`; default role volunteer.
- Ticket create deterministic id + fingerprint; duplicate key conflict/replay.
- Child creation deterministic ids, parent pending marker, close guard.
- Per-event dependency graph record with CAS cycle boundary and fail-closed
  seeding from truncated/failed ticket scans.
- Damage correction deterministic id, reuse of existing correction, and a
  durable `correction_pending` lock with stale takeover.
- Opt-in notification intent/submission with delivery separated from acceptance,
  pending/failed discovery and authorized retry.
- Signed DX workspace domain-action bridge with actor/org/resource/action scope;
  SOS domain validation is still authoritative.
- `sos-ticket-board` plugin with read tables and productAction forms.
- Create-only DX business audit intake plus a durable SOS audit obligation and
  retry path for ticket actions.
- Deterministic EOP partial-activation recovery without duplicate tickets.
- Forced event resolution remains dispatch-gated with a stored reason/override.

## Still blocked / incomplete

| Blocker | Status | Needed |
| --- | --- | --- |
| Live Tier‑2 integration | BLOCKED | Isolated staging org + machine key + real Tier‑2; no production |
| Multi-org product writes | BLOCKED | Per-org service credentials or generic product write grant (P1) |
| Ticket work UI | PARTIAL | `sos-ticket-board` plugin + signed bridge implemented locally; browser E2E BLOCKED |
| Dynamic resource registration | PARTIAL | DX resources remain a reviewed static allowlist; no self-service registration |
| Atomic mutation + audit | BLOCKED | Tier‑1 atomic transaction or durable outbox obligation; current SOS obligation is durable but not atomic |
| Append-only audit intake | VERIFIED locally | DX create-only endpoint + SOS ticket obligations; damage/strategy/resource wiring remains |
| Tamper-evident audit | NOT IMPLEMENTED | Hash chain/anchor |
| Stale correction lock operator view | PARTIAL | Reconciliation endpoint/UI; the 10-minute takeover is the current recovery |
| Child batch operator reconciliation UI | PARTIAL | Pending batch view/cleanup |
| Process-restart fault harness | NOT RUN | Restart a real process between lock/create/finalize stages |
| Resource compensation repair | PARTIAL | Authorized reconciliation endpoint/runbook; do not auto-release |
| Strategy activation durable intent | VERIFIED locally | Exact-version activation record with APPLYING/COMPLETED/RECONCILIATION_REQUIRED; no background reconciler |
| Legacy raw-record workflows | PARTIAL | Existing dispatch/event/EOP/SITREP/AAR workflow bundles are source-ready but must be migrated before activation; ticket board uses the signed bridge |
| Notification retry worker | PARTIAL | Manual pending/retry endpoints implemented; no background worker |
| Browser ticket E2E | BLOCKED | Plugin exists; no isolated DX/SOS browser target |
| Full multi-event simulation | BLOCKED | Multi-service staging, not one-container VPS |
| Remaining lifecycle (ingestion/KB/forecast/comms/readiness/delegation/recovery/demob/replay) | NOT IMPLEMENTED | Product stage, not core hardening |

## Security findings still open

- SOS JWT still carries `tier2_token` (readable by holder). Do not log tokens;
  use short TTL/token vault as future hardening.
- Tier‑2 `/capabilities/audit` lacks `audit:read`; do not proxy it directly.
- Public hazard/event routes still use machine data options in some paths;
  verify published-only filtering before release (Tier‑2 publication filters
  are the current guard).

## Release decision

**Not production-ready.** Core identity, tenant, idempotency, graph, correction,
notification and ticket-action audit invariants are improved and tested against
contract doubles/stateful doubles. Real Tier‑2 integration, dynamic resource
registration, atomic mutation+audit, browser E2E, and full lifecycle coverage
remain release blockers.
