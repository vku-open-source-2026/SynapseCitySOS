# Release blockers (current)

1. **Real cross-tier integration** — BLOCKED. No isolated staging organization,
   Tier-2 target or machine credential. The master exercise uses a stateful
   contract double; production was not mutated.
2. **Atomic mutation + protected audit** — PARTIAL. Base now commits a validated
   protected-audit row to a dedicated journal in the same transaction, with real
   PostgreSQL rollback/unique-operation evidence. HTTP/SDK exposure, durable
   replay semantics and SOS resource use remain.
3. **Dynamic resource registration** — PARTIAL. Tier-2 resources are a reviewed
   static allowlist; the bridge is generic in behavior, not self-service.
4. **Browser E2E** — BLOCKED. Workspace localization and plugin contracts are
   tested at unit/type/schema level; no isolated browser target.
5. **Public SOS console bilingual coverage** — IN_PROGRESS. The public shell/map
   is Vietnamese-first; About/Docs/Map and the full English mode are incomplete.
   All 864 workspace plugin display strings are translated and verified.
6. **Mobile bilingual coverage** — NOT_STARTED. The mobile app has no shared i18n
   layer yet.
7. **Full Operation Cascading Horizons** — PARTIAL. 42/42 executed injects PASS,
   including source dedupe/out-of-order, demobilization, manager revision impact,
   restart idempotency and read-only replay. Unexecuted groups remain in
   `master-scenario/coverage.json`.
8. **Append-only/tamper-evident storage** — NOT_IMPLEMENTED. A storage
   administrator can still rewrite Tier-1 data.
9. **Legacy raw-record workflow bundles** — PARTIAL. Remaining dispatch/event/
   EOP/SITREP/AAR bundles still write Tier-2 records directly and must not be
   activated for ownership/transfer/closure semantics.
10. **Task-owned continuation supervisor** — IMPLEMENTED and fake-worker tested
    (7/7), but real unattended handover remains intentionally not started:
    worker termination and permission isolation were not demonstrated.
11. **Knowledge-base ingestion** — PARTIAL or NOT_STARTED for the live slice;
    impact scenarios and AAR corrective actions are now implemented and tested.
12. **Demobilization cross-event scan, compensation retries and historical
    analytics** — PARTIAL; the primary demobilization and replay paths are tested,
    but cross-event contention and analytics remain.
