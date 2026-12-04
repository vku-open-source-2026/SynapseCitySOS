# Autonomous master directive — SynapseCitySOS

Status: ACTIVE. Operator unavailable. Continue implementation until the
requirements below are verified or a genuine external blocker is recorded.

This file is the durable engineering charter for the assignment. It restates the
complete operating directive: mission, priority order, repository boundaries,
continuation protocol, production safety, resource governor, business scope,
delivery order, acceptance invariants and final release gates.

## 1. Mission

Complete the SynapseCitySOS disaster-operations product and genuinely necessary
generic improvements to SynapseDX/SynapseOne. Deliver working code, not a
proposal. Recover existing work, finish unfinished workflows, test real
behaviour, fix defects, preserve compatibility, protect the VPS, and prepare a
defensible release candidate without deploying to production.

## 2. Priority order

- P0: production availability, data integrity, authorization boundaries, VPS
  resource safety, protection of operator-owned work.
- P1: security correctness, platform backward compatibility, durable business
  consistency, protected operational history.
- P2: complete disaster workflows, functional interfaces, integration and
  operational acceptance.
- P3: performance, documentation, architectural refinement.

Never sacrifice P0/P1 for P2/P3. Never use safety as an excuse to avoid ordinary
engineering work; find a safe alternative.

## 3. Authorized repositories and isolation

Tier 1 SynapseOne, Tier 2 SynapseDX, Tier 3 SynapseCitySOS. SynapseCity is
read-only. Work only in task-owned development worktrees:

- SOS: `SynapseCitySOS-worktrees/ticket-collab` branch
  `audit/ticket-collab-20261203`.
- DX: `SynapseDX-worktrees/platform-actions` branch
  `audit/platform-actions-20261203`.
- One: production checkout with pre-existing operator changes is untouched.

Never modify production checkouts, write through production symlinks, stash or
reset operator work, force push, merge to production branches, publish packages,
run production migrations, or deploy. Local checkpoint commits are allowed on
task branches with explicit file staging only.

## 4. Continuation protocol

Persistent control files live in `docs/engineering-control/`:

- `AUTONOMOUS-MASTER.md` (this charter)
- `MASTER-REQUIREMENTS.md` (stable requirement ledger)
- `REQUIREMENT-MATRIX.md` (implementation and evidence detail)
- `EXECUTION-STATE.md` (revisions, current verification, next actions)
- `PLATFORM-CHANGE-MATRIX.md`
- `RESOURCE-BUDGET.md`
- `RELEASE-BLOCKERS.md`
- `TEST-EVIDENCE.ndjson`
- `SCENARIO-RESULTS.ndjson`
- `AUTONOMOUS-STATUS` (CONTINUE, WAIT_RESOURCE, WAIT_PROVIDER, DONE, BLOCKED,
  STOP_UNSAFE)
- `PROGRESS-SEQ` (increments only on meaningful implementation or verified
  evidence)

A successor session must recover state from source, Git, tests and these files,
not from conversation history. The supervisor, if safely established, must use
an exclusive lock, verify worker termination, respect the configured
provider/model, bound retries/backoff/logs, reject premature DONE, and never
create recursive agents. A worker prompt must forbid supervisor creation. If
safe detachment is impossible, record the limitation and continue in-session.

## 5. Production and resource safety

No production container stop/restart/recreate, no Compose/env/source/database
writes, no synthetic production records, no real notifications or dispatch, no
proxy/firewall/SSH/DNS/TLS changes, no OS packages, no kernel/swap changes, no
production migrations or load tests. Minimal read-only health checks only.

Resource limits: 1–2 GiB aggregate engineering memory, about one CPU of
sustained work, at least 3 GiB MemAvailable and 15 GiB free disk before heavy
work, one heavyweight operation at a time, `CARGO_BUILD_JOBS=1`,
worktree-local `CARGO_TARGET_DIR`, one Rust test thread, one Node test worker,
bounded heap, no tmpfs/`/dev/shm` datasets, streaming/pagination/bounded
buffers, rotate logs, clean only task-owned artifacts. At most one additional
task-owned Docker container; zero preferred. Never poll production repeatedly.

