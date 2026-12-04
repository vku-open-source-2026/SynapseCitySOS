# Upstream blocker decision matrix

> **Stage 2 update (2026-12-03):** B01, B02 (single-org mode), B04, B06
> (idempotent recovery), B07 (public-console harness remains environment
> blocked) and B08 have SOS-side corrections. B03 and B05 remain genuine
> upstream contract gaps; see `docs/audits/core-hardening-report.md` and
> `remaining-release-blockers.md`. The original decision table below is kept
> intentionally as the historical audit conclusion.


Classification vocabulary is exactly the one requested:
`FIXABLE_IN_SOS_ONLY`, `FIXABLE_BY_EXISTING_SDK`, `SDK_EXPOSURE_REQUIRED`,
`TIER2_GENERIC_EXTENSION_REQUIRED`, `TIER1_PLATFORM_FIX_REQUIRED`,
`CONFIGURATION_ONLY`, `ENVIRONMENT_BLOCKED`, `INSUFFICIENT_EVIDENCE`.

No lower-tier modification is assigned unless the source or test evidence
shows it is necessary.

## B01 — Organization identity is discarded by SOS

| Field | Value |
| --- | --- |
| Root cause | `auth::identity_from_me` reads id/email/display/scopes but not `user.org_id`; `Claims`/`VerifiedIdentity` have no organization. |
| Tier‑1 capability | IAM access JWT `org` claim and `/v1/auth/me` `user.org_id`; context switch reissues for the target user row. |
| Tier‑2 capability | `/v1/capabilities/auth/me` proxies the IAM user object, including `org_id`. |
| SDK exposure | `synapsedx::auth().me()` returns the full `Value`; no SDK change. |
| Current SOS usage | Calls `auth/me` but drops org. |
| Source evidence | `apps/iam-service/src/tokens.ts`; `apps/iam-service/src/index.ts:2545-2558`; `apps/iam-service/src/db.ts:215-220`; `apps/capabilities-service/src/routes/auth.ts:326-338`; SOS `auth.rs:406-565`, `routes.rs:640-679`. |
| Test evidence | IAM `dist/tokens.test.js` 15 pass; `dist/contexts.test.js` 1 pass; SOS exchange test exists. |
| Missing contract | None for reading org. |
| Smallest fix | Add `organization_id` to `VerifiedIdentity`, `Claims` and the SOS user/session; require it for internal routes; persist it on ticket/damage records and compare on read/write. |
| Repository | SynapseCitySOS only. |
| Compatibility | Additive JWT field; old sessions without it must re-exchange. |
| Security impact | Positive: explicit tenant binding and audit attribution. |
| Migration | None; re-login/re-exchange after deploy. |
| Regression risk | Low–medium: all internal routes need a valid org claim; test fixtures updated. |
| Classification | **FIXABLE_IN_SOS_ONLY** |

## B02 — SOS uses a user bearer for Tier‑2 product datasets

| Field | Value |
| --- | --- |
| Root cause | `tier2::request_options` prefers `session.tier2_token`; the SDK sends both bearer and API key, and Tier‑2 `readCredential` chooses the bearer. Tier‑2 rejects private `sos-*` reads/writes from ordinary user tokens unless the caller is an org admin or machine credential. |
| Tier‑1 capability | User/org/machine identity; account-level API keys; service accounts. |
| Tier‑2 capability | Product dataset policy in `canWriteDataset`, `accessibleDataset`, `canAccessDataset`. |
| SDK exposure | No change; SOS can choose which credential to pass. |
| Current SOS usage | User token wins for record operations. Wiremock tests do not enforce Tier‑2 policy. |
| Source evidence | `apps/capabilities-service/src/routes/shared.ts:110-121,193-214`; `auth.ts:505-532,576-614`; SOS `tier2.rs:139-176`; SDK `client.rs` headers. |
| Test evidence | `common-workspace.test.js` 4 pass (member product read 404, write 403); `records-security.test.js` 3 pass; `auth.test.ts` member product write 403. |
| Missing contract | Either (a) a service credential path for SOS product writes, or (b) a generic user-scoped product-write grant in Tier‑2. |
| Smallest fix (single-org) | Use the configured account-level machine credential for Tier‑2 **data** calls; use the user bearer only for `/auth/me`; enforce SOS role/org/record ownership in SOS. |
| Smallest fix (multi-org) | Same, with a per-org service credential and org binding, or a Tier‑2 generic `product write grant` (see P1). |
| Repository | SynapseCitySOS for (a); SynapseDX for (b). |
| Compatibility | (a) changes Tier‑2 audit actor to the SOS service; SOS business history must carry the user. (b) preserves user attribution. |
| Security impact | (a) requires strict SOS authorization because the service credential is broad; (b) is narrower per user but needs careful policy. |
| Migration | (a) no data migration; ensure the machine key has product write scope and the correct org. |
| Regression risk | High until all SOS tests use a fake Tier‑2 that enforces product policy. |
| Classification | **FIXABLE_IN_SOS_ONLY** for single-org service-credential mode; **TIER2_GENERIC_EXTENSION_REQUIRED** for user-scoped multi-org writes |

