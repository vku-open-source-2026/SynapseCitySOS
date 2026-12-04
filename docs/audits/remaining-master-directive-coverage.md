# Remaining master-directive coverage

Status values are exactly: `VERIFIED_COMPLETE`, `PARTIAL`, `NOT_IMPLEMENTED`,
`BLOCKED`, `NOT_APPLICABLE_WITH_REASON`. No percentages are inferred.

Evidence abbreviations: SOS-164 = 164 SOS Rust tests pass (1 ignored);
GW-10 = 10 gateway tests; T2-CW = compiled `common-workspace.test.js` 4 pass;
T2-RS = compiled `records-security.test.js` 3 pass; T2-N = compiled
`notifications.test.js` 2 pass; IAM-T = `tokens.test.js` 15 pass.

## A. Environment, architecture, evidence

| § | Requirement | Status | Evidence / gap | Acceptance criteria if incomplete |
| --- | --- | --- | --- | --- |
| 0 | Principal architecture/engineering roles; autonomous execution; evidence over volume | PARTIAL | Worktree implementation + this audit; no independent human review | Human review and release authority |
| 1 | Filesystem scope; production checkout protection; isolated worktree; no destructive Git | PARTIAL | Worktree clean production; **Cargo target cache was in production checkout**, see B08 | Use task-local target; remove/relocate task cache |
| 2 | Production safety; no deploy, DB writes, alerts, credentials, services | VERIFIED_COMPLETE | Production `08a5e52` clean; health 200; no compose/container mutation by this task | — |
| 3 | One additional container maximum; no Compose up | VERIFIED_COMPLETE | 0 task containers; no Compose commands | — |
| 4 | RAM/CPU/disk limits; sequential builds; no tmpfs; bounded storage | PARTIAL | jobs=1; disk tests; no tmpfs; ~1.95 GB target cache in production | Move cache into worktree; measure full build |
| 5 | Mandatory Tier‑1/2/3 architecture | VERIFIED_COMPLETE | SOS only uses `synapsedx`; new `sos-*` datasets; no Tier‑1 direct access | — |
| 6 | Audit lower-tier capabilities, actual source/tests | PARTIAL | Identity/audit/notifications/catalog/consistency audited; not every capability (streams, warehouse, runners) | Add a per-capability verification table for remaining permutations |
| 7 | Capability reuse matrix | VERIFIED_COMPLETE | `upstream-blocker-matrix.md`, `upstream-contract-audit.md` | — |
| 8 | No forbidden infrastructure additions | VERIFIED_COMPLETE | No DB/broker/queue/auth engine/analytics service added | — |
| 9 | Lower-tier defects: reproduce, document, do not modify silently | PARTIAL | B01/B02/B03/B05 documented; no upstream reproduction with live credentials | Reproduce B02/B03 on staging with test org and record exact responses |
| 10 | Evidence-based Vietnamese/international references; traceability | PARTIAL | `2026-12-03-business-traceability.md`; no legal review/current-law verification | Legal/operator review of Decision 02 and current law |

