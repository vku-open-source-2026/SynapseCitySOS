# Stage 3 engineering report

## Executive summary

This pass extended the SOS hardening checkpoint with a signed Tier-2→Tier-3
domain-action bridge, a workspace ticket board, create-only business audit
intake, durable SOS audit obligations with retry, notification pending/retry,
EOP partial-activation recovery, and a decentralized ticket-network scenario.
It did not deploy, publish, push, or mutate production.

The result is still **not production-ready**. SOS and DX tests are green at the
contract-double/component level, but there is no real cross-tier staging test,
no browser E2E, no dynamic platform resource registration, no atomic
mutation+audit transaction, and large lifecycle areas remain unimplemented.

## Revisions and state

| Repo | Branch | Base | State |
| --- | --- | --- | --- |
| SOS dev worktree | `audit/ticket-collab-20261203` | `08a5e52` | uncommitted task changes |
| SOS production | `main` | `08a5e52` | clean, untouched |
| DX dev worktree | `audit/platform-actions-20261203` | `74d5130` | task worktree |
| DX production | `main` | `74d5130` | clean, untouched |
| One | `main` | `3ebde6e` | 39 pre-existing operator entries, untouched |
| City | `main` | `f49f9b9` | read-only; pre-existing changes not touched |

## Capabilities implemented

- Signed DX→SOS delegation with actor/org/role/resource/action/expiry scope.
- SOS `POST /v1/domain/actions` reusing existing ticket/damage domain handlers.
- DX `POST /v1/capabilities/workspace/products/sos/actions/:resource/:action`.
- DX `productAction` form binding; no raw dataset write for those forms.
- `sos-ticket-board.plugin.json`: 68 widgets, 16 read/action forms, checksum
  validated by the SOS CLI and parsed by DX `parseBundle`.
- DX create-only `POST /v1/capabilities/audit/events`.
- SOS ticket `audit_obligations[]` and authorized retry.
- SOS notification pending list and retry.
- EOP activation retry without duplicate tickets.
- Decentralized ticket network scenario (transfer/decline, dependencies,
  close guard, cancel/close).

## Verification

| Suite | Result |
| --- | --- |
| SOS Rust | 206 passed, 0 failed, 1 ignored |
| DX capabilities | 279 passed, 0 failed |
| Gateway Rust | 10 passed, 0 failed |
| SOS plugin bundles | 16/16 schema+checksum valid |
| Tier-2 focused compiled | 4 + 3 + 2 passed (earlier audit) |
| IAM focused compiled | 15 + 1 + 13 passed (earlier audit) |
| Real cross-tier | BLOCKED |
| Browser E2E | BLOCKED |
| Production validation | NOT RUN (no deploy) |

The SOS suite includes unit, static wiremock, and an in-process stateful Tier-2
double with CAS and machine-credential enforcement. The DX suite includes a
controlled HTTP SOS double for the bridge. These are not real integration
evidence.

## Security

- Product reads/writes use a server-side machine credential; a browser bearer is
  rejected by the stateful double's machine-only policy.
- Delegation tokens are HS256, short-lived, actor/org/resource/action-scoped;
  SOS re-derives permissions from its own role map.
- Human/machine separation: the bridge rejects API-key/machine callers.
- Audit append requires a machine credential; a human token is rejected.
- Cross-tenant and cross-product tests cover ticket/damage records, dependency
  targets, relationships, delegated scope and audit organization.
- No production credentials or tokens were printed or committed.

## Consistency and audit

- Ticket create: deterministic id + fingerprint + atomic create replay.
- Transfer: one pending transfer, CAS acceptance, decline preserves owner.
- Graph: per-event CAS graph, cycle rejection, fail-closed seed, cross-event
  rejection, compensation failure surfaced.
- Child/correction: deterministic ids, pending markers, retry/replay.
- Notification: pending intent, stable id, failed state, manual retry.
- Audit: obligation in same CAS, create-only append, failed state, retry.
- **Not claimed:** general multi-record atomicity, exactly-once execution,
  atomic mutation+audit, append-only embedded history, tamper-evident storage.

## Lifecycle coverage

- Preparedness: EOP strategy, events, resources, dispatch, SITREP, hazards,
  and a readiness API with four-on-the-spot pillars, gaps, verification and
  summary. A workspace readiness board and corrective-ticket automation are
  still missing.
- Response: alerts/hazards, incidents through events/tickets, dynamic routing
  suggestions, resource optimizer, transfers, dependencies, operational periods
  only through SITREP; no communication-group aggregate.
- Recovery: damage assessments/corrections, AAR, tickets can carry recovery
  phase; no recovery-project/needs-assessment entity.
- The full Operation Cascading Horizons exercise was not executed; one
  decentralized-network scenario is a contract-double test.

## Remaining blockers

- Real isolated Tier-2/SOS integration and staging acceptance.
- Browser E2E for the ticket workspace.
- Dynamic resource registration in DX.
- Atomic mutation+audit / durable outbox guarantee in Tier-1.
- Strategy activation aggregate with exact approved version and pending/applying
  state.
- Preparedness readiness/four-on-the-spot.
- Alert classification and incident fusion.
- Recovery projects/needs.
- Operational period/communication-group aggregate.
- Full multi-event exercise.
- Tamper-evident audit storage.

## Production safety

- No deploy, no Compose change, no container created, no DB/notification write.
- 63 pre-existing containers remained running; task containers: 0.
- SOS/DX public health checks returned 200 after the work.
- Build/test used `.task-target` and single-threaded execution.

## Report index

- `verification-matrix.md` — evidence by level.
- `delegated-workspace-actions.md` — bridge contract.
- `business-audit-implementation.md` — audit guarantee and limits.
- `remaining-release-blockers.md` — release blockers.
- `docs/engineering-control/` — requirement ledger, resource budget, test
  evidence, scenario results.
- `final-release-candidate.md` — configuration/migration/deploy prerequisites.
