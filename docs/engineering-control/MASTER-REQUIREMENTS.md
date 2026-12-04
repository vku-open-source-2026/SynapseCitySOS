# Master requirements ledger

Status values: NOT_STARTED, IN_PROGRESS, IMPLEMENTED_UNVERIFIED, VERIFIED_COMPLETE, PARTIAL, BLOCKED, NOT_APPLICABLE_WITH_REASON.

| ID | Requirement | Owner | Status | Evidence |
| --- | --- | --- | --- | --- |
| R01 | Preserve verified organization identity in SOS sessions and records | SOS | VERIFIED_COMPLETE | `auth::tests::*`, tenant route tests |
| R02 | Separate identity, product-data, approval and notification credentials | SOS | VERIFIED_COMPLETE | `tier2::tests::data_credentials...`, stateful double |
| R03 | Enforce tenant isolation on ticket/damage routes | SOS | VERIFIED_COMPLETE | tenant/adversarial tests |
| R04 | Idempotent keyed ticket creation | SOS | VERIFIED_COMPLETE | deterministic id/fingerprint tests |
| R05 | Single accountable owner and transfer acceptance | SOS | VERIFIED_COMPLETE | `the_decentralized_ticket_network...` |
| R06 | Authoritative bounded dependency graph with cycle rejection | SOS | VERIFIED_COMPLETE | cycle/stale/concurrent/3-node tests |
| R07 | Child creation recovery and closure guard | SOS | VERIFIED_COMPLETE | child batch/close tests, EOP recovery |
| R08 | Damage correction single authoritative replacement | SOS | VERIFIED_COMPLETE | lock/stale/retry tests |
| R09 | Notification obligation discovery and retry | SOS | VERIFIED_COMPLETE | `pending_notification_intents...` |
| R10 | Durable business audit obligation and retry | SOS+DX | VERIFIED_COMPLETE (local) | SOS audit obligation tests; DX audit append tests |
| R11 | Append-only atomic mutation+audit | Tier-1/2 | BLOCKED | requires generic atomic transaction/outbox contract |
| R12 | Generic signed Tier-2 to Tier-3 domain action bridge | DX+SOS | VERIFIED_COMPLETE (local) | `product-actions.test.ts`, delegation tests |
| R13 | Ticket collaboration workspace (read + domain actions) | DX+SOS | VERIFIED_COMPLETE (local) | `plugins/sos-ticket-board.plugin.json`, productAction form test |
| R14 | Generic workspace resource registration | DX | PARTIAL | `PRODUCT_RESOURCES` remains a reviewed static allowlist; no dynamic registration API |
| R15 | Strategy activation exact-version and partial recovery | SOS | VERIFIED_COMPLETE (local) | Exact plan version, durable `sos-strategy-activations` state, partial activation test |
| R16 | Continuous alert classification / incident fusion | SOS | NOT_STARTED | no new classifier/fusion module |
| R17 | Preparedness readiness / four-on-the-spot board | SOS | PARTIAL | readiness API, verify/waive, summary, deterministic corrective ticket; no workspace board |
| R18 | Recovery projects / needs assessment | SOS | PARTIAL | recovery project API/status/tickets added; needs assessment still missing |
| R19 | Operational periods / communication groups | SOS | PARTIAL | SITREP periods exist; no group/period aggregate |
| R20 | Browser E2E of ticket workspace | DX | BLOCKED | no isolated DX/SOS test target; plugin source validated only |
| R21 | Real cross-tier integration | All | BLOCKED | no isolated staging org/machine credential/target |
| R22 | Master disaster exercise (Operation Cascading Horizons) | SOS | PARTIAL | one decentralized-network contract-double scenario; not full 3-event exercise |
| R23 | Backward compatibility of existing City/DX consumers | DX | VERIFIED_COMPLETE (local) | DX 279 tests pass; City not modified |
| R24 | Bounded resource execution and no production mutation | All | VERIFIED_COMPLETE | resource log, 0 containers, no deploy |
| R25 | Recovery needs assessment linked to verified damage, preserving unknown quantities | SOS | IMPLEMENTED_UNVERIFIED | `needs_assessment_*` tests; unknown stays null |
| R26 | Recovery strategy exact-version activation with deterministic projects/tickets and partial recovery | SOS | IMPLEMENTED_UNVERIFIED | `recovery_strategy_activation_*` tests |
| R27 | Event-scoped communication groups with membership-based access | SOS | IMPLEMENTED_UNVERIFIED | `only_members_or_command_can_read_a_group`, non-member post test |
| R28 | Operational messages, announcements, structured decisions and acknowledgments | SOS | IMPLEMENTED_UNVERIFIED | member announcement test; message-to-ticket path implemented |
| R29 | Operational periods and shift handover with obligation acknowledgment | SOS | IMPLEMENTED_UNVERIFIED | `period_handover_requires_*` test |
| R30 | Deterministic alert classification on independent dimensions | SOS | IMPLEMENTED_UNVERIFIED | `domain::alerts` tests, low-certainty severe test |
| R31 | Conservative incident fusion preserving nearby distinct emergencies | SOS | IMPLEMENTED_UNVERIFIED | `domain::alerts` fusion test |
| R32 | Bounded automatic reconciliation of notification/audit obligations | SOS | IMPLEMENTED_UNVERIFIED | `reconciler_claims_and_delivers_*` test; background task wired |
| R33 | Full bilingual vi-VN/en-US SOS workspace presentation | DX+SOS | IN_PROGRESS | extraction tool `scripts/plugin-i18n.mjs`; DX localizer; dictionary pending |
| R34 | Bilingual public SOS console and mobile journeys | SOS | NOT_STARTED | no assessment yet |
| R35 | Complete Operation Cascading Horizons MSEL | SOS | PARTIAL | existing contract-double scenarios; full 3-event MSEL not run |
| R36 | Browser E2E and real cross-tier integration | All | BLOCKED | no isolated DX/SOS target/credential; document limitation |
| R37 | Supervisor continuation with exclusive lock and safe handover | Ops | NOT_STARTED | inspect installed OpenCode capabilities before implementing |
