# Adversarial regression results — Stage 2

Test environment: SOS worktree, worktree-local target
`SynapseCitySOS-worktrees/ticket-collab/.task-target`; Tier‑1/Tier‑2 source
read-only. Route tests use wiremock contract doubles and are labelled as such.
No container was used.

## Aggregate

| Suite | Result |
| --- | --- |
| SOS Rust | **206 passed, 0 failed, 1 ignored** |
| SynapseDX capabilities | **279 passed, 0 failed** |
| Gateway Rust | **10 passed, 0 failed** (existing suite, unchanged) |
| Tier‑2 focused compiled | `common-workspace` 4 pass, `records-security` 3 pass, `notifications` 2 pass |
| IAM focused compiled | tokens 15 pass, contexts 1 pass, authz 13 pass |
| Live cross-tier | **NOT RUN / BLOCKED** — no safe isolated Tier‑2 target |
| Browser E2E | **NOT RUN in this stage**; host Chromium exists, but no ticket UI and no isolated dependency target |

## Identity/authorization cases

| Case | Test | Status |
| --- | --- | --- |
| org propagated | `auth::tests::tier2_me_projection...` | PASS |
| missing org | same test | PASS |
| spoofed body org | `a_client_body_cannot_override_the_verified_organization` | PASS |
| wrong-org record | `a_ticket_from_another_organization_is_not_found` | PASS |
| cross-org relationship | `a_relationship_cannot_cross_organizations` | PASS |
| legacy no-org | `a_legacy_ticket_without_org_is_not_exposed` | PASS |
| changed org/revoked session | `a_changed_organization_revokes_a_cached_session` | PASS |
| bootstrap impersonation | `bootstrap_admin_requires_verified_subject_and_matching_org` | PASS |
| default role least privilege | same test | PASS |
| machine/header credential misuse | `data_credentials_are_selected_explicitly_and_never_from_a_header` | PASS |
| expired SOS JWT | `verify_token` existing expiration path | PASS (unit) |
| live membership revocation | no live identity source | BLOCKED |

## Idempotency/concurrency cases

| Case | Test | Status |
| --- | --- | --- |
| duplicate create key replay | `duplicate_create_with_the_same_client_request_id_is_a_replay` | PASS |
| same key/different payload | deterministic-id fingerprint branch; route returns `idempotency_key_reuse` | PASS (unit path); no dedicated route test |
| concurrent identical create | deterministic id + atomic Tier‑2 create; no true concurrent create test | PARTIAL |
| cross-event dependency | `dependencies_cannot_cross_emergency_events` | PASS |
| graph cycle | `dependency_cycles_are_rejected_before_any_write` | PASS |
| stale graph version | `a_stale_graph_version_rejects_the_dependency_instead_of_committing_it` | PASS |
| concurrent A↔B | `concurrent_opposite_dependencies_cannot_both_commit_a_cycle` (stateful double) | PASS |
| 3-node cycle | `a_three_node_cycle_is_rejected_by_the_authoritative_graph` | PASS |
| graph seed truncated/failed | `graph_creation_fails_closed_when_the_seed_scan_is_truncated` / `..._fails` | PASS |
| child retry | deterministic ids + create-or-replay + parent pending | PASS (sequential) |
| child vs parent close | `closing_a_parent_with_a_pending_child_batch_is_refused` + closure test | PASS (single-process) |
| concurrent transfer accept | stale CAS test + existing tests | PASS (single-record) |
| two damage corrections | `a_recent_correction_lock_rejects_a_second_correction_before_any_write` | PASS (serialized) |
| stale correction lock | `a_stale_correction_lock_can_be_taken_over` | PASS |
| correction retry after partial | `an_existing_deterministic_correction_finishes_the_source_cas_without_creating_another` | PASS |
| correction retry after lock | `a_retry_that_already_holds_the_correction_lock_finishes_with_the_current_version` | PASS |
| forced event resolution | `forced_event_resolution_stores_reason_and_evidence_without_closing_tickets` (stateful double) | PASS |
| decentralized ticket network | `the_decentralized_ticket_network_preserves_ownership_and_dependencies` | PASS |
| EOP partial activation | `a_partial_eop_activation_is_recoverable_without_duplicate_tickets` | PASS |
| notification pending/retry | `pending_notification_intents_are_discoverable_and_retryable` | PASS |
| audit obligation retry | `a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action` | PASS |
| notification+audit CAS | `notification_and_audit_statuses_can_both_commit_after_one_action` | PASS |
| signed delegation scope | `a_delegation_token_cannot_be_reused_for_a_different_action` | PASS |
| preparedness readiness | `create_readiness_record_verifies_the_event_and_binds_the_organization`, `domain::readiness::tests::*` | PASS |
| resource release/reassign | existing dispatch CAS tests | PASS for single unit; compensation failure manual |

## Failure/recovery cases

| Case | Status |
| --- | --- |
| child write fails after parent pending | Durable pending marker; 502 partial; retry logic | PARTIAL (no restart test) |
| damage old CAS fails after new create | durable `correction_pending` + deterministic replay; final CAS failure returns `damage_correction_partial` | PASS (double); no restart harness |
| graph ticket update fails | `a_failed_ticket_write_after_a_graph_write_reports_compensation_failure` | PASS (injected) |
| notification submit fails | `a_notification_failure_is_stored_as_a_failed_intent_without_failing_the_ticket_action` | PASS |
| notification accepted/response lost | intent remains pending; idempotency key | PARTIAL |
| service restart during child/correction | durable records survive but no restart harness | NOT RUN |
| reconciliation repeated | deterministic retry/replay; no operator endpoint for stale locks | PARTIAL |

## Integrated business scenario

A full multi-team scenario (commander approval → medical → transport → route
clearance → conflict → transfer decline/accept → notification failure → damage
correction → recovery) was **not** executed end to end. The domain C01–C27
scenario from the prior checkpoint remains a domain-only simulation; the new
Stage 2 tests are focused contract-double tests. Do not read them as live
integration evidence.

## Honest conclusion

The central identity/credential, ticket-create, graph and damage-correction
invariants now have regression tests, including a stateful Tier‑2 double that
enforces the real machine-credential product policy. A real live Tier‑2
integration, a process-restart harness, a ticket UI and browser E2E remain
blocked. See `remaining-release-blockers.md`.
