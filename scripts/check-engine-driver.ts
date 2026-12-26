import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import { stripVTControlCharacters } from "node:util";
import { createInterface } from "node:readline";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const wrapper = fileURLToPath(new URL("check-engine-command.py", import.meta.url));
export const digest = (bytes: string | Buffer) => createHash("sha256").update(bytes).digest("hex");
export const isVerboseEnv = (env: NodeJS.ProcessEnv | undefined = process.env) => /^(1|true|yes|on)$/i.test(String(env?.MTG_VERBOSE ?? "").trim());
export const heartbeatIntervalMs = (env: NodeJS.ProcessEnv | undefined = process.env) => { const s = env?.MTG_HEARTBEAT_SECS ? Number(env.MTG_HEARTBEAT_SECS) : 15; return Number.isFinite(s) && s > 0 ? Math.round(s * 1000) : 0; };
const NOISE_LINE = /^(?:\s*(?:Compiling|Checking|Fresh|Dirty|Updating|Locking|Downloading|Documenting|Blocking|Finished|Running|Doc-tests)\s+|test .+ \.\.\. (?:ok|ignored)\s*$|running \d+ tests?\s*$|✔ )/;

export function formatPhaseFailure(label: string, raw: string, code: number | null, signal: NodeJS.Signals | null): string {
  const dir = path.join(os.tmpdir(), "mtg-command-logs");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${new Date().toISOString().replace(/[:.]/g, "-")}-check-${label.replace(/[^A-Za-z0-9_.-]+/g, "-")}-${process.pid}.log`);
  fs.writeFileSync(file, raw, "utf8");
  for (const stale of fs.readdirSync(dir).filter(e => e.endsWith(".log")).sort().reverse().slice(50)) fs.rmSync(path.join(dir, stale), { force: true });
  const clean = stripVTControlCharacters(raw).replaceAll("\r\n", "\n").split("\n");
  const body = clean.filter(ln => !NOISE_LINE.test(ln)).join("\n").replace(/\n{3,}/g, "\n\n").trim() || clean.slice(-30).join("\n").trim();
  return `${body ? `${body}\n` : ""}--- FAILED phase ${label} (${signal ?? `exit ${code ?? 1}`}) — full log: ${file} ---\n`;
}

// This is a worktree inventory identity, not a claim that a binary contains all
// these files. Native executable build/source introspection remains required.
export function sourceIdentity(root: string) {
  const git = (...args: string[]) => {
    const result = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    if (result.status !== 0) throw new Error(`git ${args[0]} failed`);
    return result.stdout;
  };
  const gitHead = git("rev-parse", "HEAD").trim();
  const gitTree = git("rev-parse", "HEAD^{tree}").trim();
  // Fast worktree tamper fingerprint: HEAD^{tree} commits every clean tracked
  // file; --no-optional-locks avoids taking .git/index.lock; porcelain -z lists
  // every staged, unstaged, deleted, renamed or untracked path, and diff
  // --cached --raw catches index-only changes even when the working tree matches.
  const rawStatus = git("--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all");
  const stagedDiff = git("--no-optional-locks", "diff", "--cached", "--raw", "-z");
  const dirty: string[] = [];
  // Status never reports assume-unchanged (lowercase tag) or skip-worktree (S)
  // entries, so their contents are always hashed.
  for (const entry of git("--no-optional-locks", "ls-files", "-v", "-z").split("\0")) {
    const tag = entry.slice(0, 1);
    if (entry && (tag === "S" || tag !== tag.toUpperCase())) dirty.push(entry.slice(2));
  }
  const entries = rawStatus.split("\0");
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i];
    if (!entry) continue;
    const xy = entry.slice(0, 2);
    const file = entry.slice(3);
    if (file) dirty.push(file);
    // Renames/copies emit an extra NUL-terminated original path right after.
    if (xy.includes("R") || xy.includes("C")) {
      const original = entries[++i];
      if (original) dirty.push(original);
    }
  }
  const uniqueDirty = [...new Set(dirty)].sort();
  const dirtyInventory = uniqueDirty.map(name => {
    const filename = path.join(root, name);
    let stat: fs.Stats;
    try { stat = fs.lstatSync(filename); } catch { return [name, "missing"]; }
    if (stat.isSymbolicLink()) return [name, "symlink", stat.mode & 0o777, digest(fs.readlinkSync(filename))];
    if (stat.isDirectory()) return [name, "dir", stat.mode & 0o777, ""];
    return [name, "file", stat.mode & 0o777, digest(fs.readFileSync(filename))];
  });
  return {
    git_head: gitHead,
    git_tree: gitTree,
    worktree_inventory_sha256: digest(JSON.stringify({ git_tree: gitTree, status: rawStatus, staged: stagedDiff, dirty: dirtyInventory })),
    dirty_files: uniqueDirty.length,
  };
}

function executableIdentity(command: string, options: { cwd: string; env?: NodeJS.ProcessEnv }) {
  const candidates = command.includes(path.sep)
    ? [path.resolve(options.cwd, command)]
    : ((options.env ?? process.env).PATH ?? "").split(path.delimiter).map(directory => path.resolve(options.cwd, directory, command));
  for (const candidate of candidates) {
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      const filename = fs.realpathSync(candidate);
      // Multicall proxies (including rustup's cargo symlink) select behavior
      // using the invoked basename. Hash the target without invoking its name.
      return { path: candidate, resolved_path: filename, sha256: digest(fs.readFileSync(filename)) };
    } catch { /* Try the next PATH entry. */ }
  }
  throw new Error(`Executable not found: ${command}`);
}

export const ordinaryHarnesses = ["cards", "host", "mtg_catalog", "mtg_compiler", "mtg_env", "mtg_sim", "recovery", "rules"] as const;
// Every test target `cargo test --tests` builds, keyed by package: a target
// name alone could be satisfied by another package's target of that name.
export const expectedTestTargets = [
  ["mtg-catalog", "mtg_catalog"],
  ["mtg-compiler", "mtg_compiler"], ["mtg-compiler", "printed_decoder"],
  ["mtg-core-tests", "recovery"], ["mtg-core-tests", "rules"],
  ["mtg-env", "mtg_env"],
  ["mtg-server", "host"],
  ["mtg-sim", "mtg_sim"],
  ["mtg-view", "declare"],
  ["mtg-witness", "cards"],
] as const;
export const expectedTestBinaries = expectedTestTargets.map(([, target]) => target);
export const authorityExamples = ["engine::api::decision::model::Rules", "engine::player_session::PlayerSession"] as const;

const cancelSignals = ["SIGINT", "SIGTERM", "SIGHUP"] as const;
const cancelHandlers = new Set<(signal: NodeJS.Signals) => void>();
const signalDispatchers = new Map<NodeJS.Signals, () => void>();

export function onCancelSignal(handler: (signal: NodeJS.Signals) => void): () => void {
  if (cancelHandlers.size === 0) {
    for (const signal of cancelSignals) {
      const dispatch = () => {
        for (const active of [...cancelHandlers]) active(signal);
      };
      signalDispatchers.set(signal, dispatch);
      process.on(signal, dispatch);
    }
  }
  cancelHandlers.add(handler);
  return () => {
    cancelHandlers.delete(handler);
    if (cancelHandlers.size === 0) {
      for (const [signal, dispatch] of signalDispatchers) process.off(signal, dispatch);
      signalDispatchers.clear();
    }
  };
}

class CargoTestSelection {
  readonly passed = new Map<string, number>();
  readonly examples = new Set<string>();
  current = "";

  line(raw: string) {
    const line = stripVTControlCharacters(raw).trimStart();
    const ordinary = /^Running (?:unittests |tests\/).* \((?:.*\/)?([\w-]+)-[a-f0-9]+\)$/.exec(line);
    const harness = ordinary ?? /^Doc-tests (\w+)$/.exec(line);
    if (harness) {
      this.current = harness[1];
      this.passed.set(this.current, 0);
      return;
    }
    const summary = /^test result: ok\. (\d+) passed;/.exec(line);
    if (summary && this.current) {
      // A subprocess of a server test also prints a summary. The enclosing
      // libtest summary is the last one before Cargo starts the next harness.
      this.passed.set(this.current, Number(summary[1]));
    }
    if (this.current === "mtg_core") {
      const example = /^test .* - (\S+) \(line \d+\) - compile fail \.\.\. ok$/.exec(line);
      if (example) this.examples.add(example[1]);
    }
  }

  missing(label: string): string[] {
    if (label === "doc-tests") {
      const missing: string[] = authorityExamples.filter(name => !this.examples.has(name));
      if ((this.passed.get("mtg_core") ?? 0) < authorityExamples.length) missing.push("two passing core doctests");
      return missing;
    }
    return [...new Set([...ordinaryHarnesses, ...this.passed.keys()])]
      .filter(name => !this.passed.get(name));
  }
}

// Dedicated groups allow interruption to reach Cargo, test binaries and their
// descendants. No detached execution survives a normally handled cancellation.
async function child(command: string, args: string[], options: { cwd: string; env?: NodeJS.ProcessEnv; lockFd?: number; selection?: CargoTestSelection; capture?: boolean; label?: string; abortSignal?: AbortSignal }) {
  if (options.abortSignal?.aborted) return { code: 143, signal: "SIGTERM" as NodeJS.Signals, output: "", cancelled: true };
  const processChild = spawn(command, args, {
    cwd: options.cwd, env: options.env ?? process.env, detached: true,
    stdio: ["inherit", options.selection || options.capture ? "pipe" : "inherit", options.capture ? "pipe" : "inherit", ...(options.lockFd === undefined ? [] : [options.lockFd])],
  });
  const selection = options.selection;
  let captured = "";
  if (options.capture) {
    processChild.stdout?.on("data", chunk => { captured += String(chunk); });
    processChild.stderr?.on("data", chunk => { captured += String(chunk); });
  } else if (processChild.stdout && selection) processChild.stdout.pipe(process.stdout, { end: false });
  if (processChild.stdout && selection) createInterface({ input: processChild.stdout }).on("line", line => selection.line(line));
  const started = performance.now();
  const hbMs = options.capture && options.label ? heartbeatIntervalMs(options.env ?? process.env) : 0;
  const heartbeat = hbMs > 0 ? setInterval(() => { process.stderr.write(`check:engine: ${options.label} running (${Math.round((performance.now() - started) / 1000)}s)...\n`); }, hbMs) : undefined;
  let cancelledSignal: NodeJS.Signals | undefined;
  let escalation: NodeJS.Timeout | undefined;
  const killGroup = (signal: NodeJS.Signals) => {
    if (processChild.pid) {
      try { process.kill(-processChild.pid, signal); } catch (error: any) { if (error.code !== "ESRCH") throw error; }
    }
  };
  const cancel = (signal: NodeJS.Signals) => {
    cancelledSignal = signal;
    killGroup(signal);
    // Bound cancellation even when a command ignores graceful termination.
    escalation ??= setTimeout(() => killGroup("SIGKILL"), 5000);
  };
  const detachCancel = onCancelSignal(cancel);
  const onAbort = () => cancel("SIGTERM");
  options.abortSignal?.addEventListener("abort", onAbort, { once: true });
  try {
    return await new Promise<{ code: number | null; signal: NodeJS.Signals | null; output: string; cancelled: boolean }>((resolve, reject) => {
      processChild.once("error", reject);
      processChild.once("close", (code, signal) => resolve({ code: cancelledSignal ? 128 + os.constants.signals[cancelledSignal] : code, signal: cancelledSignal ?? signal, output: captured, cancelled: cancelledSignal !== undefined }));
    });
  } finally {
    clearInterval(heartbeat);
    clearTimeout(escalation);
    if (cancelledSignal) killGroup("SIGKILL");
    options.abortSignal?.removeEventListener("abort", onAbort);
    detachCancel();
  }
}

export interface MeasurementOptions {
  cwd: string;
  env?: NodeJS.ProcessEnv;
  record: (value: any) => void;
  /** The held target-lock descriptor; passed as fd 3 only to `lock` phases. */
  lockFd?: number;
  /** Recorded as `driver_command_concurrency`; 1 means the driver ran nothing alongside. */
  concurrency?: number | string;
  verbose?: boolean;
  /** Aborts this phase early when a sibling phase in the same stage fails. */
  abortSignal?: AbortSignal;
}

export interface CheckPhase {
  label: string;
  command: string;
  args: string[];
  /** Receives the held lock as fd 3 (MTG_ENGINE_LOCK_FD=3), so it may mutate the target. */
  lock?: boolean;
  /** Variables added to the caller's environment for this phase only. */
  env?: Record<string, string>;
}

// These verify the verifier against tiny fixtures/fake workers. Routine engine
// behavior checks retain the live guards below without rerunning these suites.
const harnessSelfTests: CheckPhase[] = [
  // Node strips types without checking them, so a dropped import in the gate
  // scripts only fails at run time; the tooling tests' fakes never reach some paths.
  { label: "gate-typecheck", command: "node", args: ["node_modules/typescript/bin/tsc", "-p", "scripts/tsconfig.json"] },
  { label: "tooling-tests", command: "node", args: ["--test", "scripts/check-engine-driver.test.ts", "scripts/engine-environment.test.ts"] },
  { label: "storage-safety", command: "python3", args: ["-B", "scripts/test-engine-storage.py"] },
  { label: "frozen-input-store", command: "python3", args: ["-B", "scripts/test-inputs.py"] },
  { label: "structure-tests", command: "python3", args: ["-B", "scripts/test-engine-structure.py"] },
  { label: "cache-tests", command: "python3", args: ["-B", "scripts/test-engine-cache.py"] },
  { label: "check-cached-tests", command: "python3", args: ["-B", "scripts/test-check-cached.py"] },
  { label: "deck-harness-tests", command: "python3", args: ["-B", "scripts/test-engine-decks.py"] },
  { label: "review-diff-tests", command: "python3", args: ["-B", "scripts/test-review-diff.py"] },
  { label: "archive-cut-tests", command: "python3", args: ["-B", "scripts/test-archive-cut.py"] },
  { label: "stage-deck-tests", command: "python3", args: ["-B", "scripts/test-stage-deck.py"] },
  { label: "blocker-probe-tests", command: "python3", args: ["-B", "scripts/test-blocker-probe.py"] },
  { label: "documentation-tests", command: "python3", args: ["-B", "scripts/test-check-docs.py"] },
];
const liveGuards: CheckPhase[] = [
  { label: "structure-guard", command: "python3", args: ["-B", "scripts/engine-structure-check.py"] },
  { label: "documentation-guard", command: "python3", args: ["-B", "scripts/check-docs.py"] },
  { label: "test-budget-guard", command: "python3", args: ["-B", "scripts/check-test-budget.py"] },
  // The compiler's typed archive AST is generated from the parser's TypeScript;
  // check-cached.py reruns `node scripts/generate-rust-ast.ts --check` only when its inputs change.
  { label: "generated-ast-guard", command: "python3", args: ["-B", "scripts/check-cached.py", "generated-ast"] },
  { label: "generated-step-visitor-guard", command: "node", args: ["scripts/generate-rust-step-visitor.ts", "--check"] },
  { label: "generated-field-inventory-guard", command: "node", args: ["scripts/generate-rust-field-inventory.ts", "--check"] },
  // Builds the SDK from the tracked schema export when stale (always when uncached) and
  // checks it against the client's qualification pins (packages/game-server/sdk/AGENTS.md).
  { label: "sdk-qualification-guard", command: "node", args: ["packages/game/scripts/check-sdk-qualification.mjs"] },
];
// Runs under the target lock this driver holds, so it may evict an over-budget target.
export const cachePreflight: CheckPhase = { label: "cache-preflight", command: "python3", args: ["-B", "scripts/engine-cache.py", "check"], lock: true };
// check-engine.ts runs this after the phases, pass or fail, under the same lock:
// it drops superseded incremental sessions and units, publishes external units
// to the shared seed and starts the idle reaper (docs/game-engine-development.md#storage-and-cleanup).
export const cachePrune: CheckPhase = { label: "cache-prune", command: "python3", args: ["-B", "scripts/engine-cache.py", "prune"], lock: true };

// Each worktree selects its own target (explicit CARGO_TARGET_DIR wins). Cargo
// profiles own incrementality: dev/test/quick are incremental and release is
// not, so CARGO_INCREMENTAL stays unset unless the caller chose a value: it
// changes Cargo's unit hashes, so only matching settings let the gate reuse what
// check:engine built.
// Test threads keep libtest's default 2 MiB stack, the size production threads
// get, so an inherited RUST_MIN_STACK never hides a deeper test.
// https://doc.rust-lang.org/std/thread/index.html#stack-size
export function nativeEnvironment(root: string, base: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  const selected = spawnSync("python3", ["-B", "scripts/engine-cache.py", "path"], { cwd: root, env: base, encoding: "utf8" });
  if (selected.status !== 0) throw new Error("Cannot select Cargo target; run sh scripts/engine-env.sh node scripts/engine-doctor.ts.");
  const env: NodeJS.ProcessEnv = { ...base, CARGO_TARGET_DIR: selected.stdout.trim() };
  delete env.RUST_MIN_STACK;
  return env;
}

// The advisory lock of the selected target. Worktrees with distinct targets never
// wait on each other; commands sharing one target serialize.
export function nativeLock(root: string, env: NodeJS.ProcessEnv) {
  const selected = spawnSync("python3", ["-B", "scripts/engine-cache.py", "lock"], { cwd: root, env, encoding: "utf8" });
  if (selected.status !== 0 || !path.isAbsolute(selected.stdout.trim())) throw new Error("Cannot select the Cargo target lock; run sh scripts/engine-env.sh node scripts/engine-doctor.ts.");
  return selected.stdout.trim();
}

export function pinnedRust(root: string) {
  const pin = fs.readFileSync(path.join(root, "rust-toolchain.toml"), "utf8").match(/^channel\s*=\s*"([^"]+)"/m)?.[1];
  if (!pin) throw new Error("Missing Rust channel in rust-toolchain.toml");
  const version = spawnSync("rustc", ["--version"], { encoding: "utf8" });
  if (version.status !== 0 || !version.stdout.startsWith(`rustc ${pin} `)) throw new Error(`Engine checks require pinned Rust ${pin}. Use sh scripts/engine-env.sh COMMAND.`);
  return version.stdout.trim();
}

// One feature shape for every debug Cargo command, so check, Clippy and tests
// share one compiled engine. `CHECK_SHAPE` also enables the leaf
// `mtg-witness/scenario-capture` binary so check and Clippy still cover it
// without forcing every `cargo test` run to link that 80 MB binary. A separate
// metadata-only check of the host without `testkit` keeps dead-code warnings
// visible to the production feature set.
const SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
const CHECK_SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit,mtg-witness/scenario-capture"];
// `cargo fmt --all -- --check`, rerun only when a Rust source, manifest or rustfmt changes.
const format: CheckPhase = { label: "format", command: "python3", args: ["-B", "scripts/check-cached.py", "format"] };
const productionCheck: CheckPhase = { label: "production-check", command: "cargo", args: ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"] };
const archiveAgreement: CheckPhase = { label: "archive-parser", command: "node", args: ["--test", "packages/oracle-parser/test/engine-archive-agreement.test.ts"] };
// The parser's tests run under Node type stripping, which never type-checks, so
// `tsc -p packages/oracle-parser` runs here, through check-cached.py so that
// MTG_ENGINE_GATE_NO_CACHE=1 bypasses tsc's incremental build info.
const parserTypecheck: CheckPhase = { label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"] };
// Mechanic-named variant check against the merge base with origin/main (a rise fails),
// plus the KIR variants and SDK names added and removed. It reads the test build's mtg-server.
// The client type-checks against the SDK built from the tracked schema; the
// fast gate runs it only when the SDK's inputs change, after the SDK guard.
export const clientTypecheck: CheckPhase = { label: "client-typecheck", command: "node", args: ["scripts/check-client-typecheck.ts"] };
export const reviewDiff: CheckPhase = { label: "review-diff", command: "python3", args: ["-B", "scripts/review_diff.py", "--built"] };

export const testThreads = `--test-threads=${Math.min(os.availableParallelism(), 16)}`;

export const engineCheckPlans = {
  check: {
    needsCargo: true,
    phases: [cachePreflight, ...liveGuards, format,
      { label: "rust-check", command: "cargo", args: ["check", ...CHECK_SHAPE, "--lib", "--bins", "--tests", "--examples"] },
      productionCheck],
    coverage: "Live structure/documentation/generated-AST guards and cache admission, Rust formatting, all-target workspace compilation (testkit shape), production host/simulator compilation.",
    omitted: "Clippy; all tests; parser typecheck and archive agreement; verifier harness self-tests (run check:engine:gate).",
  },
  gate: {
    needsCargo: true,
    phases: [cachePreflight, ...liveGuards, parserTypecheck, archiveAgreement, clientTypecheck, format,
      { label: "clippy", command: "cargo", args: ["clippy", ...CHECK_SHAPE, "--lib", "--bins", "--tests", "--examples", "--", "-D", "warnings"] },
      { label: "workspace-tests", command: "cargo", args: ["test", ...SHAPE, "--tests", "--", testThreads] },
      reviewDiff,
      // Only mtg-core holds doctests (enforced by engine-structure-check.py);
      // unified workspace features let `-p mtg-core --doc` reuse the workspace build.
      { label: "doc-tests", command: "cargo", args: ["test", "--locked", "-p", "mtg-core", "--features", "mtg-core/testkit", "--doc", "--", testThreads] },
      ...harnessSelfTests],
    coverage: "Live guards (except path-gated sdk-qualification-guard), cache admission and Rust formatting always; then, selected by the paths changed since the merge base with origin/main: Clippy with warnings denied, every workspace unit, doc and integration test and review-diff (any Rust input changed), sdk-qualification-guard (SDK, protocol schema, wire types or consuming packages changed), the parser typecheck and archive agreement, the client typecheck against the rebuilt SDK (SDK schema, scripts or sources changed), and each verifier harness self-test whose inputs changed.",
    omitted: "Phases whose inputs equal origin/main's; production host/simulator check (check:engine, slow tier); opt-in host witnesses that need external services; whole-archive coverage; release builds; deck benches (engine:decks).",
  },
  // Daily and at milestones: the `#[ignore = "slow tier"]` simulator games,
  // every workspace test with the full recovery matrix, and what the gate
  // leaves out. Other crates' ignored tests need external inputs.
  slow: {
    needsCargo: true,
    phases: [cachePreflight, ...liveGuards, productionCheck, ...harnessSelfTests,
      { label: "slow-sim-tests", command: "cargo", args: ["test", "--locked", "-p", "mtg-sim", "--features", "testkit,mtg-core/testkit", "--lib", "--bins", "--", "--ignored", testThreads] },
      { label: "full-recovery-tests", command: "cargo", args: ["test", ...SHAPE, "--tests", "--", testThreads], env: { MTG_RECOVERY: "full" } }],
    coverage: "Live guards and cache admission, the production host/simulator check, every verifier harness self-test, the slow-tier full-game simulator witnesses (the Krenko capacity mirror, paired arms, staged pod replay, live seat facts, Foundations stream delivery, search schedule equivalence), then every workspace unit and integration test with MTG_RECOVERY=full (every trace mode at both quanta at every recovery checkpoint).",
    omitted: "Clippy, doc tests and parser checks (run check:engine:gate); other crates' ignored qualification tests that need external inputs.",
  },
  tooling: {
    needsCargo: false,
    phases: [...harnessSelfTests, ...liveGuards],
    coverage: "Verifier harness self-tests and live structure/documentation guards; no Cargo, cache admission or lock.",
    omitted: "Rust formatting, compilation, Clippy and tests; parser typecheck and archive agreement.",
  },
} satisfies Record<string, { needsCargo: boolean; phases: CheckPhase[]; coverage: string; omitted: string }>;
export type CheckMode = keyof typeof engineCheckPlans;

