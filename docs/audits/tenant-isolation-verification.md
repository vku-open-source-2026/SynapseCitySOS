# Tenant isolation verification — Stage 2

## Supported deployment mode

**Single-organization SOS deployment.** One `SOS_ORGANIZATION_ID` and one
account-level Tier‑2 machine credential are configured. This is the only mode
claimed as verified in this stage. Multi-organization user-scoped product
writes remain an upstream blocker.

## Defense layers

1. **Identity:** `/v1/capabilities/auth/me` must return `user.org_id`; SOS
   rejects missing org or an org different from `SOS_ORGANIZATION_ID`.
2. **Session:** `Claims.organization_id` is required for internal routes and is
   revalidated every `SOS_SESSION_REVALIDATE_SECONDS`.
3. **Record:** ticket/damage records carry `organization_id`; list, summary,
   direct get, child scan, routing, transfer, dependency and relationship paths
   compare the session org to the record org.
4. **Storage:** product data uses the configured machine credential and the
   `sos-*` dataset; a browser-supplied API key is never forwarded.
5. **Relationship traversal:** both source and target tickets are checked
   before a dependency/relationship is added; a foreign target is returned as
   `ticket_not_found`.
6. **Legacy:** missing record org is rejected, not treated as a wildcard.

## Test evidence

| Case | Test | Result |
| --- | --- | --- |
| org propagation | `auth::tests::tier2_me_projection...` with `org_id` | PASS |
| missing org | `auth::tests::tier2_me_projection...` missing-org case | PASS |
| spoofed body org | `tickets_api::tests::a_client_body_cannot_override_the_verified_organization` | PASS |
| wrong-org record | `tickets_api::tests::a_ticket_from_another_organization_is_not_found` | PASS |
| legacy no-org record | `tickets_api::tests::a_legacy_ticket_without_org_is_not_exposed` | PASS |
| cross-org relationship | `tickets_api::tests::a_relationship_cannot_cross_organizations` | PASS |
| changed org on live session | `routes::route_tests::a_changed_organization_revokes_a_cached_session` | PASS |
| machine/data credential separation | `tier2::tests::data_credentials_are_selected_explicitly_and_never_from_a_header` | PASS |
| stateful machine path | `tickets_api::tests::the_stateful_tier2_double_proves_the_machine_credential_data_path` | PASS (double rejects user bearer) |
| bootstrap impersonation | `auth::tests::bootstrap_admin_requires_verified_subject_and_matching_org` | PASS |
| default least privilege | same test asserts default volunteer | PASS |

All are SOS tests. They are not a real Tier‑2 integration test.

## Not claimed

- No live cross-tenant request was executed against production or staging.
- No multi-organization mode is claimed.
- The Tier‑2 product-dataset policy is reproduced from source and compiled
  focused tests, not a live deployment.
- The machine credential's actual tenant/product scope must be verified by an
  operator before release. If it is a user-bound key, product writes will be
  rejected and startup should be treated as misconfigured.

## Migration of legacy records

Records without `organization_id` are deliberately inaccessible. A safe
migration proposal:

1. Export the affected records with an authorized operator/admin credential.
2. Bind each record to the verified organization that owns its dataset
   (dataset tenant is authoritative; do not infer from a title/email).
3. Write the binding through a controlled migration job, preserving record
   version/history.
4. Re-run the isolation tests; never make a missing org globally readable.

No production migration was executed. No Tier‑1/Tier‑2 source was changed.
