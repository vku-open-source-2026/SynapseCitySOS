# SynapseCitySOS — Tier 3 emergency operations product

SynapseCitySOS owns emergency operations. Read
[`PRODUCT_BOUNDARY.md`](PRODUCT_BOUNDARY.md) before changing code, routes, APIs
or datasets. When working in the workspace, the workspace-level
`FEATURE_BOUNDARY.md` is authoritative.

The repository is split into product parts:

- `apps/gateway`: public HTTPS API boundary and console proxy (Rust/Axum);
- `apps/sos-service`: Tier-3 emergency operations backend;
- `apps/console`: emergency operations console;
- `infra`: edge/deployment files.

## Dependency contract

- Import the Tier-2 `@synapsedx/capabilities` client from the public npm
  registry (`^0.3.0` or later). Do not use a `file:` sibling checkout or a
  vendored tarball.
- Default Tier-2 URL is `https://synapsedx.sbs`. Set `SYNAPSEDX_BASE_URL` only
  to another public HTTPS endpoint. Do not call SynapseOne, a private service
  port, localhost or a database from this repository.
- Use Tier-2 capabilities instead of local implementations: `ai/chat` for EOP
  drafts (a typed `503` when unavailable, an explicit opt-in deterministic
  fallback only), `events` for the hazard stream, `jobs`/`jobs/:id/runs` for the
  VNDMS connector status, and record versions/`If-Match` for conditional
  updates. Never add a local scheduler, poller, model client or event store.
- Persist SOS records through the Tier-2 records API. Read public projections
  through the Tier-2 publication/entity API. Queueing and persistence remain
  owned by Tiers 1 and 2.
- Do not call, import or proxy SynapseCity. A link to
  `https://synapsecity.sbs` is public navigation only.
- Do not add cross-product imports or API calls anywhere in the workspace.

## Feature ownership

Owned: hazard feeds including flood, storm, landslide and VNDMS ingestion;
emergency events and public emergency projection; EOP; dispatch and responder
assignment; emergency resource units; SITREP and deltas; AAR; live hazard SSE;
emergency command centre, phase boards and rescue operations; public
hazard/emergency map; map/geocode/AI for this product.

Emergency resource units are rescue logistics (teams, vehicles, medical
supplies, rescue equipment, shelters), not infrastructure assets. SOS must not
grow an asset registry, asset lifecycle, GIS asset map, maintenance work order,
IoT sensor management or infrastructure budget. A City asset may appear only as
an opaque `affected_asset_ids` reference on an emergency event.

Not owned: city assets, city incidents, IoT, maintenance, technician portal,
infrastructure alerts, budgets, operational reports, city users, geofences,
data ingest, public asset map and public incident reporting. Never add these
modules, routes, types or datasets here.

## Responders are resource units

SOS responders are `sos-resource-units` under `/v1/emergency/resources`. They
are not City users. Do not add `/v1/users`, read `city-users`, or resolve City
operator IDs. Dispatch assignment references an SOS resource unit under
`assigned_resource_unit_id`; `assigned_user_id` is a deprecated mirror.

Tier-3 login/session management is retired. Every `/v1/auth/*` path except
`POST /v1/auth/exchange` returns `410 workspace_moved`; exchange verifies a
Tier-2 user bearer and issues the only supported short-lived SOS session.
Login, registration, sessions and roles belong to SynapseDX. Do not add a new
local session store, password table or demo administrator path. Tokens are
accepted only from `Authorization: Bearer`, never a query string.

Internal emergency routes still require a verified principal and the
role-derived permission described below. The public projection and hazard feed
remain anonymous read surfaces.

Internal emergency routes require a session **and** a permission:
`emergency:read` for reads, `emergency:write` for event/SITREP writes,
`emergency:dispatch` for dispatch/resource/hazard mutations, and
`emergency:eop` for EOP approve/publish. Missing or insufficient permission is
`403` with a stable `error` code. Keep hazard reads and the public projection
list (`/v1/emergency/public`, `/v1/emergency/public/status`,
`/v1/emergency/public/mutual-aid/:id` (public projection only, no contact/agency/coords),
`/v1/emergency/stream/hazards`, `/v1/emergency/resources/shelters/near` (with `availability_warning`),
`/v1/hazards`, `/v1/hazards/recent`, `/v1/hazards/vndms-live`,
`/v1/hazards/ingest/status`, `/v1/hazards/geo/*`, `/v1/map/*`, `/v1/geo/*`,
`/v1/ai/*`, `/v1/sos`) unauthenticated. `POST /v1/hazards/ingest` is an
authenticated feed sink; scheduling belongs to Tier-2, not SOS.

## API namespace ownership

Owned:

```text
GET  /health, /ready
GET  /v1/sos
*    /v1/auth
*    /v1/emergency
*    /v1/emergency/eop
*    /v1/emergency/dispatch
*    /v1/emergency/resources
*    /v1/emergency/sitrep
*    /v1/emergency/after-action
*    /v1/emergency/stream/hazards
*    /v1/hazards
*    /v1/geo
*    /v1/map
*    /v1/ai
```

The gateway must return `404` with `{ "error": "not_found" }` for every foreign
City namespace before proxying: `/v1/assets*`, `/v1/incidents*`,
`/v1/maintenance*`, `/v1/iot*`, `/v1/alerts*`, `/v1/budgets*`, `/v1/reports*`,
`/v1/geofences*`, `/v1/ingest*`, `/v1/notifications*`, `/v1/public/assets*`,
`/v1/public/incidents*`. There is no `/v1/users` namespace.

## Dataset ownership

Use only `sos-*` datasets:

```text
sos-emergency-events        sos-eop-plans
sos-dispatch-orders         sos-resource-units
sos-sitreps                 sos-hazard-layers
sos-after-action-reports    sos-hazard-ingest-runs
sos-mutual-aid-requests     sos-operational-tickets
sos-damage-assessments     sos-ticket-graphs
sos-strategy-activations   sos-readiness-items
sos-recovery-projects      sos-needs-assessments
sos-recovery-activations   sos-communication-groups
sos-operational-messages   sos-operational-periods
sos-alerts                 sos-incident-clusters
sos-information-sources    sos-observations
```

Never read or write a `city-*` dataset. Keep the start-up prefix guard and its
test when adding datasets.

## Console route ownership

Tier 3 is **public presentation only** (2026-11-14 workspace contract). Keep:
`/`, `/about`, `/docs`, `/map`.

Retired work surfaces redirect to `https://synapsedx.sbs/workspace`:
`/login`, `/register`, `/workspace/**`, `/admin/**` (including
`/admin/emergency-center/**`). They return `308` from
`apps/console/nginx.conf` and `infra/nginx/`, and the root route redirects
client-side. Route modules are redirect stubs/notices — never mount a local
command-centre dashboard or login form again. `/v1/auth/*` answers
`410 workspace_moved` before auth handling, except `POST /v1/auth/exchange`.

**Release gate:** do not deploy the public-only redirects or retire the
production command-centre pages until the DX workflow binding for event/dispatch
actions is verified end to end (see `plugins/workflows/README.md`).

Work interfaces are product plugins in DX; portable bundles live in `plugins/`
with `npm run plugins:check` / `npm run plugins:test` and
`docs/PLUGIN_SYNC.md`. Pre-migration route source is archived (not built) in
`plugins/source/`.

Never add `/admin/assets*`, `/admin/incidents*`, `/admin/iot*`,
`/admin/budgets*`, `/admin/reports*`, `/admin/alerts*`, `/admin/ingest`,
`/admin/users*`, `/technician*`, `/asset/$id`, `/public/report*`,
`/public/incidents*` or `/disaster`. The public hazard map is `/map`.
`routeTree.gen.ts` must contain only owned routes.

## Commands

```bash
npm ci
npm run build
npm test
# Rust service tests (the shipped binary). Run sequentially.
(cd apps/sos-service && cargo test -- --test-threads=1)
(cd apps/gateway && cargo test)                       # Rust gateway tests
(cd apps/sos-service && cargo run)                     # SOS service (synapsecity-sos binary, as in the Dockerfile)
(cd apps/gateway && cargo run)                         # public API gateway (synapsecity-sos-gateway binary)
npm run start:service:legacy                           # legacy TS reference server (tests only; diverges from the Rust binary)
npm run start:gateway:legacy                           # legacy TS reference gateway (tests only)
npm run dev --workspace=@synapsecity/sos-console     # console dev server
docker compose up -d --build                         # production stack
```

The public map and command centre must never render an outage as "safe" or an
empty snapshot. SSE emits a named `error` event and keeps the last good
snapshot; `/health` and `/ready` report per-dependency state.

Before release, verify:

```bash
grep -rniE "assets|incidents|iot|maintenance|budgets|reports|alerts|geofences|ingest|technician" \
  README.md AGENTS.md PRODUCT_BOUNDARY.md apps/console/README.md
```

Every city-feature match must be an explicit not-owned statement or a public
navigation link. Also check that no source file imports City modules or calls
City APIs.

## Release order

1. SynapseOne and its SDK at `https://api.synapseone.space`.
2. SynapseDX capabilities SDK/API at `https://synapsedx.sbs`.
3. SynapseCitySOS at `https://sos.synapsecity.sbs`, configured with the public
   Tier-2 URL.

SynapseCitySOS does not wait for SynapseCity and must not depend on it.

## Project identity

- Team: VKU.VIC.
- Members: Ho Sy Bao Nhan; Tran Thi Thuy Duong; Vo Thanh Nam.
- Repository license: Apache-2.0. Preserve `LICENSE` and `NOTICE` in all distributions.
