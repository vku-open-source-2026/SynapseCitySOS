# Verification matrix — Stage 3

This file separates evidence by strength. A passing test at one level is not
evidence at a stronger level.

## Environment

| Item | Value |
| --- | --- |
| Worktree | `SynapseCitySOS-worktrees/ticket-collab` |
| Build target | `.task-target` inside the worktree (git-ignored) |
| Tier‑1 source | read-only; no edits; pre-existing operator changes untouched |
| Tier‑2 source | modified in `SynapseDX` worktree for the signed bridge and audit intake |
| Production | no deploy, no Compose change, no database/notification writes |
| Task containers | 0 |
| Test execution | single-threaded, `CARGO_BUILD_JOBS=1` |

## 1. Unit evidence

Pure domain/config/auth logic. No HTTP server.

| Area | Representative tests | Result |
| --- | --- | --- |
| Ticket state machine / dependency cycle | `domain::tickets::tests::*` | PASS |
| Damage correction domain | `domain::damage::tests::correction_creates_a_new_version_and_marks_the_old_one_superseded` | PASS |
| Claims/role/permission | `auth::tests::*` | PASS |
| Config production guards | `config::tests::*` | PASS |
| Error mapping | `error::tests::*` | PASS |

## 2. Wiremock route/contract-double evidence

The SOS router is exercised against static wiremock responses. These prove the
route's request/response and error mapping, not real Tier‑2 state.

| Area | Representative tests | Result |
| --- | --- | --- |
| Ticket create/replay | `create_ticket_verifies_the_event_and_persists_a_received_record`, `duplicate_create_with_the_same_client_request_id_is_a_replay` | PASS |
| Tenant isolation | `a_client_body_cannot_override_the_verified_organization`, `a_ticket_from_another_organization_is_not_found`, `a_legacy_ticket_without_org_is_not_exposed`, `a_relationship_cannot_cross_organizations` | PASS |
| Graph cycle/CAS | `dependency_cycles_are_rejected_before_any_write`, `a_stale_graph_version_rejects_the_dependency_instead_of_committing_it`, `dependencies_cannot_cross_emergency_events` | PASS |
| Graph fail-closed seed | `graph_creation_fails_closed_when_the_seed_scan_is_truncated`, `graph_creation_fails_closed_when_the_seed_scan_fails` | PASS |
| Graph compensation | `a_failed_ticket_write_after_a_graph_write_reports_compensation_failure` | PASS |
| Child close guard | `closing_a_parent_with_open_mandatory_children_is_rejected`, `closing_a_parent_with_a_pending_child_batch_is_refused` | PASS |
| Damage correction lock/replay | `a_recent_correction_lock_rejects_a_second_correction_before_any_write`, `a_stale_correction_lock_can_be_taken_over`, `an_existing_deterministic_correction_finishes_the_source_cas_without_creating_another`, `a_retry_that_already_holds_the_correction_lock_finishes_with_the_current_version` | PASS |
| Notification success/failure intent | `ticket_assignment_can_queue_a_notification_without_treating_it_as_acceptance`, `a_notification_failure_is_stored_as_a_failed_intent_without_failing_the_ticket_action` | PASS |
| Notification pending/retry | `pending_notification_intents_are_discoverable_and_retryable` | PASS |
| Audit append/retry | `a_ticket_action_stores_a_submitted_business_audit_obligation`, `a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action`, `notification_and_audit_statuses_can_both_commit_after_one_action` | PASS |
| EOP partial activation | `a_partial_eop_activation_is_recoverable_without_duplicate_tickets` | PASS |
| Decentralized network | `the_decentralized_ticket_network_preserves_ownership_and_dependencies` | PASS |
| Preparedness readiness | `create_readiness_record_verifies_the_event_and_binds_the_organization`, `domain::readiness::tests::*` | PASS |

## 3. Stateful Tier‑2 contract-double evidence

An in-process axum server stores records, enforces `If-Match` CAS, rejects a
user bearer for product datasets, and accepts only the configured machine key.
This is stronger than static wiremock but is still a double.

| Test | What it proves | Result |
| --- | --- | --- |
| `the_stateful_tier2_double_proves_the_machine_credential_data_path` | user bearer → 403, machine key → 200; SOS create/get round-trips with the machine credential | PASS |
| `concurrent_opposite_dependencies_cannot_both_commit_a_cycle` | two opposite edges submitted concurrently; at most one commits | PASS |
| `a_three_node_cycle_is_rejected_by_the_authoritative_graph` | A→B→C then C→A is rejected with `ticket_dependency_cycle` | PASS |
| `forced_event_resolution_stores_reason_and_evidence_without_closing_tickets` | dispatch-gated force stores reason/evidence/unresolved snapshot and leaves the ticket open | PASS |
| `a_partial_eop_activation_is_recoverable_without_duplicate_tickets` | injected mid-activation write failure; retry creates only missing tickets | PASS |
| `pending_notification_intents_are_discoverable_and_retryable` | pending intent is listed and submitted with a stable id | PASS |
| `a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action` | audit append failure is durable and retry succeeds | PASS |
| `the_decentralized_ticket_network_preserves_ownership_and_dependencies` | transfer/decline, dependency, close guard and reopen path | PASS |

The double is not the real Tier‑2 policy engine, notification provider, audit
store, or tenant membership service.

## 4. Real Tier‑2 integration evidence

**NOT RUN / BLOCKED.** No isolated staging organization, machine credential, or
Tier‑2 target was available. Production was not mutated. Static source review
and focused compiled Tier‑2 tests are recorded in
`upstream-contract-audit.md`; they are not a live integration result.

## 5. Browser E2E evidence

**NOT RUN / BLOCKED.** The `sos-ticket-board` plugin and signed bridge exist,
but there is no isolated DX/SOS browser target and no authorized staging
organization. Host Chromium exists; no container was started. Plugin schema,
checksum and DX `parseBundle` acceptance are verified, not a rendered browser
session.

## 6. Production evidence

| Check | Result |
| --- | --- |
| Deploy performed | No |
| Compose/production config changed | No |
| Production database/records written | No |
| Production notification sent | No |
| Task containers created | 0 |
| Production SOS/DX health during audit | 200 (observed; not a Stage 2 integration test) |

## Aggregate

| Suite | Result |
| --- | --- |
| SOS Rust | **206 passed, 0 failed, 1 ignored** |
| SynapseDX capabilities | **279 passed, 0 failed** |
| Gateway Rust | **10 passed, 0 failed** |
| Tier‑2 focused compiled | 4 + 3 + 2 passed |
| IAM focused compiled | 15 + 1 + 13 passed |
| Live Tier‑2 | BLOCKED |
| Browser E2E | BLOCKED |
| DX business audit append | 5 tests pass (fake Tier-1) |
| DX signed bridge | 6 tests pass (controlled SOS double) |
| SOS ticket plugin | schema+checksum validated; DX parser accepted |
| Docker task containers | 0 |

## Honest conclusion

The SOS-side invariants are covered by unit and double-based tests, including
one stateful contract double. The DX signed bridge, audit intake and ticket
plugin are validated locally. Real cross-tier integration, process-restart
fault injection, browser E2E, dynamic resource registration, atomic
mutation+audit, and tamper-evident audit remain unverified or upstream-blocked.