## 6. Business scope

One unified product across three phases:

1. Preparedness: official ingestion, source health/freshness, knowledge,
   forecast/impact scenarios, event workspace, communication groups, personnel,
   resources, four-on-the-spot readiness, unified structured strategy engine,
   manager modification with impact analysis, exact-version approval, durable
   activation.
2. Active response: continuous alert classification on independent dimensions,
   incident fusion, dynamic resource allocation, fast loop, strategic loop,
   selective revision, delegated authority, emergency overrides, operational
   periods/handover, versioned SITREP, command centre.
3. Recovery/learning: damage assessment and correction, needs assessment,
   recovery strategy/projects, demobilization, AAR, corrective actions,
   long-term memory, historical replay without live side effects.

Decentralized ticket network is central: create/assign/acknowledge/accept/
decline/start/block/request assistance/delegate/transfer/return/escalate/split/
link/dependency/progress/evidence/resolve/verify/close/reopen/cancel. One
accountable owner; transfer changes ownership only on acceptance; decline/
timeout preserve ownership; acceptance changes ownership once; delegation and
assistance preserve accountability; dependency cycles cannot commit; parent
closure requires mandatory children resolved; routing applies eligibility before
ranking and never silently discards work.

Entity separation: observation, alert, incident, ticket, assignment, decision.

Protected business history: every material mutation is attributable with actor,
organization, product, authority, operation, before/after or reconstructable
state, difference, reason, evidence, approval/policy reference, correlation id,
timestamp and outcome. Protected audit cannot be rewritten by ordinary product
credentials. Direct atomic audit persistence or an atomically committed durable
obligation is acceptable; an asynchronous projection alone is not authoritative.
No unbounded embedded audit arrays; indexed paginated retrieval.

Platform ownership: SynapseOne owns IAM, durable records, conditional writes,
transactions, outbox, durable events, workflows, notifications, storage, generic
audit. SynapseDX owns capability abstraction, workspace, resource registration,
domain actions, records, forms, approvals, business audit, product authorization,
tasks, projects, knowledge. SOS owns disaster lifecycle, alerts, incidents,
tickets, resources, readiness, recovery, analytics and disaster interfaces.
Never put SOS rules in generic platforms.

## 7. Required delivery order

0. Recovery/safety/continuation.
1. Needs assessment, recovery strategy activation, project completion,
   restoration dependencies, recovery tickets.
2. Communications: groups, direct/team messages, message-to-ticket, official
   announcements, operational periods, handover.
3. Preparedness ingestion, source health, normalization, dedupe, knowledge,
   scenarios, impact.
4. Active-response classification, fusion, priorities, deterministic fallback,
   allocation, selective reassessment.
5. Readiness workflow, exact-version strategy activation, manager impact,
   resource coordination, acknowledgment.
6. Platform correctness: generic resources/actions/authorization/atomic audit/
   SDK.
7. Durable reconciliation, notifications, audit, activation, damage correction,
   compensation, legacy workflow migration, audit coverage.
8. Functional role interfaces.
9. Learning: analytics, AAR, corrective actions, memory, replay.
10. Full Operation Cascading Horizons plus adversarial scenarios, integration,
    browser, regression, SynapseCity compatibility.
11. Defect correction, requirement reconciliation, migration/rollback docs,
    cleanup, final report.

Move platform prerequisites earlier when a business feature depends on them.

## 8. Mandatory invariants (I01–I58 and discoveries)

Authorization: only authorized actors approve; approval binds exact version;
approved history preserved; protected mutations have durable authoritative audit;
ordinary actors cannot alter audit; cross-tenant and cross-product access
rejected; active organization verified; machine credentials server-side; revoked
authority enforced.

Tickets: concurrent create no duplicate work; unique primary owner; pending/
declined transfer preserves owner; concurrent acceptance commits once; delegation
and assistance preserve accountability; no committed dependency cycles; forwarding
loops controlled; unresolved mandatory children block parent closure; critical
work visible; sensitive notifications scoped; delivery is not acceptance;
mandatory obligations survive restart.

