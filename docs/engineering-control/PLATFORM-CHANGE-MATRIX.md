# Platform change matrix

| Repo | Change | Necessity | Compatibility | Regression |
| --- | --- | --- | --- | --- |
| SynapseDX dev worktree | Signed product-action bridge (`routes/product-actions.ts`, `sos-actions.ts`, `product-action-catalog.ts`) | Domain actions cannot be raw Tier-2 record PATCHes | Additive endpoint; existing routes unchanged | 279 tests pass |
| SynapseDX dev worktree | `productAction` form binding and direct bridge execution | Workspace forms need SOS domain validation without workflow raw writes | New optional widget field; existing bundles unchanged | 28 workspace-plugin tests pass |
| SynapseDX dev worktree | `tickets`/`damage` read resources | Ticket workspace reads existing SOS datasets | Additive catalog entries | Catalog tests pass |
| SynapseDX dev worktree | `POST /v1/capabilities/audit/events` | Durable business audit intake for product services | Additive create-only endpoint; no update/delete | 5 audit-append tests pass |
| SynapseDX dev worktree | Config `sosActions` | Enable bridge only when both URL and secret exist | Optional; absent = 503, no startup break | config tests pass |
| SynapseOne | None | No Tier-1 change required for this slice | n/a | pre-existing operator changes untouched |
| SynapseCity | None (read-only) | n/a | n/a | not modified |
| SynapseDX console | Workspace presentation localizer (`lib/workspaceI18n.ts`, `locales/sos-workspace-vi.ts`) | SOS plugin content is English-only; translating source would lose authoritative text and require bundle/checksum churn | Additive presentation layer; machine ids, resources, targets and action ids untouched; unknown strings fall back to English | typecheck + unit tests; existing i18n untouched |
| SynapseDX console | Field/status/date localization helpers | Table headers and status chips were raw machine text | Additive helpers; only active when selected language is Vietnamese | RecordTable fallback preserved |
| SOS service | New datasets/APIs: needs, recovery activations, communication groups/messages, periods, alerts, incident clusters | Phase 2/3 workflows had no durable aggregates | Additive `sos-*` datasets and routes; existing routes unchanged | 222 SOS tests pass |
| SynapseOne Base | Dedicated `synapseone_base_protected_audit` journal committed in the same transaction; validated envelope; before/after state from storage; unique operation id | Protected audit must not leak into document change-feed/Stream topics and must be reconstructable | Additive table/field; ordinary outbox unchanged; callers without audit unaffected | 2 Rust tests + real PostgreSQL commit/rollback test; branch CI only |