## B. Lifecycle and workspace

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 11 | One unified three-phase lifecycle | PARTIAL | Event/EOP/ticket/damage/AAR share records; no phase policy engine | Phase transition policy, authority and evidence for all transitions |
| 12 | Lifecycle state machine incl. prepare/active/recover/reopen/archive | PARTIAL | Event statuses monitoring/resolved; ticket phases; no archive state | Explicit event phase/archive model with reopen and evidence |
| 13 | Unified event workspace (CUP, strategy, groups, tickets, resources, SITREP, AAR) | PARTIAL | Records exist; no single workspace aggregate/UI | Read model/UI aggregating all entities without silos |
| 14 | Continuous ingestion: sources, parse, dedupe, geo, freshness, health | PARTIAL | Existing VNDMS/hazard ingest/status; no source registry/new crawler | Source health model and bounded scheduled ingestion |
| 15 | Knowledge base/RAG with trust separation and prompt-injection safety | NOT_IMPLEMENTED | Tier‑2 RAG exists; SOS has no KB integration | Ingest trusted/unt trusted sources separately; citations; injection tests |
| 16 | Forecasting/impact scenarios, uncertainty, official vs SOS estimates | NOT_IMPLEMENTED | Existing hazard feed only; no forecast/impact model | Scenario schema, provenance, uncertainty, official-source labeling |
| 17 | Communication groups, announcements, ack, handover, message→ticket | NOT_IMPLEMENTED | No SOS messaging/group model; comments only | Authorized groups + announcement/ack + conversion tests |
| 18 | Resource/personnel readiness, states, capacity, double-allocation | PARTIAL | Resource registry/dispatch CAS; states limited; quantity gaps | Readiness fields, qualifications, capacity tests |
| 19 | Four-on-the-spot actionable checklists | NOT_IMPLEMENTED | No checklist model | Measurable checklist, evidence, gaps, corrective task/deadline |
| 20 | Unified strategy engine, machine-readable, deterministic validation | PARTIAL | EOP is structured; AI proposal validation partial | Full schema validation, feasibility/conflict/safety checks |
| 21 | Strategy approval/activation lifecycle, version binding, idempotent work | PARTIAL | EOP four-eyes/versioning; ticket activation via from-EOP | Approval bound to version; activation manifest; no duplicates |

## C. Tickets

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 22 | Ticket-driven operational architecture, direct collaboration | PARTIAL | API/domain; no UI; real Tier‑2 write path broken (B02) | Working end-to-end UI/API with machine/authorized path |
| 23 | Separate observation/alert/incident/ticket/assignment/decision | PARTIAL | Ticket/incident IDs/source; no full alert/observation aggregate | Unified IDs and relationships with tests |
| 24 | Create/assign/collaborate/execute/escalate operations | PARTIAL | Most implemented; request-info/attachments/merge missing | All listed operations with history and tests |
| 25 | Explicit transfer/delegate/assist/escalate/return/split/merge | PARTIAL | Transfer/decline/accept/delegate/split/assist; merge missing | Merge preserving originals; full handoff matrix |
| 26 | Relationship graph, cycle/dependency validation, forwarding control | PARTIAL | Parent/child/depends/related; merge; concurrent cycle race | Graph record or transaction; concurrent cycle test |
| 27 | Explicit state machine with authorized transitions/CAS/evidence | PARTIAL | Implemented; no field-level evidence requirement for every action | Transition table and evidence schema enforced |
| 28 | Recipient routing by jurisdiction/role/qualification/workload | PARTIAL | Deterministic suggestions; assign does not enforce qualification | Hard eligibility enforced on assignment |
| 29 | Notification/ack deadlines; delivery vs acceptance | NOT_IMPLEMENTED | No notification integration | Outbox/status/pending states; ack separate; deadline tests |
| 30 | Server-side ticket permissions, cross-org/event/jurisdiction | PARTIAL | Role/owner checks; no org/jurisdiction read filter | Verified org + scoped reads; authz matrix tests |
| 31 | Ticket interfaces (my work, incoming, transfers, commander) | BLOCKED | No ticket resource/action bridge in DX; no ticket UI | B05 resolved; interface acceptance tests |

