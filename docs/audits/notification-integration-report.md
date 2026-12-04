# Notification integration report — Stage 2

## What was integrated

SOS now can submit ticket notifications through the existing Tier‑2
notifications capability (`client.notifications().send`) when
`SOS_NOTIFICATIONS_ENABLED=true`.

The ticket record stores a bounded `notification_intents[]` entry:

```json
{
  "id": "notification-ticket-123-4-accept",
  "action": "accept",
  "state": "pending|submitted|failed",
  "recipient": "responder@example.org",
  "notification_id": "...",
  "error": null,
  "created_at": "...",
  "updated_at": "..."
}
```

The intent is added in the same ticket CAS as the action. After the action
commits, SOS submits the notification with the intent id as
`idempotencyKey`. The response id is stored and the intent is updated through a
single `update_known` CAS against the action's returned record version; a
failure is stored as `failed`. If SOS crashes between the two writes, the
intent remains `pending` and is visible.

## Recipient resolution

- Person owner: owner id is used only if it is an email address.
- Unit/queue owner: the first roster member that is an email address is used.
- No arbitrary client-supplied destination is accepted.
- A team/role with no email recipient produces no notification; the ticket
  action still succeeds and the missing intent is visible by absence.

This is deliberately conservative. A future resolver can use DX
people/org-units or SOS resource roster data, but no client-provided address is
trusted.

## Delivery vs acceptance

The following remain distinct:

- notification intent created;
- notification platform accepted (`202`);
- delivery status from the notification capability;
- ticket acknowledged;
- assignment accepted.

A `202` response does not prove delivery. Notification delivery never changes
ticket ownership or acceptance. Ticket acknowledgment remains the explicit
`acknowledge`/`accept` transition.

## Configuration / safety

- `SOS_NOTIFICATIONS_ENABLED=false` by default; no accidental sends.
- Tier‑2 recipient binding requires the machine credential to be allowed to
  address the agency domain, or an operator tenant admin. Set
  `SYNAPSEDX_NOTIFICATION_RECIPIENT_DOMAINS` in Tier‑2; do not modify it from
  SOS.
- No email/SMS/webhook/push notification is sent in tests. The test uses a
  wiremock notification endpoint returning `202`.
- No provider secrets are stored in SOS.

## Test

`tickets_api::tests::ticket_assignment_can_queue_a_notification_without_treating_it_as_acceptance`
asserts the notification submission occurs once and the ticket transition
succeeds.
`tickets_api::tests::a_notification_failure_is_stored_as_a_failed_intent_without_failing_the_ticket_action`
asserts a provider 500 still returns a successful ticket action and stores a
`failed` intent through the second CAS. Both are contract-double tests, not
live delivery tests.

## Remaining limitations

- No operator UI for pending/failed notification intents.
- No background retry worker in SOS; retries are the caller's/operator's
  responsibility plus the platform outbox after acceptance.
- A lost response after platform acceptance leaves `pending` until reconciled;
  the platform idempotency key prevents a duplicate on retry.
- No team/role fan-out; recipients are resolved conservatively.
