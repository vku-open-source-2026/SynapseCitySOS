<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="apps/console/public/brand/logo-lockup-dark.png">
    <img src="apps/console/public/brand/logo-lockup-light.png" width="380" alt="SynapseCity SOS">
  </picture>
</p>

<h3 align="center">Open-source Tier-3 emergency command, live hazard monitoring, and disaster response</h3>

<p align="center">
  <a href="https://github.com/vku-open-source-2026/SynapseCitySOS/actions/workflows/ci.yml"><img src="https://github.com/vku-open-source-2026/SynapseCitySOS/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/vku-open-source-2026/SynapseCitySOS/actions/workflows/release.yml"><img src="https://github.com/vku-open-source-2026/SynapseCitySOS/actions/workflows/release.yml/badge.svg" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License"></a>
  <a href="https://opendatacommons.org/licenses/pddl/1-0/"><img src="https://img.shields.io/badge/data-PDDL--1.0-brightgreen" alt="Data License"></a>
  <a href="https://sos.synapsecity.sbs/docs"><img src="https://img.shields.io/badge/ETSI-NGSI--LD%20v1.9-0EA5E9" alt="ETSI NGSI-LD v1.9"></a>
  <a href="docs/CAP_NGSI_LD.md"><img src="https://img.shields.io/badge/OASIS-CAP%201.2-F97316" alt="OASIS CAP 1.2"></a>
</p>

<p align="center">
  <a href="https://sos.synapsecity.sbs">Live Portal</a> ·
  <a href="https://sos.synapsecity.sbs/map">Live Hazard Map</a> ·
  <a href="https://sos.synapsecity.sbs/docs">API Docs</a> ·
  <a href="https://synapsedx.sbs/workspace">Command Workspace</a> ·
  <a href="https://synapsecity.sbs">Sibling App: SynapseCity</a>
</p>

---

**SynapseCitySOS** is the emergency preparedness, response, and recovery product (Tier 3) of the Synapse platform. It unifies multi-source hazard feeds (including VNDMS ingestion), live SSE hazard streaming, AI-assisted Emergency Operations Plans (EOP), responder & shelter dispatch, immutable Situation Reports (SITREPs), and After-Action Reviews (AAR) atop **SynapseDX** (`@synapsedx/capabilities`).

## Preview

| Emergency Command Portal (`sos.synapsecity.sbs`) | Live Hazard Map & AI Brief (`sos.synapsecity.sbs/map`) |
| :---: | :---: |
| ![SynapseCitySOS Landing](docs/screenshots/landing-light.png) | ![SynapseCitySOS Hazard Map](docs/screenshots/hazard-map-light.png) |

### Demo

![SynapseCitySOS Before-to-During AI + GRASP + 4-Eyes Approval & Auto Campaign Chat demo](docs/demos/synapsecitysos.gif)

Live end-to-end screen recording with real clicks, visible pointer, and step captions (`74s`, **Before → During Disaster Transition on Campaign `SOS-DN-2026-004`**):
1. **Before Disaster (`Bản tin gốc KTTV` + `21` Available Resources)** — Selects the dedicated exercise event (`Ứng phó mưa lớn & ngập lụt lưu vực sông Hàn – Hải Châu`), inspects the linked NCHMF/KTTV warning (`nchmf.gov.vn`), and filters the 21 ready Da Nang resources across all 7 capability categories (`personnel`, `vehicle`, `medical_supply`, `rescue_equipment`, `shelter`, `communications`, `food_supply`).
2. **Phase Transition (`Trước thiên tai` → `Trong thiên tai`)** — Clicks **`Kích hoạt chiến dịch diễn tập`** to activate the campaign live and unlock AI response planning.
3. **DeepSeek AI Plan + Task Breakdown + GRASP Metaheuristic (`4×` fast-forward during AI thinking)** — Submits field context (`Soạn kế hoạch ứng phó`); DeepSeek drafts the Vietnamese response plan and breaks it into 7 actionable tasks while the **GRASP** optimizer assigns compatible local Da Nang resources to all 7 tasks.
4. **Admin 1 Human-in-the-Loop Override & 4-Eyes Submission** — Demonstrates that AI is decision-support only: Admin 1 (`admin@synapsedx.sbs`) manually reassigns a resource (`Trường THPT Phan Châu Trinh`), adjusts priority, assigns task leads by username, selects chat participants, and clicks **`Gửi duyệt kế hoạch`**.
5. **Admin 2 Independent 4-Eyes Approval & Auto-Created Campaign War-Room Chat** — Admin 2 (`admin@synapsecity.sbs`) reviews the plan, enters a review note, and clicks **`Duyệt và tạo kế hoạch cùng nhóm chat`**, automatically compiling the approved **EOP**, **7 Dispatch Orders**, and a dedicated MS-Teams-style campaign chat room (**`SOS · Ứng phó mưa lớn & ngập lụt lưu vực sông Hàn – Hải Châu`**) with auto-invited members (`5`), pinned **`Tài nguyên phân bổ`** (`7`), and **`Công việc & EOP`** tabs.