## D. Phase 2 / response

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 32 | Phase 2 reuses capabilities with dynamic policy | PARTIAL | Tickets/resources/EOP exist; policy/delegation missing | Delegation and dynamic policy tests |
| 33 | Continuous alert classification (CAP dimensions/update/cancel/expiry) | PARTIAL | Hazard source fields; no CAP lifecycle | CAP model, update/cancel/expiry, source preservation |
| 34 | Incident fusion/dedupe/reversal | NOT_IMPLEMENTED | No fusion engine | Deterministic candidate match + review/reversal tests |
| 35 | Dynamic allocation hard constraints/capacity/cross-event | PARTIAL | Dispatch/optimizer; quantity/cross-event limits | Capacity-aware allocation with conflicts |
| 36 | Fast and strategic loops | PARTIAL | Ticket loop exists; no explicit loop orchestration | Bounded fast path; strategic snapshot/approval |
| 37 | Strategy revision with impact diff, selective activation | NOT_IMPLEMENTED | EOP versions; no revision diff/impact | Structured diff + affected tickets/resources |
| 38 | Emergency delegation/override policy | NOT_IMPLEMENTED | No policy model; force event override only | Delegation schema, limits, review, non-waivable rules |
| 39 | Operational periods/SITREP/handover | PARTIAL | SITREP exists; no periods/handover | Period model, handover checklist, outstanding work |

## E. Phase 3 / recovery

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 40 | Recovery as active work reusing ticket/strategy/resource | PARTIAL | Damage + tickets + EOP recover phase; no recovery projects | Recovery work items/dependencies tests |
| 41 | Structured/versioned damage assessment | PARTIAL | Implemented API/domain (7 tests); no UI/duplicate conflict review | UI/action bridge; duplicate/conflict review |
| 42 | Recovery strategy with dependencies/approval | PARTIAL | EOP phase recover; no recovery project links | Recovery plan schema, approval, task generation |
| 43 | Resource demobilization/inventory reconciliation | NOT_IMPLEMENTED | No demob flow | Release/consume/remaining/maintenance tests |
| 44 | AAR comparing forecast/plan/actual | PARTIAL | Existing KPI + ticket metrics; no forecast-vs-actual | Comparison model with real inputs |
| 45 | Long-term memory/replay/retention | PARTIAL | Records retained; no replay/analytics/retention policy | Read-only replay, export, retention tests |

## F. History/governance

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 46 | Full business history for every material mutation | PARTIAL | Embedded history; no append-only audit | Append event for every mutation; actor/reason |
| 47 | History fields (before/after/actor/role/policy/approval/result) | PARTIAL | Most fields; before/after not always full; no policy version | Schema-validated history envelope |
| 48 | Approved records immutable; revision/rollback | PARTIAL | EOP approved immutable; tickets no approved record | Versioned approval and rollback tests |
| 49 | Impact analysis before changes | NOT_IMPLEMENTED | No structured impact engine | Affected tickets/resources/safety report |
| 50 | Audit integrity/tamper resistance | PARTIAL | No append-only/hash chain; audit read gap | P2/P3 + protection tests |
| 51 | Concurrency/idempotency across critical operations | PARTIAL | Single-record CAS; create/child/correction races | Concurrent tests for all operations |

## G. Code/performance/AI

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 52 | Complete SOS implementation audit | PARTIAL | New modules/routes reviewed; not all console/mobile/legacy | Full route/module inventory |
| 53 | Mandatory risk areas (gateway timeouts, tokens, workflows, spatial, secrets) | PARTIAL | AI timeout/HITL fixed; product credential gap found; others not re-tested | Per-risk test evidence |
| 54 | Performance for small VPS; bounded work; no LLM per event | PARTIAL | Bounded scans; no load measurements | Measure at 5k tickets; cache/query strategy |
| 55 | AI is decision support, no autonomous official action | PARTIAL | EOP AI requires human approval; no ticket AI | Validation/approval tests |
| 56 | AI output validation/fallback/provenance | PARTIAL | EOP strict JSON; no ticket AI | Schema/ID/unit validation tests |

