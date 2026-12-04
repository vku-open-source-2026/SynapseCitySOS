# Core hardening report — Stage 2

## Executive result

The SOS checkpoint has been corrected at the core identity, tenant, credential,
idempotency, dependency-graph, child-creation and notification boundaries.
Build output is now workspace-local. The previous 164-test checkpoint is now
**206 passing tests, 1 ignored**, but real Tier‑2 integration and the ticket UI
remain blocked, and append-only audit/multi-org writes remain upstream.

Do not treat this as production readiness.

## Source and environment

| Item | Value |
| --- | --- |
| SOS production checkout | `08a5e52513acd3d567bf4540c34265028afe1364`, clean |
| SOS development worktree | `SynapseCitySOS-worktrees/ticket-collab`, branch `audit/ticket-collab-20261203` |
| SOS worktree state | previous uncommitted feature changes + Stage 2 corrections + reports |
| SynapseDX | `74d51302c9986ad40ba555bb6ed02bc2dc60d153`, clean |
| SynapseOne | `3ebde6e440b0e283b52d470627055f1b959416d2`, **39 pre-existing/external uncommitted entries**, untouched |
| Runtime caveat | `synapsedx-capabilities-1` was externally recreated during the previous audit; source may not match the running image |
| Task build target | `SynapseCitySOS-worktrees/ticket-collab/.task-target` (workspace-local) |
| Task containers | **0** |
| Production | no deploy, no Compose, no DB, no notification; SOS/DX health 200 |

## Implemented corrections

1. **Identity**: `org_id`, `email_verified`, `auth_version` preserved from
   `/auth/me`; missing org rejected; claims/session carry org.
2. **Credential separation**: user bearer only for identity; machine credential
   only for product data; user bearer only for approvals; no browser API key.
3. **Tenant enforcement**: ticket/damage records carry org; list/get/summary/
   actions/relationships/dependencies/children/corrections filter and compare.
4. **Revocation**: bounded `/auth/me` revalidation with org/version/role checks.
5. **Least privilege**: verified subject+org bootstrap; default role volunteer;
   legacy email admin ignored.
6. **Ticket idempotency**: deterministic id + canonical fingerprint + replay
   vs conflict; atomic create race handled via `record_exists` re-read.
7. **Dependency graph**: per-event bounded graph record, CAS serialization,
   cycle check on merged graph, stale-version conflict, graph seeding from
   existing ticket edges, compensation attempt.
8. **Child creation**: deterministic child ids, create-or-replay, parent
   `child_creation_pending` CAS, close guard, bounded retry behavior.
9. **Damage correction**: deterministic correction id, reuse existing
   correction, source `correction_pending` lock with stale takeover, final CAS
   clears the lock, partial state explicit.
10. **Notifications**: opt-in intent in ticket CAS, Tier‑2
    `notifications.send` with idempotency key, submitted/failed status stored
    through a single CAS, delivery kept separate from acceptance.
11. **Forced event resolution**: still dispatch-gated + reason + stored
    unresolved snapshot; does not release resources or close tickets.
12. **Signed workspace actions**: SynapseDX mints a short-lived actor/org/
    resource/action token; SOS verifies it and reuses its own domain routes.
    Caller-supplied roles, raw dataset writes and machine credentials are not
    accepted by the SOS endpoint.
13. **Ticket workspace**: `sos-ticket-board` provides read tables plus
    productAction forms for the validated ticket and damage operations; it
    never writes raw product records.
14. **Business audit obligation**: ticket actions can persist a pending audit
    obligation in the same CAS, append it to the DX create-only audit intake,
    and retry a failed append. This is durable but not a Tier-1 atomic
    mutation+audit transaction.
15. **Audit honesty**: no claim of append-only/tamper-proof history; bounds and
    upstream limitations documented.

## Verification

| Suite | Result |
| --- | --- |
| SOS Rust | 206 passed, 0 failed, 1 ignored |
| SynapseDX capabilities | 279 passed, 0 failed |
| Gateway Rust | 10 passed (existing) |
| Tier‑2 focused compiled | 4 + 3 + 2 passed |
| IAM focused compiled | 15 + 1 + 13 passed |
| Live Tier‑2 | BLOCKED / not run |
| Browser ticket E2E | BLOCKED (no ticket UI/isolated target) |
| Docker | 0 task containers |

Key new tests:

- identity/org: `bootstrap_admin_requires_verified_subject_and_matching_org`,
  `tier2_me_projection...`, `a_changed_organization_revokes_a_cached_session`;
- tenant: `a_client_body_cannot_override_the_verified_organization`,
  `a_ticket_from_another_organization_is_not_found`,
  `a_legacy_ticket_without_org_is_not_exposed`,
  `a_relationship_cannot_cross_organizations`;