Full-quality video: [synapsecitysos.mp4](docs/demos/synapsecitysos.mp4) (`1280×720`, `30 fps`) · Poster: [synapsecitysos-poster.png](docs/demos/synapsecitysos-poster.png). Recorded `2026-12-09` against the live production deployment.

## Key Features

- **Live Hazard Feeds & Spatial Search** — Flood, storm, landslide, and VNDMS feeds with radius (`near`) and GeoJSON polygon (`within`) queries.
- **Real-Time SSE Hazard Stream** — Shared Tier-2 event subscription streaming sanitized hazard snapshots and degraded-feed warnings without silent empty states.
- **AI-Grounded EOP Orchestration** — Versioned Emergency Operations Plan drafts generated via Tier-2 AI (with deterministic doctrine fallback) that compile directly into dispatch orders.
- **Responder & Shelter Dispatch** — Availability-aware unit optimizer across rescue teams, vehicles, medical supplies, equipment, and public shelters.
- **Immutable SITREPs & Automated AAR KPIs** — Delta-revisioned situation reports and weighted response/dispatch/SITREP/resource after-action scoring.
- **Native Android App & 4×3 SOS Widget** — GPS hazard radar, shelter finder, foreground SSE alerts, and home-screen emergency widget (`mobile/`).

## Architecture

<p align="center">
  <img src="docs/screenshots/architecture-light.png" width="100%" alt="SynapseCitySOS Tier-3 Emergency Command Architecture">
</p>

