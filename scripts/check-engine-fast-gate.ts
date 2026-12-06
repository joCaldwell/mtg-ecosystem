// Two-stage overlapped engine verification gate: the phases of
// `engineCheckPlans.gate`, scheduled for wall time instead of in sequence.
//
// Stage 0 (after cache-preflight under the held lock fd 3), in parallel:
//   - `cargo test --tests --no-run --message-format=json-render-diagnostics`
//     builds every test binary and releases Cargo's build-dir lock on exit.
//   - The non-Cargo phases, in a 6-way pool. `structure-guard`, `format`,
//     `documentation-guard` and `sdk-qualification-guard` always run. Any other phase skips only when its
//     stamp in `<CARGO_TARGET_DIR>/gate-stamps/` matches a key over: the phase
//     command and env; the contents of its listed repo paths; the version,
//     resolved realpath and size/mtime of each tool it uses; npm's installed
//     package inventory (`node_modules/.package-lock.json`) for Node phases;
//     allowlisted ambient variables (STAMP_ENV); and this worktree's realpath.
//     A phase that cannot be keyed runs. Not keyed: in-place edits to
//     installed npm packages that leave that inventory unchanged, and files
//     outside the listed paths (no stamped phase reads any).
//   - format, generated-ast-guard and parser-typecheck run through
//     scripts/check-cached.py, which (like the archive agreement) may reuse its
//     own content-keyed pass inside the phase. That inner record is written
//     only when its key holds across the check, so a stamp committed over a
//     reused pass is no weaker than one over a fresh run, and
//     MTG_ENGINE_GATE_NO_CACHE=1 bypasses both layers.
//   - Nothing is stamped during the run. `check-engine.ts` commits a passing
//     phase's stamp only after the end-of-run source identity equals the
//     start, and only if the phase's key, recomputed then, equals the key
//     taken before it ran (`commitGateStamps`).
//
// Stage 1 (after Stage 0 passes), in parallel:
//   - Every built test binary runs directly, without Cargo or its lock: `cards`
//     at full width beside a small pool of the rest, longest first, at libtest's
//     default 2 MiB thread stack. The built (package, target) inventory must
//     equal `expectedTestTargets`, and every binary must pass at least one
//     test. Each binary gets the runtime environment `cargo test` gives it
//     (`cargoRuntimeEnv`) except the manifest metadata text variables
//     (CARGO_PKG_DESCRIPTION, _AUTHORS, ...), which no test reads.
//   - Clippy, the production check and the full `cargo test --doc`, in
//     sequence under Cargo's lock. Doc tests always run: only rustdoc knows
//     which doctests exist (`#![doc = include_str!(..)]`, `cfg_attr` docs,
//     indented blocks), and `cargo test --doc -- --list` costs as much as the
//     run (6.8 s vs 6.3 s warm) while holding the same lock.
//   - `review-diff`, which reads the `mtg-server` binary the test build made
//     and counts the base and head trees' guardrails fresh (never stamped).
//
// The one scheduling difference from the sequential gate: test binaries run
// concurrently. The slow tier still runs them one at a time through Cargo.
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight,
  digest,
  engineCheckPlans,
  expectedTestTargets,
  measuredCommand,
  onCancelSignal,
  ordinaryHarnesses,
  type CheckPhase,
  type MeasurementOptions,
} from "./check-engine-driver.ts";

const STAMP_SCHEMA_VERSION = 2;

/** Executables, plus npm's installed inventory, that a stamped phase depends on. */
export type ToolKey = "node" | "node_modules" | "python3" | "git" | "flock";
export type ToolVersions = Record<ToolKey, string | null>;

export interface ClosedInputSpec {
  /** Repository-relative pathspecs covering the exact closed inputs. */
  paths: readonly string[];
  /** Tools that can change the check's outcome. */
  tools: readonly ToolKey[];
}

/** The ambient part of every stamp key in one run. */
export interface StampContext {
  /** Realpath of the worktree: a stamp never crosses worktrees. */
  root: string;
  tools: ToolVersions;
  /** Allowlisted ambient variables, sorted by name. */
  env: [string, string][];
}

/** A passing phase's stamp, written only by `commitGateStamps`. */
export interface PendingStamp {
  label: string;
  file: string;
  /** The key computed before the phase ran. */
  digest: string;
}

