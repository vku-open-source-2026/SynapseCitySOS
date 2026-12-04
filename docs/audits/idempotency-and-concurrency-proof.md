# Idempotency and concurrency proof — Stage 2

## Ticket creation

**Before:** scan for `client_request_id`, then create a random id. Two
concurrent requests could both observe no match.

**After:**

- compute a canonical fingerprint of the material create fields;
- derive a deterministic record id:
  `SHA-256("ticket|org|event|client_request_id")` (20-byte hex suffix);
- if the deterministic record already exists, replay only when the
  `client_request_hash` and `client_request_id` match; otherwise return
  `409 idempotency_key_reuse`;
- after an atomic create conflict (`record_exists`), re-read the deterministic
  id and apply the same fingerprint check;
- no scan-then-create race for keyed creates.

**Evidence:**
`tickets_api::tests::duplicate_create_with_the_same_client_request_id_is_a_replay`
and `deterministic_ticket_id`/`ticket_create_fingerprint` unit path.
The test double is wiremock; it is not a live Tier‑2 concurrency test.

**Limits:** keyless creates are intentionally non-idempotent; the caller must
supply `client_request_id`/`Idempotency-Key`. The fingerprint selected fields
are bounded; unknown fields are not part of the fingerprint (documented).

## Child creation

**Before:** sequential create with random ids; `record_exists` on retry was an
error; parent close could race past child creation.

**After:**

- child ids are deterministic from parent + relation/key/index/fingerprint;
- `record_exists` is read as a replay and checked for the same parent;
- the parent is CAS-updated to `child_creation_pending=true` before any child
  write; close refuses while pending;
- the parent is marked complete after all children;
- if a child fails, the parent remains pending and the 502 includes the created
  children; retry can complete/replay.

**Evidence:**
`tickets_api::tests::a_parent_can_delegate_and_split_work_without_losing_ownership`
(includes parent PATCH expectations),
`closing_a_parent_with_open_mandatory_children_is_rejected`, and
`closing_a_parent_with_a_pending_child_batch_is_refused`. The parent CAS is the
serialization boundary; a true concurrent child/close harness is still not
present.

## Dependency graph

**Before:** read target graph, validate, then CAS only the source ticket.

**After:**

- a bounded per-event `sos-ticket-graphs` record is the serialization boundary;
- execution dependencies must reference a ticket in the same event; a
  cross-event edge is rejected with `ticket_dependency_cross_event`, so the
  per-event graph is authoritative for every accepted edge;
- edges are merged and cycle-checked on the merged graph, then CAS-updated;
- a stale graph version returns `409 ticket_graph_conflict`;
- the ticket relationship is updated after the graph; a ticket update failure
  attempts a graph rollback and returns `ticket_graph_compensation_failed` if
  rollback also fails;
- graph creation seeds existing ticket relationships so legacy data cannot
  bypass the boundary;
- seeding fails closed if the ticket scan fails or is truncated; an incomplete
  scan never creates an empty authoritative graph;
- graph size is capped at 500 nodes (fail closed above).

**Evidence:**
`dependency_cycles_are_rejected_before_any_write`,
`a_stale_graph_version_rejects_the_dependency_instead_of_committing_it`,
`concurrent_opposite_dependencies_cannot_both_commit_a_cycle` (stateful Tier‑2
double, opposite edges submitted concurrently),
`a_three_node_cycle_is_rejected_by_the_authoritative_graph`,
`graph_creation_fails_closed_when_the_seed_scan_is_truncated`,
`graph_creation_fails_closed_when_the_seed_scan_fails`, and
`a_failed_ticket_write_after_a_graph_write_reports_compensation_failure`.
No multi-process live concurrency test was run.

## Damage correction

**Before:** new random id, then CAS old; retry created another new version.

**After:**

- new id is deterministic from the target + correction key/body fingerprint;
- an existing deterministic correction with `supersedes=old` is reused, and a
  retry completes the source CAS instead of creating another version;
- the source record is CAS-marked with `correction_pending={id,at,by}` before
  the new assessment is created, so a second concurrent correction with a
  different deterministic id is rejected with
  `409 damage_correction_in_progress`;
- a stale marker (older than 10 minutes) may be taken over, preventing a
  permanent lock from a crashed process;
- the final CAS clears the marker and sets `superseded_by`; a failure returns
  `damage_correction_partial` with the durable created id and leaves the
  marker for reconciliation.

**Evidence:**
`a_correction_creates_a_new_version_and_marks_the_old_record_superseded`,
`a_recent_correction_lock_rejects_a_second_correction_before_any_write`,
`a_stale_correction_lock_can_be_taken_over`, and
`an_existing_deterministic_correction_finishes_the_source_cas_without_creating_another`.
These are wiremock contract-double tests; no process-restart harness exists.
The 10-minute takeover window is a bounded operational heuristic, not a
distributed lease.

## Transfer ownership

Single-record `pending_transfer` → CAS acceptance is correct. Concurrent accepts
with the same version produce one winner; the second receives
`record_version_conflict`. Notification/audit side effects are not part of that
single record.

## Honest claim

The service now has **atomic single-record invariants** and **deterministic
idempotent creation**. It does **not** have a general multi-record transaction.
There is no claim of exactly-once execution beyond the verified Tier‑2
idempotency/CAS behavior.
