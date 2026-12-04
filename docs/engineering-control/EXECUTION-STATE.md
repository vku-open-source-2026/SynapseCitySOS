# Execution state

## Revisions

| Repo | Path | Branch | Revision | State |
| --- | --- | --- | --- | --- |
| SOS dev | `SynapseCitySOS-worktrees/ticket-collab` | `audit/ticket-collab-20261203` | `5f92246` + protected-resource changes | task worktree |
| SOS production | `SynapseCitySOS` | `main` | `b9b3ce6` | clean, untouched |
| DX dev | `SynapseDX-worktrees/platform-actions` | `audit/platform-actions-20261203` | `53c066c` + protected-contract changes | task worktree |
| DX production | `SynapseDX` | `main` | `2684612` | clean, untouched |
| One dev | `SynapseOne-worktrees/base-protected-audit` | `audit/base-protected-audit-20261204` | `b874b55` + durable replay changes | task worktree |
| One production | `SynapseOne` | `main` | `532cfd8` + 39 pre-existing entries | untouched |

## Current verification (2026-12-04)

- SynapseOne Base Rust: **63 passed**, 0 failed, including HTTP replay/history and
  real PostgreSQL durable idempotency/concurrency/rollback coverage.
- SynapseOne JS SDK: **66 passed**, 0 failed (build + named protected write helper).
- DX capabilities: **281 passed**, 0 failed (including protected record route and
  signed SOS product-action bridge).
- SOS Rust: **245 passed**, 0 failed, 1 ignored.
- Master exercise: **57/57 executed injects PASS**, including F01/F02/F16/F17/F19
  resource reservation, contention, release and idempotent compensation.
- Public console: 46 unit tests, 9 Chromium browser tests and production build pass. Mobile: 14 unit tests
  and typecheck pass. Gateway: 10 tests pass. Workflows/plugins: 18 validators pass.
- Live three-tier slice: real Base + real DX + real SOS against isolated
  PostgreSQL passed protected create, reserve, release, audit, replay, conflict
  and authoritative history checks.
- Task-owned containers: one isolated PostgreSQL 16 container used for real
  transaction tests; removed after verification. No production change/deploy.

## Implemented in this context

- Tier-1 protected mutation contract: trusted HTTP envelope, dedicated audit
  journal, durable operation ledger, same-fingerprint replay, conflicting
  fingerprint conflict, create-only version semantics, restart-safe outcomes,
  privileged history reconstruction endpoint.
- Tier-1 JS SDK `setProtectedDocument` and `protectedHistory` helpers.
- Tier-2 protected record update capability used by product domain actions.
- SOS resource workflow: reserve, allocate/assign, release, compensate and
  demobilize now use the protected mutation path; resource CAS prevents double
  allocation; failed dispatch reservation compensates the resource.
- DX signed SOS action bridge registers resource reserve/release/compensate.
- Master exercise now covers cross-event resource contention and compensation.

## Next executable actions

1. Complete the remaining public/mobile bilingual presentation and browser E2E
   when an isolated authorized target is available.
2. Migrate remaining legacy event/EOP/SITREP/AAR raw-record bundles to signed
   domain actions.
3. Add protected create semantics to Tier-2 for resource registration.
4. Execute the remaining MSEL groups that are not yet represented in the
   executable master scenario (higher-priority reprioritization, failed
   compensation restart, overlapping-phase recovery).
5. Continue system-wide hardening from `HARDENING-BACKLOG.md`.

Do not start a detached unattended worker. No task-owned process or container
is intentionally left running after verification.