// Ambient variables that change how Node, Python, Git or the repo's scripts
// behave. PATH is covered by each tool's resolved realpath instead.
const STAMP_ENV = /^(NODE_OPTIONS|NODE_PATH|PYTHON\w+|LANG|LANGUAGE|LC_\w+|TZ|GIT_(DIR|WORK_TREE|INDEX_FILE|OBJECT_DIRECTORY|ALTERNATE_OBJECT_DIRECTORIES|CONFIG\w*)|MTG_\w+)$/;
// Driver plumbing that varies between runs without changing any phase.
const STAMP_ENV_IGNORED = new Set(["MTG_ENGINE_TIMING_FILE", "MTG_ENGINE_LOCK_FD", "MTG_ENGINE_GATE_LEGACY", "MTG_ENGINE_GATE_NO_CACHE"]);

// Exact closed input closures for stampable non-Cargo gate phases.
// `structure-guard` (inspects the Git index), `format` (all Rust sources),
// `documentation-guard` (its links may point anywhere, ignored paths included)
// and `sdk-qualification-guard` (its SDK build manifest names its own sources)
// always run live in Stage 0. Any phase absent from this map also runs live.
export const CLOSED_INPUTS: Readonly<Record<string, ClosedInputSpec>> = {
  "generated-ast-guard": {
    paths: [
      "scripts/check-cached.py",
      "scripts/generate-rust-ast.ts",
      "scripts/generate-rust-ast.legacy-decoder.sha256",
      "packages/oracle-parser/src",
      "packages/game-engine/crates/oracle-ast/src/generated.rs",
      "packages/game-engine/crates/oracle-ast/src/printed.rs",
      "packages/game-engine/crates/oracle-ast/src/vocab.rs",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node", "node_modules", "python3"],
  },
  "generated-step-visitor-guard": {
    paths: [
      "scripts/generate-rust-step-visitor.ts",
      "packages/game-engine/crates/oracle-ast/src/generated.rs",
      "packages/game-engine/crates/oracle-ast/src/steps.rs",
    ],
    tools: ["node"],
  },
  "generated-field-inventory-guard": {
    paths: [
      "scripts/generate-rust-field-inventory.ts",
      "packages/game-engine/crates/oracle-ast/src/generated.rs",
      "packages/game-engine/crates/oracle-ast/src/field_inventory.rs",
    ],
    tools: ["node"],
  },
  "parser-typecheck": {
    // tsc also loads every installed `@types/*` package: node_modules is keyed.
    paths: [
      "tsconfig.base.json",
      "packages/oracle-parser",
      "scripts",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node", "node_modules", "python3"],
  },
  "archive-parser": {
    paths: [
      "packages/oracle-parser",
      "packages/game-engine/tests/fixtures",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node", "node_modules"],
  },
  "tooling-tests": {
    paths: [
      "scripts",
      "package.json",
      "package-lock.json",
      "rust-toolchain.toml",
      ".node-version",
      "packages/oracle-parser/package.json",
    ],
    tools: ["node", "node_modules", "python3", "git", "flock"],
  },
  "storage-safety": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
  "frozen-input-store": {
    paths: ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
    tools: ["python3"],
  },
  "worktree-safety": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
  "structure-tests": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
  "cache-tests": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
  "check-cached-tests": {
    paths: ["scripts"],
    tools: ["python3"],
  },
  "deck-harness-tests": {
    paths: ["scripts", "packages/game-engine/tests/fixtures"],
    tools: ["python3"],
  },
  "rework-sweep-tests": {
    paths: [
      "scripts",
      "packages/game-engine/crates",
      "packages/game-server/src",
      "packages/game-engine/tests/fixtures",
    ],
    tools: ["python3", "git"],
  },
  "review-diff-tests": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
  "archive-cut-tests": {
    paths: ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
    tools: ["python3", "git"],
  },
  "stage-deck-tests": {
    paths: ["scripts"],
    tools: ["python3"],
  },
  "blocker-probe-tests": {
    paths: ["scripts"],
    tools: ["python3"],
  },
  "documentation-tests": {
    paths: ["scripts"],
    tools: ["python3", "git"],
  },
};

// Longest-first priority for parallel multi-binary test scheduling.
const HARNESS_PRIORITY: Record<string, number> = {
  cards: 100,
  mtg_sim: 90,
  "mtg-sim": 85,
  recovery: 80,
  mtg_core: 75,
  rules: 70,
  host: 60,
  mtg_server: 50,
  mtg_compiler: 40,
  mtg_contracts: 30,
};

export interface BuiltArtifact {
  /** Cargo target name. */
  name: string;
  kind: string[];
  pkgName: string;
  pkgVersion: string;
  executable: string;
  manifestPath: string;
}

export interface TestBinaryResult {
  name: string;
  pkgName: string;
  kind: string[];
  code: number;
  signal: NodeJS.Signals | null;
  passed: number;
  wallSeconds: number;
}

const targetId = (bin: { pkgName: string; name: string }) => `${bin.pkgName}/${bin.name}`;

function hostSnapshot() {
  return {
    load_average: os.loadavg(),
    free_memory_bytes: os.freemem(),
    logical_cpus: os.availableParallelism(),
  };
}

function resolveOnPath(root: string, command: string, env: NodeJS.ProcessEnv): string | null {
  for (const directory of (env.PATH ?? "").split(path.delimiter)) {
    try {
      const candidate = path.resolve(root, directory, command);
      fs.accessSync(candidate, fs.constants.X_OK);
      return fs.realpathSync(candidate);
    } catch { /* Try the next PATH entry. */ }
  }
  return null;
}

// What the phases actually execute: the PATH-resolved tool (as they spawn it),
// its version output, its realpath and its size/mtime.
function toolIdentity(root: string, command: string, args: string[], env: NodeJS.ProcessEnv): string | null {
  const resolved = resolveOnPath(root, command, env);
  if (!resolved) return null;
  const result = spawnSync(command, args, { cwd: root, env, encoding: "utf8" });
  const text = `${result.stdout ?? ""}${result.stderr ?? ""}`.trim();
  if (result.status !== 0 || !text) return null;
  const stat = fs.statSync(resolved);
  return `${text}\n${resolved}\n${stat.size}:${stat.mtimeMs}`;
}

export function probeStampContext(root: string, env: NodeJS.ProcessEnv = process.env): StampContext {
  let installed: string | null = null;
  try { installed = digest(fs.readFileSync(path.join(root, "node_modules/.package-lock.json"))); } catch { /* Unkeyable: Node phases run. */ }
  return {
    root: fs.realpathSync(root),
    tools: {
      node: toolIdentity(root, "node", ["--version"], env),
      node_modules: installed,
      // sys.prefix tells a venv apart from the interpreter it shares.
      python3: toolIdentity(root, "python3", ["-c", "import sys; print(sys.version); print(sys.prefix)"], env),
      git: toolIdentity(root, "git", ["--version"], env),
      flock: toolIdentity(root, "flock", ["--version"], env),
    },
    env: Object.entries(env)
      .filter((entry): entry is [string, string] => entry[1] !== undefined && STAMP_ENV.test(entry[0]) && !STAMP_ENV_IGNORED.has(entry[0]))
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  };
}

function gitLsFiles(root: string, extraArgs: readonly string[]): string[] | null {
  const res = spawnSync("git", ["--no-optional-locks", "ls-files", "-z", ...extraArgs], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (res.status !== 0) return null;
  return [...new Set(res.stdout.split("\0").filter(Boolean))].sort();
}

function hashFileEntry(root: string, rel: string, cache: Map<string, string>): string {
  const cached = cache.get(rel);
  if (cached !== undefined) return cached;
  const abs = path.join(root, rel);
  const h = createHash("sha256");
  h.update(rel);
  h.update("\0");
  let stat: fs.Stats;
  try {
    stat = fs.lstatSync(abs);
  } catch {
    h.update("missing\0");
    const entry = h.digest("hex");
    cache.set(rel, entry);
    return entry;
  }
  if (stat.isSymbolicLink()) {
    h.update(`symlink\0${stat.mode & 0o777}\0`);
    h.update(fs.readlinkSync(abs));
  } else if (stat.isDirectory()) {
    h.update(`dir\0${stat.mode & 0o777}\0`);
  } else {
    h.update(`file\0${stat.mode & 0o777}\0`);
    h.update(fs.readFileSync(abs));
  }
  h.update("\0");
  const entry = h.digest("hex");
  cache.set(rel, entry);
  return entry;
}

/**
 * Compute an exact closed-input SHA-256 stamp key for a non-Cargo phase, or
 * `null` if the phase has no closed specification or any input or tool cannot
 * be keyed. Returning `null` forces the check to execute.
 */
export function computePhaseStamp(
  context: StampContext,
  phase: CheckPhase,
  fileCache = new Map<string, string>(),
): string | null {
  const spec = CLOSED_INPUTS[phase.label];
  if (!spec) return null;
  if (spec.tools.some(tool => !context.tools[tool])) return null;
  const files = gitLsFiles(context.root, ["--cached", "--others", "--exclude-standard", "--", ...spec.paths]);
  if (!files) return null;
  const h = createHash("sha256");
  h.update(`stamp-v${STAMP_SCHEMA_VERSION}\0`);
  h.update(JSON.stringify({
    root: context.root,
    label: phase.label,
    command: phase.command,
    args: phase.args,
    env: phase.env ?? null,
    ambient: context.env,
    paths: spec.paths,
    tools: spec.tools.map(tool => [tool, context.tools[tool]]),
  }));
  h.update("\0");
  for (const rel of files) {
    h.update(hashFileEntry(context.root, rel, fileCache));
    h.update("\0");
  }
  return h.digest("hex");
}

function readMatchingStamp(stampFile: string, expectedDigest: string): boolean {
  try {
    const parsed = JSON.parse(fs.readFileSync(stampFile, "utf8"));
    return (
      parsed?.schema_version === STAMP_SCHEMA_VERSION
      && parsed?.input_sha256 === expectedDigest
      && parsed?.passed === true
    );
  } catch {
    return false;
  }
}

function writeStampAtomic(stampFile: string, payload: Record<string, unknown>) {
  const tmp = `${stampFile}.${process.pid}.${Math.random().toString(16).slice(2)}.tmp`;
  fs.writeFileSync(tmp, `${JSON.stringify(payload)}\n`);
  fs.renameSync(tmp, stampFile);
}

/**
 * Write the stamps of phases that passed, once the caller has confirmed the
 * end-of-run source identity equals the start. Each key is recomputed now, with
 * fresh tool probes and file hashes; a phase whose inputs moved during the run
 * stays unstamped and runs next time.
 */
export function commitGateStamps(root: string, pending: readonly PendingStamp[], env: NodeJS.ProcessEnv = process.env) {
  const context = probeStampContext(root, env);
  const fileCache = new Map<string, string>();
  const written: string[] = [];
  const stale: string[] = [];
  for (const stamp of pending) {
    const phase = engineCheckPlans.gate.phases.find(p => p.label === stamp.label);
    if (!phase || computePhaseStamp(context, phase, fileCache) !== stamp.digest) {
      stale.push(stamp.label);
      continue;
    }
    writeStampAtomic(stamp.file, {
      schema_version: STAMP_SCHEMA_VERSION,
      label: stamp.label,
      input_sha256: stamp.digest,
      passed: true,
    });
    written.push(stamp.label);
  }
  return { written, stale };
}

/**
 * Package name and version from a Cargo package id: the spec form
 * (`path+file:///…/core#mtg-core@0.1.0`, or `…/mtg-core#0.1.0` when the
 * directory names the package) or the older `mtg-core 0.1.0 (path+file://…)`.
 * https://doc.rust-lang.org/cargo/reference/pkgid-spec.html
 */
export function parsePackageId(id: string): { name: string; version: string } | null {
  const spec = /^[a-z+]+:\/\/[^#]*?([^/#]+)#(?:([^@#/]+)@)?([^@#/\s]+)$/.exec(id);
  if (spec) return { name: spec[2] ?? spec[1], version: spec[3] };
  const legacy = /^(\S+) (\S+) \(.+\)$/.exec(id);
  return legacy ? { name: legacy[1], version: legacy[2] } : null;
}

export interface RustRuntime {
  /** Cargo's own executable, as `cargo test` exports it in CARGO. */
  cargo: string | null;
  /** Host standard-library directory Cargo adds to the dynamic library path. */
  hostLib: string | null;
}

export function probeRustRuntime(env: NodeJS.ProcessEnv): RustRuntime {
  const printed = spawnSync("rustc", ["--print", "sysroot", "--print", "host-tuple"], { env, encoding: "utf8" });
  const [sysroot, host] = printed.status === 0 ? printed.stdout.trim().split("\n") : [];
  if (!sysroot || !host) return { cargo: null, hostLib: null };
  const cargo = path.join(sysroot, "bin", "cargo");
  return { cargo: fs.existsSync(cargo) ? cargo : null, hostLib: path.join(sysroot, "lib", "rustlib", host, "lib") };
}

/**
 * The runtime variables `cargo test` gives a test process, apart from the
 * manifest metadata text (CARGO_PKG_DESCRIPTION, _AUTHORS, _LICENSE, ...).
 * https://doc.rust-lang.org/cargo/reference/environment-variables.html#environment-variables-cargo-sets-for-crates
 * https://doc.rust-lang.org/cargo/reference/environment-variables.html#dynamic-library-paths
 */
export function cargoRuntimeEnv(bin: BuiltArtifact, runtime: RustRuntime, inherited: NodeJS.ProcessEnv): Record<string, string> {
  const semver = /^(\d+)\.(\d+)\.(\d+)(?:-([^+]*))?/.exec(bin.pkgVersion);
  const libraryPath = [path.dirname(path.dirname(bin.executable)), runtime.hostLib, inherited.LD_LIBRARY_PATH].filter(Boolean).join(path.delimiter);
  return {
    ...(runtime.cargo ? { CARGO: runtime.cargo } : {}),
    CARGO_MANIFEST_DIR: path.dirname(bin.manifestPath),
    CARGO_MANIFEST_PATH: bin.manifestPath,
    CARGO_PKG_NAME: bin.pkgName,
    CARGO_PKG_VERSION: bin.pkgVersion,
    CARGO_PKG_VERSION_MAJOR: semver?.[1] ?? "",
    CARGO_PKG_VERSION_MINOR: semver?.[2] ?? "",
    CARGO_PKG_VERSION_PATCH: semver?.[3] ?? "",
    CARGO_PKG_VERSION_PRE: semver?.[4] ?? "",
    LD_LIBRARY_PATH: libraryPath,
  };
}

/**
 * Spawn one child in its own process group so cancellation reaches every
 * descendant without leaving orphan Cargo/rustc/test processes.
 */
function spawnManaged(
  command: string,
  args: string[],
  options: {
    cwd: string;
    env?: NodeJS.ProcessEnv;
    stdio: ["ignore" | "inherit" | "pipe", "inherit" | "pipe", "inherit" | "pipe"];
    onStdoutLine?: (line: string) => void;
    onStdout?: (chunk: string) => void;
    onStderr?: (chunk: string) => void;
  },
): Promise<{ code: number | null; signal: NodeJS.Signals | null; cancelled: boolean }> {
  const proc = spawn(command, args, {
    cwd: options.cwd,
    env: options.env ?? process.env,
    detached: true,
    stdio: options.stdio,
  });
  if (proc.stdout && options.onStdoutLine) {
    createInterface({ input: proc.stdout }).on("line", options.onStdoutLine);
  }
  if (proc.stdout && options.onStdout) {
    proc.stdout.on("data", chunk => options.onStdout!(String(chunk)));
  }
  if (proc.stderr && options.onStderr) {
    proc.stderr.on("data", chunk => options.onStderr!(String(chunk)));
  }
  let cancelledSignal: NodeJS.Signals | undefined;
  let escalation: NodeJS.Timeout | undefined;
  const killGroup = (signal: NodeJS.Signals) => {
    if (proc.pid) {
      try { process.kill(-proc.pid, signal); } catch (error: any) { if (error.code !== "ESRCH") throw error; }
    }
  };
  const detach = onCancelSignal(signal => {
    cancelledSignal = signal;
    killGroup(signal);
    escalation ??= setTimeout(() => killGroup("SIGKILL"), 5000);
  });
  return new Promise((resolve, reject) => {
    proc.once("error", error => {
      clearTimeout(escalation);
      detach();
      reject(error);
    });
    proc.once("close", (code, signal) => {
      clearTimeout(escalation);
      if (cancelledSignal) killGroup("SIGKILL");
      detach();
      resolve({
        code: cancelledSignal ? 128 + os.constants.signals[cancelledSignal] : code,
        signal: cancelledSignal ?? signal,
        cancelled: cancelledSignal !== undefined,
      });
    });
  });
}

async function runPool<T, R>(
  items: readonly T[],
  limit: number,
  fn: (item: T) => Promise<R>,
  shouldStop?: () => boolean,
): Promise<R[]> {
  const results: R[] = [];
  let next = 0;
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (next < items.length && !shouldStop?.()) {
      const index = next++;
      results[index] = await fn(items[index]);
    }
  });
  await Promise.all(workers);
  return results.filter((r): r is R => r !== undefined);
}

/** Expected `package/target` test binaries absent from the build. */
export function missingExpectedTargets(binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[]): string[] {
  const present = new Set(binaries.map(targetId));
  return expectedTestTargets.map(([pkgName, name]) => targetId({ pkgName, name })).filter(id => !present.has(id));
}

export function validateHarnessResults(
  binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[],
  results: readonly TestBinaryResult[],
): { ok: boolean; failed: string | null; reason: string | null } {
  const missingBuilt = missingExpectedTargets(binaries);
  if (missingBuilt.length) {
    return {
      ok: false,
      failed: `missing:${missingBuilt.join(",")}`,
      reason: `workspace-tests: missing expected test binaries: ${missingBuilt.join(", ")}`,
    };
  }
  const failedRun = results.find(r => r.code !== 0);
  if (failedRun) {
    return {
      ok: false,
      failed: `test:${failedRun.name}`,
      reason: null,
    };
  }
  const zeroPassed = results.filter(r => r.passed <= 0).map(targetId);
  const passedNames = new Set(results.filter(r => r.passed > 0).map(r => r.name));
  const missingOrdinary = ordinaryHarnesses.filter(name => !passedNames.has(name));
  const missingAll = [...new Set([...missingOrdinary, ...zeroPassed])];
  if (missingAll.length) {
    return {
      ok: false,
      failed: `missing:${missingAll.join(",")}`,
      reason: `workspace-tests: missing passing tests for ${missingAll.join(", ")}`,
    };
  }
  return { ok: true, failed: null, reason: null };
}

export function parsePassedCount(stdout: string): number {
  let passed = 0;
  for (const raw of stdout.split("\n")) {
    const line = stripVTControlCharacters(raw).trimStart();
    const match = /^test result: ok\. (\d+) passed;/.exec(line);
    if (match) passed = Number(match[1]);
  }
  return passed;
}

async function buildTestBinaries(testPhase: CheckPhase, options: MeasurementOptions): Promise<{
  code: number;
  binaries: BuiltArtifact[];
}> {
  const started = performance.now();
  const host = hostSnapshot();
  // The gate's own `cargo test` selection, built without running.
  const separator = testPhase.args.indexOf("--");
  const args = [...(separator < 0 ? testPhase.args : testPhase.args.slice(0, separator)), "--no-run", "--message-format=json-render-diagnostics"];
  const binaries: BuiltArtifact[] = [];
  const unparsed: string[] = [];
  const result = await spawnManaged("cargo", args, {
    cwd: options.cwd,
    env: options.env,
    stdio: ["inherit", "pipe", "inherit"],
    onStdoutLine: line => {
      if (!line.startsWith("{")) return;
      let msg: any;
      try { msg = JSON.parse(line); } catch { return; }
      if (msg.reason !== "compiler-artifact" || typeof msg.executable !== "string" || !msg.profile?.test) return;
      const pkg = typeof msg.package_id === "string" ? parsePackageId(msg.package_id) : null;
      if (!pkg || typeof msg.manifest_path !== "string") {
        unparsed.push(String(msg.package_id));
        return;
      }
      binaries.push({
        name: msg.target.name,
        kind: Array.isArray(msg.target?.kind) ? msg.target.kind : [],
        pkgName: pkg.name,
        pkgVersion: pkg.version,
        executable: msg.executable,
        manifestPath: msg.manifest_path,
      });
    },
  });
  const wallSeconds = (performance.now() - started) / 1000;
  let code = result.code ?? 1;
  if (code === 0 && unparsed.length) {
    console.error(`workspace-tests-build: unrecognized Cargo package ids: ${unparsed.join(", ")}`);
    code = 1;
  }
  options.record({
    kind: "command",
    label: "workspace-tests-build",
    stage: 0,
    args,
    code,
    signal: result.signal,
    dispatch_wall_seconds: wallSeconds,
    driver_command_concurrency: options.concurrency,
    host,
    binaries: binaries.map(targetId),
  });
  return { code, binaries };
}

async function runOneTestBinary(
  bin: BuiltArtifact,
  threads: number,
  runtime: RustRuntime,
  options: MeasurementOptions,
): Promise<TestBinaryResult> {
  const started = performance.now();
  const host = hostSnapshot();
  const inherited = options.env ?? process.env;
  const env: NodeJS.ProcessEnv = { ...inherited, ...cargoRuntimeEnv(bin, runtime, inherited) };
  let stdout = "";
  let output = "";
  const res = await spawnManaged(bin.executable, [`--test-threads=${threads}`, "-q"], {
    cwd: path.dirname(bin.manifestPath),
    env,
    stdio: ["ignore", "pipe", "pipe"],
    onStdout: chunk => {
      stdout += chunk;
      output += chunk;
    },
    onStderr: chunk => {
      output += chunk;
    },
  });
  const wallSeconds = (performance.now() - started) / 1000;
  const code = res.code ?? (res.signal ? 128 + os.constants.signals[res.signal] : 1);
  const passed = parsePassedCount(stdout);
  // A crash (stack overflow, abort) is a failure to explain; a cancelled gate is not.
  if (code !== 0 && !res.cancelled) {
    process.stderr.write(`--- FAILED harness ${targetId(bin)} (${res.signal ?? `exit ${code}`}) ---\n${output}\n`);
  }
  options.record({
    kind: "command",
    label: `test:${bin.name}`,
    package: bin.pkgName,
    stage: 1,
    target_kind: bin.kind,
    code,
    signal: res.signal,
    passed,
    threads,
    dispatch_wall_seconds: wallSeconds,
    driver_command_concurrency: options.concurrency,
    host,
  });
  return { name: bin.name, pkgName: bin.pkgName, kind: bin.kind, code, signal: res.signal, passed, wallSeconds };
}

async function runTestBinariesParallel(
  binaries: BuiltArtifact[],
  options: MeasurementOptions,
  isCancelled: () => boolean,
): Promise<{ code: number; wallSeconds: number; failed: string | null }> {
  const started = performance.now();
  const preMissing = missingExpectedTargets(binaries);
  if (preMissing.length) {
    console.error(`workspace-tests: missing expected test binaries: ${preMissing.join(", ")}`);
    return { code: 1, wallSeconds: 0, failed: `missing:${preMissing.join(",")}` };
  }

  const runtime = probeRustRuntime(options.env ?? process.env);
  const sorted = [...binaries].sort((a, b) => (HARNESS_PRIORITY[b.name] ?? 10) - (HARNESS_PRIORITY[a.name] ?? 10));
  const cards = sorted.filter(b => b.name === "cards");
  const rest = sorted.filter(b => b.name !== "cards");
  const totalThreads = Math.min(os.availableParallelism(), 16);
  const cardsThreads = totalThreads;
  const restConcurrency = Math.min(4, Math.max(1, Math.floor(os.availableParallelism() / 4)));
  const threadsFor = (name: string) => Math.min(totalThreads, ["recovery", "rules", "mtg_core", "mtg_sim"].includes(name) ? 8 : 4);

  let anyFailed = false;
  const runOne = async (bin: BuiltArtifact, threads: number) => {
    const res = await runOneTestBinary(bin, threads, runtime, options);
    if (res.code !== 0) anyFailed = true;
    return res;
  };
  const [cardsResults, restResults] = await Promise.all([
    Promise.all(cards.map(b => runOne(b, cardsThreads))),
    runPool(rest, restConcurrency, b => runOne(b, threadsFor(b.name)), () => anyFailed || isCancelled()),
  ]);
  const all = [...cardsResults, ...restResults];
  const wallSeconds = (performance.now() - started) / 1000;
  const validation = validateHarnessResults(binaries, all);
  if (!validation.ok) {
    if (validation.reason) console.error(validation.reason);
    const failedBin = all.find(r => r.code !== 0);
    return { code: failedBin?.code ?? 1, wallSeconds, failed: validation.failed };
  }
  return { code: 0, wallSeconds, failed: null };
}

export async function runFastGate(
  options: MeasurementOptions,
): Promise<{ code: number; completed: string[]; failed: string | null; pendingStamps: PendingStamp[] }> {
  const completed: string[] = [];
  const pendingStamps: PendingStamp[] = [];
  const env = options.env ?? process.env;
  const stampDir = path.join(env.CARGO_TARGET_DIR ?? path.join(options.cwd, "target/engine"), "gate-stamps");
  fs.mkdirSync(stampDir, { recursive: true });
  const noCache = env.MTG_ENGINE_GATE_NO_CACHE === "1";

  let cancelledSignal: NodeJS.Signals | null = null;
  const detachCancel = onCancelSignal(signal => { cancelledSignal = signal; });
  const isCancelled = () => cancelledSignal !== null;
  const cancelledCode = () => 128 + os.constants.signals[cancelledSignal!];
  const finish = (code: number, failed: string | null) => ({ code, completed, failed, pendingStamps });

  try {
    // 1. Cache preflight (must run under held lock fd 3 before Cargo).
    const preflight = await measuredCommand(cachePreflight.label, cachePreflight.command, [...cachePreflight.args], {
      ...options,
      lockFd: options.lockFd,
      env: options.lockFd !== undefined ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (preflight.code !== 0) return finish(preflight.code ?? 1, cachePreflight.label);
    completed.push(cachePreflight.label);

    const gatePhases = engineCheckPlans.gate.phases;
    const phase = (label: string) => gatePhases.find(p => p.label === label)!;
    const rustLane = ["clippy", "production-check", "doc-tests"].map(phase);
    const reviewDiff = phase("review-diff");
    const rustLabels = new Set([cachePreflight.label, "workspace-tests", reviewDiff.label, ...rustLane.map(p => p.label)]);
    const nonCargoPhases = gatePhases.filter(p => !rustLabels.has(p.label));
    const phaseEnv = (p: CheckPhase) => (p.env ? { ...env, ...p.env } : env);

    const context = probeStampContext(options.cwd, env);
    const fileCache = new Map<string, string>();
    const stage0 = { ...options, env, lockFd: undefined, concurrency: "overlapped:stage0" };
    const stage1 = { ...options, env, lockFd: undefined, concurrency: "overlapped:stage1" };

    // Stage 0: Cargo test build IN PARALLEL with the content-stamped non-Cargo lane.
    const runNonCargoLane = async (): Promise<{ code: number; failed: string | null }> => {
      const toRun: { phase: CheckPhase; file: string; key: string | null }[] = [];
      for (const p of nonCargoPhases) {
        const key = computePhaseStamp(context, p, fileCache);
        const file = path.join(stampDir, `${p.label}.json`);
        if (!noCache && key && readMatchingStamp(file, key)) {
          options.record({ kind: "command", label: p.label, stage: 0, cache_hit: true, input_sha256: key, code: 0, dispatch_wall_seconds: 0 });
          completed.push(p.label);
          continue;
        }
        toRun.push({ phase: p, file, key });
      }
      let anyFailed = false;
      const results = await runPool(toRun, 6, async ({ phase: p, file, key }) => {
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...stage0, env: phaseEnv(p) });
        const code = res.code ?? 1;
        if (code === 0) {
          // check-engine.ts commits this once the source is known unchanged.
          if (key) pendingStamps.push({ label: p.label, file, digest: key });
          completed.push(p.label);
        } else {
          anyFailed = true;
        }
        return { label: p.label, code };
      }, () => anyFailed || isCancelled());
      const failed = results.find(r => r.code !== 0);
      return { code: failed?.code ?? 0, failed: failed?.label ?? null };
    };

    const [buildResult, nonCargoResult] = await Promise.all([
      buildTestBinaries(phase("workspace-tests"), stage0),
      runNonCargoLane(),
    ]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (buildResult.code !== 0) return finish(buildResult.code, "workspace-tests-build");
    if (nonCargoResult.code !== 0) return finish(nonCargoResult.code, nonCargoResult.failed);
    completed.push("workspace-tests-build");

    // Stage 1: compiled test binaries IN PARALLEL with Clippy, the production
    // check and the full doc tests, which share Cargo's lock in sequence.
    const runRustCheckLane = async (): Promise<{ code: number; failed: string | null }> => {
      for (const p of rustLane) {
        if (isCancelled()) return { code: cancelledCode(), failed: "cancelled" };
        // `doc-tests` keeps the sequential gate's check that both authority examples ran.
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...stage1, env: phaseEnv(p) });
        if (res.code !== 0) return { code: res.code ?? 1, failed: p.label };
        completed.push(p.label);
      }
      return { code: 0, failed: null };
    };

    const runReviewDiff = async () => {
      if (isCancelled()) return cancelledCode();
      const res = await measuredCommand(reviewDiff.label, reviewDiff.command, [...reviewDiff.args], { ...stage1, env: phaseEnv(reviewDiff) });
      return res.code ?? 1;
    };

    const [testResult, checkResult, diffCode] = await Promise.all([
      runTestBinariesParallel(buildResult.binaries, stage1, isCancelled),
      runRustCheckLane(),
      runReviewDiff(),
    ]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (testResult.code !== 0) return finish(testResult.code, testResult.failed);
    completed.push("workspace-tests");
    if (checkResult.code !== 0) return finish(checkResult.code, checkResult.failed);
    if (diffCode !== 0) return finish(diffCode, reviewDiff.label);
    completed.push(reviewDiff.label);
    return finish(0, null);
  } finally {
    detachCancel();
  }
}
