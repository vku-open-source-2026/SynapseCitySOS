# Requirement matrix (detail)

| Requirement | Business objective | Existing capability reused | Change | Acceptance evidence | Status | Limitation |
| --- | --- | --- | --- | --- | --- | --- |
| Authoritative tenant identity | Prevent cross-org access | Tier-1 IAM, DX auth/me | Preserve org in session/records; enforce on routes | auth/tenant tests | VERIFIED_COMPLETE | Single-org deployment mode |
| Credential separation | No browser machine key; no user-token product writes | Tier-1 IAM, DX records | Explicit data/user/identity credential selectors | tier2/stateful tests | VERIFIED_COMPLETE | Machine key scope must be operator-verified |
| Ticket create idempotency | No duplicates on retry | Base conditional create | Deterministic id + fingerprint | create/replay tests | VERIFIED_COMPLETE | Keyless create remains non-idempotent |
| Ticket ownership/transfer | One accountable owner | Existing ticket domain | Transfer pending/accept/decline, CAS | decentralized network test | VERIFIED_COMPLETE | No multi-owner model |
| Dependency graph | No committed cycles | Per-event graph record | CAS graph, seed fail-closed, cross-event reject | cycle/concurrency tests | VERIFIED_COMPLETE | 500-node bound; single-org graph id |
| Child/delegation/assistance | Split work without losing accountability | Ticket children | Deterministic children, pending marker, close guard | child/close tests | VERIFIED_COMPLETE | Concurrent different batches not leased |
| Damage correction | One authoritative replacement | Damage assessments | Deterministic id + correction lock + retry | correction tests | VERIFIED_COMPLETE | 10-minute takeover heuristic |
| Notification obligation | Don't lose responder notifications | DX notifications | Pending intent, submit, failed state, retry endpoint | notification tests | VERIFIED_COMPLETE | No background worker |
| Business audit | Material actions attributable | DX audit collection | Create-only intake, SOS obligation, retry | audit tests | VERIFIED_COMPLETE | Not atomic/tamper-evident |
| Workspace action bridge | UI must call SOS domain logic | DX workspace plugins | Signed token, SOS domain action endpoint | bridge tests | VERIFIED_COMPLETE | Shared secret; no live DX→SOS test |
| Ticket workspace | Responders can work tickets | DX widgets | `sos-ticket-board` plugin, productAction forms | schema/checksum/parse + component test | VERIFIED_COMPLETE | Browser E2E blocked |
| Dynamic resource registration | Products register resources | Static PRODUCT_RESOURCES | None (reviewed allowlist extended) | n/a | PARTIAL | No self-service API |
| Strategy activation recovery | No duplicate work after partial activation | EOP + tickets + new activation dataset | Exact version activation record with PENDING/APPLYING/COMPLETED/RECONCILIATION_REQUIRED, partial retry | activation tests | VERIFIED_COMPLETE (local) | No background reconciler |
| Preparedness readiness | Four-on-the-spot board | New readiness dataset/API | Records, gaps, verify/waive, summary, corrective ticket | readiness tests | PARTIAL | No workspace board; corrective ticket partial recovery is explicit |
| Alert classification/fusion | Correct incident picture | Hazards/events | None | n/a | NOT_STARTED | Needs classifier/fusion module |
| Recovery projects/needs | Real Phase 3 work | New recovery project dataset/API | Planned/approved/active/blocked/completed, restoration tickets | recovery tests + master exercise | VERIFIED_COMPLETE (local) | Projects, needs, demobilization, replay |
| Operational periods/groups | Shift handover, collaboration | SITREP | None | n/a | PARTIAL | No group/period aggregate |
| Full exercise | Validate integrated behavior | Test doubles | One network scenario | scenario trace | PARTIAL | 3-event exercise not run |
| Browser E2E | Real UI acceptance | DX console | Plugin exists | none | BLOCKED | No isolated target |
| Real Tier-2 integration | Prove platform behavior | Staging | None | none | BLOCKED | No staging credentials/target |
| Needs assessment | Phase 3 needs linked to verified damage | Damage + events | New `sos-needs-assessments` API, unknown-preserving quantities | recovery_api tests + master exercise | VERIFIED_COMPLETE (local) | Duplicate-risk is advisory, not an automatic merge |
| Recovery strategy activation | Activate exact approved recovery version | EOP + projects + tickets | New `sos-recovery-activations`, deterministic project/ticket ids, reconciliation state | recovery activation tests + master replay | VERIFIED_COMPLETE (local) | No browser workflow yet |
| Communication groups | Scoped operational collaboration | Events + tickets | New groups/messages datasets, membership checks, announcements, ack, message-to-ticket | comms_api tests + master exercise | VERIFIED_COMPLETE (local) | Attachments are references; no upload pipeline |
| Operational periods | Shift handover | New period dataset | Open/close with obligation acknowledgment and successor | comms_api tests + master exercise | VERIFIED_COMPLETE (local) | No automatic roster export |
| Alert classification | Independent urgency/severity/certainty | Hazards | Deterministic bilingual keyword/exposure/hint classifier | domain::alerts tests + master exercise | VERIFIED_COMPLETE (local) | Rules are operational heuristics, not official forecasting |
| Incident fusion | Associate observations conservatively | Alerts + observations | Union-find with time/place/source/content evidence and reasons | domain::alerts tests + master exercise | VERIFIED_COMPLETE (local) | Human review remains authoritative |
| Automatic reconciliation | Recover durable obligations | Ticket intents/audit | Bounded 60s worker, CAS claim, bounded attempts, terminal visibility | reconciler test | VERIFIED_COMPLETE (local) | Not yet run through process restart with a real Tier-2 |
| Bilingual workspace | vi/en operational UI | DX i18n | Presentation dictionary + localizer, machine ids untouched | extraction/check tool; 864/864 keys; DX tests | VERIFIED_COMPLETE (local) | Public/mobile remain R34 |
| Public/mobile bilingual | vi/en public journeys | SOS console/mobile | None yet | none | NOT_STARTED | Needs separate i18n layer |
| Official source registry | Track official feeds and health | New sources API | Registration, cadence, failures, rate-limit, freshness | sources_api tests; master A01/A06/A08 | VERIFIED_COMPLETE (local) | Scheduler remains Tier-2-owned |
| Observation dedupe | Avoid duplicate business effects | New observations dataset | Semantic key, exact duplicate replay, out-of-order historical preservation | sources_api + master A02/A03/A04 | VERIFIED_COMPLETE (local) | Crawlers/parsers are source-specific |
| Demobilization | Release only eligible resources | Resource/dispatch/ticket data | Active-work guard, condition, inventory reconciliation, status history | demobilization tests; master K31 | VERIFIED_COMPLETE (local) | Cross-event assignment scan is bounded |
| Manager revision impact | Preserve approved history and show consequences | EOP + tickets | New draft version, structured diff, affected open tickets, safety/resource/personnel deltas | eop_revision tests; master B05/B08 | VERIFIED_COMPLETE (local) | Approval remains a separate exact-version step |
| Recovery reconciler | Recover interrupted activation | Activation records | Stale-only scan, system actor, bounded retry | stale guard test; runtime wiring | VERIFIED_COMPLETE (local) | No separate scheduler introduced |
| Historical replay | Learn without side effects | Durable records | Read-only sorted timeline from 8 domains | replay test; master L14/L15 | VERIFIED_COMPLETE (local) | Pagination is bounded; no write path |
| Corrective actions | Turn lessons into verified improvement | AAR + new dataset | Create, transition, evidence-required implementation, independent verification | corrective_api test | VERIFIED_COMPLETE (local) | Live AAR-to-corrective journey not yet in the master slice |
