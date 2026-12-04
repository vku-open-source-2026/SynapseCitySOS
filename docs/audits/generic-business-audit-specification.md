# Generic business audit specification

Status: proposal only; Tier‑1/Tier‑2 source unchanged.

## Distinctions

| Layer | Meaning | Current status |
| --- | --- | --- |
| Version history | current/previous domain versions | SOS embedded history; bounded |
| Append-only app audit | immutable business events | missing generic API |
| Tamper-evident | hash-chain/signature detects edits | not established |
| Tamper-resistant | access control prevents edits | partial (tenant/API) |
| Atomic mutation+audit | one durable commit | not available across records |

## Proposed append contract (Tier‑2)

`POST /v1/capabilities/audit/events` (write):

```json
{
  "eventId": "stable-uuid-or-key",
  "entityType": "ticket",
  "entityId": "ticket-123",
  "datasetId": "sos-operational-tickets",
  "recordId": "ticket-123",
  "recordVersion": 7,
  "action": "ticket.transfer_accepted",
  "reason": "specialty handoff",
  "approvalRef": "approval-...",
  "correlationId": "request-id",
  "before": { "owner": "team-a" },
  "after": { "owner": "team-b" },
  "evidence": [{ "type": "file", "id": "..." }],
  "at": "2026-12-03T..."
}
```

- actor/tenant are derived from the verified principal, never body.
- eventId is unique per tenant; retries return existing.
- create-only; no update/delete route.
- query reuses `/capabilities/audit` with entity/correlation filters; add
  `audit:read` or entity policy.
- bounded before/after; no secrets; optional hash-chain field.

## Consistency

The append endpoint alone is not atomic with the record write. Two options:

1. **Intent/commit:** append `intent` before mutation, append `commit` after;
   both are immutable; reconcile by eventId. A lost commit is visible.
2. **Strict:** Tier‑1 Base adds a generic transaction that writes one document
   change + one audit document in the same Postgres transaction. This is the
   only claim of atomicity.

Do not call option 1 atomic. Do not introduce a general multi-document
transaction if the smaller mutation+audit contract is sufficient.

## Failure modes

| Failure | Result |
| --- | --- |
| record write succeeds, audit fails | intent remains; operator/reconciler can append commit; mutation not silently unaudited |
| audit succeeds, record fails | intent/commit policy marks abandoned; no record change |
| duplicate retry | eventId returns same event |
| tenant spoof | 403/404; actor/tenant from principal |
| audit read by ordinary member | blocked by `audit:read`/entity policy |

## Migration

Additive collection/endpoint. Backfill existing SOS history with deterministic
`(recordId, version, actionIndex)` ids. Retention/export policy required. No
production migration executed.
