#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
/**
 * Temporary engineering-continuation supervisor.
 *
 * This is not a production service and must not be installed system-wide. It
 * runs one worker at a time, acquires an exclusive task lock, verifies resource
 * headroom, reads the durable engineering state, requires source/evidence
 * progress, backs off after repeated no-progress rounds, and rejects a `DONE`
 * claim while the requirement matrix still contains unfinished requirements.
 *
 * Real unattended OpenCode execution requires an explicit session id; the
 * supervisor never adds `--auto` and never changes global configuration.
 *
 * Usage:
 *   node scripts/autonomous-supervisor.mjs --opencode-session ses_...
 *   node scripts/autonomous-supervisor.mjs --fake-worker scripts/fake-worker.mjs
 *   node scripts/autonomous-supervisor.mjs --dry-run
 */
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
  closeSync,
  fsyncSync,
  statfsSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";

const DEFAULT_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function parseArgs(argv) {
  const args = {
    root: DEFAULT_ROOT,
    control: "docs/engineering-control",
    maxIterations: 1,
    maxNoProgress: 3,
    minMemMb: 3072,
    minDiskMb: 15360,
    backoffMs: 15000,
    dryRun: false,
    opencodeSession: "",
    fakeWorker: "",
    workerTimeoutMs: 30 * 60 * 1000,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const value = argv[index];
    const next = () => {
      const found = argv[++index];
      if (!found) throw new Error(`${value} requires a value`);
      return found;
    };
    switch (value) {
      case "--root": args.root = resolve(next()); break;
      case "--control": args.control = next(); break;
      case "--max-iterations": args.maxIterations = Number(next()); break;
      case "--max-no-progress": args.maxNoProgress = Number(next()); break;
      case "--min-mem-mb": args.minMemMb = Number(next()); break;
      case "--min-disk-mb": args.minDiskMb = Number(next()); break;
      case "--backoff-ms": args.backoffMs = Number(next()); break;
      case "--opencode-session": args.opencodeSession = next(); break;
      case "--fake-worker": args.fakeWorker = resolve(next()); break;
      case "--worker-timeout-ms": args.workerTimeoutMs = Number(next()); break;
      case "--dry-run": args.dryRun = true; break;
      case "--help":
        console.log("Usage: node scripts/autonomous-supervisor.mjs [--opencode-session ses_...] [--fake-worker file] [--dry-run]");
        process.exit(0);
        break;
      default:
        throw new Error(`unknown argument ${value}`);
    }
  }
  return args;
}

class SupervisorStop extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

function read(path, fallback = "") {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return fallback;
  }
}

function write(path, value) {
  const temporary = `${path}.tmp-${process.pid}`;
  const fd = openSync(temporary, "w");
  try {
    writeFileSync(fd, value);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
  renameSync(temporary, path);
}

function memAvailableMb() {
  const info = read("/proc/meminfo");
  const match = info.match(/^MemAvailable:\s+(\d+)\s+kB/m);
  return match ? Number(match[1]) / 1024 : 0;
}

function diskAvailableMb(path) {
  const stats = statfsSync(path);
  return (stats.bavail * stats.bsize) / (1024 * 1024);
}

function pidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function acquireLock(lockPath) {
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      const fd = openSync(lockPath, "wx");
      writeFileSync(fd, JSON.stringify({ pid: process.pid, started_at: new Date().toISOString() }));
      closeSync(fd);
      return () => rmSync(lockPath, { force: true });
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      let existing = {};
      try { existing = JSON.parse(read(lockPath, "{}")); } catch { /* stale/corrupt */ }
      if (pidAlive(Number(existing.pid))) {
        throw new SupervisorStop(3, `another supervisor is active (pid ${existing.pid})`);
      }
      rmSync(lockPath, { force: true });
    }
  }
  throw new SupervisorStop(3, "could not acquire the supervisor lock");
}

function rotateLog(logPath) {
  if (!existsSync(logPath)) return;
  if (statSync(logPath).size < 5 * 1024 * 1024) return;
  rmSync(`${logPath}.1`, { force: true });
  renameSync(logPath, `${logPath}.1`);
}

function appendLog(logPath, message) {
  mkdirSync(dirname(logPath), { recursive: true });
  rotateLog(logPath);
  writeFileSync(logPath, `${new Date().toISOString()} ${message}\n`, { flag: "a" });
}

function fingerprint(root, controlDir) {
  let status = "";
  try {
    status = execFileSync("git", ["-C", root, "status", "--porcelain"], { encoding: "utf8" });
  } catch {
    status = "";
  }
  // Source/evidence progress only: PROGRESS-SEQ, evidence and the Git working
  // tree. Task logs live outside the tracked paths and do not count by themselves.
  const pieces = [
    read(join(controlDir, "PROGRESS-SEQ")),
    read(join(controlDir, "TEST-EVIDENCE.ndjson")),
    read(join(controlDir, "SCENARIO-RESULTS.ndjson")),
    status,
  ];
  return createHash("sha256").update(pieces.join("\u0000")).digest("hex");
}

function rejectsDone(controlDir) {
  const matrix = read(join(controlDir, "REQUIREMENT-MATRIX.md"));
  const unfinished = /NOT_STARTED|IN_PROGRESS|IMPLEMENTED_UNVERIFIED|PARTIAL|BLOCKED/.test(matrix);
  const blockers = read(join(controlDir, "RELEASE-BLOCKERS.md"));
  const openBlocker = /BLOCKED|NOT_IMPLEMENTED|PARTIAL|UNVERIFIED/.test(blockers);
  return unfinished || openBlocker;
}

