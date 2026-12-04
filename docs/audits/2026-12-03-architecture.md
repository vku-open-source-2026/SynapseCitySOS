# Architecture and data flow — 2026-12-03

## Preserved three-tier layout

```text
SynapseCitySOS (Tier 3)
  apps/console        public presentation only
  apps/gateway        public HTTPS boundary, SSE, timeouts
  apps/sos-service    emergency domain + API
        |
        | synapsedx Rust SDK over public HTTPS
        v
SynapseDX (Tier 2)   datasets, records, approvals, AI, spatial, events/jobs
        |
        v
SynapseOne (Tier 1)  identity, Base records, LDS, queue, workflow, audit
```

No new runtime dependency, database, queue, cache, scheduler or container was
added. The only persistence change is two new private `sos-*` datasets.

## New datasets

| Dataset | Purpose | Visibility |
| --- | --- | --- |
| `sos-operational-tickets` | Event-linked work, owner, status, history, routing, relationships | private |
| `sos-damage-assessments` | Provisional/verified/disputed damage records and correction chain | private |

Both are created lazily by the existing `ensure_dataset` adapter and included
in `/health` dependency checks and `/v1/sos` metadata.

## Ticket request flow

```text
DX/user or authorized API client
  -> gateway (HTTPS, correlation id, timeout, boundary)
  -> SOS dispatcher (auth + role permission)
  -> tickets_api (route shape, record version, reference checks)
  -> domain::tickets (state machine, ownership, handoff, cycles)
  -> tier2::update (If-Match/ifVersion, single-record compare-and-swap)
  -> SynapseDX records -> SynapseOne Base/LDS
```

The service is stateless. A committed ticket is one record; ownership is one
`owner` object, never a list of primary owners. A pending transfer is stored in
`pending_transfer`, so the old owner remains accountable until the target
accepts. Acceptance replaces the owner and appends both routing and status
history in the same record update.

## Ticket state machine

```text
received -> triaged -> assigned -> acknowledged -> accepted -> in_progress
                                                        |  ^
                                                        v  |
                                                     blocked
in_progress/blocked -> resolved -> verified -> closed
closed/cancelled -> reopened
any active -> cancelled (dispatcher, reason required)
```

- `assign` is dispatcher-only.
- `acknowledge`, `accept`, `start`, `block`, `progress`, `resolve`, `decline`
  require the accountable owner (or a dispatcher override).
- `verify` and `close` are dispatcher-only; critical tickets cannot be verified
  by their resolver.
- Every mutation requires `If-Match` or `expected_version` and returns `428`
  without it. Tier-2 `409 version_conflict` is surfaced as
  `record_version_conflict`.
- `start` fails closed when an execution dependency is unresolved.
- `close` fails closed when a mandatory child or execution dependency is open.
- Parent closure never closes children; children retain their own records.

## Handoff semantics

| Operation | Effect on accountable owner |
| --- | --- |
| transfer request | unchanged; `pending_transfer` set |
| decline | unchanged; pending cleared; reason recorded |
| accept | atomically replaced in one CAS update; previous owner retained in history |
| delegate / split / assist | new child records; parent owner unchanged |
| escalate | priority raised and oversight fields set; owner unchanged |

Forwarding is bounded by `forward_limit` (default 4). Repeating the same
target twice is rejected as `ticket_forwarding_loop`. Dependency cycles are
rejected by a depth-first check before any write; graphs over 64 nodes fail
closed rather than guessing.

## Damage assessment flow

```text
provisional -> verified (dispatcher, independent of assessor)
            -> disputed (dispatcher, reason)
provisional/verified -> superseded (only by a correction)
correction: create new version -> CAS old record to superseded_by=new
```

Unknown quantity/value is `null` with `quantity_state`/`value_state =
"unknown"`. The summary never adds unknown as zero, excludes superseded and
duplicate records, and reports verified and provisional totals separately.

## Consistency boundaries

- Single-record updates are atomic through Tier-2 conditional writes.
- Cross-record operations are deliberately not presented as transactions:
  - ticket transfer uses one record, so ownership moves once;
  - damage correction writes the new record first, then marks the old one
    superseded, and returns a visible `damage_correction_partial` on failure;
  - child creation returns a `ticket_child_partial` body listing what was
    created before a failure.
- Event resolution now scans open tickets/dispatch orders and refuses unless an
  authorized dispatcher supplies `force:true` with a reason; the override is
  stored on the event.

## Authorization boundary

- Public: hazard/event projections, map, geo, AI status/chat, public mutual-aid
  projection, shelter-near.
- Internal reads: `emergency:read`; ticket and damage reads additionally
  require `emergency:write` so volunteers/citizens cannot enumerate them.
- Ticket routing summary requires `emergency:dispatch`.
- HITL list/decide/handoff requires `emergency:dispatch` (fixed).
- Damage verify/dispute requires `emergency:dispatch`.
- Ticket verify/close/reopen/cancel and assign require `emergency:dispatch`.
- No console command surface was added; Tier 3 remains public-only.

## Residual architectural limits

1. The SOS session has no organization id, so a responder can list tickets for
   other organizations within the same SOS deployment. Unit/role rosters narrow
   action rights but do not provide tenant isolation.
2. Embedded history arrays are mutable through the Tier-2 records API by a
   holder of the write credential. They are not an append-only audit ledger.
3. There is no notification provider call for tickets; notification is a state
   transition, not proof of delivery or acknowledgment.
4. The DX plugin catalog does not expose a `tickets` resource, so no portable
   ticket work page can be installed without a Tier-2 change.