export function parseCheckArguments(args: string[]) {
  let mode: CheckMode = "check";
  let selected = false;
  let planOnly = false;
  let help = false;
  let verbose = false;
  for (const arg of args) {
    if (arg === "--plan") planOnly = true;
    else if (arg === "--help") help = true;
    else if (arg === "--verbose" || arg === "-v") verbose = true;
    else if (arg.startsWith("--") && Object.hasOwn(engineCheckPlans, arg.slice(2))) {
      if (selected) throw new Error("Select exactly one engine check mode.");
      mode = arg.slice(2) as CheckMode;
      selected = true;
    } else throw new Error(`Unknown engine check argument: ${arg}`);
  }
  return { mode, planOnly, help, verbose };
}

export async function runCheckPhases(phases: readonly CheckPhase[], options: MeasurementOptions, execute = measuredCommand) {
  const completed: string[] = [];
  for (const phase of phases) {
    // Only a lock phase inherits the held descriptor; engine-cache.py verifies it.
    const held = phase.lock && options.lockFd !== undefined;
    const base = options.env ?? process.env;
    const env = phase.env ? { ...base, ...phase.env } : base;
    const result = await execute(phase.label, phase.command, [...phase.args], {
      ...options,
      lockFd: held ? options.lockFd : undefined,
      env: held ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (result.code !== 0) return { code: result.code ?? 1, completed, failed: phase.label };
    completed.push(phase.label);
  }
  return { code: 0, completed, failed: null };
}

export async function measuredCommand(label: string, command: string, args: string[], options: MeasurementOptions) {
  const identity = executableIdentity(command, options);
  const python = executableIdentity("python3", options);
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-time-"));
  const output = path.join(directory, "usage.json");
  const started = performance.now();
  const drivers = [wrapper, fileURLToPath(import.meta.url), fileURLToPath(new URL("check-engine.ts", import.meta.url))].map(filename => ({ path: filename, sha256: digest(fs.readFileSync(filename)) }));
  const host = { load_average: os.loadavg(), free_memory_bytes: os.freemem(), logical_cpus: os.availableParallelism() };
  let result: Awaited<ReturnType<typeof child>> | undefined;
  let failure: unknown;
  const quiet = !options.verbose && !isVerboseEnv(options.env);
  try {
    const selection = ["workspace-tests", "doc-tests"].includes(label) ? new CargoTestSelection() : undefined;
    const wrapperArgs = selection ? [wrapper, output, "--cargo-test-output"] : [wrapper, output];
    // The harness parser below needs Cargo's raw lines, quiet or not.
    const childEnv = { ...(options.env ?? process.env), MTG_ENGINE_RAW_CARGO: "1" };
    result = await child(python.path, [...wrapperArgs, identity.path, ...args], { ...options, env: childEnv, selection, capture: quiet, label });
    const missing = selection?.missing(label) ?? [];
    if (result.code === 0 && missing.length) {
      console.error(`${label}: missing passing tests for ${missing.join(", ")}`);
      result.code = 1;
    }
    if (quiet && result.code !== 0 && !result.cancelled && result.output && !missing.length) process.stderr.write(formatPhaseFailure(label, result.output, result.code, result.signal));
    return { code: result.code, signal: result.signal };
  } catch (error) { failure = error; throw error; }
  finally {
    try {
      const summary = result ? { code: result.code, signal: result.signal } : undefined;
      options.record({ kind: "command", label, command: identity.path, args, executable: identity, measurement_drivers: drivers, python, cwd: options.cwd, started_at: new Date(Date.now() - (performance.now() - started)).toISOString(), dispatch_wall_seconds: (performance.now() - started) / 1000, host, driver_command_concurrency: options.concurrency ?? 1, internal_concurrency: "command_default", other_host_concurrency: "not_measured", ...summary, error: failure instanceof Error ? failure.message : undefined, usage: fs.existsSync(output) ? JSON.parse(fs.readFileSync(output, "utf8")) : null });
    } finally { fs.rmSync(directory, { recursive: true, force: true }); }
  }
}

export async function withAdvisoryLock<T>(filename: string, options: MeasurementOptions, work: (descriptor: number) => Promise<T>): Promise<T> {
  fs.mkdirSync(path.dirname(filename), { recursive: true });
  const descriptor = fs.openSync(filename, "a");
  const started = performance.now();
  try {
    // flock and Node share one open file description. The lock remains held by
    // this descriptor after flock exits, without locking nested Cargo again.
    const result = await child("flock", ["--exclusive", "3"], { cwd: options.cwd, lockFd: descriptor });
    options.record({ kind: "lock", path: filename, wait_wall_seconds: (performance.now() - started) / 1000, ...result });
    if (result.code !== 0) throw new Error(`Lock acquisition interrupted: ${result.signal ?? result.code}`);
    return await work(descriptor);
  } finally { fs.closeSync(descriptor); }
}