> **Isolated VPC & Product Boundary:** SynapseCitySOS runs in an isolated zero-inbound stack published via Tier-1 **Synapse Tunnel** (`synapseone tunnel run`), communicating with **SynapseDX (Tier 2)** for `@synapsedx/capabilities` SDK calls and scheduled KTTV/VNDMS `POST /v1/hazards/ingest` webhooks. SynapseCitySOS owns disaster and emergency operations only; municipal infrastructure belongs to its sibling product, [SynapseCity](https://github.com/vku-open-source-2026/SynapseCity) ([PRODUCT_BOUNDARY.md](PRODUCT_BOUNDARY.md)).

```mermaid
erDiagram
    sos-emergency-events ||..o{ sos-eop-plans : "emergency_event_id"
    sos-emergency-events |o..o{ sos-dispatch-orders : "emergency_event_id"
    sos-emergency-events ||..o{ sos-sitreps : "emergency_event_id"
    sos-after-action-reports }o..|| sos-emergency-events : "emergency_event_id"
    sos-hazard-layers }o..o| sos-emergency-events : "linked_event_id"
    sos-dispatch-orders }o..o| sos-resource-units : "assigned_resource_unit_id"
    sos-dispatch-orders }o..o| DX_Approval : "approval_id via DX API"
    sos-emergency-events {
        string id
        string event_type
        string status
        string started_at
    }
    sos-eop-plans {
        string id
        string emergency_event_id
        number version
        string status
    }
    sos-dispatch-orders {
        string id
        string emergency_event_id
        string assigned_resource_unit_id
        string approval_id
        array assignments
    }
    sos-resource-units {
        string id
        string resource_type
        string status
    }
    sos-sitreps {
        string id
        string emergency_event_id
        number version
        array deltas
    }
    sos-after-action-reports {
        string id
        string emergency_event_id
        string report_code
        object kpi
    }
    sos-hazard-layers {
        string id
        string event_type
        string linked_event_id
        string observed_at
    }
    DX_Approval {
        string id
        string entityId "order ID for single assignment"
        string action "dispatch.assign"
        string status
    }
```

### Data Standards and Schema Constraints

| Standard | What it defines | Role in this repository |
| --- | --- | --- |
| [CAP](https://docs.oasis-open.org/emergency/cap/v1.2/CAP-v1.2-os.html) | OASIS Common Alerting Protocol, a message format for exchanging emergency alerts. | The SOS service accepts optional CAP 1.2 JSON in the project’s `cap_alert` field on hazard writes and VNDMS ingestion. Public `HazardAlert` entities expose supplied or derived alerts as `capAlert`. [CAP profile](docs/CAP_NGSI_LD.md) · [Projection](apps/sos-service/src/routes.rs#L4601) |
| [NGSI-LD](https://www.etsi.org/deliver/etsi_gs/CIM/001_099/009/01.09.01_60/gs_CIM009v010901p.pdf) | ETSI context information model and API for entities, properties, and relationships. | The SOS service maps SynapseDX data to `EmergencyEvent`, `HazardAlert`, and `EmergencyShelter` entities through its read-only `/v1/public/ngsi-ld/v1` API. [Entity handler](apps/sos-service/src/routes.rs#L4736) |
| [SOSA](https://www.w3.org/TR/vocab-ssn/) | W3C Sensor, Observation, Sample, and Actuator vocabulary. | Reference only. The SOS JSON-LD context adds the project’s `capAlert` term to the ETSI core context. [Context handler](apps/sos-service/src/routes.rs#L477) |
| [GeoJSON](https://www.rfc-editor.org/rfc/rfc7946.html) | RFC 7946 format for geographic geometries and features. Positions put longitude before latitude. | The SOS service builds GeoJSON `Point` geometry from VNDMS records and accepts `Polygon` and `MultiPolygon` geometry for hazard area queries. [Ingest mapping](apps/sos-service/src/domain/vndms.rs#L498) · [Geometry validator](apps/sos-service/src/domain/geo.rs#L187) |

A **standard** defines shared interoperability rules. A **schema** defines a record’s fields, types, and required values. A **constraint** is a rule enforced by the system.

CAP 1.2 requires an alert scope and allows `Public`, `Restricted`, or `Private`. The SOS hazard API enforces its narrower JSON profile by accepting only `Public` for supplied alerts. [Profile schema](apps/sos-service/src/domain/cap-alert.schema.json#L8) · [API validator](apps/sos-service/src/routes.rs#L3389)

## Open Data Standards (ETSI NGSI-LD & OASIS CAP 1.2)

Public warning alerts, active emergencies, and evacuation shelters are published as linked-data entities via [**ETSI NGSI-LD v1.9**](https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.9.jsonld) combined with an [**OASIS CAP 1.2**](https://docs.oasis-open.org/emergency/cap/v1.2/CAP-v1.2-os.html) JSON alert profile ([Interactive NGSI-LD Explorer](https://sos.synapsecity.sbs/docs) · [Full Profile & Wire Spec](docs/CAP_NGSI_LD.md)):

| Standard | Entity / Artifact | Role & Key Fields | Machine-Readable Links |
| :--- | :--- | :--- | :--- |
| **ETSI NGSI-LD v1.9** | `HazardAlert` | Active/draft hydromet & disaster observations with `location` (`GeoProperty`, GeoJSON `[lng, lat]`) and embedded CAP payload | [`entities?type=HazardAlert`](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities?type=HazardAlert) |
| **OASIS CAP 1.2 (JSON)** | `HazardAlert.capAlert` | Standardized CAP message inside `JsonProperty` (`identifier`, `sender`, `sent`, `status`, `msgType`, `scope`, `info[].{category, event, urgency, severity, certainty, area, expires}`) validated on write | [`cap-alert.schema.json`](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/cap-alert.schema.json)<br>[`sos-context.jsonld`](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld) |
| **ETSI NGSI-LD v1.9** | `EmergencyEvent` · `EmergencyShelter` | Public campaign state and evacuation shelter capacity/location graph (`options=keyValues` supported) | [`entities?type=EmergencyShelter`](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities?type=EmergencyShelter&options=keyValues) |

<details>
<summary>Inspect live <code>HazardAlert</code> NGSI-LD + OASIS CAP 1.2 JSON-LD payload</summary>

```json
{
  "@context": [
    "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld"
  ],
  "id": "urn:ngsi-ld:HazardAlert:...",
  "type": "HazardAlert",
  "severity": { "type": "Property", "value": "high" },
  "capAlert": {
    "type": "JsonProperty",
    "json": {
      "identifier": "sos-f0eb3f...",
      "sender": "sos.synapsecity.sbs",
      "sent": "2026-12-09T09:00:00+00:00",
      "status": "Draft",
      "msgType": "Alert",
      "scope": "Public",
      "info": [{
        "language": "vi-VN",
        "category": ["Met"],
        "event": "TIN DỰ BÁO GIÓ MẠNH, SÓNG LỚN VÀ MƯA DÔNG TRÊN BIỂN",
        "urgency": "Unknown",
        "severity": "Unknown",
        "certainty": "Unknown"
      }]
    }
  }
}
```

</details>

## Quickstart

### 1. Query Live Hazard & Emergency Feeds (Zero Setup)

Public NGSI-LD + CAP 1.2 feeds, evacuation shelter entities, and the real-time SSE stream require no API key (self-published data under **PDDL-1.0**):

```bash
# Query HazardAlert entities (with embedded OASIS CAP 1.2 JSON profile in capAlert)
curl -sH "Accept: application/ld+json" \
  "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities?type=HazardAlert&limit=1"

# Query EmergencyShelter entities in compact keyValues format
curl -sH "Accept: application/ld+json" \
  "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities?type=EmergencyShelter&limit=3&options=keyValues"

# Fetch CAP 1.2 JSON Schema & SOS JSON-LD @context
curl -s "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/cap-alert.schema.json"
curl -s "https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld"

# Subscribe to the real-time SSE hazard stream
curl -N "https://sos.synapsecity.sbs/v1/emergency/stream/hazards"
```

### 2. Self-Host with Docker Compose (Recommended)

Requires **Docker Engine 24+** and **Docker Compose v2.24+**. Because **SynapseCitySOS** (Tier 3) runs strictly on **SynapseDX** (Tier 2) — which authenticates credentials through **SynapseOne** (Tier 1) — you need a scoped API key (`SYNAPSEDX_API_KEY`) and the Tier-2 base URL (`SYNAPSEDX_BASE_URL`):

1. **Obtain an API Key (`SYNAPSEDX_API_KEY`):**
   - Create an account-scoped Tier-1 API key (`synapseone_...`) in the SynapseOne Admin Console ([`cloud.synapseone.space`](https://cloud.synapseone.space) → **Keys**, or your self-hosted SynapseOne console) for the organization connected to your SynapseDX deployment.

2. **Configure `.env` (`SYNAPSEDX_API_KEY` & `SYNAPSEDX_BASE_URL`):**

   ```bash
   git clone https://github.com/vku-open-source-2026/SynapseCitySOS.git
   cd SynapseCitySOS
   cp .env.example .env
   ```

   Edit `.env` to set your API key and Tier-2 base URL:

   ```dotenv
   # Required for private emergency record writes, hazard ingestion & AI EOP drafts
   SYNAPSEDX_API_KEY=synapseone_<your_api_key>
   AUTH_SECRET=<generate_a_strong_random_secret>

   # Case A — Default (connect to the public SynapseDX platform):
   SYNAPSEDX_BASE_URL=https://synapsedx.sbs

   # Case B — Self-hosted SynapseDX (override the base URL):
   # Point to your self-hosted Tier-2 HTTPS gateway (or local gateway port with
   # ALLOW_LOCAL_DEPENDENCIES=true for local development)
   # SYNAPSEDX_BASE_URL=https://dx.your-domain.example
   ```

3. **Start the stack:**

   ```bash
   export SYNAPSECITYSOS_VERSION=v0.2.2     # or latest
   docker compose pull
   docker compose up -d --no-build
   curl http://127.0.0.1:8086/health
   ```

### 3. Run Locally from Source

Requires **Node.js 20+**, **Rust 1.82+**, and **Docker Compose v2.24+**:

```bash
npm ci
npm run build

# Start the SOS backend against public or self-hosted Tier-2 SynapseDX
SYNAPSEDX_BASE_URL=https://synapsedx.sbs \
SYNAPSEDX_API_KEY=synapseone_<your_api_key> \
  npm run start:service:legacy

# In a second terminal, run the public hazard map console
npm run dev --workspace=@synapsecity/sos-console
```

## Usage

### Key API Endpoints

| Method & Path | Auth & Standard | Description |
| :--- | :---: | :--- |
| `GET /v1/public/ngsi-ld/v1/entities?type=HazardAlert` | Public · NGSI-LD + CAP | Query `HazardAlert` entities with embedded OASIS CAP 1.2 JSON in `capAlert`. |
| `GET /v1/public/ngsi-ld/v1/entities?type=EmergencyShelter` | Public · NGSI-LD | Query evacuation shelters and capacities (`options=keyValues` supported). |
| `GET /v1/public/ngsi-ld/v1/cap-alert.schema.json` | Public · JSON Schema | Official JSON Schema validating `capAlert` payloads against CAP 1.2. |
| `GET /v1/public/ngsi-ld/v1/sos-context.jsonld` | Public · JSON-LD | NGSI-LD v1.9 + SOS `@context` definition (`capAlert`). |
| `GET /v1/hazards/recent?hours=24` | Public · Geo JSON | Recent non-expired flood, storm, and landslide observations for the live map. |
| `GET /v1/emergency/resources/shelters/near` | Public · Geo JSON | Nearby emergency shelters (`lat`, `lng`, `radius_m`) with capacity status. |
| `GET /v1/emergency/stream/hazards` | Public · SSE | Unbuffered Server-Sent Events stream of active hazard snapshots. |
| `POST /v1/auth/exchange` | Tier-2 Bearer | Exchange a verified SynapseDX user token for a short-lived SOS session. |
| `* /v1/emergency/{eop,dispatch,sitrep,after-action}` | SOS Bearer | Command-center workflows operated via the SynapseDX Workspace. |

Find nearby emergency shelters via cURL:

```bash
curl -s "https://sos.synapsecity.sbs/v1/emergency/resources/shelters/near?lat=16.0544&lng=108.2022&radius_m=10000"
```

### Importing Workspace Plugins into SynapseDX & Demo Seed

All emergency command center, dispatch, EOP, SITREP, AAR, responder, and volunteer work interfaces run inside the Tier-2 **SynapseDX Command Workspace** (`/workspace`) and are shipped as declarative JSON plugin bundles in [`plugins/`](plugins/README.md) (`plugins/*.plugin.json`) with backing workflow definitions in [`plugins/workflows/`](plugins/workflows/README.md).

#### 1. Validate Local Plugin Bundles

```bash
npm run plugins:check   # validate all 15 plugins/*.plugin.json bundles & checksums
npm run plugins:pins    # verify workflowRef checksum pins against plugins/workflows/*.workflow.json
```

#### 2. Import Plugins into SynapseDX (CLI or Studio UI)

- **Option A — Via the Plugin Bundle CLI:**
  Provide an organization administrator Bearer token in `SYNAPSEDX_TOKEN` (and set `SYNAPSEDX_BASE_URL` or pass `--base-url https://dx.your-domain.example` if self-hosting SynapseDX):

  ```bash
  export SYNAPSEDX_TOKEN="<your_dx_admin_bearer_token>"
  # Optional when self-hosting SynapseDX (must be a public HTTPS origin):
  export SYNAPSEDX_BASE_URL="https://synapsedx.sbs"

  # Import a single plugin bundle as a draft
  npm run plugins:import -- --file plugins/sos-command-overview.plugin.json

  # Or import every SOS plugin bundle in plugins/
  for f in plugins/*.plugin.json; do
    npm run plugins:import -- --file "$f"
  done
  ```

- **Option B — Via the SynapseDX Workspace Studio UI (Bulk Import):**
  1. Sign in as an organization administrator at [`https://synapsedx.sbs/admin/workspaces`](https://synapsedx.sbs/admin/workspaces) (or `https://<your-synapsedx-domain>/admin/workspaces`).
  2. Ensure the backing workflow artifacts from `plugins/workflows/*.workflow.json` are imported under **Admin → Workflows** (`/admin/workflows`) and bound to the organization's `synapsedx-organization` API-key credential.
  3. In **Workspace Studio**, select product **SynapseCity SOS (`sos`)** → **Builder** tab → click **Import** (or **Bulk Import**) and upload the `plugins/*.plugin.json` files.

#### 3. Publish & Install for the Organization

Imported bundles are created in **`draft`** state and are never auto-published:
1. In **Workspace Studio → Builder**, review each imported draft and click **Publish** to lock an immutable versioned snapshot.
2. Switch to the **Organization install** tab and click **Install** on each published plugin (assigning target roles: `admin`, `manager`, `operator`, `responder`, `volunteer`).
3. Emergency personnel can now access the live SOS command pages at [`/workspace?product=sos`](https://synapsedx.sbs/workspace?product=sos).

#### 4. Demo Seed

Tạo bộ dữ liệu diễn tập cho ba giai đoạn với bản tin NCHMF làm nguồn. Xem cách
nhập vào workspace diễn tập và quay video trong [hướng dẫn diễn tập](docs/DEMO_PACK.md).

```bash
npm run --silent demo:seed > sos-exercise.json
```

### Android Client & Home-Screen Widget

- **Signed APK:** <https://synapsedx.sbs/v1/capabilities/public/files/synapsecity-sos-android-0.1.2-arm64-x86_64/content>
- **GitHub Release:** [`mobile-v0.1.2`](https://github.com/vku-open-source-2026/SynapseCitySOS/releases/tag/mobile-v0.1.2) (`SHA-256: f8c6621ad94b2edc8ccdac0352d7d592458d4c6aa848722fe4362c76c7bcd584`)

Build and verify from source ([mobile/README.md](mobile/README.md)):

```bash
cd mobile
npm ci
npm run verify
npm run build:android
```

## Testing & Contributing

```bash
npm test
npm run test:public-only
(cd apps/gateway && cargo test)
```

See [CONTRIBUTING.md](CONTRIBUTING.md), [PRODUCT_BOUNDARY.md](PRODUCT_BOUNDARY.md), and [CHANGELOG.md](CHANGELOG.md) for contribution guidelines and release history.

## Public warning data

The public NGSI-LD API publishes `HazardAlert` with the CAP 1.2 JSON alert
profile in `capAlert`. See the [profile and wire examples](docs/CAP_NGSI_LD.md).

## License

The source code is licensed under the [Apache License 2.0](LICENSE).
SynapseCitySOS makes its rights in the datasets it publishes as open data
available under [ODC PDDL 1.0](https://opendatacommons.org/licenses/pddl/1.0/).
Third-party material, including NCHMF and VNDMS bulletins, is subject to the
source's terms. See [NOTICE](NOTICE) for the data notice and
[THIRD-PARTY.md](THIRD-PARTY.md) for software attributions.