## H. Execution/testing

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 57 | Stage A discovery/baseline | VERIFIED_COMPLETE | Baseline report, revisions, tests | — |
| 58 | Stage B gap analysis | VERIFIED_COMPLETE | This report + blocker matrix | — |
| 59 | Stage C implementation in batches | PARTIAL | Ticket/damage implementation; no commit | Commit/branch review |
| 60 | Stage D integration trace UI→gateway→SOS→Tier2→Tier1 | PARTIAL | Mocked route tests; no live trace | Staging trace with real credentials |
| 61 | Test levels (unit/domain/state/API/auth/concurrency/failure/frontend/mobile/load) | PARTIAL | 164 SOS, 10 gateway, focused Tier‑2/IAM; no browser/mobile/load | Add missing levels |
| 62 | Exact test classification/evidence | VERIFIED_COMPLETE | Reports state PASS/BLOCKED/SKIPPED/ignored | — |
| 63 | I01–I30 safety invariants | PARTIAL | See invariant table below | Close each partial/blocked invariant |

### I01–I30 invariant detail

| ID | Invariant | Status | Evidence / gap |
| --- | --- | --- | --- |
| I01 | Unauthorized cannot approve strategy | VERIFIED_COMPLETE | EOP/HITL tests; HITL dispatch gate |
| I02 | Approved versions not silently overwritten | VERIFIED_COMPLETE | published EOP immutable test; EOP version tests |
| I03 | Every material mutation traceable | PARTIAL | Embedded history; no append-only audit |
| I04 | Concurrent modifications cannot lose updates | PARTIAL | CAS tests; create idempotency race |
| I05 | Resource cannot exceed capacity | PARTIAL | dispatch single-unit check; quantity model incomplete |
| I06 | Shared resources not double-booked | VERIFIED_COMPLETE for single unit; PARTIAL quantity | dispatch resource status/CAS tests |
| I07 | Unqualified personnel cannot receive restricted assignment | PARTIAL | routing filters; assign does not enforce qualifications |
| I08 | Transfer cannot leave work ownerless | VERIFIED_COMPLETE | transfer tests |
| I09 | Concurrent accept cannot create two owners | VERIFIED_COMPLETE (single-record CAS test) | no live concurrent run |
| I10 | Duplicate requests cannot create duplicate critical work | PARTIAL | sequential idempotency; concurrent race |
| I11 | Dependency cycles rejected | PARTIAL | sequential test; concurrent race |
| I12 | Forwarding loops controlled | VERIFIED_COMPLETE | domain simulation |
| I13 | Critical unresolved tickets remain visible | PARTIAL | summary/close guard; no UI |
| I14 | Delivery does not equal acceptance | VERIFIED_COMPLETE | no notification; explicit accept transition |
| I15 | Emergency mode does not bypass authorization | PARTIAL | no emergency mode; force event is dispatch-gated |
| I16 | Invalid AI output cannot become executable | PARTIAL | EOP validation; no ticket AI |
| I17 | Unapproved plans cannot activate restricted ops | PARTIAL | from-EOP requires approved/published; existing EOP |
| I18 | Official warnings distinguishable from estimates | PARTIAL | hazard source fields; no CAP lifecycle |
| I19 | Historical evidence not deleted on correction | PARTIAL | damage correction chain; no immutable audit |
| I20 | Recovery does not terminate rescue | PARTIAL | event unresolved guard; no phase policy |
| I21 | Replay no live side effects | NOT_IMPLEMENTED | no replay |
| I22 | Cross-organization data protected | PARTIAL/BLOCKED | Tier‑2 tenancy; SOS no org claim; B01/B02 |
| I23 | Source outages visible | PARTIAL | existing ingest status; no source registry |
| I24 | Repeated events no duplicate effects | PARTIAL | Tier‑1 idempotency available; SOS not using for create |
| I25 | Partial failure not shown as success | PARTIAL | explicit partial bodies; some actions still optimistic |
| I26 | Audit history protected | PARTIAL | mutable records; no append-only |
| I27 | Archived records not modified by ordinary actions | VERIFIED_COMPLETE for generic PUT/EOP; tickets no archive | — |
| I28 | Concurrent release/reassign consistent | PARTIAL | CAS/compensation; manual repair |
| I29 | Test activities cannot escape simulation | PARTIAL | domain simulation only; no live sim namespace |
| I30 | One-container/production protection | VERIFIED_COMPLETE | 0 containers; production clean |

