# Business requirements and traceability — 2026-12-03

This is an engineering traceability record, not a legal compliance certificate.
Vietnamese law and provincial practice must be reviewed by the operating
authority before production use.

## References

- Vietnam Decision 02/QĐ-TWPCTT (18 Feb 2020), handbook for building disaster
  response plans by disaster risk level:
  <https://thuvienphapluat.vn/van-ban/Tai-nguyen-Moi-truong/Quyet-dinh-02-QD-TWPCTT-2020-So-tay-huong-dan-xay-dung-phuong-an-ung-pho-thien-tai-447154.aspx>
- OASIS Common Alerting Protocol 1.2:
  <https://docs.oasis-open.org/emergency/cap/v1.2/CAP-v1.2-os.html>
- FEMA HSEEP design and development:
  <https://preptoolkit.fema.gov/web/hseep-resources/design-and-development>
- UNDRR Sendai Framework 2015–2030:
  <https://www.undrr.org/publication/sendai-framework-disaster-risk-reduction-2015-2030>
- OWASP Logging Cheat Sheet:
  <https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html>

The Vietnamese disaster-prevention legal framework and its current
administrative structure (province/commune rather than obsolete district
responsibilities) must be verified against the effective text in force at
deployment time. The implementation stores jurisdiction as data; it does not
hardcode district authority.

## Requirement traceability

| Requirement | Source / interpretation | SOS implementation | Acceptance evidence | Status |
| --- | --- | --- | --- | --- |
| One lifecycle, three phases | Decision 02 preparedness/response/recovery structure; product requirement | Event records; ticket `phase` (`prepare`/`respond`/`recover`); EOP phases; damage assessments; AAR | ticket phase validation; EOP actions; damage tests | PARTIAL — preparedness crawlers and full phase policy are not implemented |
| Local command / local forces / local equipment / local logistics | Decision 02 "four on the spot" principle | Resource registry, owner queues, local jurisdiction fields, ticket routing | resource and ticket tests | PARTIAL — measurable readiness checklists are not implemented |
| Official warning vs internal estimate | CAP 1.2 urgency/severity/certainty; product honesty rule | Existing hazard feed and public projections keep source fields; SOS AI metadata is labelled | existing hazard tests; no AI forecast was added | PARTIAL — no separate CAP alert lifecycle |
| Direct responder-to-team requests | Product requirement | `POST /v1/emergency/tickets` with explicit owner; assigned on creation | `create_ticket_verifies...`; C01–C03 simulation | IMPLEMENTED |
| Accountable single owner | Product invariant | `owner` object; pending transfer does not change owner; CAS acceptance | transfer tests; direct-collaboration simulation | IMPLEMENTED |
| Transfer / decline / accept / escalate are distinct | Product requirement | Separate endpoints and history events; escalation raises priority without transfer | domain and route tests | IMPLEMENTED |
| Delegation / split / assistance | Product requirement | `POST /:id/children` with `relation` and mandatory children | parent/child route test; simulation | IMPLEMENTED (API) |
| Dependency cycles rejected | Product requirement | DFS cycle check before write; 64-node fail-closed bound | dependency-cycle test | IMPLEMENTED |
| Forwarding loops controlled | Product requirement | Routing history + forward limit; repeated target rejected | forwarding-loop simulation | IMPLEMENTED |
| Parent cannot close over open mandatory children | Product requirement | `assert_can_close`; child scan truncation fails closed | parent-close route test | IMPLEMENTED |
| Critical ticket independent verification | Product requirement | Critical resolver cannot verify own work without admin | domain test | IMPLEMENTED |
| Resource capacity / no double booking | Product requirement; existing dispatch | Dispatch CAS reservation and compensation; ticket routing applies availability/capability hard filters | existing dispatch tests; routing test | PARTIAL — quantity-based dispatch semantics remain conservative |
| Strategy approval bound to version | Product requirement | Existing EOP four-eyes approval; approved EOP seeds tickets idempotently | EOP tests; from-EOP test | IMPLEMENTED for EOP; no new strategy engine |
| Damage records versioned and corrected, not deleted | Decision 02 recovery reporting; product requirement | `supersedes`/`superseded_by`; new version; old marked superseded | damage correction tests | IMPLEMENTED |
| Unknown damage is not zero | Product requirement | `quantity:null` + `quantity_state:"unknown"`; summary counts unknown separately | damage unknown test | IMPLEMENTED |
| AAR uses actual records | HSEEP after-action practice | Existing KPI engine plus ticket routing/ownership metrics | AAR tests; ticket metrics code | PARTIAL — no forecast-vs-actual model |
| History for material changes | OWASP logging; product P0 | Per-mutation history with actor, role, reason, previous/new owner/status, CAS version | ticket/damage tests | PARTIAL — mutable record history, not append-only ledger |
| Replay has no live side effects | Product requirement | No replay endpoint was added; historical reads are read-only | architecture review | NOT IMPLEMENTED |
| AI cannot approve itself or execute unsafe work | Product safety requirement | Existing EOP AI proposals require human approval; ticket state machine has no AI path | EOP/HITL tests | IMPLEMENTED for existing AI surface |
| Citizen cannot read internal tickets | Product requirement | Ticket/damage reads require `emergency:write`; volunteers denied | volunteer-read test | IMPLEMENTED at role level; org isolation remains blocked |
| Notifications distinguish sent/delivered/acknowledged | Product requirement | Ticket acknowledgement is explicit; no delivery claim is made | API design review | PARTIAL — provider not integrated |

## Business invariants added to the ticket domain

1. A ticket that requires a primary owner always has exactly one `owner`.
2. A transfer request never clears the current owner; only acceptance changes
   it, and acceptance is a single conditional record write.
3. A resolved critical ticket cannot be verified by the actor who resolved it
   unless that actor is a platform admin.
4. A ticket cannot start while an execution dependency is not terminal.
5. A parent cannot close while a mandatory child or execution dependency is
   open; a truncated child scan fails closed.
6. Closing a parent never closes children implicitly.
7. Reopening clears current resolution/verification fields but preserves the
   complete history, including the previous closed period.
8. Duplicate create retries with the same client request id return the existing
   ticket rather than creating a second unit of work.
9. Damage correction creates a new version; the previous verified quantity is
   never overwritten or deleted.
10. Unknown damage quantity/value remains unknown in storage and aggregation.

## Explicit non-claims

- This implementation does **not** claim formal compliance with Decision
  02/QĐ-TWPCTT or any other legal instrument.
- The AAR score is an engineering KPI, not an official performance rating or
  individual blame score.
- Routing suggestions are deterministic eligibility filters plus a heuristic
  ranking; they are not a proven global optimum.
- The simulation in `domain/tickets.rs` is a domain interaction test, not a
  field exercise or a substitute for HSEEP validation.
