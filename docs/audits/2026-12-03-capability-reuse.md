# Capability reuse matrix — 2026-12-03

This matrix records what SOS actually uses. It is based on the checked-out
source and the Tier-2 API/SDK contracts, not on README marketing claims.

| Business need | Existing SOS implementation | Tier-2 contract actually used | Tier-1 dependency (indirect) | Evidence | Decision | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Record persistence for tickets and damage assessments | New `sos-operational-tickets`, `sos-damage-assessments` via `tier2.rs` | `POST/PATCH/GET /v1/capabilities/datasets/:id/records`, `records/query` | SynapseBase records, LDS publication | `tier2::write/update/get/list_all`; route tests with `wiremock` | Reuse; no local database | VERIFIED AVAILABLE |
| Optimistic concurrency | `If-Match`/`ifVersion` on all ticket/damage mutations | Tier-2 records `If-Match`/`ifVersion`; `409 version_conflict` | versioned records | `expected_version`, `tier2::update`; stale-transfer test | Reuse | VERIFIED AVAILABLE |
| Dataset creation/health | `ensure_dataset`, `dependency_health` | `POST /datasets`, `GET /datasets/:id` | SynapseBase/LDS | `tier2.rs`; health checks | Reuse | VERIFIED AVAILABLE |
| Auth exchange | `POST /v1/auth/exchange` | `auth/me` | Tier-1 IAM | `routes::auth_exchange` | Reuse | VERIFIED AVAILABLE (no org claim) |
| Four-eyes approval | EOP/dispatch approval endpoints | `/v1/capabilities/approvals` | Tier-1 workflow/approval storage | `create_approval`, `assert_approval_ready`; HITL tests | Reuse; now dispatch-gated | VERIFIED AVAILABLE |
| Event lifecycle | `sos-emergency-events`, `event_resolve` | records | SynapseBase | event create/resolve routes | Extend with unresolved-work guard | VERIFIED AVAILABLE |
| Strategy / EOP | `sos-eop-plans`, AI draft, approve/publish/submit | records, `ai/chat` | SynapseBase, workflow/AI | `domain::eop`, EOP tests | Reuse; approved EOP seeds tickets | VERIFIED AVAILABLE |
| Resource registry | `sos-resource-units` | records | SynapseBase | `resource_create/status`, dispatch reservation | Reuse; add routing eligibility | VERIFIED AVAILABLE |
| Resource reservation | Dispatch assignment CAS | records conditional write | SynapseBase | `dispatch_approve` compensation; dispatch tests | Reuse | VERIFIED AVAILABLE |
| Ticket collaboration | New domain/routes | records only | SynapseBase | 25 ticket tests | New SOS domain module | IMPLEMENTED |
| Damage assessment | New domain/routes | records only | SynapseBase | 7 damage tests | New SOS domain module | IMPLEMENTED |
| SITREP / AAR | Existing `domain::sitrep`, `domain::after_action` | records | SynapseBase | existing 128-test baseline plus AAR tests | Extend AAR with ticket metrics | VERIFIED AVAILABLE |
| Spatial hazard reads | SOS hazard routes | Tier-2 PostGIS spatial capability, bounded fallback | PostgreSQL/PostGIS | `hazards_*`, `domain::geo` | Reuse | AVAILABLE WITH LIMITATIONS |
| AI drafting | EOP generation | `ai/chat` with `SYNAPSEDX_AI_TIMEOUT_MS` | AI capability | `ai.rs`, EOP tests | Reuse; gateway timeout fixed | AVAILABLE WITH LIMITATIONS |
| Notification delivery | None for tickets | Tier-2 notifications advertised | Tier-1 notifications | `docs/API.md` | Not implemented; no fake delivery | MISSING |
| Ticket work UI | None | DX plugin catalog has no `tickets` resource | DX workspace | `scripts/lib/plugin-bundle.mjs` allow-list | Blocked by Tier-2 catalog contract | BLOCKED |
| Organization membership | SOS session has role only | `auth/me` returns user identity, no org id exposed to SOS | Tier-1 IAM/orgs | `auth::identity_from_me` | Rosters enforced per ticket; cross-org isolation not proven | BLOCKED |
| Append-only audit | Embedded `history` arrays | records versioning, hard delete exists | SynapseBase | `sos-operational-tickets` | Application history only, not tamper-proof | AVAILABLE WITH LIMITATIONS |
| Workflow execution | DX workflow artifacts for existing SOS operations | Tier-1 workflow engine via DX | Tier-1 workflow | `plugins/workflows/` | Not extended for tickets (would bypass SOS state machine) | DOCUMENTED BUT UNVERIFIED |

## Reuse decisions

1. **No new database, queue, broker or scheduler.** Tickets and damage
   assessments are records under existing `sos-*` datasets.
2. **No generic ticket service outside SOS.** Ticket semantics are disaster
   operations semantics (ownership, handoff, escalation), so they belong in the
   Tier-3 domain.
3. **No direct Tier-1 access.** The service still depends only on the
   `synapsedx` Rust client.
4. **No Tier-2 modification.** Missing ticket/UI/org capabilities are recorded
   rather than patched upstream.
5. **No new UI surface in the SOS console.** Tier 3 remains public-only; the
   ticket API is ready for a DX work surface when the catalog exposes it.

## Contract evidence

- `apps/sos-service/Cargo.toml` depends on `synapsedx = "0.7.0"`; no
  `@synapseone/sdk` or direct HTTP to SynapseOne.
- `src/tier2.rs` is the only persistence adapter and enforces the `sos-`
  dataset prefix at startup.
- `docs/API.md` in SynapseDX documents records CRUD, If-Match, dataset
  publication and the approvals/AI/events/jobs capabilities used here.
- The Rust SDK source at
  `/root/.cargo/registry/src/index.crates.io-*/synapsedx-0.7.0/src/records.rs`
  confirms the request shapes and conditional-update path.