## I. Simulations/algorithms

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 64 | Simulation rules, deterministic clock, artifacts | PARTIAL | Domain C simulation; no deterministic clock/file artifacts | Full scenario harness with recorded injects |
| 65 | Master scenario A–I | PARTIAL/BLOCKED | C domain; A/B/E/F/G/I partial; D/H not run | Execute A–I in an isolated multi-service test env |
| 66 | Additional adversarial scenarios | PARTIAL | CAS/cycle/forward tests; no full adversarial matrix | Add conflict/stale/duplicate/phase scenarios |
| 67 | Allocation optimizer validation | PARTIAL | Existing optimizer tests; no brute-force comparison | Exhaustive small-instance reference tests |
| 68 | Alert classification metrics | NOT_IMPLEMENTED | No labelled evaluation | Precision/recall/confusion fixtures |
| 69 | Historical analytics KPI validation | PARTIAL | AAR ticket metrics; no edge-case fixtures | Manual KPI fixtures with missing/duplicate/reopened |

## J. Security/UI/review/deliverables

| § | Requirement | Status | Evidence / gap | Acceptance criteria |
| --- | --- | --- | --- | --- |
| 70 | Authorization test matrix all personas | PARTIAL | Role/owner/core tests; no full persona matrix | Matrix tests with synthetic identities |
| 71 | Security review (JWT, CSRF, SSRF, uploads, prompt injection) | PARTIAL | Identity/product policy/HITL/timeout; no upload/CSRF/prompt-injection test | Add focused security tests |
| 72 | Role-oriented interfaces | BLOCKED | No ticket UI; public console only | B05 resolved for all roles |
| 73 | Frontend behavior states/loading/conflict | PARTIAL | Public console tests; no ticket UI | UI state tests |
| 74 | Version history UI | NOT_IMPLEMENTED | API history exists; no UI | Paginated history view |
| 75 | Independent adversarial review | PARTIAL | This self-review; same model, not independent | Separate reviewer/model pass |
| 76 | Deliverables A–H | PARTIAL | New audit docs + prior reports; not all gate evidence | Complete release package |
| 77 | Evidence requirements | PARTIAL | Source/tests cited; no live cross-tier trace | Staging evidence with real credentials |
| 78 | Mandatory completion gates | PARTIAL | See blockers; not production-ready | All gates or explicit blocked list |
| 79 | Cleanup | VERIFIED_COMPLETE | 0 task containers; no production source change; caches remain (B08) | Relocate/remove task cache if requested |
| 80 | Final response format | VERIFIED_COMPLETE | Final response distinguishes verified/inferred/blocked | — |

## K. Master scenario coverage detail

| Scenario | Status | Evidence / blocker |
| --- | --- | --- |
| A. Preparedness | PARTIAL | Event/EOP/resource/ticket records; no crawler/readiness checklist |
| B. Sudden disaster | PARTIAL | Event/resource/ticket support; no live multi-event run |
| C. Direct collaboration | PARTIAL (strong) | Domain C01–C27 pass; HTTP transfer/close/deps; real Tier‑2 write path broken |
| D. Alert classification | NOT_IMPLEMENTED | No labelled alert study |
| E. Resource contention | PARTIAL | Dispatch CAS tests; ticket routing; quantity gap |
| F. Governance | PARTIAL | HITL/independent verification/stale writes; no full manager scenario |
| G. Connectivity failures | PARTIAL | CAS/timeout/partial bodies; no injected proxy/outbox failure suite |
| H. Multi-event | BLOCKED | Requires isolated multi-service env; one-container policy |
| I. Recovery/learning | PARTIAL | Damage/ticket metrics/AAR; no replay/demob |