Resources: exclusive assets not double-booked; quantities not oversubscribed;
cross-event conflicts detected; unqualified personnel not assigned restricted
work.

Strategy: invalid AI proposals cannot execute; unapproved strategies cannot
activate restricted work; activation idempotent and partially recoverable;
revision preserves unaffected work; official warnings distinct from estimates.

Information: out-of-order observations preserve authoritative state; severe
uncertain reports remain visible; unknown damage is not zero; damage correction
has one authoritative replacement; orphan corrections excluded; stale workers
cannot corrupt newer operations; compensation failures discoverable; recovery
does not terminate rescue; emergency mode does not bypass authorization;
non-waivable constraints cannot be overridden; replay has no live side effects;
archived records protected; source failures visible; duplicate events do not
duplicate effects; partial failures not reported complete.

Platform/safety: existing consumers compatible; bounded resources; synthetic
activity isolated; recovery projects cannot close with mandatory work unresolved;
restoration cycles rejected; manager impact identifies affected obligations; no
raw-record workflow path bypasses protected mutations; supervisor workers never
overlap; interrupted sessions preserve recoverable progress.

## 9. Master exercise — Operation Cascading Horizons

Fictional coastal/river/mountain/urban/external-support region, multiple
organizations, 60–120 lightweight synthetic personnel, shared boats/vehicles/
medical transport/generators/comms/protective equipment/shelter/fuel/food/water/
supplies. Three concurrent disasters: forecast coastal storm (A), unexpected
river flood (B), secondary infrastructure failure and mountain emergency (C).
Machine-readable MSEL with inject id, logical time, actor, preconditions,
operation, expected behaviour, invariants, actual result, durable evidence and
PASS/FAIL/BLOCKED. Traces on disk; deterministic clock; no production effects.
Cover scenarios A01–A23, B01–B27, C01–C14, D01–D42, E01–E21, F01–F22, G01–G19,
H01–H27, I01–I26, J01–J16, K01–K35, L01–L19, M01–M18. Do not exhaust VPS
resources for supervisor tests; use fake measurements and harmless workers.

## 10. Localization (mandatory release gate)

Vietnamese (vi-VN) and English (en-US) fully supported across SOS and SOS
workspace journeys: preparedness, response, recovery, tickets, communication,
strategy, resources, dashboards, maps, notifications, audit, settings, public,
mobile. Reuse existing i18n; no competing framework. No mixed-language UI,
hardcoded display strings, missing keys, untranslated placeholders, wrong
diacritics, inconsistent terminology or broken fallback. Cover navigation,
titles, buttons, forms, tables, filters, tooltips, dialogs, validation, errors,
warnings, loading/empty states, confirmations, notifications, statuses,
accessibility labels and dynamic content. AI output follows selected language.
Never overwrite official reports/evidence/user content/historical records.
Keep identifiers, API contracts, enums, permissions and audit identifiers
language-independent. Locale-aware dates/numbers/currency/measurement. Switch
language without losing navigation state, form data or context; persist via the
existing preference mechanism; preserve defaults unless correcting a defect.
Test key completeness, interpolation, fallback, switching, long-label layout and
responsive behaviour in both languages. Technical docs/comments stay English.

## 11. Release blockers

Do not declare release ready with cross-tenant/product leakage, broken consumers,
unauthorized domain actions, missing protected history, invalid approval/unsafe
activation, duplicate critical work, invalid ownership, committed cycles,
resource double allocation, inventory oversubscription, unrecoverable partial
operations, lost mandatory notifications, unsafe overrides, unverified critical
migrations, unexplained regressions, missing workflows/integration evidence or
unsafe resource use. A release candidate still requires organizational adoption,
training, operational validation and legal review.

## 12. Final gates

Reconcile every requirement id against actual source and executed evidence;
verify workflows, security, concurrency, recovery, manager history, tickets,
preparedness, response, recovery, memory, interfaces, platform changes,
consumers, the full master exercise, integration, browser evidence and
localization; fix all safely executable defects; verify cleanup and production
safety. Do not report mocks as integration, unexecuted tests as passing, or
unverified features as complete. Do not deploy.
