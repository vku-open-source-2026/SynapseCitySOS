# Durable operation recovery — Stage 2

## Principle

There is no general multi-record transaction in the verified SOS/Tier‑2
contract. Correctness is provided by:

- single-record CAS;
- deterministic ids and idempotency fingerprints;
- durable pending markers on the parent/aggregate record;
- bounded compensation and explicit partial-failure responses.

HTTP 502 is not a recovery mechanism; every partial state is durable and
discoverable through the aggregate record or returned ids.

## Child ticket creation

States on the parent ticket:

- `child_creation_pending=false` — normal;
- `child_creation_pending=true` — a batch has been started; close is refused;
- `child_creation_count` — monotonic attempt count, visible for audit.

Flow:

```text
read parent + expected version
  -> CAS parent pending=true
  -> create deterministic children (create-or-replay)
  -> CAS parent pending=false
```

Failure windows:

| Window | Durable state | Recovery |
| --- | --- | --- |
| Before parent CAS | no child | retry |
| After parent CAS, before children | pending=true | retry uses deterministic ids |
| Some children, failure | pending=true, partial body with created | retry replays created, completes remaining |
| Children all created, parent not cleared | pending=true | retry/cleanup clears |
| Concurrent close | sees pending or loses parent CAS | close rejected/retry |

Remaining: there is no operator dashboard for pending batches yet; the parent
field and 502 details are the discoverable state. The pending flag is a closure
guard, not a per-batch lease: two different child batches can run concurrently,
and either may clear the flag. This is safe for closure because the child scan
still runs, but it is not a general batch coordinator.

## Damage correction

Flow:

```text
old assessment + expected version
  -> deterministic new id (target + correction key/fingerprint)
  -> CAS old -> correction_pending={id,at,by}
  -> create-or-reuse new version
  -> CAS old -> superseded, clear pending
```

Failure windows:

| Window | Durable state | Recovery |
| --- | --- | --- |
| Before lock CAS | no new record | retry |
| Lock held, before create | old has `correction_pending` | retry; stale marker after 10 min may be taken over |
| New created, final CAS fails | old pending + new provisional | retry finds deterministic new id and completes the source CAS |
| Second different correction while lock active | old pending | `409 damage_correction_in_progress`; no create |
| Create fails | old pending | best-effort clear; otherwise stale takeover |

The final failure returns `damage_correction_partial` with
`created_id`/`previous_id`; the aggregate summary may include the provisional
until reconciliation. A reconciliation endpoint/operator view for a stale
pending marker is **not implemented**; the 10-minute takeover is the bounded
recovery mechanism.

## Dependency graph change

Graph record is authoritative for the cycle invariant. The graph CAS is the
serialization boundary. If the ticket relationship write fails after the graph
write, SOS removes the edge and CASes the graph back. If that compensation
fails, the response is `ticket_graph_compensation_failed` with the ticket id and
the graph remains ahead; reconciliation must compare graph edges to ticket
relationships.

## Resource reservation / compensation

Existing dispatch compensation is retained. If release compensation fails, the
unit remains assigned and the error/log is visible. A reconciliation endpoint
does not exist; this remains a manual operator action and a release limitation.
No automatic release is performed because the resource may be in operational
use. There is no strategy-activation endpoint in this stage, so no durable
strategy intent is claimed.

## Event resolution

The unresolved-work guard is fail-closed on a truncated scan. `force:true`
requires `emergency:dispatch` and a reason and stores the unresolved snapshot
and actor in `resolution_override`. It does not close tickets or release
resources.

## Notification intent

Ticket actions can append a `notification_intents[]` entry with
`state=pending` in the same ticket CAS, then submit through the existing
notification capability. The intent is updated to `submitted`/`failed` with a
single `update_known` CAS against the action's returned record version. If the
response is lost, the pending intent remains visible; a retry uses the same
notification idempotency key. A submit failure keeps the ticket transition
successful and stores `failed`; it never changes ownership or acceptance.

Operators can discover pending/failed intents through
`GET /v1/emergency/tickets/notifications/pending` and retry one through
`POST /v1/emergency/tickets/{id}/notifications/{intent_id}/retry`. There is no
background worker yet; the endpoint is the bounded recovery path.

## Business audit obligation

With `SOS_AUDIT_ENABLED=true`, a ticket action adds an `audit_obligations[]`
entry in the same CAS, then appends it to the DX create-only audit intake. A
failed append leaves a `failed` obligation on the ticket and can be retried via
`POST /v1/emergency/tickets/{id}/audit/{obligation_id}/retry`. This is a durable
obligation, not an atomic Tier-1 mutation+audit transaction.

This is **not** an atomic ticket+notification transaction. It is a durable
intent with explicit status. The platform notification outbox provides
retry/delivery status after acceptance; a successful submit does not prove
delivery or acceptance.
