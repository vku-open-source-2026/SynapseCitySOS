# Signed delegated workspace actions

## Problem

The existing SOS workspace form bindings executed Tier-1 workflows that wrote
Tier-2 `sos-*` records directly. That bypassed SOS ownership, transfer,
dependency, closure and audit rules. Making the browser call SOS with the SOS
machine credential would let a browser assert an actor and role, which is not
acceptable.

## Implemented contract

1. The DX workspace verifies the human session and resolves the caller's SOS
   workspace role from the server-stored member grant.
2. DX mints an HS256 token with:
   - `iss=synapsedx`, `aud=synapsecity-sos`;
   - subject, username/email, organization;
   - one role and one `resource` + `action` scope;
   - short `exp` (30–300 s), `iat`, `jti`.
3. DX calls `POST {SOS}/v1/domain/actions` with the token; no browser bearer or
   machine credential is forwarded.
4. SOS verifies signature, issuer, audience, expiry, maximum TTL, organization
   and scope. It derives permissions from the SOS role, not from token data.
5. SOS maps the action to its existing ticket/damage handler and passes a
   synthetic `Claims` plus the domain body. All normal domain checks
   (writer/dispatcher/owner, expected version, state transition, tenant,
   dependency, idempotency) still run.
6. The response is the normal SOS domain response/error. DX does not retry a
   mutating call automatically.

## Registered actions

`tickets`: create, get, history, children, dependencies, relationships,
transfer request/accept/decline, comment, triage, assign, acknowledge, accept,
decline, start, block, unblock, progress, resolve, verify, close, reopen,
cancel, escalate.

`damage`: create, list, summary, get, history, verify, dispute, correct.

No action maps to a raw Tier-2 record PATCH. Unknown resources/actions fail
closed.

## Input aliases

The delegated envelope uses `target_id` for the ticket/assessment path. To avoid
colliding with domain fields, the SOS adapter accepts:

- `depends_on_id` → dependency `target_id`;
- `related_target_id` → relationship `target_id`;
- `to_id` + `to_kind` → transfer `to_owner`.

## Evidence

- SOS: `a_signed_dx_delegation_can_execute_a_ticket_domain_action`,
  `a_delegation_token_cannot_be_reused_for_a_different_action`,
  `an_expired_delegation_token_is_rejected`,
  `a_delegated_read_only_role_cannot_mutate`.
- DX: `product-actions.test.ts` (6 tests) verifies signature, scope, role,
  human-only actor, unknown action and upstream error propagation.
- Plugin: `plugins/sos-ticket-board.plugin.json` uses `productAction` forms and
  passes both the SOS bundle validator and the DX `parseBundle` parser.

## Limitations

- This is a local component/contract-double proof, not a live DX→SOS
  integration test.
- The bridge secret is a shared symmetric secret; rotation requires coordinated
  deployment. A future key-id/JWKS design would improve rotation.
- The SOS role is selected from workspace membership at execution time; a
  revoked membership is effective on the next action.
- The token does not carry a Tier-2 bearer, so the SOS domain layer uses its
  existing machine data credential for product records.
