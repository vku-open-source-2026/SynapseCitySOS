#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
/**
 * Acceptance tests for the temporary continuation supervisor. Harmless fake
 * workers only: no model calls, no network, no production access.
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
  existsSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const supervisor = join(root, "scripts", "autonomous-supervisor.mjs");

function fixture() {
  const dir = mkdtempSync(join(tmpdir(), "sos-supervisor-"));
  mkdirSync(join(dir, "docs", "engineering-control"), { recursive: true });
  mkdirSync(join(dir, ".task-logs"), { recursive: true });
  const control = join(dir, "docs", "engineering-control");
  writeFileSync(join(control, "AUTONOMOUS-STATUS"), "CONTINUE\n");
  writeFileSync(join(control, "PROGRESS-SEQ"), "1\n");
  writeFileSync(join(control, "TEST-EVIDENCE.ndjson"), "");
  writeFileSync(join(control, "SCENARIO-RESULTS.ndjson"), "");
  writeFileSync(join(control, "REQUIREMENT-MATRIX.md"), "| R1 | demo | layer | change | evidence | PARTIAL | note |\n");
  writeFileSync(join(control, "RELEASE-BLOCKERS.md"), "1. demo blocker — PARTIAL\n");
  return dir;
}

function worker(dir, name, source) {
  const path = join(dir, name);
  writeFileSync(path, source);
  return path;
}

function run(dir, args) {
  return spawnSync(process.execPath, [supervisor, "--root", dir, "--control", "docs/engineering-control", "--min-mem-mb", "1", "--min-disk-mb", "1", ...args], {
    encoding: "utf8",
    timeout: 30_000,
  });
}

test("STOP_UNSAFE prevents any worker launch", () => {
  const dir = fixture();
  try {
    writeFileSync(join(dir, "docs", "engineering-control", "AUTONOMOUS-STATUS"), "STOP_UNSAFE\n");
    const marker = join(dir, "launched.txt");
    const fake = worker(dir, "mark.mjs", `import { writeFileSync } from "node:fs"; writeFileSync(${JSON.stringify(marker)}, "x");`);
    const result = run(dir, ["--fake-worker", fake]);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(existsSync(marker), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a live supervisor lock rejects a duplicate supervisor", () => {
  const dir = fixture();
  try {
    writeFileSync(join(dir, ".task-logs", "supervisor.lock"), JSON.stringify({ pid: process.pid }));
    const fake = worker(dir, "noop.mjs", "");
    const result = run(dir, ["--fake-worker", fake]);
    assert.equal(result.status, 3, result.stderr);
    assert.match(result.stderr, /another supervisor is active/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a worker that advances durable progress is accepted", () => {
  const dir = fixture();
  try {
    const fake = worker(dir, "progress.mjs", `
      import { appendFileSync, writeFileSync } from "node:fs";
      const c = "docs/engineering-control";
      writeFileSync(c + "/PROGRESS-SEQ", "2\\n");
      appendFileSync(c + "/TEST-EVIDENCE.ndjson", JSON.stringify({suite:"fake",passed:1}) + "\\n");
    `);
    const result = run(dir, ["--fake-worker", fake, "--max-iterations", "1"]);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(join(dir, "docs", "engineering-control", "PROGRESS-SEQ"), "utf8").trim(), "2");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("repeated no-progress rounds stop instead of looping forever", () => {
  const dir = fixture();
  try {
    const fake = worker(dir, "noop.mjs", "");
    const result = run(dir, ["--fake-worker", fake, "--max-iterations", "5", "--max-no-progress", "2", "--backoff-ms", "1"]);
    assert.equal(result.status, 4, result.stderr);
    assert.match(result.stderr, /no meaningful progress/);
    assert.equal(readFileSync(join(dir, "docs", "engineering-control", "PROGRESS-SEQ"), "utf8").trim(), "1");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("premature DONE is rejected while the requirement matrix is unfinished", () => {
  const dir = fixture();
  try {
    writeFileSync(join(dir, "docs", "engineering-control", "AUTONOMOUS-STATUS"), "DONE\n");
    const marker = join(dir, "launched.txt");
    const fake = worker(dir, "mark.mjs", `import { writeFileSync } from "node:fs"; writeFileSync(${JSON.stringify(marker)}, "x");`);
    const result = run(dir, ["--fake-worker", fake]);
    assert.equal(result.status, 6, result.stderr);
    assert.equal(existsSync(marker), false);
    assert.equal(readFileSync(join(dir, "docs", "engineering-control", "AUTONOMOUS-STATUS"), "utf8").trim(), "CONTINUE");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("DONE with no open blockers does not launch a worker", () => {
  const dir = fixture();
  try {
    const control = join(dir, "docs", "engineering-control");
    writeFileSync(join(control, "REQUIREMENT-MATRIX.md"), "| R1 | demo | layer | change | evidence | VERIFIED_COMPLETE | none |\n");
    writeFileSync(join(control, "RELEASE-BLOCKERS.md"), "No open blockers.\n");
    writeFileSync(join(control, "AUTONOMOUS-STATUS"), "DONE\n");
    const marker = join(dir, "launched.txt");
    const fake = worker(dir, "mark.mjs", `import { writeFileSync } from "node:fs"; writeFileSync(${JSON.stringify(marker)}, "x");`);
    const result = run(dir, ["--fake-worker", fake]);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(existsSync(marker), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("resource pressure defers heavy work and records WAIT_RESOURCE", () => {
  const dir = fixture();
  try {
    const fake = worker(dir, "noop.mjs", "");
    const result = run(dir, ["--fake-worker", fake, "--min-mem-mb", "99999999"]);
    assert.equal(result.status, 5, result.stderr);
    assert.equal(readFileSync(join(dir, "docs", "engineering-control", "AUTONOMOUS-STATUS"), "utf8").trim(), "WAIT_RESOURCE");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