## B03 — No complete append-only business audit

| Field | Value |
| --- | --- |
| Root cause | SOS history is embedded in a mutable record; Tier‑2 audit rows are best-effort and omit before/after/reason/approval; Base change feed has full post-state but no actor/reason and is not exposed to SOS. |
| Tier‑1 capability | IAM audit; Base transactional outbox/change feed; workflow executions. |
| Tier‑2 capability | `/capabilities/audit` read; `recordAudit` internal write; no public append endpoint. |
| SDK exposure | `audit().list` exists; no `audit().append`. |
| Current SOS usage | None; embedded history only. |
| Source evidence | `routes/audit.ts:35-67`; `platform.ts:183-193,602-628`; `records.ts` audit details only `{published}`; Base `schema.ts:101-128`, `store.rs:2188-2235,2794-2859`; `base-service/audit.rs:1-9`. |
| Test evidence | Tier‑2 audit capabilities test exists; no SOS audit integration test. |
| Missing contract | Generic append-only business audit event with actor, entity/dataset/record, action, reason, approvalRef, correlationId, before/after or diff, evidence, timestamp; ideally atomic with the business write or with an idempotent intent/commit protocol. |
| Smallest fix | Tier‑2 generic `POST /v1/capabilities/audit/events` (append-only, principal-derived actor), plus a Tier‑1 atomic mutation+audit envelope for true atomicity; or expose Base changes and enrich Tier‑2 audit details as an interim. |
| Repository | SynapseDX for append/query; SynapseOne for true atomicity. |
| Compatibility | Additive endpoint; existing audit reads unaffected. |
| Security impact | Positive if tenant-scoped and not writable/deletable by ordinary actors; negative if audit read remains ungated. |
| Migration | New collection/schema; retention policy; no data migration. |
| Regression risk | Medium; audit writes add latency and failure handling. |
| Classification | **TIER2_GENERIC_EXTENSION_REQUIRED**; **TIER1_PLATFORM_FIX_REQUIRED** for transactional record+audit atomicity |

## B04 — Notification delivery is not integrated

| Field | Value |
| --- | --- |
| Root cause | SOS has no `client.notifications()` call and no ticket notification state/outbox. |
| Tier‑1 capability | Durable notification outbox, retries, attempts, templates, preferences, idempotency, status. |
| Tier‑2 capability | `/capabilities/notifications` send/list/get/cancel/templates/preferences. |
| SDK exposure | `notifications.send/get/list/cancel/templates/preferences` in 0.7.0. |
| Current SOS usage | None. |
| Source evidence | `docs/notifications.md:10-90`; `apps/notifications-service/src/index.ts:232-305`; `routes/notifications.ts:380-520`; SDK `notifications.rs`. |
| Test evidence | `dist/src/notifications.test.js` 2 pass. |
| Missing contract | None for delivery. Team/role targeting is not native; SOS can resolve recipients via people/org units. Non-admin sends require domain allowlist or admin. |
| Smallest fix | SOS sends assignment/transfer/escalation notifications through the SDK with an idempotency key derived from the ticket transition; store returned notification ids and delivery status; keep acknowledgment as a separate SOS transition. Configure `SYNAPSEDX_NOTIFICATION_RECIPIENT_DOMAINS` for agency domains. |
| Repository | SynapseCitySOS only. |
| Compatibility | Additive; no data migration beyond ticket notification fields. |
| Security impact | Must not send to arbitrary recipients; use allowlist and authorization checks. |
| Migration | None. |
| Regression risk | Medium: notification failures must not fail the ticket transition; use pending state/reconciliation. |
| Classification | **FIXABLE_IN_SOS_ONLY** (plus **CONFIGURATION_ONLY** for recipient domains) |

## B05 — No ticket work surface in DX

| Field | Value |
| --- | --- |
| Root cause | `PRODUCT_RESOURCES` is a static allowlist; no `tickets` key and no resource-registration API. A catalog entry alone would read raw records but not invoke SOS invariants. |
| Tier‑1 capability | Workflow engine, executions, credentials, public HTTPS allowlists, audit. |
| Tier‑2 capability | Workspace plugins, catalog, widget data, workflow artifacts, membership. |
| SDK exposure | No SDK issue; the limitation is a Tier‑2 catalog/action contract. |
| Current SOS usage | No plugin; Tier‑3 console is public-only. |
| Source evidence | `workspace-plugins.ts:128-134,140-212,651-656`; catalog route `routes/workspace-plugins.ts:1787-1794`; form payload `3840-3850`; workflow credential refs `workflow-artifacts.ts:44-45,617-625,777-831`. |
| Test evidence | Plugin validator 30 pass; no ticket resource test; no SOS action bridge test. |
| Missing contract | Generic resource registration with a read dataset and declared actions, plus an authorized Tier‑3 action bridge that preserves SOS ownership/state/CAS/history. |
| Smallest fix | Add a generic `ProductResource` descriptor for an app-owned resource with `datasetId` + `actionWorkflowRef`/Tier‑3 endpoint; or add a generic workspace action bridge that can authenticate to SOS with a verified user context. Do not make forms write SOS datasets directly. |
| Repository | SynapseDX (catalog/action bridge); SynapseCitySOS (workflow artifacts/API acceptance). |
| Compatibility | Additive catalog schema; existing resources unchanged. |
| Security impact | High: must not expose arbitrary URLs or direct dataset writes; must enforce SOS session/role/owner. |
| Migration | New catalog fields/version; plugin bundle schema version. |
| Regression risk | High; cross-product auth and action semantics need contract tests. |
| Classification | **TIER2_GENERIC_EXTENSION_REQUIRED** (UI table + action bridge) |