- idempotency: `duplicate_create_with_the_same_client_request_id_is_a_replay`;
- graph: `dependency_cycles_are_rejected_before_any_write`,
  `dependencies_cannot_cross_emergency_events`,
  `a_stale_graph_version_rejects_the_dependency_instead_of_committing_it`,
  `concurrent_opposite_dependencies_cannot_both_commit_a_cycle`,
  `a_three_node_cycle_is_rejected_by_the_authoritative_graph`,
  `graph_creation_fails_closed_when_the_seed_scan_is_truncated`,
  `graph_creation_fails_closed_when_the_seed_scan_fails`,
  `a_failed_ticket_write_after_a_graph_write_reports_compensation_failure`;
- child/closure: `a_parent_can_delegate_and_split_work_without_losing_ownership`,
  `closing_a_parent_with_open_mandatory_children_is_rejected`,
  `closing_a_parent_with_a_pending_child_batch_is_refused`;
- damage correction: `a_recent_correction_lock_rejects_a_second_correction_before_any_write`,
  `a_stale_correction_lock_can_be_taken_over`,
  `an_existing_deterministic_correction_finishes_the_source_cas_without_creating_another`,
  `a_retry_that_already_holds_the_correction_lock_finishes_with_the_current_version`;
- notification: `ticket_assignment_can_queue_a_notification_without_treating_it_as_acceptance`,
  `a_notification_failure_is_stored_as_a_failed_intent_without_failing_the_ticket_action`;
- stateful Tier-2 double: `the_stateful_tier2_double_proves_the_machine_credential_data_path`,
  `concurrent_opposite_dependencies_cannot_both_commit_a_cycle`,
  `a_three_node_cycle_is_rejected_by_the_authoritative_graph`,
  `forced_event_resolution_stores_reason_and_evidence_without_closing_tickets`,
  `the_decentralized_ticket_network_preserves_ownership_and_dependencies`,
  `a_partial_eop_activation_is_recoverable_without_duplicate_tickets`,
  `pending_notification_intents_are_discoverable_and_retryable`,
  `a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action`;
- delegated bridge: `a_signed_dx_delegation_can_execute_a_ticket_domain_action`,
  `a_delegation_token_cannot_be_reused_for_a_different_action`,
  `an_expired_delegation_token_is_rejected`,
  `a_delegated_read_only_role_cannot_mutate`;
- DX bridge: `product-actions.test.ts` (6 tests), `audit-append.test.ts` (5 tests),
  workspace plugin suite (28 tests).

## Changed files (Stage 2 relative to the prior checkpoint)

- `apps/sos-service/src/auth.rs`
- `apps/sos-service/src/config.rs`
- `apps/sos-service/src/state.rs`
- `apps/sos-service/src/tier2.rs`
- `apps/sos-service/src/routes.rs`
- `apps/sos-service/src/tickets_api.rs`
- `apps/sos-service/src/damage_api.rs`
- `apps/sos-service/src/domain/tickets.rs`
- `apps/sos-service/src/domain/damage.rs`
- `apps/sos-service/src/domain/readiness.rs`
- `apps/sos-service/src/readiness_api.rs`
- `.env.example`, `docker-compose.yml`, `.gitignore`
- `plugins/sos-ticket-board.plugin.json`, `plugins/README.md`
- `scripts/lib/plugin-bundle.mjs`
- new audit/hardening reports under `docs/audits/` and `docs/engineering-control/`

SynapseDX (development working tree, `main` at `74d5130` + changes):

- `apps/capabilities-service/src/config.ts`
- `apps/capabilities-service/src/errors.ts`
- `apps/capabilities-service/src/workspace-plugins.ts`
- `apps/capabilities-service/src/routes/workspace-plugins.ts`
- `apps/capabilities-service/src/routes/audit.ts`
- `apps/capabilities-service/src/routes/product-actions.ts`
- `apps/capabilities-service/src/sos-actions.ts`
- `apps/capabilities-service/src/product-action-catalog.ts`
- `apps/capabilities-service/src/server.ts`
- `apps/capabilities-service/src/product-actions.test.ts`
- `apps/capabilities-service/src/audit-append.test.ts`
- `.env.example`

## Resource evidence

- Build used `.task-target` inside the authorized worktree; the previous shared
  production target caches were not modified this pass.
- Host: 15 GiB RAM, ~5.7 GiB available at start, 6 vCPU, 39 GiB free.
- Builds used `CARGO_BUILD_JOBS=1`; tests single-threaded.
- No tmpfs/RAM-backed data; no stress test.

## Remaining release blockers

Live Tier‑2 integration, dynamic resource registration, atomic
mutation+audit, strategy-activation aggregate, preparedness/readiness,
alert/incident fusion, recovery projects, operational periods/groups, stale
correction-lock operator view, resource compensation repair, browser E2E and the
full multi-event exercise. See `remaining-release-blockers.md`.
