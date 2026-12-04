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
| R11 | Append-only atomic mutation+audit | Tier-1/2 | VERIFIED_COMPLETE (protected paths) | Base durable ledger + atomic audit journal + SHA-256 chain; live three-tier slice |
| R12 | Generic signed Tier-2 to Tier-3 domain action bridge | DX+SOS | VERIFIED_COMPLETE (local) | `product-actions.test.ts`, delegation tests |
| R13 | Ticket collaboration workspace (read + domain actions) | DX+SOS | VERIFIED_COMPLETE (local) | `plugins/sos-ticket-board.plugin.json`, productAction form test |
| R14 | Generic workspace resource registration | DX | PARTIAL | Protected create plus lifecycle actions; dataset registration remains operator allowlist |
| R15 | Strategy activation exact-version and partial recovery | SOS | VERIFIED_COMPLETE (local) | Exact plan version, durable `sos-strategy-activations` state, partial activation test |
| R16 | Continuous alert classification / incident fusion | SOS | VERIFIED_COMPLETE (local) | `domain::alerts` + alert API + master exercise |
| R17 | Preparedness readiness / four-on-the-spot board | SOS | PARTIAL | readiness API + workspace board plugin; browser E2E not run |
| R18 | Recovery projects / needs assessment | SOS | VERIFIED_COMPLETE (local) | project lifecycle/tickets, needs assessment, demobilization and read-only replay |
| R19 | Operational periods / communication groups | SOS | VERIFIED_COMPLETE (local) | comms/period APIs and tests |
| R20 | Browser E2E of ticket workspace | DX | BLOCKED | no isolated DX/SOS test target; plugin source validated only |
| R21 | Real cross-tier integration | All | VERIFIED_COMPLETE (resource slice) | `scripts/live-tier-protected-resource.mjs` real Base+DX+SOS+isolated PostgreSQL; IAM front door stubbed |
| R22 | Master disaster exercise (Operation Cascading Horizons) | SOS | PARTIAL | one decentralized-network contract-double scenario; not full 3-event exercise |
| R23 | Backward compatibility of existing City/DX consumers | DX | VERIFIED_COMPLETE (local) | DX 279 tests pass; City not modified |
| R24 | Bounded resource execution and no production mutation | All | VERIFIED_COMPLETE | resource log, 0 containers, no deploy |
| R25 | Recovery needs assessment linked to verified damage, preserving unknown quantities | SOS | VERIFIED_COMPLETE (local) | `needs_assessment_*` tests; unknown stays null |
| R26 | Recovery strategy exact-version activation with deterministic projects/tickets and partial recovery | SOS | VERIFIED_COMPLETE (local) | `recovery_strategy_activation_*` tests; master exercise idempotent replay |
| R27 | Event-scoped communication groups with membership-based access | SOS | VERIFIED_COMPLETE (local) | group access tests; master exercise group/announcement/ack |
| R28 | Operational messages, announcements, structured decisions and acknowledgments | SOS | VERIFIED_COMPLETE (local) | announcement/ack and message-to-ticket in master exercise |
| R29 | Operational periods and shift handover with obligation acknowledgment | SOS | VERIFIED_COMPLETE (local) | `period_handover_requires_*` test |
| R30 | Deterministic alert classification on independent dimensions | SOS | VERIFIED_COMPLETE (local) | domain and master-exercise classification tests |
| R31 | Conservative incident fusion preserving nearby distinct emergencies | SOS | VERIFIED_COMPLETE (local) | `domain::alerts` fusion test |
| R32 | Bounded automatic reconciliation of notification/audit obligations | SOS | VERIFIED_COMPLETE (local) | reconciler test; runtime worker wired with bounded attempts |
| R33 | Full bilingual vi-VN/en-US SOS workspace presentation | DX+SOS | VERIFIED_COMPLETE (local) | 864/864 keys; DX localizer and tests; public/mobile separate (R34) |
| R34 | Bilingual public SOS console and mobile journeys | SOS | PARTIAL | Public shell i18n + persisted switch; mobile tabs/settings; remaining body copy tracked |
| R35 | Complete Operation Cascading Horizons MSEL | SOS | PARTIAL | 49/49 executed injects PASS; remaining original groups explicitly tracked |
| R36 | Browser E2E and real cross-tier integration | All | PARTIAL | Live three-tier resource slice passes; browser E2E still needs isolated target |
| R37 | Supervisor continuation with exclusive lock and safe handover | Ops | NOT_STARTED | inspect installed OpenCode capabilities before implementing |
| R38 | Official source registry with freshness, failures and rate-limit visibility | SOS | VERIFIED_COMPLETE (local) | sources_api tests + master A01/A06/A08 |
| R39 | Observation normalization, exact/semantic dedupe and out-of-order protection | SOS | VERIFIED_COMPLETE (local) | semantic-key and master A02/A03/A04 |
| R40 | Resource demobilization with active-work guard and inventory reconciliation | SOS | VERIFIED_COMPLETE (local) | demobilization tests + master K31 |
| R41 | Manager strategy revision preserving the approved original with structured impact | SOS | VERIFIED_COMPLETE (local) | eop_revision tests + master B05/B08 |
| R42 | Background reconciliation of stale recovery activations | SOS | VERIFIED_COMPLETE (local) | stale-only guard test + bounded worker wiring |
| R43 | Read-only historical replay with no live side effects | SOS | VERIFIED_COMPLETE (local) | replay test + master L14/L15 |
| R44 | Corrective actions with owner, evidence and independent verification | SOS | VERIFIED_COMPLETE (local) | corrective_api test; evidence gate and creator-cannot-verify rule |
| R45 | Transparent forecast/impact scenarios with unknown-preserving exposure and exact-version review | SOS | VERIFIED_COMPLETE (local) | scenarios_api test + master A17/A17b |
| R47 | Official source crawler and scheduled freshness | SOS | VERIFIED_COMPLETE (local) | `sources_api::crawl` + bounded scheduler; local feed adapter test |
| R48 | Tamper-evident protected audit | Tier-1 | VERIFIED_COMPLETE (local) | Per-collection SHA-256 chain + privileged verify endpoint; PostgreSQL test |
| R49 | Durable failed-compensation obligation | SOS | VERIFIED_COMPLETE (local) | `sos-resource-reconciliations` + bounded reconciler; stale-holder fence |
| R46 | Separate read-only SOS queries from dataset provisioning and fail closed on incomplete safety scans | SOS | VERIFIED_COMPLETE (local) | all query helpers are read-only; explicit startup provisioning; replay/demob/dedupe fail closed; read-only test asserts zero metadata calls |
