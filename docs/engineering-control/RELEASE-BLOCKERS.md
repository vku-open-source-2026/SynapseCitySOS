# Release blockers (current)

1. **Real cross-tier integration** — BLOCKED. No isolated staging organization,
   Tier-2 target or machine credential. The master exercise uses a stateful
   contract double; production was not mutated.
2. **Atomic mutation + audit** — BLOCKED. Ticket mutations store a durable audit
   obligation and append to Tier-2; this is not yet a Tier-1 atomic transaction
   plus protected audit write.
3. **Dynamic resource registration** — PARTIAL. Tier-2 resources remain a reviewed
   static allowlist. The bridge and productAction binding are generic in behavior,
   not in self-service registration.
4. **Strategy activation background reconciler** — PARTIAL. Recovery activation is
   idempotent and replay-tested; it has no autonomous background reconciler yet.
5. **Browser E2E** — BLOCKED. Workspace localization and plugin contracts are
   tested at unit/type/schema level; no isolated browser target.
6. **Public SOS console bilingual coverage** — IN_PROGRESS. The public shell/map is
   Vietnamese-first with several English labels; About/Docs/Map and mobile screens
   do not yet have a complete en-US presentation layer. All 828 workspace plugin
   display strings are translated and verified.
7. **Mobile bilingual coverage** — NOT_STARTED. The mobile app has no shared i18n
   layer yet.
8. **Full Operation Cascading Horizons** — PARTIAL. 31/31 executed injects PASS,
   including transfer races, dependency cycles, restart idempotency and recovery
   activation. Unexecuted groups are listed in
   `master-scenario/coverage.json`.
9. **Append-only/tamper-evident storage** — NOT_IMPLEMENTED. Audit append is
   create-only, but a storage administrator can still rewrite Tier-1 data.
10. **Legacy raw-record workspace workflows** — PARTIAL. Existing dispatch/event/
    EOP/SITREP/AAR workflow bundles remain source-ready but write Tier-2 records
    directly. They must not be activated for ownership/transfer/closure semantics
    until migrated to SOS domain actions. The ticket/recovery boards use the signed
    product-action bridge.
11. **Task-owned continuation supervisor** — IMPLEMENTED and fake-worker tested
    (7/7), but real unattended handover is intentionally not started: overlapping
    worker termination and permission isolation were not demonstrated. The current
    session continues manually in the same authorized worktree.
12. **Demobilization / historical replay** — NOT_STARTED for the live slice. Damage,
    AAR and recovery project foundations exist.
