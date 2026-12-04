#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
/**
 * Isolated three-tier live check: real SynapseOne Base + real SynapseDX
 * capabilities service + real SynapseCitySOS service, with a stub IAM front
 * door and an isolated PostgreSQL database. No production service is touched.
 *
 * Prerequisites: build the two Rust binaries with CARGO_TARGET_DIR=.task-target,
 * build the DX capabilities service, and provide an empty isolated PostgreSQL
 * database via LIVE_TIER_DATABASE_URL. The stub only replaces Tier-1 IAM for
 * this test; Base, DX and SOS are the real services.
 */
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, writeFileSync } from "node:fs";

const BASE_DIR = process.env.SYNAPSEONE_WORKTREE || "/root/migrated-synapse/home/phamngoclananh30032009/OLP_OSS_2026/SynapseOne-worktrees/base-protected-audit";
const DX_DIR = process.env.SYNAPSEDX_WORKTREE || "/root/migrated-synapse/home/phamngoclananh30032009/OLP_OSS_2026/SynapseDX-worktrees/platform-actions";
const SOS_DIR = process.env.SYNAPSECITYSOS_WORKTREE || "/root/migrated-synapse/home/phamngoclananh30032009/OLP_OSS_2026/SynapseCitySOS-worktrees/ticket-collab";
const LOG_DIR = process.env.LIVE_TIER_LOG_DIR || "/tmp/opencode/live-tier-logs";
mkdirSync(LOG_DIR, { recursive: true });

const ports = {
  base: Number(process.env.LIVE_TIER_BASE_PORT || 18090),
  dx: Number(process.env.LIVE_TIER_DX_PORT || 18091),
  stub: Number(process.env.LIVE_TIER_STUB_PORT || 18092),
  sos: Number(process.env.LIVE_TIER_SOS_PORT || 18093),
};
const pg = process.env.LIVE_TIER_DATABASE_URL || "postgres://verify:verify@127.0.0.1:55439/live";
const children = [];
let stub;

function log(name, data) {
  const text = data.toString();
  process.stdout.write(`[${name}] ${text}`);
}

function start(name, command, args, cwd, env) {
  const child = spawn(command, args, {
    cwd,
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.on("data", (chunk) => log(name, chunk));
  child.stderr.on("data", (chunk) => log(`${name}:err`, chunk));
  children.push(child);
  return child;
}

async function waitFor(url, name, timeoutMs = 60_000) {
  const started = Date.now();
  let last = "";
  while (Date.now() - started < timeoutMs) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(2500) });
      last = `${response.status}`;
      if (response.status > 0) return;
    } catch (error) {
      last = String(error?.message || error);
    }
    await new Promise((resolve) => setTimeout(resolve, 300));
  }
  throw new Error(`${name} did not become ready: ${last}`);
}

