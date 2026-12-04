# Release blockers (current)

1. **Real cross-tier integration** — VERIFIED FOR THE RESOURCE SLICE. The
   isolated harness `scripts/live-tier-protected-resource.mjs` runs the real
   SynapseOne Base, real SynapseDX capabilities service and real SynapseCitySOS
   service against an isolated PostgreSQL database, with only the Tier-1 IAM
   front door stubbed. It verifies protected create → reserve → release →
   identical replay → conflicting fingerprint → authoritative history and the
   SHA-256 audit chain. Production was not mutated. Remaining domains still need
   the same live migration.
2. **Atomic mutation + protected audit** — VERIFIED FOR THE PROTECTED PATH.
   Base commits a validated protected-audit row and a durable operation outcome
   in the same transaction, seals each row into a per-collection SHA-256 chain,
   exposes trusted HTTP/SDK methods, and returns the committed outcome for
   identical retries. Real PostgreSQL tests cover concurrent create/update,
   conflicting fingerprints, restart replay, audit rollback and chain
   verification. SOS generic routes, tickets, damage, readiness, alerts,
   communications, corrective actions, scenarios, sources, recovery and the
   resource lifecycle use the protected path.
3. **Dynamic resource registration** — PARTIAL. Tier-2 resources are a reviewed
   static allowlist; the bridge is generic in behavior, not self-service.
4. **Browser E2E** — PARTIAL. Public navigation, map and the persisted
   vi/en switch pass 9 Playwright browser tests. The DX workspace and mobile
   journeys still need an isolated browser target.
5. **Public SOS console bilingual coverage** — PARTIAL. The public shell,
   About page, navigation, footer, home journey and public-map CTA have a
   persisted vi/en switch, browser-tested switching and a shared dictionary.
   API documentation body and the dense map control surface still need the same
   treatment. All 864 workspace plugin display strings are translated and
   verified.
6. **Mobile bilingual coverage** — PARTIAL. The mobile app now has a persisted
   vi/en setting, bilingual tab labels and localized settings; remaining screen
   body copy is still Vietnamese-first and needs the same dictionary pass.
7. **Full Operation Cascading Horizons** — PARTIAL. 57/57 executed injects PASS,
   including J01-J06/J12/J15/J16 third-disaster, shared-resource conflict and
   unsafe-closure checks, F01/F02/F16/F17/F19 resource contention/compensation,
   source dedupe/out-of-order, demobilization, manager revision impact, restart
   idempotency and expanded read-only replay. Unexecuted groups remain in
   `master-scenario/coverage.json`.
8. **Append-only/tamper-evident storage** — IMPLEMENTED. Every protected audit
   row carries a per-collection SHA-256 `previous_hash`/`entry_hash`, and the
   privileged verify endpoint detects rewritten, reordered or deleted entries.
   A database superuser can still delete an entire chain; that trust assumption
   is documented.
9. **Legacy raw-record workflow bundles** — RESOLVED FOR STANDARD RECORD MUTATIONS.
   SynapseDX now routes ordinary record POST and PATCH through the protected
   contract by default, deriving a trusted envelope for legacy workflow
   consumers. Bundled dispatch/EOP/SITREP/mutual-aid workflows therefore gain
   atomic audit without manifest-specific rewrites. Explicit opt-out remains
   only for tests.

10. **Task-owned continuation supervisor** — IMPLEMENTED and fake-worker tested
    (7/7), but real unattended handover remains intentionally not started:
    worker termination and permission isolation were not demonstrated.
11. **Knowledge-base ingestion** — PARTIAL/INTEGRATED. Crawled observations are
    sent incrementally to the DX knowledge document index with source, URL and
    observation time. `events/{id}/evidence` retrieves observations plus DX
    citations, and approved/draft scenario evidence is injected into EOP
    generation. Live end-to-end RAG/forecast acceptance still needs a real DX
    knowledge target.
12. **Demobilization cross-event scan, compensation retries and historical
    analytics** — PARTIAL. Cross-event contention, stale-holder fencing and
    durable compensation obligations with bounded reconciliation are tested;
    historical analytics remains open.

13. **Historical state reconstruction** — IMPLEMENTED FOR THE PROTECTED WRITE
    PATH. `events/{id}/reconstruct?at=` reads the Tier-2 protected-audit
    snapshot per dataset and refuses to substitute current records when no
    historical event snapshot exists. Replay and analytics remain separate
    read-only views.

14. **Legacy SOS workflow domain enforcement** — FAIL-CLOSED, MIGRATION OPEN.
    SynapseDX now rejects raw POST/PATCH on `sos-*` datasets with
    `domain_action_required`; unrelated platform datasets keep ordinary
    backward-compatible writes. Bundled workflows that still issue raw SOS
    writes will fail until they are bound to signed SOS domain actions.
