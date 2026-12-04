# Release candidate documentation

Status: **not production-ready**. This is a development worktree evidence set.

## Exact development revisions

| Repo | Branch | Base revision | Working tree |
| --- | --- | --- | --- |
| SynapseCitySOS | `audit/ticket-collab-20261203` | `08a5e52513acd3d567bf4540c34265028afe1364` | uncommitted task changes |
| SynapseDX dev worktree | `audit/platform-actions-20261203` | `74d51302c9986ad40ba555bb6ed02bc2dc60d153` | task changes |
| SynapseDX production | `main` | `74d5130` | clean, untouched |
| SynapseOne | `main` | `3ebde6e440b0e283b52d470627055f1b959416d2` | pre-existing operator entries only; untouched |
| SynapseCity | `main` (read-only) | not modified | not modified |

No push, merge, tag, package publication, or deploy was performed.

## Required configuration (names only; never commit values)

SOS:

- `SOS_ORGANIZATION_ID` (required in production)
- `AUTH_SECRET` (required in production)
- `SYNAPSEDX_BASE_URL`
- `SYNAPSEDX_API_KEY` (organization machine credential with product dataset access)
- `SOS_DELEGATION_SECRET` (same value as DX; minimum 32 chars)
- `SOS_AUDIT_ENABLED=true` to enable ticket audit obligations
- `SOS_NOTIFICATIONS_ENABLED=true` only after recipient-domain/provider readiness

DX:

- `SYNAPSEDX_SOS_ACTIONS_URL=https://sos.synapsecity.sbs`
- `SYNAPSEDX_SOS_DELEGATION_SECRET` (same value as SOS)
- `SYNAPSEDX_SOS_ACTIONS_TIMEOUT_MS` (default 15000)
- existing `SYNAPSEONE_*` and `SYNAPSEDX_*` configuration

## Required migrations

- No production migration was executed.
- Additive DX audit intake uses the existing audit collection.
- Additive SOS ticket fields (`audit_obligations`, `notification_intents`,
  `child_creation_pending`, `child_creation_count`, `organization_id`,
  `client_request_hash`) use serde defaults; legacy records without
  `organization_id` are deliberately inaccessible until migrated.
- Legacy ticket/damage migration must bind the authoritative organization and
  preserve record versions; see `tenant-isolation-verification.md`.

## Deployment sequence (when authorized, not performed here)

1. Deploy the DX capabilities build with the signed bridge and audit intake.
2. Set matching bridge secrets and verify DX health/readiness.
3. Deploy the SOS build with `SOS_ORGANIZATION_ID`, machine data credential,
   `SOS_DELEGATION_SECRET`, and audit/notification flags as appropriate.
4. Verify `/health`, `/ready`, `/v1/sos`, and a read-only ticket query from a
   staging organization.
5. Run a single staging ticket accept/transfer/close scenario and confirm the
   audit obligation becomes `submitted`.
6. Install `sos-ticket-board.plugin.json` in the staging workspace and verify
   the form `canSubmit` state and one action.
7. Only then consider organization rollout.

## Rollback / forward recovery

- Remove the `sos-ticket-board` installation and the new bridge config to
  disable workspace actions; existing SOS routes remain.
- Disable `SOS_AUDIT_ENABLED`/`SOS_NOTIFICATIONS_ENABLED` to stop outbound
  delivery; pending obligations remain visible on records.
- Do not delete audit records or pending obligations. Retry after restoring the
  downstream service.
- If a ticket is in a pending child batch/correction, follow the retry/recovery
  path; do not force-close or hard-delete.
- A rollback must not rewrite existing ticket history or approved records.

## Compatibility

- DX existing static resources and plugin bundles remain valid; the new fields
  are optional.
- SOS existing routes are unchanged; new routes are additive.
- `productAction` is an optional form binding; a bundle without it behaves
  exactly as before.
- SynapseOne was not changed in this pass; its pre-existing operator changes
  were left intact.

## Remaining release blockers

See `remaining-release-blockers.md` and
`docs/engineering-control/RELEASE-BLOCKERS.md`. The most important are real
cross-tier/browser evidence, dynamic registration, atomic mutation+audit,
strategy activation aggregate, preparedness/alert/recovery lifecycle coverage,
and a full disaster exercise.