## B06 — Cross-record consistency is not transactional

| Field | Value |
| --- | --- |
| Root cause | Tier‑1/Tier‑2 expose single-record CAS and per-item bulk, not multi-record transactions. SOS performs sequential writes for children/correction/activation. |
| Tier‑1 capability | Base per-document transaction, outbox, idempotency; batch per-op. |
| Tier‑2 capability | Records CAS, bulk per-item, Faststore idempotency; no multi-record transaction. |
| SDK exposure | No transaction method. |
| Current SOS usage | Sequential writes with partial-failure responses. |
| Source evidence | Base `store.rs` batch/changes; Tier‑2 `records.ts` bulk; SOS `tickets_api.rs` child loop, `damage_api.rs` correction; see `ticket-consistency-review.md`. |
| Test evidence | Single-record CAS tests pass; no concurrent child/correction test. |
| Missing contract | For true atomicity: a Tier‑1 multi-document transaction or Tier‑2 idempotent saga with durable intent/outbox and reconciliation. |
| Smallest fix | SOS-only: deterministic IDs + idempotency keys + pending/committed batch record + reconciliation endpoint. Upstream only if atomicity is a hard requirement. |
| Repository | SynapseCitySOS for idempotent saga; Tier‑1/Tier‑2 for true transactions. |
| Compatibility | SOS additive; upstream transaction endpoint is a new generic contract. |
| Security impact | Reconciliation must be authorized and audited. |
| Migration | SOS batch/intent records; upstream additive. |
| Regression risk | Medium–high; failure paths need tests. |
| Classification | **FIXABLE_IN_SOS_ONLY** for idempotent reconciliation; **TIER1_PLATFORM_FIX_REQUIRED** for atomic multi-record commits |

## B07 — Browser E2E classification

| Field | Value |
| --- | --- |
| Root cause | No isolated dev-server/dependency target for the worktree; no ticket UI exists to test. |
| Tier‑1/Tier‑2 | n/a. |
| Current environment | Host Chromium `1255` at `/root/.cache/ms-playwright/chromium-1255/...`; Playwright in `SynapseCitySOS/node_modules`; `chrome --headless --dump-dom about:blank` exit 0. |
| Current SOS tests | `apps/console/e2e` covers public map/navigation only; README requires a dev server. |
| Missing contract | An isolated app target with dependency resolution that does not write into the production checkout. |
| Smallest fix | Create an authorized task-local copy/worktree console target with a read-only dependency link or install-free module resolution, run only public specs; do not test ticket UI until B05 is resolved. |
| Repository | SynapseCitySOS/process. |
| Classification | **ENVIRONMENT_BLOCKED** for this audit; **FIXABLE_IN_SOS_ONLY** (test harness) for public console E2E |

## B08 — Cargo target cache was outside the SOS worktree

| Field | Value |
| --- | --- |
| Root cause | Builds used `CARGO_TARGET_DIR=/root/.../SynapseCitySOS/apps/{sos-service,gateway}/target`, in the production checkout, not the development worktree. |
| Impact | No source/runtime change; `.gitignore` excludes `**/target/`. But it violates the stated write-boundary intent and leaves ~1.95 GB of caches outside the worktree. |
| Evidence | `du -sh` 1.2G sos target, 750M gateway target; worktree has no `target/`; production git status clean. |
| Smallest fix | Use a task-local target directory inside the authorized worktree or an explicitly approved cache; remove only task-owned cache if the operator requests. |
| Classification | **CONFIGURATION_ONLY** / process violation, not a platform blocker |

## B09 — Runtime/source drift observed during the audit

| Field | Value |
| --- | --- |
| Observation | `synapsedx-capabilities-1` was recreated at `2026-12-03T19:45:19Z` during the audit; SOS/gateway/console start times were unchanged. SynapseOne had **39 uncommitted entries** during the audit (IAM schema/index/db, gateway, notifications, warehouse, docs). This session ran no Docker mutation and did not edit Tier‑1/Tier‑2. |
| Impact | The runtime Tier‑2 may not correspond exactly to source `74d5130`; Tier‑1 citations may include uncommitted working-tree changes, not only `3ebde6e`. All conclusions are source-based. |
| Evidence | `docker inspect` start time; DX clean at `74d5130`; SynapseOne `git status` 39 entries; SOS health 200. |
| Classification | **INSUFFICIENT_EVIDENCE** about the external actor; treated as external operational change, not a blocker to SOS code audit |
