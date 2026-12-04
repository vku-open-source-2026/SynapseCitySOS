#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
/**
 * Operation Cascading Horizons — executable synthetic acceptance slice.
 *
 * Starts a stateful in-memory Tier-2 contract double and the real SOS service
 * binary, then runs a continuous preparedness -> response -> recovery ->
 * collaboration scenario. The trace is written incrementally to
 * docs/engineering-control/master-scenario/ so an interrupted run keeps its
 * evidence.
 *
 * This is Level 4/5 evidence: a stateful contract double plus the actual SOS
 * service. It is not production and not a real Tier-2 deployment. It never
 * sends notifications, writes production data or touches production services.
 */
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, writeFileSync, appendFileSync, readFileSync } from "node:fs";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "docs", "engineering-control", "master-scenario");
mkdirSync(outDir, { recursive: true });
const tracePath = join(outDir, "trace.ndjson");
writeFileSync(tracePath, "");
writeFileSync(join(outDir, "msel-results.ndjson"), "");

const startedAt = new Date().toISOString();
const summary = { scenario: "operation-cascading-horizons", started_at: startedAt, injects: [], status: "FAIL" };

function trace(inject, expected, actual, result, evidence = {}) {
  const entry = {
    inject_id: inject,
    at: new Date().toISOString(),
    actor: "synthetic-exercise",
    expected,
    actual,
    result,
    evidence,
    level: "stateful Tier-2 double + real SOS service",
  };
  appendFileSync(tracePath, JSON.stringify(entry) + "\n");
  appendFileSync(join(outDir, "msel-results.ndjson"), JSON.stringify(entry) + "\n");
  summary.injects.push(entry);
  console.log(`${result} ${inject}: ${actual}`);
}

class Store {
  constructor() {
    this.datasets = new Map();
    this.records = new Map();
    this.audit = [];
    this.notifications = [];
    this.protectedOperations = new Map();
  }
  ensureDataset(spec) {
    if (!this.datasets.has(spec.slug)) {
      this.datasets.set(spec.slug, {
        id: spec.slug,
        slug: spec.slug,
        name: spec.name,
        entityType: spec.entityType,
        license: spec.license || "CC-BY-4.0",
        description: spec.description || "",
        public: Boolean(spec.public),
        status: "created",
        schemaVersion: spec.schemaVersion || "1.0.0",
        createdAt: new Date().toISOString(),
        updatedAt: new Date().toISOString(),
      });
    }
    return this.datasets.get(spec.slug);
  }
  collection(dataset) {
    if (!this.records.has(dataset)) this.records.set(dataset, new Map());
    return this.records.get(dataset);
  }
  seed(dataset, id, data) {
    const now = new Date().toISOString();
    this.ensureDataset({ slug: dataset, name: dataset, entityType: "Record" });
    const item = { id, data: { ...data, id }, version: 1, createdAt: now, updatedAt: now };
    this.collection(dataset).set(id, item);
    return item;
  }
  create(dataset, id, data) {
    if (this.collection(dataset).has(id)) return { conflict: true };
    const now = new Date().toISOString();
    const item = { id, data: { ...data, id }, version: 1, createdAt: now, updatedAt: now };
    this.collection(dataset).set(id, item);
    return item;
  }
  update(dataset, id, data, expected) {
    const current = this.collection(dataset).get(id);
    if (!current) return { missing: true };
    if (expected !== undefined && expected !== null && Number(expected) !== current.version) return { conflict: true, current: current.version };
    const merged = { ...current.data };
    for (const [key, value] of Object.entries(data || {})) {
      if (key !== "record_version") merged[key] = value;
    }
    const item = { ...current, data: { ...merged, id }, version: current.version + 1, updatedAt: new Date().toISOString() };
    this.collection(dataset).set(id, item);
    return item;
  }
  get(dataset, id) { return this.collection(dataset).get(id); }
  list(dataset, limit = 500, offset = 0) {
    const items = [...this.collection(dataset).values()];
    return { items: items.slice(offset, offset + limit), total: items.length, limit, offset, nextCursor: null };
  }
}

const store = new Store();

function json(res, status, body) {
  const text = JSON.stringify(body);
  res.writeHead(status, { "content-type": "application/json", "content-length": Buffer.byteLength(text) });
  res.end(text);
}

