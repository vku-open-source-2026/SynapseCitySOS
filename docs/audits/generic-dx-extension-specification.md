# Generic DX resource and action bridge — implementation-ready proposal

Status: proposal only; Tier‑2 is read-only.

## Problem

`PRODUCT_RESOURCES` is a static allowlist (`key/path/dataset`). A new `tickets`
entry would let widgets read raw records but not invoke SOS's ownership,
transfer, dependency, CAS and history rules. Workflow forms currently use the
organization `X-API-Key`, not a Tier‑3 session.

## Generic model

```json
{
  "key": "operational-tickets",
  "product": "sos",
  "dataset": "sos-operational-tickets",
  "readOnly": true,
  "detailKey": "id",
  "actions": [
    {
      "id": "accept",
      "label": "Accept work",
      "workflowRef": "sos-ticket-accept",
      "inputSchema": { "type": "object", "required": ["ticketId", "expectedVersion"] },
      "outputSchema": { "type": "object" }
    }
  ]
}
```

- `dataset` is a tenant-scoped read allowlist; no URL is returned.
- Product mutations are only `actions`; no raw dataset write.
- The catalog validates key/product/dataset/action ids and hashes the descriptor.
- Existing static resources continue; schema is additive.

## Action bridge

Preferred generic mechanism:

1. DX workflow has a verified `submittedBy` subject.
2. A new server-side credential binding targets an HTTPS Tier‑3 action base
   URL, not an arbitrary per-node URL.
3. DX sends:
   - `Authorization: Bearer <product service token>` (server-side secret);
   - `X-SynapseDX-Actor: <verified subject>`;
   - `X-SynapseDX-Organization: <verified org>`;
   - `X-SynapseDX-Correlation-Id` and a signed request HMAC/timestamp.
4. SOS verifies the service token + signature, requires actor/org, then runs
   its own state machine. A body `actor` field is never trusted.

Alternative: DX mints a Tier‑1 delegated user token for `submittedBy`; SOS
accepts it via `/auth/me`. This requires the documented Tier‑1 exchange fixes
and `SYNAPSEDX_TRUST_DELEGATED_TOKENS=true`, and still uses SOS's machine
credential for product data.

## Threat model

| Threat | Control |
| --- | --- |
| Actor spoofing | actor from verified token/signed header, not body |
| Cross-tenant action | org claim + SOS record org check |
| Replay | request id + timestamp + idempotency key; short window |
| Credential exposure | server-side binding; never returned to browser/plugin |
| SSRF | exact HTTPS origin allowlist; no user-controlled URL; private hosts blocked |
| Direct record bypass | product dataset writes remain denied; actions only |
| Confused deputy | action workflows pinned by revision+checksum; SOS owner/role checks |
| Error leakage | stable error envelope; no upstream body/secrets |

## Compatibility

- Additive fields with defaults; old bundles remain valid.
- Plugin schema version bump; unsupported action refs rejected at import.
- Rollback: remove new resource/action entries; existing static resources
  unaffected.
