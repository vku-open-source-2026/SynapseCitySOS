# Audit integrity limitations — Stage 2

## What SOS has

Every ticket/damage mutation appends a structured entry to the record's
`history` array in the **same CAS update**. The entry includes actor, role,
action, from/to status, owner before/after, priority before/after, reason,
evidence, correlation request id, timestamp and the domain result. This is
**application-level version history (A)**.

History arrays are bounded:

- tickets: 2,000 entries; comments 500; relationships 200;
- damage assessments: 1,000 entries.

When a bound is reached, the mutation is rejected with a stable
`*_history_limit` error rather than silently dropping history. This prevents
unbounded record growth but means an archive/compaction policy is required for
long-lived tickets.

## What SOS does not have

- **No append-only business audit (B).** A direct Tier‑2 record writer or a
  machine key can alter the embedded array.
- **No tamper-evident storage (C).** No hash chain/signature/anchor is exposed.
- **No claim of tamper resistance (D).** A service credential/database operator
  can still mutate or delete records.
- No atomic record + audit transaction. Tier‑2 `recordAudit` is a separate,
  best-effort Base write; failure is swallowed; details are sparse.
- Tier‑2 `/capabilities/audit` is operation-level and currently not protected
  by an `audit:read` gate; SOS does not expose it to users.

## Existing platform capabilities

- Tier‑1 Base transaction outbox/change feed has full post-state, version,
  operation and event id; no actor/reason/approval and no Tier‑2 proxy.
- Tier‑1 IAM audit has actor/org/action/context; org-admin read; no business
  before/after.
- Workflow executions retain input/output/principal but are not a generic
  business audit API.

## Required upstream contract

See `generic-business-audit-specification.md`. Until it is authorized:
- do not describe SOS history as append-only or tamper-proof;
- keep the embedded history and CAS;
- use Tier‑2 audit only as corroborating operation evidence;
- record the release limitation in `remaining-release-blockers.md`.

## Migration note

If a dedicated audit collection is introduced, existing embedded histories can
be backfilled with a deterministic `(record_id, version, action_index)` event
id. No production migration is executed in this stage.