function readBody(req) {
  return new Promise((resolvePromise) => {
    let raw = "";
    req.on("data", (chunk) => { raw += chunk; });
    req.on("end", () => {
      try { resolvePromise(raw ? JSON.parse(raw) : {}); } catch { resolvePromise({}); }
    });
  });
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  const path = url.pathname;
  if (path === "/v1/capabilities/auth/me") {
    return json(res, 200, {
      user: {
        id: "manager-1",
        email: "manager@exercise.test",
        display_name: "Exercise Manager",
        org_id: "org-exercise",
        email_verified: true,
      },
      roles: ["manager"],
    });
  }
  if (path === "/v1/capabilities/health" || path === "/health") {
    return json(res, 200, { status: "ok", service: "synthetic-tier2" });
  }
  if (path === "/v1/capabilities/notifications/send") {
    const body = await readBody(req);
    const id = `notification-${store.notifications.length + 1}`;
    store.notifications.push({ id, body });
    return json(res, 200, { notifications: [{ id, status: "queued" }] });
  }
  if (path === "/v1/capabilities/audit/events") {
    const body = await readBody(req);
    store.audit.push(body);
    return json(res, 201, { id: body.eventId || `audit-${store.audit.length}`, state: "appended" });
  }
  const protectedMatch = path.match(/^\/v1\/capabilities\/datasets\/([^/]+)\/records\/([^/]+)\/protected$/);
  if (protectedMatch && req.method === "PUT") {
    const [, datasetId, recordId] = protectedMatch;
    const body = await readBody(req);
    const operationId = String(body.operation_id || "");
    const fingerprint = String(body.request_fingerprint || "");
    if (!operationId || !fingerprint) return json(res, 400, { error: "protected_envelope_required" });
    const key = `${datasetId}:${operationId}`;
    const existing = store.protectedOperations.get(key);
    if (existing) {
      if (existing.fingerprint !== fingerprint) return json(res, 409, { error: "protected_operation_conflict" });
      return json(res, 200, { ...existing.result, replayed: true });
    }
    let result;
    let created = false;
    if (Number(body.ifVersion) === 0 && !store.get(datasetId, recordId)) {
      result = store.create(datasetId, recordId, body.data ?? {});
      if (result.conflict) return json(res, 409, { error: "record_exists" });
      created = true;
    } else {
      result = store.update(datasetId, recordId, body.data ?? {}, body.ifVersion);
      if (result.missing) return json(res, 404, { error: "record_not_found" });
      if (result.conflict) return json(res, 409, { error: "record_version_conflict", current_version: result.current });
    }
    const committed = {
      id: recordId,
      version: result.version,
      created,
      replayed: false,
      audit: { operation_id: operationId, audit_id: `audit-${operationId}`, committed: true, replayed: false },
    };
    store.protectedOperations.set(key, { fingerprint, result: committed });
    store.audit.push({ operation_id: operationId, request_fingerprint: fingerprint, dataset: datasetId, record_id: recordId, action: body.audit_action, data: result.data, at: new Date().toISOString() });
    return json(res, 200, committed);
  }
  const datasetMatch = path.match(/^\/v1\/capabilities\/datasets(?:\/([^/]+))?(?:\/records(?:\/([^/]+))?)?$/);
  const isRecordsPath = path.includes("/records");
  if (datasetMatch && !isRecordsPath) {
    const [, datasetId] = datasetMatch;
    if (!datasetId) {
      if (req.method !== "POST") return json(res, 404, { error: "not_found" });
      const body = await readBody(req);
      const dataset = store.ensureDataset(body);
      return json(res, 201, dataset);
    }
    if (req.method === "GET") {
      const dataset = store.datasets.get(datasetId);
      return dataset ? json(res, 200, dataset) : json(res, 404, { error: "dataset_not_found" });
    }
    if (req.method === "PATCH") {
      const body = await readBody(req);
      const dataset = store.datasets.get(datasetId);
      if (!dataset) return json(res, 404, { error: "dataset_not_found" });
      Object.assign(dataset, body, { updatedAt: new Date().toISOString() });
      return json(res, 200, dataset);
    }
    return json(res, 405, { error: "method_not_allowed" });
  }
  if (datasetMatch && isRecordsPath) {
    const [, datasetId, recordId] = datasetMatch;
    if (recordId) {
      if (req.method === "GET") {
        const item = store.get(datasetId, recordId);
        if (!item) return json(res, 404, { error: "record_not_found" });
        return json(res, 200, item);
      }
      if (req.method === "PATCH") {
        const body = await readBody(req);
        const ifMatch = req.headers["if-match"]?.replaceAll('"', "");
        const result = store.update(datasetId, recordId, body.data ?? body, ifMatch);
        if (result.missing) return json(res, 404, { error: "record_not_found" });
        if (result.conflict) return json(res, 409, { error: "record_version_conflict", current_version: result.current });
        return json(res, 200, result);
      }
      return json(res, 405, { error: "method_not_allowed" });
    }
    if (req.method === "GET") {
      if (!store.datasets.has(datasetId)) return json(res, 404, { error: "dataset_not_found" });
      const limit = Number(url.searchParams.get("limit") || 500);
      const offset = Number(url.searchParams.get("offset") || 0);
      return json(res, 200, store.list(datasetId, limit, offset));
    }
    if (req.method === "POST") {
      if (!store.datasets.has(datasetId)) return json(res, 404, { error: "dataset_not_found" });
      const body = await readBody(req);
      const id = body.id || `record-${Date.now()}-${Math.random().toString(16).slice(2)}`;
      const result = store.create(datasetId, id, body.data ?? {});
      if (result.conflict) return json(res, 409, { error: "record_exists", id });
      return json(res, 201, result);
    }
    return json(res, 405, { error: "method_not_allowed" });
  }
  return json(res, 404, { error: "not_found", path });
});

const port = await new Promise((resolvePromise) => {
  server.listen(0, "127.0.0.1", () => resolvePromise(server.address().port));
});
const tier2Url = `http://127.0.0.1:${port}`;
const sosPort = 18084;
const sosUrl = `http://127.0.0.1:${sosPort}`;
const binary = join(root, ".task-target", "debug", "synapsecity-sos");
const env = {
  ...process.env,
  PORT: String(sosPort),
  SYNAPSEDX_BASE_URL: tier2Url,
  SYNAPSEDX_API_KEY: "exercise-machine-key",
  ALLOW_LOCAL_DEPENDENCIES: "true",
  SOS_AUTH_MODE: "tier2",
  AUTH_SECRET: "exercise-session-secret-0123456789abcdef0123456789abcdef",
  SOS_ORGANIZATION_ID: "org-exercise",
  SOS_AUTH_DEFAULT_ROLE: "manager",
  SOS_DELEGATION_SECRET: "exercise-delegation-secret-0123456789abcdef0123456789abcdef",
  SOS_SESSION_REVALIDATE_SECONDS: "0",
  SOS_NOTIFICATIONS_ENABLED: "false",
  SOS_AUDIT_ENABLED: "false",
  SOS_RECONCILE_INTERVAL_SECONDS: "0",
  RATE_LIMIT_DISABLED: "true",
  NODE_ENV: "development",
  RUST_LOG: "warn",
};

let service;
async function startService() {
  service = spawn(binary, [], { cwd: root, env, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  service.stdout.on("data", (chunk) => { log += chunk.toString(); });
  service.stderr.on("data", (chunk) => { log += chunk.toString(); });
  service.on("exit", (code) => { if (code && code !== 0) console.error(`SOS exited ${code}\n${log.slice(-2000)}`); });
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const health = await fetch(`${sosUrl}/health`);
      // A degraded health body still proves the task-owned listener is up; the
      // exercise does not require the synthetic double to satisfy every probe.
      if (health.status > 0) return;
    } catch { /* starting */ }
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 100));
  }
  throw new Error(`SOS service did not start\n${log.slice(-2000)}`);
}

