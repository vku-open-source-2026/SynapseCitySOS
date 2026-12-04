# Operational tickets and damage assessments

Status: API implementation 2026-12-03. Work-surface integration with the DX
workspace is blocked until the DX plugin catalog exposes a `tickets` resource.

All endpoints are under the SOS session boundary. Ticket/damage reads require
`emergency:write`; command views require `emergency:dispatch`. Every mutation
requires `If-Match: <version>` or `expected_version` and returns `428` without
one. A stale version returns `409 record_version_conflict`.

## Tickets

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/v1/emergency/tickets` | List/filter tickets (`status`, `priority`, `kind`, `phase`, `event_id`, `owner_id`, `parent_id`, `mine`, `open`, `q`, `limit`, `offset`) |
| POST | `/v1/emergency/tickets` | Create a ticket; `client_request_id`/`Idempotency-Key` makes retries safe |
| GET | `/v1/emergency/tickets/summary` | Dispatcher overview counts (requires dispatch) |
| GET | `/v1/emergency/tickets/routing/suggest` | Deterministic eligible-recipient suggestions (requires dispatch) |
| POST | `/v1/emergency/tickets/from-eop` | Seed work from an approved/published EOP (requires EOP) |
| GET | `/v1/emergency/tickets/:id` | Full current record |
| GET | `/v1/emergency/tickets/:id/history` | Paginated action/ownership history |
| GET | `/v1/emergency/tickets/:id/comments` | Paginated comments |
| GET | `/v1/emergency/tickets/:id/children` | Child work |
| POST | `/v1/emergency/tickets/:id/children` | Delegate/assist/split (`relation` + `children[]`; parent `expected_version` required) |
| GET | `/v1/emergency/tickets/:id/relationships` | Relationship graph and pending transfer |
| POST | `/v1/emergency/tickets/:id/dependencies` | Add `depends_on`/`blocked_by` with cycle rejection; both tickets must belong to the same emergency event |
| POST | `/v1/emergency/tickets/:id/relationships` | Add assistance/duplicate/cause/related link |
| POST | `/v1/emergency/tickets/:id/transfer` | Request handoff; current owner stays accountable |
| POST | `/v1/emergency/tickets/:id/transfer/accept` | Target accepts; single CAS ownership move |
| POST | `/v1/emergency/tickets/:id/transfer/decline` | Target declines with reason |
| POST | `/v1/emergency/tickets/:id/actions/:action` | `triage`, `assign`, `acknowledge`, `accept`, `decline`, `start`, `block`, `unblock`, `progress`, `resolve`, `verify`, `close`, `reopen`, `cancel`, `escalate` |
| POST | `/v1/emergency/tickets/:id/comments` | Add an internal comment |

### Create example

```json
{
  "emergency_event_id": "event-1",
  "title": "Injured person needs medical support",
  "description": "Two people trapped at grid 10.77,106.70",
  "kind": "medical",
  "priority": "critical",
  "phase": "respond",
  "owner": { "kind": "person", "id": "medical-team-1" },
  "required_capability": "medical",
  "client_request_id": "field-report-2026-12-03-001"
}
```

Creating with an explicit person/unit owner starts in `assigned`; a queue-owned
ticket starts in `received`. The direct recipient can acknowledge/accept
without a dispatcher hop.

### Transfer example

```json
POST /v1/emergency/tickets/ticket-1/transfer
{
  "to_owner": { "kind": "unit", "id": "logistics-2", "label": "Logistics 2" },
  "reason": "closer route and available boat",
  "expected_version": 4
}
```

The original owner remains accountable until the target calls
`POST .../transfer/accept` with the current version. A decline clears the
pending handoff and keeps the owner. Two concurrent acceptances cannot both
commit; the second receives `record_version_conflict`.

## Damage assessments

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/v1/emergency/damage-assessments` | List by event/category/status |
| POST | `/v1/emergency/damage-assessments` | Create a provisional assessment |
| GET | `/v1/emergency/damage-assessments/summary` | Verified/provisional/unknown aggregates |
| GET | `/v1/emergency/damage-assessments/:id` | Current record |
| POST | `/v1/emergency/damage-assessments/:id/verify` | Independent verification (dispatch) |
| POST | `/v1/emergency/damage-assessments/:id/dispute` | Dispute with reason (dispatch) |
| POST | `/v1/emergency/damage-assessments/:id/correct` | Create a corrected version; old becomes superseded |
| GET | `/v1/emergency/damage-assessments/:id/history` | Correction chain |

`quantity`/`estimated_value_vnd` may be `null`; then `quantity_state`/
`value_state` is `"unknown"`. They are never converted to zero. A correction
requires a reason and `expected_version`; it creates a new record and marks the
old one `superseded` via CAS.

## Workspace actions and audit

The DX workspace uses `POST /v1/domain/actions` with a short-lived delegation
token minted by SynapseDX. The token is scoped to one resource/action, actor,
organization and role; SOS re-derives permissions and runs the same domain
handlers described above. It is not a raw record-write path and does not accept
a caller-supplied role.

The `sos-ticket-board` plugin exposes ticket/damage tables and product-action
forms for the registered operations. It is a workspace UI source bundle, not a
second backend.

When `SOS_AUDIT_ENABLED=true`, ticket actions add a durable
`audit_obligations[]` entry in the same ticket CAS and append it to the DX
create-only audit intake. A failed append remains visible as `failed` and can be
retried by a dispatcher/owner. This is not an atomic Tier-1 mutation+audit
transaction and embedded `history` is not an append-only ledger.

## Authorization summary

| Operation | Minimum authority |
| --- | --- |
| Create/list/read own operational records | `emergency:write` |
| Assign, verify, close, reopen, cancel a ticket | `emergency:dispatch` |
| Ticket summary/routing suggestions | `emergency:dispatch` |
| HITL queue/decide/handoff | `emergency:dispatch` |
| Damage verify/dispute | `emergency:dispatch` |
| Approved EOP -> tickets | `emergency:eop` |
| Ticket/damage reads | `emergency:write` (volunteers/citizens denied) |

A dispatcher override is recorded as the acting principal; it never silently
changes ownership. Critical tickets require a verifier other than the resolver
unless the actor has `emergency:admin`.