function workerPrompt() {
  return [
    "You are a fresh SynapseCitySOS engineering worker. Read docs/engineering-control/AUTONOMOUS-MASTER.md,",
    "MASTER-REQUIREMENTS.md, EXECUTION-STATE.md and RELEASE-BLOCKERS.md first.",
    "Continue the next unfinished executable requirement with actual source code and tests.",
    "Do not create another supervisor or recursive agent. Do not deploy, touch production, or run more than one heavyweight operation.",
    "Update the requirement matrix, evidence and PROGRESS-SEQ only for real progress. End only when context or a genuine blocker forces it.",
  ].join(" ");
}

function runWorker(args, logPath) {
  const command = args.fakeWorker
    ? process.execPath
    : "opencode";
  const commandArgs = args.fakeWorker
    ? [args.fakeWorker]
    : [
        "run",
        "--standalone",
        "--session",
        args.opencodeSession,
        "--prompt",
        workerPrompt(),
      ];
  appendLog(logPath, `worker start: ${command} ${commandArgs.slice(0, 4).join(" ")}`);
  return new Promise((resolvePromise) => {
    const child = spawn(command, commandArgs, {
      cwd: args.root,
      env: { ...process.env, SOS_SUPERVISOR_WORKER: "1" },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let output = "";
    const collect = (chunk) => {
      const text = chunk.toString();
      output += text;
      if (output.length > 200_000) output = output.slice(-100_000);
      appendLog(logPath, text.trimEnd().slice(0, 4000));
    };
    child.stdout.on("data", collect);
    child.stderr.on("data", collect);
    const timer = setTimeout(() => {
      appendLog(logPath, "worker timeout; terminating only the task-owned worker");
      child.kill("SIGTERM");
      setTimeout(() => child.kill("SIGKILL"), 5000).unref();
    }, args.workerTimeoutMs);
    child.on("exit", (code, signal) => {
      clearTimeout(timer);
      resolvePromise({ code: code ?? (signal ? 124 : 1), signal, output });
    });
  });
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const controlDir = join(args.root, args.control);
  const statusPath = join(controlDir, "AUTONOMOUS-STATUS");
  const progressPath = join(controlDir, "PROGRESS-SEQ");
  const logPath = join(args.root, ".task-logs", "supervisor.log");
  const lockPath = join(args.root, ".task-logs", "supervisor.lock");

  const releaseLock = acquireLock(lockPath);
  const cleanup = () => releaseLock();
  process.on("SIGINT", () => { cleanup(); process.exit(130); });
  process.on("SIGTERM", () => { cleanup(); process.exit(143); });

  try {
    const status = read(statusPath, "BLOCKED").trim();
    if (status === "DONE" && rejectsDone(controlDir)) {
      write(statusPath, "CONTINUE\n");
      throw new SupervisorStop(6, "premature DONE rejected: unfinished requirements remain");
    }
    if (["DONE", "BLOCKED", "STOP_UNSAFE"].includes(status)) {
      appendLog(logPath, `no worker: status ${status}`);
      throw new SupervisorStop(0, `status ${status} does not permit a worker`);
    }
    const mem = memAvailableMb();
    const disk = diskAvailableMb(args.root);
    if (mem < args.minMemMb || disk < args.minDiskMb) {
      write(statusPath, "WAIT_RESOURCE\n");
      appendLog(logPath, `resource gate: mem=${mem.toFixed(0)}MB disk=${disk.toFixed(0)}MB`);
      throw new SupervisorStop(5, "resource gate not met; status WAIT_RESOURCE");
    }
    if (status === "WAIT_RESOURCE" || status === "WAIT_PROVIDER") write(statusPath, "CONTINUE\n");
    if (!args.fakeWorker && !args.opencodeSession) {
      throw new SupervisorStop(2, "real unattended mode requires --opencode-session; refusing to guess a session");
    }
    if (args.dryRun) {
      appendLog(logPath, "dry run: lock, status and resource gates passed");
      console.log("dry-run ok");
      return;
    }

    let noProgress = 0;
    for (let iteration = 1; iteration <= args.maxIterations; iteration += 1) {
      const before = fingerprint(args.root, controlDir);
      const beforeSeq = Number(read(progressPath, "0").trim()) || 0;
      const result = await runWorker(args, logPath);
      const after = fingerprint(args.root, controlDir);
      const afterSeq = Number(read(progressPath, "0").trim()) || 0;
      const advanced = after !== before || afterSeq > beforeSeq;
      appendLog(logPath, `worker exit ${result.code}; progress=${advanced}; seq=${beforeSeq}->${afterSeq}`);
      if (result.code !== 0 && !advanced) {
        noProgress += 1;
      } else if (!advanced) {
        noProgress += 1;
      } else {
        noProgress = 0;
      }
      const nextStatus = read(statusPath, "CONTINUE").trim();
      if (["DONE", "BLOCKED", "STOP_UNSAFE"].includes(nextStatus)) {
        if (nextStatus === "DONE" && rejectsDone(controlDir)) {
          write(statusPath, "CONTINUE\n");
          appendLog(logPath, "premature DONE rejected; continuing");
        } else {
          appendLog(logPath, `stop: worker set ${nextStatus}`);
          break;
        }
      }
      if (noProgress >= args.maxNoProgress) {
        appendLog(logPath, `stopping after ${noProgress} no-progress rounds`);
        throw new SupervisorStop(4, "no meaningful progress; supervisor stopped");
      }
      if (iteration < args.maxIterations && noProgress > 0) {
        await delay(Math.min(args.backoffMs * 2 ** (noProgress - 1), 5 * 60 * 1000));
      }
    }
  } finally {
    cleanup();
  }
}

main().catch((error) => {
  if (error instanceof SupervisorStop) {
    console.error(error.message);
    process.exit(error.code);
  }
  console.error(error.stack || String(error));
  process.exit(1);
});
