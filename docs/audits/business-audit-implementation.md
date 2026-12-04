# Business audit implementation — current guarantee

## What was added

### DX create-only intake

`POST /v1/capabilities/audit/events` accepts a product-service (machine)
credential and creates one record in the Tier-2 audit collection. It has no
update or delete route. It validates a strict envelope, organization binding,
event id, actor, entity, before/after, reason, evidence, versions and
correlation id. A repeated `eventId` returns `idempotent: true` without
overwriting the existing record; a different payload cannot replace it.

The existing `GET /v1/capabilities/audit` projection can query the appended
records by record/actor/action. Actor/tenant are server-recorded; the body
organization must match an org-bound machine credential.

### SOS durable obligation

When `SOS_AUDIT_ENABLED=true`, a ticket action adds an `audit_obligations[]`
entry to the same ticket CAS that performs the business mutation. The entry
contains the selected before/after material fields, actor, action, reason and
state. After the CAS, SOS appends the event to DX with the obligation id as the
idempotency key and records `submitted` or `failed`.

If the append fails, the ticket action still succeeds, the obligation remains
`failed`, and an authorized dispatcher/owner can retry:

`POST /v1/emergency/tickets/{id}/audit/{obligation_id}/retry`.

## Actual guarantee

- The business mutation and the **obligation** are durable in one record CAS.
- A successful append creates a create-only DX audit record.
- A failed append is visible and retryable; it is not silently lost.
- This is **not** an atomic Tier-1 mutation+audit transaction. A storage
  administrator can still rewrite Tier-1 data.
- The embedded ticket `history` remains mutable application history; it is not
  the authoritative append-only ledger.
- Only ticket actions are wired in this stage. Damage/strategy/resource
  mutations still lack an audit obligation.

## Evidence

SOS:

- `a_ticket_action_stores_a_submitted_business_audit_obligation`;
- `a_failed_audit_delivery_remains_retryable_without_failing_the_ticket_action`.

DX:

- `audit-append.test.ts` (5 tests): append/read, duplicate idempotency, human
  token rejection, organization mismatch, unknown fields.

## Remaining work

- Tier-1/SynapseBase atomic mutation+audit transaction or durable outbox
  obligation exposed through the SDK.
- Audit obligations for damage, EOP/strategy activation, resource reservation
  and compensation.
- Audit read authorization distinct from ordinary business membership.
- Tamper-evident chain/checkpoint design if required.