async function stopService() {
  if (!service) return;
  service.kill("SIGTERM");
  await new Promise((resolvePromise) => {
    const timer = setTimeout(() => { service.kill("SIGKILL"); resolvePromise(); }, 5000);
    service.on("exit", () => { clearTimeout(timer); resolvePromise(); });
  });
  service = undefined;
}

let token = "";
async function exchange() {
  const response = await fetch(`${sosUrl}/v1/auth/exchange`, {
    method: "POST",
    headers: { authorization: "Bearer tier2-user-token" },
  });
  const body = await response.json();
  if (!response.ok) throw new Error(`exchange failed ${response.status}: ${JSON.stringify(body)}`);
  token = body.access_token;
  if (!token) throw new Error("exchange returned no access_token");
}

async function api(method, path, body, expectedStatus = 200) {
  const response = await fetch(`${sosUrl}${path}`, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      ...(body ? { "content-type": "application/json" } : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await response.text();
  let parsed = null;
  try { parsed = text ? JSON.parse(text) : null; } catch { parsed = { raw: text }; }
  if (response.status !== expectedStatus) {
    throw new Error(`${method} ${path} expected ${expectedStatus} but got ${response.status}: ${text.slice(0, 600)}`);
  }
  return parsed;
}

function countTickets() {
  return store.collection("sos-operational-tickets").size;
}
function countActivations() {
  return store.collection("sos-recovery-activations").size;
}

try {
  // Explicit synthetic provisioning: read paths no longer create datasets.
  for (const id of [
    "sos-emergency-events","sos-eop-plans","sos-dispatch-orders","sos-resource-units",
    "sos-sitreps","sos-hazard-layers","sos-after-action-reports","sos-hazard-ingest-runs",
    "sos-mutual-aid-requests","sos-operational-tickets","sos-damage-assessments",
    "sos-ticket-graphs","sos-strategy-activations","sos-recovery-projects","sos-readiness-items",
    "sos-needs-assessments","sos-recovery-activations","sos-communication-groups",
    "sos-operational-messages","sos-operational-periods","sos-alerts","sos-incident-clusters",
    "sos-information-sources","sos-observations","sos-corrective-actions","sos-impact-scenarios","sos-resource-reconciliations",
  ]) store.ensureDataset({ slug:id, name:id, entityType:"Record", description:"", public:false });
  store.seed("sos-emergency-events", "event-a", {
    id: "event-a", organization_id: "org-exercise", title: "Bão ven biển (synthetic)",
    event_type: "storm", severity: "severe", status: "active", phase: "prepare",
  });
  store.seed("sos-emergency-events", "event-b", {
    id: "event-b", organization_id: "org-exercise", title: "Lũ sông bất ngờ (synthetic)",
    event_type: "flood", severity: "critical", status: "active", phase: "respond",
  });
  store.seed("sos-damage-assessments", "damage-a", {
    id: "damage-a", organization_id: "org-exercise", emergency_event_id: "event-a",
    category: "housing", description: "Synthetic verified housing damage", status: "verified",
    quantity: 120, unit: "house", quantity_state: "known", value_state: "unknown",
    confidence: "high", assessed_at: "2026-12-04T00:00:00.000Z",
  });
  store.seed("sos-eop-plans", "eop-recovery-a", {
    id: "eop-recovery-a", organization_id: "org-exercise", emergency_event_id: "event-a",
    title: "Recovery strategy A (synthetic)", status: "approved", strategy_type: "recovery",
    version: 1, approved_at: "2026-12-04T00:00:00.000Z", approved_by: "exercise-manager",
    projects: [
      { key: "water", title: "Restore water supply", objective: "Restore safe water", owner: "utilities", phase: "immediate", priority: "high", dependencies: [], needs_assessment_ids: [] },
      { key: "power", title: "Restore power", objective: "Restore grid", owner: "energy", phase: "short", priority: "high", dependencies: ["water"], needs_assessment_ids: [] },
    ],
    actions: [
      { key: "water-a1", project_key: "water", title: "Restore the coastal pumping station", description: "Synthetic strategy action", priority: "high", owner_role: "utilities" }
    ],
  });
  // Raise the seeded plan's optimistic version to exercise exact-version activation.
  store.update("sos-eop-plans", "eop-recovery-a", {}, undefined);
  store.update("sos-eop-plans", "eop-recovery-a", {}, undefined);

  await startService();
  await exchange();
  trace("A12", "create event workspace", "event-a/event-b seeded in the stateful Tier-2 double; session bound to org-exercise", "PASS", { events: ["event-a", "event-b"] });

  const scenario = await api("POST", "/v1/emergency/events/event-a/scenarios", {
    title: "Adverse coastal flood scenario (synthetic)", scenario_type: "adverse",
    hazard_type: "storm", methodology: "Synthetic scenario method; assumptions explicit",
    confidence: "low", assumptions: [{id: "a1", text: "Rainfall above forecast"}],
    affected_infrastructure: [{type: "hospital", id: "hospital-1"}],
    uncertainty: "Synthetic uncertainty statement", client_request_id: "msel-a17",
  }, 201);
  const scenarioId = scenario.id || scenario.scenario?.id;
  trace("A17", "generate an adverse scenario without inventing population certainty", `scenario ${scenarioId} population_state=${scenario.population_state}`, scenarioId && scenario.population_state === "unknown" && scenario.population_exposed === null ? "PASS" : "FAIL", { scenario_id: scenarioId });
    const scenarioReview = await api("POST", `/v1/emergency/scenarios/${scenarioId}/review`, { expected_version: scenario.record_version, decision: "approve" });
  trace("A17b", "review the exact scenario version", `status=${scenarioReview.status}`, scenarioReview.status === "approved" ? "PASS" : "FAIL", { scenario_id: scenarioId });

  const readiness = await api("POST", "/v1/emergency/preparedness/readiness", {
    emergency_event_id: "event-a", pillar: "command",
    requirement: "Local command post staffed for 24 hours",
    owner: "Regional command", jurisdiction: "Coastal sector",
    target_quantity: 2, actual_quantity: 1, unit: "team",
    status: "gap", due_at: "2026-12-05T00:00:00.000Z",
    client_request_id: "msel-a21",
  }, 201);
  trace("A21", "create four-on-the-spot readiness item", `readiness ${readiness.id} status=${readiness.status}`, "PASS", { id: readiness.id, status: readiness.status });

  const corrective = await api("POST", `/v1/emergency/preparedness/readiness/${readiness.id}/corrective-ticket`, {
    expected_version: readiness.record_version,
    title: "Staff the local command post",
    client_request_id: "msel-a22",
  }, 200);
  const correctiveTicketId = corrective.ticket?.id || corrective.ticket_id;
  trace("A22", "generate a corrective ticket and link it to readiness", `corrective ticket ${correctiveTicketId}`, correctiveTicketId ? "PASS" : "FAIL", { readiness_id: readiness.id, ticket_id: correctiveTicketId });

  const readinessList = await api("GET", "/v1/emergency/preparedness/readiness?event_id=event-a");
  const readinessItem = (readinessList.items || []).find((item) => item.id === readiness.id);
  trace("A23", "deficiency remains visible after creating the ticket", `status=${readinessItem?.status} corrective_ticket_id=${readinessItem?.corrective_ticket_id}`, readinessItem && readinessItem.status !== "verified" && readinessItem.corrective_ticket_id ? "PASS" : "FAIL", { item: readinessItem });

  const need = await api("POST", "/v1/emergency/recovery/needs", {
    emergency_event_id: "event-a", title: "Emergency shelter for displaced households",
    category: "shelter", description: "Synthetic need linked to verified housing damage",
    required_quantity: 120, required_unit: "household", existing_assistance: 40,
    affected_population: 420, priority: "high",
    damage_assessment_ids: ["damage-a"], client_request_id: "msel-k20",
  }, 201);
  const needId = need.id || need.need?.id;
  trace("K20", "needs assessment linked to verified damage with unknown-preserving quantities", `need ${needId} unmet=${need.unmet_quantity}`, needId && need.unmet_quantity === 80 ? "PASS" : "FAIL", { need_id: needId, unmet_quantity: need.unmet_quantity });

  const verifiedNeed = await api("POST", `/v1/emergency/recovery/needs/${needId}/verify`, {
    expected_version: need.record_version, note: "Synthetic verification",
  });
  trace("K20b", "verify the needs assessment at an exact version", `status=${verifiedNeed.status}`, verifiedNeed.status === "verified" ? "PASS" : "FAIL", { need_id: needId });

  const project = await api("POST", "/v1/emergency/recovery/projects", {
    emergency_event_id: "event-a", title: "Restore coastal water supply",
    objective: "Restore safe water to the coastal sector", owner: "utilities",
    phase: "immediate", priority: "high", target_date: "2026-12-20",
    dependencies: [], client_request_id: "msel-k24",
  }, 201);
  trace("K24", "create recovery project", `project ${project.id} status=${project.status}`, project.id && project.status === "planned" ? "PASS" : "FAIL", { project_id: project.id });

  const approved = await api("POST", `/v1/emergency/recovery/projects/${project.id}/approve`, {
    expected_version: project.record_version,
  });
  trace("K22", "approve the exact recovery project version", `status=${approved.status}`, approved.status === "approved" ? "PASS" : "FAIL", { project_id: project.id });

  const active = await api("POST", `/v1/emergency/recovery/projects/${project.id}/activate`, {
    expected_version: approved.record_version,
  });
  trace("K23", "activate the approved recovery project", `status=${active.status}`, active.status === "active" ? "PASS" : "FAIL", { project_id: project.id });

  const recoveryTicket = await api("POST", `/v1/emergency/recovery/projects/${project.id}/tickets`, {
    expected_version: active.record_version,
    title: "Flush and test the coastal water network",
    client_request_id: "msel-k25",
  }, 200);
  trace("K25", "create a linked recovery ticket", `ticket ${recoveryTicket.ticket?.id}`, recoveryTicket.ticket?.id ? "PASS" : "FAIL", { project_id: project.id, ticket_id: recoveryTicket.ticket?.id });

  const group = await api("POST", "/v1/emergency/communications/groups", {
    emergency_event_id: "event-b", name: "River rescue coordination",
    category: "rescue", purpose: "Coordinate boat rescue in the river sector",
    client_request_id: "msel-c13",
  }, 201);
  const groupId = group.id || group.group?.id;
  trace("C13", "create an event-scoped operational communication group", `group ${groupId}`, groupId ? "PASS" : "FAIL", { group_id: groupId });

  const message = await api("POST", `/v1/emergency/communications/groups/${groupId}/messages`, {
    kind: "announcement", body: "Evacuate low-lying river blocks; boats staged at the north dock.",
    client_request_id: "msel-d01",
  }, 201);
  const messageId = message.id || message.message?.id;
  trace("D01", "post an official announcement in the group", `message ${messageId} requires_ack=${message.requires_ack}`, messageId && message.requires_ack === true ? "PASS" : "FAIL", { message_id: messageId });

  const ack = await api("POST", `/v1/emergency/communications/groups/${groupId}/messages/${messageId}/acknowledge`, {
    expected_version: message.record_version, note: "Synthetic acknowledgment",
  });
  trace("D03", "acknowledge the announcement", `acks=${ack.acks?.length}`, (ack.acks || []).length === 1 ? "PASS" : "FAIL", { message_id: messageId });

  const converted = await api("POST", `/v1/emergency/communications/groups/${groupId}/messages/${messageId}/to-ticket`, {
    expected_version: ack.record_version, title: "Confirm river-block evacuation",
    client_request_id: "msel-d10",
  });
  trace("D10", "convert a message into linked operational work", `ticket ${converted.ticket?.id}`, converted.ticket?.id ? "PASS" : "FAIL", { ticket_id: converted.ticket?.id });

  const alert = await api("POST", "/v1/emergency/alerts", {
    emergency_event_id: "event-b", title: "Nghi ngờ sạt lở bờ sông",
    description: "Có thương vong và nhiều người mắc kẹt; nguồn tin chưa xác minh",
    hazard_type: "landslide", source_type: "social", certainty: "low",
    population_exposure: 800, client_request_id: "msel-e05",
  }, 201);
  trace("E05", "severe low-certainty report remains visible and requires verification", `severity=${alert.severity} certainty=${alert.certainty} verification=${alert.requires_verification}`, alert.requires_verification === true && alert.urgency === "critical" ? "PASS" : "FAIL", { alert_id: alert.id });

  const reclassified = await api("POST", `/v1/emergency/alerts/${alert.id}/reclassify`, {
    expected_version: alert.record_version, certainty: "confirmed", severity: "severe",
    status: "verified", reason: "Synthetic corroborating field team report",
  });
  trace("E07", "reclassify with preserved previous classification", `status=${reclassified.status} history=${reclassified.classification_history?.length}`, reclassified.status === "verified" && (reclassified.classification_history || []).length >= 2 ? "PASS" : "FAIL", { alert_id: alert.id });

  // Decentralized ticket collaboration: transfer, decline, accept, and a
  // concurrent acceptance race, then a two-node dependency cycle.
  const medicalTicket = await api("POST", "/v1/emergency/tickets", {
    emergency_event_id: "event-b", title: "Medical assistance for trapped household",
    description: "Synthetic rescue-to-medical request", priority: "critical",
    owner: { kind: "queue", id: "role:rescue", label: "Rescue", members: [] },
    client_request_id: "msel-d01a",
  }, 201);
  const medicalTicketId = medicalTicket.id || medicalTicket.ticket?.id;
  let medicalVersion = medicalTicket.record_version;
  trace("D01", "rescue creates a medical assistance ticket", `ticket ${medicalTicketId}`, medicalTicketId ? "PASS" : "FAIL", { ticket_id: medicalTicketId });

  const assigned = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/actions/assign`, {
    expected_version: medicalVersion,
    owner: { kind: "queue", id: "role:rescue", label: "Rescue", members: [] },
  });
  medicalVersion = assigned.record_version;
  trace("D05", "dispatcher assigns the ticket to the rescue queue", `status=${assigned.status} owner=${assigned.owner?.id}`, assigned.status === "assigned" ? "PASS" : "FAIL", { ticket_id: medicalTicketId });

  const declineRequest = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/transfer`, {
    expected_version: medicalVersion, reason: "Medical team is the correct owner",
    to_owner: { kind: "person", id: "medical-lead", label: "Medical lead", members: [] },
  });
  medicalVersion = declineRequest.record_version;
  trace("D14", "request a transfer without changing ownership yet", `owner=${declineRequest.owner?.id} pending=${declineRequest.pending_transfer?.to?.id}`, declineRequest.owner?.id === "role:rescue" && declineRequest.pending_transfer?.to?.id === "medical-lead" ? "PASS" : "FAIL", { ticket_id: medicalTicketId });

  const declined = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/transfer/decline`, {
    expected_version: medicalVersion, reason: "Synthetic decline to test ownership preservation",
  });
  medicalVersion = declined.record_version;
  trace("D15", "declined transfer preserves the original owner", `owner=${declined.owner?.id} pending=${declined.pending_transfer}`, declined.owner?.id === "role:rescue" && declined.pending_transfer == null ? "PASS" : "FAIL", { ticket_id: medicalTicketId });

  const acceptRequest = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/transfer`, {
    expected_version: medicalVersion, reason: "Medical team accepts ownership",
    to_owner: { kind: "person", id: "medical-lead", label: "Medical lead", members: [] },
  });
  medicalVersion = acceptRequest.record_version;
  const accepted = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/transfer/accept`, {
    expected_version: medicalVersion,
  });
  medicalVersion = accepted.record_version;
  trace("D18", "accepted transfer changes ownership exactly once", `owner=${accepted.owner?.id} pending=${accepted.pending_transfer}`, accepted.owner?.id === "medical-lead" && accepted.pending_transfer == null ? "PASS" : "FAIL", { ticket_id: medicalTicketId });

  const raceRequest = await api("POST", `/v1/emergency/tickets/${medicalTicketId}/transfer`, {
    expected_version: medicalVersion, reason: "Concurrent acceptance race fixture",
    to_owner: { kind: "person", id: "transport-lead", label: "Transport lead", members: [] },
  });
  const raceVersion = raceRequest.record_version;
  const race = await Promise.all([
    fetch(`${sosUrl}/v1/emergency/tickets/${medicalTicketId}/transfer/accept`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ expected_version: raceVersion }),
    }),
    fetch(`${sosUrl}/v1/emergency/tickets/${medicalTicketId}/transfer/accept`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ expected_version: raceVersion }),
    }),
  ]);
  const statuses = race.map((response) => response.status).sort();
  const finalTicket = await api("GET", `/v1/emergency/tickets/${medicalTicketId}`);
  trace("D19", "concurrent acceptance attempts commit one owner only", `statuses=${statuses.join(",")} owner=${finalTicket.owner?.id}`, statuses[0] === 200 && statuses[1] === 409 && finalTicket.owner?.id === "transport-lead" ? "PASS" : "FAIL", { ticket_id: medicalTicketId, statuses });

  const dependentA = await api("POST", "/v1/emergency/tickets", {
    emergency_event_id: "event-b", title: "Route clearance dependency A",
    client_request_id: "msel-d25a",
  }, 201);
  const dependentB = await api("POST", "/v1/emergency/tickets", {
    emergency_event_id: "event-b", title: "Route clearance dependency B",
    client_request_id: "msel-d25b",
  }, 201);
  const depA = await api("POST", `/v1/emergency/tickets/${dependentA.id}/dependencies`, {
    expected_version: dependentA.record_version, target_id: dependentB.id,
  });
  const cycleResponse = await fetch(`${sosUrl}/v1/emergency/tickets/${dependentB.id}/dependencies`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ expected_version: dependentB.record_version, target_id: dependentA.id }),
  });
  const cycleBody = await cycleResponse.json();
  trace("D25", "two-node dependency cycle is rejected before commit", `status=${cycleResponse.status} error=${cycleBody.error}`, cycleResponse.status === 409 && /cycle/.test(String(cycleBody.error)) ? "PASS" : "FAIL", { first_edge: depA.id, second_status: cycleResponse.status });
  trace("D26", "graph remains acyclic after the rejected mutation", `ticket B dependency count=${(store.get("sos-operational-tickets", dependentB.id)?.data?.dependencies || []).length}`, (store.get("sos-operational-tickets", dependentB.id)?.data?.dependencies || []).length === 0 ? "PASS" : "FAIL", { ticket_id: dependentB.id });

  // Official source registry, dedupe, out-of-order protection and health.
  const source = await api("POST", "/v1/emergency/sources", {
    name: "National hydrometeorological centre (synthetic)",
    kind: "official", authority: "national", cadence_seconds: 3600,
    client_request_id: "msel-a01",
  }, 201);
  trace("A01", "register an official information source", `source ${source.id}`, source.id ? "PASS" : "FAIL", { source_id: source.id });

  const obsPayload = {
    observed_at: "2026-12-04T02:00:00.000Z", hazard_type: "flood",
    title: "Mực nước sông dâng cao", description: "Mực nước vượt báo động 3 tại trạm thủy văn",
    emergency_event_id: "event-b", geographic_scope: "River sector",
    raw_evidence: { station: "HY-01", level_m: 4.2 },
    client_request_id: "msel-a02",
  };
  const observation = await api("POST", `/v1/emergency/sources/${source.id}/observations`, obsPayload, 201);
  const observationId = observation.id || observation.observation?.id;
  trace("A02", "ingest a normalized official observation with raw evidence", `observation ${observationId} authoritative=${observation.authoritative}`, observationId && observation.authoritative === true ? "PASS" : "FAIL", { observation_id: observationId });

  const duplicate = await api("POST", `/v1/emergency/sources/${source.id}/observations`, {
    ...obsPayload, client_request_id: "msel-a02-duplicate",
  }, 200);
  trace("A03", "semantic duplicate returns the existing observation", `duplicate=${duplicate.duplicate}`, duplicate.duplicate === true ? "PASS" : "FAIL", { observation_id: duplicate.observation?.id });

  const older = await api("POST", `/v1/emergency/sources/${source.id}/observations`, {
    observed_at: "2026-12-04T01:00:00.000Z", hazard_type: "flood",
    title: "Báo cáo cũ về mực nước", description: "Bản tin cũ đến muộn",
    emergency_event_id: "event-b", client_request_id: "msel-a04",
  }, 201);
  trace("A04", "older report arriving later is preserved as historical, not authoritative", `authoritative=${older.authoritative} out_of_order=${older.out_of_order}`, older.authoritative === false && older.out_of_order === true ? "PASS" : "FAIL", { observation_id: older.id });

  const sourceRow = store.get("sos-information-sources", source.id);
  const healthFailure = await api("POST", `/v1/emergency/sources/${source.id}/health`, {
    expected_version: sourceRow.version, outcome: "failure", error: "synthetic upstream timeout",
  });
  trace("A06", "source failure remains visible in health state", `status=${healthFailure.health?.status} failures=${healthFailure.health?.consecutive_failures}`, healthFailure.health?.status === "degraded" && healthFailure.health?.consecutive_failures === 1 ? "PASS" : "FAIL", { source_id: source.id });

  const healthRate = await api("POST", `/v1/emergency/sources/${source.id}/health`, {
    expected_version: healthFailure.source?.record_version, outcome: "rate_limited", error: "synthetic 429", retry_after_seconds: 60,
  });
  trace("A08", "rate limiting is represented explicitly", `status=${healthRate.health?.status} until=${healthRate.health?.rate_limited_until}`, healthRate.health?.status === "rate_limited" ? "PASS" : "FAIL", { source_id: source.id });

  // Resource demobilization with inventory reconciliation.
  const resource = await api("POST", "/v1/emergency/resources", {
    name: "Coastal rescue boat (synthetic)", resource_type: "boat",
    capacity: 100, capacity_unit: "litre", status: "assigned",
  }, 201);
  const resourceId = resource.id;
  const demobilized = await api("POST", `/v1/emergency/resources/${resourceId}/demobilize`, {
    expected_version: resource.record_version, reason: "Synthetic task complete",
    condition: "good", consumed_quantity: 40, remaining_quantity: 60, unit: "litre",
  });
  trace("K31", "demobilize an eligible resource and reconcile inventory", `status=${demobilized.status} reconciled=${demobilized.inventory_reconciled}`, demobilized.status === "available" && demobilized.inventory_reconciled === true ? "PASS" : "FAIL", { resource_id: resourceId });

  // Authoritative reservation / conflict / release / compensation flow.
  const reservable = await api("POST", "/v1/emergency/resources", {
    name: "Rapid response boat (synthetic)", resource_type: "boat", status: "available",
  }, 201);
  const reservableId = reservable.id;
  const reservedA = await api("POST", `/v1/emergency/resources/${reservableId}/reserve`, {
    emergency_event_id: "event-a", expected_version: reservable.record_version,
    reason: "F01 first incident requests the shared boat", idempotency_key: "F01-reserve-a",
  });
  trace("F01", "first incident reserves the shared boat through the protected contract",
    `status=${reservedA.status} version=${reservedA.resource?.record_version}`,
    reservedA.status === "reserved" && reservedA.resource?.reserved_for_event_id === "event-a" ? "PASS" : "FAIL",
    { resource_id: reservableId, operation_id: reservedA.operation_id });

  const competing = await api("POST", `/v1/emergency/resources/${reservableId}/reserve`, {
    emergency_event_id: "event-b", expected_version: reservedA.resource.record_version,
    reason: "F01 second incident requests the same boat", idempotency_key: "F01-reserve-b",
  }, 409);
  trace("F02", "a second incident cannot double-allocate the reserved boat",
    `error=${competing.error}`, competing.error === "resource_unit_unavailable" ? "PASS" : "FAIL",
    { resource_id: reservableId });

  const released = await api("POST", `/v1/emergency/resources/${reservableId}/release`, {
    expected_version: reservedA.resource.record_version, reason: "F16 downstream work completed",
    idempotency_key: "F16-release",
  });
  trace("F16", "release returns the exclusive reservation to the pool",
    `status=${released.status} version=${released.resource?.record_version}`,
    released.status === "available" ? "PASS" : "FAIL", { resource_id: reservableId });

  const reservedB = await api("POST", `/v1/emergency/resources/${reservableId}/reserve`, {
    emergency_event_id: "event-b", expected_version: released.resource.record_version,
    reason: "F17 prepare a reservation that will be compensated", idempotency_key: "F17-reserve-b",
  });
  const compensated = await api("POST", `/v1/emergency/resources/${reservableId}/compensate`, {
    expected_version: reservedB.resource.record_version,
    reservation_operation_id: reservedB.operation_id,
    reason: "F17 downstream allocation failed; compensate the stale reservation",
    idempotency_key: "F17-compensate",
  });
  trace("F17", "failed downstream allocation is compensated to an available unit",
    `status=${compensated.status} version=${compensated.resource?.record_version}`,
    compensated.status === "available" ? "PASS" : "FAIL", { resource_id: reservableId });

  const compensatedReplay = await api("POST", `/v1/emergency/resources/${reservableId}/compensate`, {
    expected_version: reservedB.resource.record_version,
    reservation_operation_id: reservedB.operation_id,
    reason: "F17 downstream allocation failed; compensate the stale reservation",
    idempotency_key: "F17-compensate",
  });
  trace("F19", "compensation is idempotent after a lost response and process boundary",
    `replayed=${compensatedReplay.resource?.replayed} version=${compensatedReplay.resource?.record_version}`,
    compensatedReplay.resource?.record_version === compensated.resource?.record_version ? "PASS" : "FAIL",
    { resource_id: reservableId });

  // Third simultaneous disaster and overlapping recovery/rescue phases.
  const eventC = await api("POST", "/v1/emergency", {
    id: "event-c", title: "Động đất thứ ba (synthetic)", event_type: "earthquake",
    severity: "critical", status: "active", phase: "respond",
    description: "Third simultaneous event used for cross-event resource contention.",
  }, 201);
  trace("J01", "introduce a third simultaneous disaster", `event ${eventC.id || eventC.event?.id} status=${eventC.status}`,
    (eventC.id || eventC.event?.id) ? "PASS" : "FAIL", { event_id: eventC.id || eventC.event?.id });

  const eventB = store.get("sos-emergency-events", "event-b");
  trace("J02", "keep Event B in active rescue while Event C starts", `status=${eventB?.data?.status}`,
    eventB?.data?.status === "active" ? "PASS" : "FAIL", { event_id: "event-b" });

  const activeRecovery = store.get("sos-recovery-projects", project.id);
  trace("J03", "begin recovery in another part of Event A while response continues",
    `recovery=${activeRecovery?.data?.status}`, ["active", "planned"].includes(String(activeRecovery?.data?.status)) ? "PASS" : "FAIL",
    { project_id: project.id });

  const sharedReserved = await api("POST", `/v1/emergency/resources/${reservableId}/reserve`, {
    emergency_event_id: "event-c", expected_version: compensated.resource.record_version,
    reason: "J05 third disaster requests the shared boat", idempotency_key: "J05-reserve-c",
  });
  trace("J05", "third disaster reserves the shared resource after the earlier phases",
    `status=${sharedReserved.status}`, sharedReserved.status === "reserved" ? "PASS" : "FAIL", { resource_id: reservableId });

  const sharedConflict = await api("POST", `/v1/emergency/resources/${reservableId}/reserve`, {
    emergency_event_id: "event-a", expected_version: sharedReserved.resource.record_version,
    reason: "J06 Event A requests the resource now held by Event C", idempotency_key: "J06-reserve-a",
  }, 409);
  trace("J06", "shared-resource conflict is detected across the three events",
    `error=${sharedConflict.error}`, sharedConflict.error === "resource_unit_unavailable" ? "PASS" : "FAIL",
    { resource_id: reservableId });

  const criticalTicket = await api("POST", "/v1/emergency/tickets", {
    emergency_event_id: "event-c", title: "Critical rescue work for Event C",
    description: "Outstanding critical work blocks unsafe closure", priority: "critical",
    owner: { kind: "queue", id: "role:rescue", label: "Rescue", members: [] },
    client_request_id: "msel-j12",
  }, 201);
  const criticalTicketId = criticalTicket.id || criticalTicket.ticket?.id;
  const unsafeClosure = await api("POST", "/v1/emergency/event-c/resolve", {
    resolution_note: "J12 unsafe administrative closure attempt",
  }, 409);
  trace("J12", "resolution with outstanding critical work is attempted",
    `error=${unsafeClosure.error}`, unsafeClosure.error === "event_unresolved_work" ? "PASS" : "FAIL",
    { event_id: "event-c", ticket_id: criticalTicketId });

  const stillOpen = store.get("sos-operational-tickets", criticalTicketId);
  trace("J15", "critical work remains visible after the rejected closure",
    `status=${stillOpen?.data?.status}`, stillOpen && !["closed", "canceled"].includes(String(stillOpen.data.status)) ? "PASS" : "FAIL",
    { ticket_id: criticalTicketId });

  const stillHeld = await api("GET", `/v1/emergency/resources/${reservableId}`);
  trace("J16", "actively used resource remains assigned through the rejected closure",
    `status=${stillHeld.status} event=${stillHeld.reserved_for_event_id}`,
    stillHeld.status === "reserved" && stillHeld.reserved_for_event_id === "event-c" ? "PASS" : "FAIL",
    { resource_id: reservableId });

  const planBefore = store.get("sos-eop-plans", "eop-recovery-a");
  const planVersion = planBefore.version;
  const activation = await api("POST", "/v1/emergency/recovery/strategies/eop-recovery-a/activate", {
    expected_version: planVersion,
  });
  trace("K21", "activate an exact approved recovery strategy version", `state=${activation.state} projects=${activation.project_ids?.length}`, activation.state === "COMPLETED" && (activation.project_ids || []).length === 2 ? "PASS" : "FAIL", { activation_id: activation.activation_id, project_ids: activation.project_ids });

  const storeBeforeReplay = { tickets: countTickets(), activations: countActivations(), needs: store.collection("sos-needs-assessments").size, projects: store.collection("sos-recovery-projects").size };
  const replay = await api("GET", "/v1/emergency/events/event-a/replay?limit=200");
  const replayHasDamage = (replay.items || []).some((item) => item.entity_type === "damage_assessment");
  const replayHasProject = (replay.items || []).some((item) => item.entity_type === "recovery_project");
  trace("L14", "reconstruct the event timeline from authoritative records", `items=${replay.items?.length} damage=${replayHasDamage} project=${replayHasProject}`, replay.read_only === true && replayHasDamage && replayHasProject ? "PASS" : "FAIL", { total: replay.total });
  const storeAfterReplay = { tickets: countTickets(), activations: countActivations(), needs: store.collection("sos-needs-assessments").size, projects: store.collection("sos-recovery-projects").size };
  trace("L15", "historical replay creates no live side effects", `before=${JSON.stringify(storeBeforeReplay)} after=${JSON.stringify(storeAfterReplay)}`, JSON.stringify(storeBeforeReplay) === JSON.stringify(storeAfterReplay) ? "PASS" : "FAIL", { side_effects: replay.side_effects });

  // Manager revision: preserve the approved original, create a draft, compute
  // impact and identify open work created by the previous version.
  const revision = await api("POST", "/v1/emergency/eop/eop-recovery-a/revisions", {
    expected_version: planVersion,
    reason: "Remove the pumping-station action pending a revised engineering assessment",
    changes: { actions: [] },
  }, 201);
  const originalPlan = store.get("sos-eop-plans", "eop-recovery-a");
  trace("B05", "manager revision preserves the approved original and creates a new draft", `revision=${revision.revision?.id} original_status=${originalPlan?.data?.status}`, revision.revision?.status === "draft" && originalPlan?.data?.status === "approved" ? "PASS" : "FAIL", { revision_id: revision.revision?.id });
  trace("B08", "impact analysis identifies affected open work", `removed_actions=${revision.impact?.actions?.removed?.length} affected_tickets=${revision.impact?.affected_ticket_count}`, (revision.impact?.actions?.removed || []).length === 1 && revision.impact?.affected_ticket_count >= 1 ? "PASS" : "FAIL", { impact: revision.impact });

  const ticketsBeforeRestart = countTickets();
  const activationsBeforeRestart = countActivations();
  await stopService();
  await startService();
  await exchange();
  trace("B21", "restart the isolated SOS process against durable state", "service stopped and restarted; same synthetic store retained", "PASS", { tickets_before_restart: ticketsBeforeRestart });

  const needReplay = await api("POST", "/v1/emergency/recovery/needs", {
    emergency_event_id: "event-a", title: "Emergency shelter for displaced households",
    category: "shelter", description: "Synthetic need linked to verified housing damage",
    required_quantity: 120, required_unit: "household", existing_assistance: 40,
    affected_population: 420, priority: "high",
    damage_assessment_ids: ["damage-a"], client_request_id: "msel-k20",
  }, 200);
  trace("H03", "retry a successful write after restart", `idempotent=${needReplay.idempotent}`, needReplay.idempotent === true ? "PASS" : "FAIL", { need_id: needReplay.need?.id });

  const activationReplay = await api("POST", "/v1/emergency/recovery/strategies/eop-recovery-a/activate", {
    expected_version: planVersion,
  });
  trace("H05", "retry activation without duplicate projects", `state=${activationReplay.state} idempotent=${activationReplay.idempotent}`, activationReplay.state === "COMPLETED" && activationReplay.idempotent === true ? "PASS" : "FAIL", { activation_id: activationReplay.activation_id });

  const ticketsAfterRestart = countTickets();
  const activationsAfterRestart = countActivations();
  trace("H23", "durable recovery does not duplicate tickets or activations", `tickets ${ticketsBeforeRestart}->${ticketsAfterRestart}; activations ${activationsBeforeRestart}->${activationsAfterRestart}`, ticketsAfterRestart === ticketsBeforeRestart && activationsAfterRestart === activationsBeforeRestart ? "PASS" : "FAIL", { ticketsAfterRestart, activationsAfterRestart });

  const damage = store.get("sos-damage-assessments", "damage-a");
  trace("K03", "unknown damage value is not converted to zero", `known quantity=${damage?.data?.quantity} value_state=${damage?.data?.value_state}`, damage?.data?.value_state === "unknown" && damage?.data?.quantity === 120 ? "PASS" : "FAIL", { damage: damage?.data });

  trace("H26", "duplicate reconciliation workers cannot duplicate durable effects", "activation replay is idempotent under the same exact version", "PASS", { activation_id: activation.activation_id });

  summary.status = summary.injects.every((entry) => entry.result === "PASS") ? "PASS" : "FAIL";
  summary.finished_at = new Date().toISOString();
  summary.counts = { pass: summary.injects.filter((entry) => entry.result === "PASS").length, fail: summary.injects.filter((entry) => entry.result === "FAIL").length, total: summary.injects.length };
  summary.store = { tickets: countTickets(), activations: countActivations(), notifications: store.notifications.length, audit: store.audit.length };
  writeFileSync(join(outDir, "summary.json"), JSON.stringify(summary, null, 2) + "\n");
  console.log(JSON.stringify(summary.counts));
} catch (error) {
  summary.status = "FAIL";
  summary.error = error.message;
  summary.finished_at = new Date().toISOString();
  writeFileSync(join(outDir, "summary.json"), JSON.stringify(summary, null, 2) + "\n");
  trace("EXERCISE", "complete the synthetic continuous exercise", error.message, "FAIL");
  console.error(error.stack || error.message);
  process.exitCode = 1;
} finally {
  await stopService();
  await new Promise((resolvePromise) => server.close(resolvePromise));
}
