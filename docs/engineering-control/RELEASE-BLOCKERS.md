# Release blockers (current)

1. **Real cross-tier integration** — BLOCKED. No isolated staging organization, machine credential, or Tier-2 target; production was not mutated.
2. **Atomic mutation + audit** — BLOCKED. SOS stores a durable audit obligation in the same record CAS and appends to DX; this is not a Tier-1 atomic transaction plus audit write.
3. **Dynamic resource registration** — PARTIAL. DX resources remain a reviewed static allowlist. The bridge and productAction binding are generic in behavior, not in registration.
4. **Strategy activation aggregate** — VERIFIED locally for exact EOP version, but no background reconciler for `APPLYING`/`RECONCILIATION_REQUIRED` states.
5. **Preparedness readiness / four-on-the-spot** — PARTIAL. Readiness API, verification and deterministic corrective ticket exist; workspace board and automatic retry/reconciliation are missing.
6. **Alert classification / incident fusion** — NOT_STARTED.
7. **Recovery projects / needs assessment** — PARTIAL. Damage and AAR exist; no recovery project/needs entity.
8. **Operational periods / communication groups** — PARTIAL. SITREP periods exist; no group/period aggregate.
9. **Browser E2E** — BLOCKED. No isolated DX/SOS target; plugin and bridge are validated at API/schema level.
10. **Full Operation Cascading Horizons exercise** — PARTIAL. One ticket-network scenario is executed; the 3-event multi-phase exercise is not.
11. **Append-only/tamper-evident storage** — NOT_IMPLEMENTED. Audit append is create-only, but an administrator with storage access can still rewrite Tier-1 data.
12. **Legacy raw-record workspace workflows** — PARTIAL. The existing dispatch/event/EOP/SITREP/AAR workflow bundles remain source-ready but pending credential binding; they write Tier-2 records directly. They must not be activated for ownership/transfer/closure semantics until migrated to SOS domain actions. The new ticket board does not use them.