function stopAll() {
  for (const child of children.reverse()) {
    try { child.kill("SIGTERM"); } catch { /* ignore */ }
  }
  if (stub) try { stub.close(); } catch { /* ignore */ }
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function jsonRequest(url, options = {}) {
  const response = await fetch(url, {
    ...options,
    headers: { "content-type": "application/json", ...(options.headers || {}) },
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
  });
  const text = await response.text();
  let body = null;
  try { body = text ? JSON.parse(text) : null; } catch { body = { raw: text }; }
  return { status: response.status, body };
}

try {
  // Stub IAM + Base front door. It injects the trusted gateway headers that
  // the real edge would add after credential verification.
  stub = createServer(async (req, res) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (url.pathname === "/v1/auth/verify") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({
        type: "apikey",
        account_id: "acct-live",
        org: "org-live",
        scopes: ["*"],
      }));
      return;
    }
    if (url.pathname === "/v1/auth/me") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({
        user: {
          id: "service-live",
          email: "service@live.test",
          display_name: "Live Service",
          org_id: "org-live",
          email_verified: true,
        },
        scopes: ["*"],
      }));
      return;
    }
    if (!url.pathname.startsWith("/v1/base")) {
      res.writeHead(404, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: "not_found", path: url.pathname }));
      return;
    }
    let raw = "";
    for await (const chunk of req) raw += chunk;
    const headers = { ...req.headers };
    delete headers.host;
    delete headers["content-length"];
    delete headers["x-synapseone-user"];
    headers["x-synapseone-kind"] = "apikey";
    headers["x-synapseone-account"] = "acct-live";
    if (!headers["x-synapseone-org"]) headers["x-synapseone-org"] = "org-live";
    const upstream = await fetch(`http://127.0.0.1:${ports.base}${url.pathname}${url.search}`, {
      method: req.method,
      headers,
      body: ["GET", "HEAD"].includes(req.method) ? undefined : raw,
    });
    const text = await upstream.text();
    res.writeHead(upstream.status, { "content-type": upstream.headers.get("content-type") || "application/json" });
    res.end(text);
  });
  await new Promise((resolve) => stub.listen(ports.stub, "127.0.0.1", resolve));

  start("base", process.env.SYNAPSEONE_BASE_BINARY || `${BASE_DIR}/.task-target/debug/synapseone-base`, [], `${BASE_DIR}/apps/base-service`, {
    PORT: String(ports.base),
    NODE_ENV: "development",
    DATABASE_URL: pg,
    DATABASE_DIRECT_URL: pg,
    AUDIT_TRAIL: "false",
    BASE_OUTBOX_RELAY_MS: "60000",
  });
  await waitFor(`http://127.0.0.1:${ports.base}/health`, "base");

  start("dx", "node", ["dist/src/server.js"], `${DX_DIR}/apps/capabilities-service`, {
    PORT: String(ports.dx),
    NODE_ENV: "development",
    ALLOW_LOCAL_DEPENDENCIES: "true",
    SYNAPSEONE_BASE_URL: `http://127.0.0.1:${ports.stub}`,
    SYNAPSEONE_API_KEY: "live-service-key",
    SYNAPSEDX_AUTH_MODE: "required",
    SYNAPSEDX_PUBLIC_URL: `http://127.0.0.1:${ports.dx}`,
    SYNAPSEDX_AUTH_ORG_SLUG: "org-live",
    SYNAPSEDX_RESOLVE_ORG_ADMIN: "false",
    SYNAPSEONE_TENANT: "org-live",
    SYNAPSEDX_KTTV_SCHEDULE_ENABLED: "false",
    SYNAPSEDX_CORS_ORIGINS: `http://127.0.0.1:${ports.sos}`,
    SYNAPSEDX_IDEMPOTENCY_ENABLED: "false",
  });
  await waitFor(`http://127.0.0.1:${ports.dx}/v1/capabilities/health`, "dx");

  const token = "live-user-token";
  const createDataset = await jsonRequest(`http://127.0.0.1:${ports.dx}/v1/capabilities/datasets`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}` },
    body: {
      slug: "sos-resource-units",
      name: "Live SOS resource units",
      entityType: "ResourceUnit",
      license: "CC-BY-4.0",
      public: false,
      schemaVersion: "1.0.0",
    },
  });
  assert([200, 201].includes(createDataset.status) || createDataset.body?.error?.code === "dataset_exists", `dataset create failed: ${JSON.stringify(createDataset.body)}`);

  const created = await jsonRequest(`http://127.0.0.1:${ports.dx}/v1/capabilities/datasets/sos-resource-units/records/live-boat-1/protected`, {
    method: "PUT",
    headers: {
      authorization: `Bearer ${token}`,
      "x-synapseone-product": "synapsecitysos",
      "x-synapseone-actor": "human-live-1",
      "x-synapseone-org": "org-live",
    },
    body: {
      data: { id: "live-boat-1", name: "Live boat", resource_type: "boat", status: "available" },
      ifVersion: 0,
      operation_id: "live-create-1",
      request_fingerprint: "sha256:live-create-1",
      audit_action: "resource.create",
    },
  });
  assert(created.status === 200 && created.body.version === 1, `protected record create failed: ${created.status} ${JSON.stringify(created.body)}`);

  const payload = {
    data: { status: "reserved" },
    ifVersion: 1,
    operation_id: "live-op-1",
    request_fingerprint: "sha256:live-1",
    audit_action: "resource.reserve",
  };
  const headers = {
    authorization: `Bearer ${token}`,
    "x-synapseone-product": "synapsecitysos",
    "x-synapseone-actor": "human-live-1",
    "x-synapseone-org": "org-live",
  };
  const first = await jsonRequest(`http://127.0.0.1:${ports.dx}/v1/capabilities/datasets/sos-resource-units/records/live-boat-1/protected`, {
    method: "PUT", headers, body: payload,
  });
  assert(first.status === 200, `protected write failed: ${first.status} ${JSON.stringify(first.body)}`);
  assert(first.body.replayed === false && first.body.version === 2, `unexpected first outcome ${JSON.stringify(first.body)}`);

  const replay = await jsonRequest(`http://127.0.0.1:${ports.dx}/v1/capabilities/datasets/sos-resource-units/records/live-boat-1/protected`, {
    method: "PUT", headers, body: payload,
  });
  assert(replay.status === 200 && replay.body.replayed === true && replay.body.version === 2, `replay failed ${JSON.stringify(replay.body)}`);

  const conflict = await jsonRequest(`http://127.0.0.1:${ports.dx}/v1/capabilities/datasets/sos-resource-units/records/live-boat-1/protected`, {
    method: "PUT", headers,
    body: { ...payload, ifVersion: 2, request_fingerprint: "sha256:different" },
  });
  assert(conflict.status === 409, `conflicting fingerprint should be 409, got ${conflict.status} ${JSON.stringify(conflict.body)}`);

  // Verify the authoritative audit row in the isolated database through the
  // privileged Base history endpoint (machine gateway headers).
  const history = await jsonRequest(`http://127.0.0.1:${ports.base}/v1/base/collections/synapsedx_capability_records/documents/live-boat-1/protected-history`, {
    headers: {
      "x-synapseone-kind": "apikey",
      "x-synapseone-account": "acct-live",
      "x-synapseone-org": "org-live",
    },
  });
  assert(history.status === 200, `history failed: ${history.status} ${JSON.stringify(history.body)}`);
  assert((history.body.items?.length || 0) >= 1, `expected at least one audit row, got ${JSON.stringify(history.body)}`);
  assert(history.body.items[0].envelope?.actor === "human-live-1", `trusted actor missing: ${JSON.stringify(history.body.items[0].envelope)}`);

  // Real SOS service against the real DX service.
  start("sos", process.env.SYNAPSECITYSOS_BINARY || `${SOS_DIR}/.task-target/debug/synapsecity-sos`, [], `${SOS_DIR}`, {
    PORT: String(ports.sos),
    SYNAPSEDX_BASE_URL: `http://127.0.0.1:${ports.dx}`,
    SYNAPSEDX_API_KEY: "live-service-key",
    ALLOW_LOCAL_DEPENDENCIES: "true",
    SOS_AUTH_MODE: "tier2",
    AUTH_SECRET: "live-session-secret-0123456789abcdef0123456789abcdef",
    SOS_ORGANIZATION_ID: "org-live",
    SOS_AUTH_DEFAULT_ROLE: "manager",
    SOS_DELEGATION_SECRET: "live-delegation-secret-0123456789abcdef0123456789abcdef",
    SOS_SESSION_REVALIDATE_SECONDS: "0",
    SOS_NOTIFICATIONS_ENABLED: "false",
    SOS_AUDIT_ENABLED: "false",
    SOS_RECONCILE_INTERVAL_SECONDS: "0",
    RATE_LIMIT_DISABLED: "true",
    NODE_ENV: "development",
    RUST_LOG: "warn",
  });
  await waitFor(`http://127.0.0.1:${ports.sos}/health`, "sos", 90_000);

  const exchange = await jsonRequest(`http://127.0.0.1:${ports.sos}/v1/auth/exchange`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}` },
  });
  assert(exchange.status === 200 && exchange.body.access_token, `SOS exchange failed: ${exchange.status} ${JSON.stringify(exchange.body)}`);
  const sosToken = exchange.body.access_token;

  const resource = await jsonRequest(`http://127.0.0.1:${ports.sos}/v1/emergency/resources`, {
    method: "POST",
    headers: { authorization: `Bearer ${sosToken}` },
    body: { name: "SOS live boat", resource_type: "boat", status: "available" },
  });
  assert(resource.status === 201, `SOS resource create failed: ${resource.status} ${JSON.stringify(resource.body)}`);
  const sosResourceId = resource.body.id;

  const reserved = await jsonRequest(`http://127.0.0.1:${ports.sos}/v1/emergency/resources/${sosResourceId}/reserve`, {
    method: "POST",
    headers: { authorization: `Bearer ${sosToken}` },
    body: {
      emergency_event_id: "event-live-1",
      expected_version: resource.body.record_version,
      reason: "Three-tier live reservation",
      idempotency_key: "live-reserve-1",
    },
  });
  assert(reserved.status === 200, `SOS reserve failed: ${reserved.status} ${JSON.stringify(reserved.body)}`);
  assert(reserved.body.status === "reserved", `unexpected reserve body ${JSON.stringify(reserved.body)}`);

  const released = await jsonRequest(`http://127.0.0.1:${ports.sos}/v1/emergency/resources/${sosResourceId}/release`, {
    method: "POST",
    headers: { authorization: `Bearer ${sosToken}` },
    body: {
      expected_version: reserved.body.resource.record_version,
      reason: "Three-tier live release",
      idempotency_key: "live-release-1",
    },
  });
  assert(released.status === 200 && released.body.status === "available", `SOS release failed: ${released.status} ${JSON.stringify(released.body)}`);

  const sosHistory = await jsonRequest(`http://127.0.0.1:${ports.base}/v1/base/collections/synapsedx_capability_records/documents/${sosResourceId}/protected-history`, {
    headers: {
      "x-synapseone-kind": "apikey",
      "x-synapseone-account": "acct-live",
      "x-synapseone-org": "org-live",
    },
  });
  assert(sosHistory.status === 200, `SOS history failed: ${sosHistory.status}`);
  const actions = (sosHistory.body.items || []).map((item) => item.envelope?.action);
  assert(actions.includes("resource.create") && actions.includes("resource.reserve") && actions.includes("resource.release"), `missing SOS audit actions: ${JSON.stringify(actions)}`);

  const at = new Date().toISOString();
  const reconstructed = await jsonRequest(
    `http://127.0.0.1:${ports.dx}/v1/capabilities/history/reconstruct?dataset_id=sos-resource-units&at=${encodeURIComponent(at)}`,
    { headers: { authorization: `Bearer ${token}` } },
  );
  assert(reconstructed.status === 200, `history reconstruction failed: ${reconstructed.status} ${JSON.stringify(reconstructed.body)}`);
  assert(
    (reconstructed.body.items || []).some((item) => item.id === sosResourceId),
    `reconstructed snapshot is missing the SOS resource: ${JSON.stringify(reconstructed.body)}`,
  );

  const chain = await jsonRequest(`http://127.0.0.1:${ports.base}/v1/base/collections/synapsedx_capability_records/protected-audit/verify`, {
    headers: {
      "x-synapseone-kind": "apikey",
      "x-synapseone-account": "acct-live",
      "x-synapseone-org": "org-live",
    },
  });
  assert(chain.status === 200, `chain verification failed: ${chain.status}`);
  assert(chain.body.verification?.valid === true, `chain invalid: ${JSON.stringify(chain.body)}`);

  writeFileSync(`${LOG_DIR}/result.json`, JSON.stringify({
    ok: true,
    base: ports.base,
    dx: ports.dx,
    sos: ports.sos,
    protected_history: history.body.items.length,
    sos_history_actions: actions,
    audit_chain_entries: chain.body.verification.entries,
    audit_chain_valid: chain.body.verification.valid,
    reconstructed_items: reconstructed.body.items.length,
  }, null, 2));
  console.log(JSON.stringify({ ok: true, sos_history_actions: actions }));
} catch (error) {
  writeFileSync(`${LOG_DIR}/result.json`, JSON.stringify({ ok: false, error: String(error?.stack || error) }, null, 2));
  console.error(error);
  process.exitCode = 1;
} finally {
  stopAll();
  await new Promise((resolve) => setTimeout(resolve, 500));
}
