# Hardening backlog

Non-blocking findings preserved during functional delivery. Critical security,
authorization or data-integrity defects are fixed immediately and are not
deferred here.

| ID | Area | Finding | Impact | Next action |
| --- | --- | --- | --- | --- |
| HB-01 | Tier-2 UX | Resource creation still uses the ordinary create path; protected create semantics are not exposed by the Tier-2 records route. | Registration itself is not audited as a protected operation. | Add an explicit create-only protected route with `ifVersion: 0` and an operation ledger entry. |
| HB-02 | Tier-2/3 | Dispatch approval still performs resource reserve + order assignment as two protected commits with compensation, not a single multi-document transaction. | A process crash between commits can leave a recoverable inconsistent pair. | Evaluate a generic protected batch envelope or a dedicated allocation document as the single linerization point; keep compensation durable until then. |
| HB-03 | Notifications | Resource compensation does not yet create a durable repair obligation when its own protected write fails. | Operator must reconcile manually from logs. | Persist a bounded reconciliation intent before the compensation attempt and retry with a stale-worker fence. |
| HB-04 | History | Protected history is restricted to machine/service credentials in Base; there is no product-facing admin history UI. | Auditors need a service call. | Add a DX capability for authorized manager history with pagination and redaction. |
| HB-05 | Localization | Workspace plugin strings are complete, but public/mobile journeys remain partially Vietnamese-only. | Incomplete bilingual presentation. | Finish public console and mobile dictionaries, then run the key-completeness gate. |
| HB-06 | Browser E2E | No isolated browser target was established in this environment. | UI acceptance relies on component tests. | Provision an isolated DX/SOS target without touching production and run Playwright journeys. |
| HB-07 | Legacy workflows | Some event/EOP/SITREP/AAR workflow bundles still write raw Tier-2 records. | They bypass protected audit if activated for protected domains. | Migrate each bundle to signed SOS domain actions and add a contract test that rejects raw writes. |
| HB-08 | Tamper evidence | Audit rows are append-only by convention and API restriction, but a database superuser can rewrite them. | No cryptographic tamper evidence against storage-admin compromise. | Add hash chaining or periodic signed checkpoints after the functional scope is complete. |
| HB-09 | Reconciliation | The 60-second worker is process-local and has no separate scheduler deployment. | Restart recovery depends on the service restarting. | Keep the in-process worker, document the availability assumption, or bind it to the platform scheduler. |
| HB-10 | Test environment | The generic PostgreSQL 16 image lacks PostGIS, so the full Base live suite needs the project image. | One pre-existing PostGIS test cannot run on the minimal image. | Use the project PostGIS image for full live suites; protected-contract tests already pass on plain PostgreSQL. |
