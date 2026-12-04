# Release blockers (current)

1. **Real cross-tier integration** — VERIFIED FOR THE RESOURCE SLICE. The
   isolated harness `scripts/live-tier-protected-resource.mjs` runs the real
   SynapseOne Base, real SynapseDX capabilities service and real SynapseCitySOS
   service against an isolated PostgreSQL database, with only the Tier-1 IAM
   front door stubbed. It verifies reserve → protected audit → HTTP replay →
   conflicting fingerprint → release and reads the authoritative history from
   Base. Production was not mutated. Remaining domains still need the same live
   migration.
2. **Atomic mutation + protected audit** — IMPLEMENTED FOR THE RESOURCE SLICE.
   Base commits a validated protected-audit row and a durable operation outcome
   in the same transaction, exposes trusted HTTP/SDK methods, and returns the
   committed outcome for identical retries. Real PostgreSQL tests cover
   concurrent create/update, conflicting fingerprints, restart replay and audit
   rollback. SOS reserve/allocate/assign/release/compensate/demobilize use the
   protected path. Remaining domains still need migration.
3. **Dynamic resource registration** — PARTIAL. Tier-2 resources are a reviewed
   static allowlist; the bridge is generic in behavior, not self-service.
4. **Browser E2E** — BLOCKED. Workspace localization and plugin contracts are
   tested at unit/type/schema level; no isolated browser target.
5. **Public SOS console bilingual coverage** — PARTIAL. The public shell
   (navigation, footer, home hero/capabilities/public-map/CTA) now has a
   persisted vi/en switch and a tested dictionary; About/Docs/Map body copy and
   the remaining public pages still need the same treatment. All 864 workspace
   plugin display strings are translated and verified.
6. **Mobile bilingual coverage** — PARTIAL. The mobile app now has a persisted
   vi/en setting, bilingual tab labels and localized settings; remaining screen
   body copy is still Vietnamese-first and needs the same dictionary pass.
7. **Full Operation Cascading Horizons** — PARTIAL. 49/49 executed injects PASS,
   including F01/F02/F16/F17/F19 resource reservation, contention, release and
   idempotent compensation, plus source dedupe/out-of-order, demobilization,
   manager revision impact, restart idempotency and read-only replay. Unexecuted
   groups remain in `master-scenario/coverage.json`.
8. **Append-only/tamper-evident storage** — NOT_IMPLEMENTED. A storage
   administrator can still rewrite Tier-1 data.
9. **Legacy raw-record workflow bundles** — PARTIAL. The resource lifecycle
   workflow now uses the protected route with a stable operation id and trusted
   actor header. Remaining dispatch/event/EOP/SITREP/AAR bundles still write
   Tier-2 records directly and must not be activated for ownership/transfer/
   closure semantics.
10. **Task-owned continuation supervisor** — IMPLEMENTED and fake-worker tested
    (7/7), but real unattended handover remains intentionally not started:
    worker termination and permission isolation were not demonstrated.
11. **Knowledge-base ingestion** — PARTIAL or NOT_STARTED for the live slice;
    impact scenarios and AAR corrective actions are now implemented and tested.
12. **Demobilization cross-event scan, compensation retries and historical
    analytics** — PARTIAL; primary demobilization, cross-event contention and
    idempotent compensation are tested, but durable retry of a failed
    compensation and analytics remain (see `HARDENING-BACKLOG.md`).
