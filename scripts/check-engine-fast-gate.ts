// Two-stage overlapped engine verification gate: the phases of
// `engineCheckPlans.gate`, scheduled for wall time instead of in sequence and
// selected by the paths this checkout changes since its merge base with
// origin/main (committed, staged, unstaged and untracked; `gateSelection`).
//
// Selection: the live guards, `format` and `cache-preflight` always run. The
// Rust phases (test build and run, Clippy, doc tests, `review-diff`) run only
// when a changed path lies in `RUST_AREA`; any other phase listed in
// `PHASE_AREAS` runs only when a changed path lies in its area. With no merge
// base every phase runs. A skipped phase's inputs equal origin/main's, which
// passed this gate; the slow tier reruns the rest daily.
//
// Stage 0 (after cache-preflight under the held lock fd 3), in parallel:
//   - `cargo test --tests --no-run --message-format=json-render-diagnostics`
//     builds every test binary and releases Cargo's build-dir lock on exit.
//   - The selected non-Cargo phases, in a 6-way pool, then `client-typecheck`.
//
// Stage 1 (after Stage 0 passes), in parallel:
//   - Every built test binary runs directly, without Cargo or its lock: `cards`
//     at full width beside a small pool of the rest, longest first, at libtest's
//     default 2 MiB thread stack. The built (package, target) inventory must
//     equal `expectedTestTargets`, and every binary must pass at least one
//     test. Each binary gets the runtime environment `cargo test` gives it
//     (`cargoRuntimeEnv`) except the manifest metadata text variables
//     (CARGO_PKG_DESCRIPTION, _AUTHORS, ...), which no test reads.
//   - Clippy and the full `cargo test --doc`, in sequence under Cargo's lock.
//     Doc tests always run with the Rust phases: only rustdoc knows which
//     doctests exist.
//   - `review-diff`, which reads the `mtg-server` binary the test build made
//     and checks mechanic-named variants and KIR/SDK diffs against the merge base.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight,
  clientTypecheck,
  digest,
  engineCheckPlans,
  expectedTestTargets,
  formatPhaseFailure, heartbeatIntervalMs, isVerboseEnv,
  measuredCommand,
  onCancelSignal,
  ordinaryHarnesses,
  type CheckPhase,
  type MeasurementOptions,
} from "./check-engine-driver.ts";

// Every path a Rust build, test, lint or `review-diff` reads: the workspace,
// the fixtures and parser sources Rust tests load, and the scripts they run.
// Pure TS/docs paths under packages/game-server/sdk/{src,scripts} are excluded
// so SDK-only edits run client-typecheck + sdk-qualification without compiling Rust.
export const RUST_AREA = [
  "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rustfmt.toml", ".cargo",
  "clippy.toml", ".clippy.toml",
  "packages/game-engine",
  "packages/game-server/Cargo.toml", "packages/game-server/build.rs",
  "packages/game-server/src", "packages/game-server/tests",
  "packages/game-server/examples", "packages/game-server/tools",
  "packages/game-server/sdk/schema",
  "packages/game/fixtures/foundations-opening/opening-seat0.json",
  "packages/oracle-parser",
  "scripts", "package.json", "package-lock.json", "inputs.lock.json",
] as const;
const RUST_PHASES = new Set(["workspace-tests", "clippy", "doc-tests", "review-diff"]);
const GATE_CACHE_KEEP = 200;

// Workspace crate dependency graph (including dev-deps) for scoping Clippy in
// Stage 1: origin/main already passed Clippy, so crates that are unchanged and
// do not depend on any changed crate can reuse Stage 0's compiled artifacts
// without running clippy-driver again. Any change outside known crate trees
// (root manifests, lockfile, toolchain, scripts) runs Clippy on the full workspace.
export const CRATE_DEPS: Readonly<Record<string, readonly string[]>> = {
  "mtg-de": [],
  "mtg-build-id": [],
  "mtg-oracle-ast": ["mtg-de"],
  "mtg-contracts": ["mtg-de"],
  "mtg-view": ["mtg-contracts", "mtg-de"],
  "mtg-observe": ["mtg-view", "mtg-contracts"],
  "mtg-core": ["mtg-view", "mtg-contracts", "mtg-de"],
  "mtg-compiler": ["mtg-contracts", "mtg-oracle-ast"],
  "mtg-catalog": ["mtg-compiler", "mtg-contracts"],
  "mtg-core-tests": ["mtg-core", "mtg-contracts", "mtg-view"],
  "mtg-sim": ["mtg-contracts", "mtg-build-id", "mtg-catalog", "mtg-compiler", "mtg-core"],
  "mtg-witness": ["mtg-compiler", "mtg-contracts", "mtg-core", "mtg-observe", "mtg-sim"],
  "mtg-env": ["mtg-core", "mtg-sim", "mtg-observe", "mtg-contracts"],
  "mtg-server": ["mtg-core", "mtg-contracts", "mtg-de", "mtg-build-id", "mtg-sim"],
};
const CRATE_PATH_PREFIXES: readonly [string, readonly string[]][] = [
  ["packages/game-engine/crates/core/tests/", ["mtg-core-tests"]],
  ["packages/game-engine/crates/core-tests/", ["mtg-core-tests"]],
  ["packages/game-engine/crates/de/", ["mtg-de"]],
  ["packages/game-engine/crates/build-id/", ["mtg-build-id"]],
  ["packages/game-engine/crates/oracle-ast/", ["mtg-oracle-ast"]],
  ["packages/game-engine/crates/contracts/", ["mtg-contracts"]],
  ["packages/game-engine/crates/view/", ["mtg-view"]],
  ["packages/game-engine/crates/observe/", ["mtg-observe"]],
  ["packages/game-engine/crates/core/", ["mtg-core"]],
  ["packages/game-engine/crates/compiler/", ["mtg-compiler"]],
  ["packages/game-engine/crates/catalog/", ["mtg-catalog"]],
  ["packages/game-engine/crates/sim/", ["mtg-sim"]],
  ["packages/game-engine/crates/witness/", ["mtg-witness"]],
  ["packages/game-engine/crates/env/", ["mtg-env"]],
  ["packages/game-engine/tests/fixtures/", ["mtg-core", "mtg-compiler"]],
  ["packages/game-server/sdk/", ["mtg-server"]],
  ["packages/game-server/", ["mtg-server"]],
  ["packages/game/fixtures/foundations-opening/opening-seat0.json", ["mtg-server"]],
];

// Scripts proven not to influence what any Rust crate compiles or how Cargo /
// Clippy runs (read-only analysis, docs/budget/structure guards, deck/CLI tools,
// dev-only wrappers, release/ops scripts, and script unit tests). Anything else
// under `scripts/` — including `engine-env.sh`, `engine-bin/*`, `engine-cargo.py`,
// `engine-cache.py`, `engine-jobserver.py`, `engine-storage.py`, `engine-bootstrap*`,
// `check-engine*`, `generate-rust-*`, `archive-parser.ts`, `tsconfig.json`, and
// any newly added script — invalidates Clippy for the full workspace.
const CLIPPY_INERT_SCRIPTS = new Set([
  "scripts/archive-cut.py",
  "scripts/blocker-concepts.tsv",
  "scripts/blocker-probe.py",
  "scripts/blocker_labels.py",
  "scripts/check-cached.py",
  "scripts/check-client-typecheck.ts",
  "scripts/check-docs.py",
  "scripts/check-printed-regressions.py",
  "scripts/check-seats.py",
  "scripts/check-formats.py",
  "scripts/check-test-budget.py",
  "scripts/engine-decks.py",
  "scripts/engine-doctor.ts",
  "scripts/engine-structure-check.py",
  "scripts/inputs.py",
  "scripts/play-deck.sh",
  "scripts/review_diff.py",
  "scripts/rework-baseline.py",
  "scripts/server-release.mjs",
  "scripts/ship-watch.sh",
  "scripts/stage-deck.py",
  "scripts/sym.py",
]);

function isClippyInertScript(file: string): boolean {
  if (CLIPPY_INERT_SCRIPTS.has(file)) return true;
  if (file.startsWith("scripts/systemd/")) return true;
  return /^scripts\/(?:test-[^/]+\.py|[^/]+\.test\.ts)$/.test(file);
}

const NON_BUILD_ID_CRATES = new Set(["mtg-server", "mtg-witness", "mtg-core-tests"]);

function transitiveExclusions(touched: ReadonlySet<string>): string[] {
  const affected = new Set(touched);
  // Any production engine crate change refreshes mtg-build-id (see build_input.rs).
  if ([...touched].some(c => !NON_BUILD_ID_CRATES.has(c))) affected.add("mtg-build-id");
  let grew = true;
  while (grew) {
    grew = false;
    for (const [crate, deps] of Object.entries(CRATE_DEPS)) {
      if (!affected.has(crate) && deps.some(dep => affected.has(dep))) {
        affected.add(crate);
        grew = true;
      }
    }
  }
  return Object.keys(CRATE_DEPS).filter(crate => !affected.has(crate)).sort();
}

/** Workspace crates unaffected by `changed` that Clippy can exclude safely. */
export function clippyExclusions(changed: readonly string[] | null): string[] {
  if (changed === null) return [];
  const touched = new Set<string>();
  let sawInertScript = false;
  for (const file of changed) {
    if (!within(file, RUST_AREA)) continue;
    if (file === "Cargo.toml" || file.endsWith("/Cargo.toml")) return [];
    if (isClippyInertScript(file)) {
      sawInertScript = true;
      continue;
    }
    const match = CRATE_PATH_PREFIXES.find(([prefix]) => file.startsWith(prefix));
    if (!match) return [];
    for (const crate of match[1]) touched.add(crate);
  }
  if (touched.size === 0) {
    return sawInertScript ? Object.keys(CRATE_DEPS).sort() : [];
  }
  return transitiveExclusions(touched);
}

/** Workspace crates unaffected by `changed` that Cargo can exclude safely for tests.
 * Conservative: fixtures, scripts, parser and any Cargo.toml run the full workspace. */
export function testExclusions(changed: readonly string[] | null): string[] {
  if (changed === null) return [];
  const touched = new Set<string>();
  for (const file of changed) {
    if (!within(file, RUST_AREA)) continue;
    if (file === "Cargo.toml" || file.endsWith("/Cargo.toml")) return [];
    if (file.startsWith("packages/game-engine/tests/fixtures/")) return [];
    const match = CRATE_PATH_PREFIXES.find(([prefix]) => file.startsWith(prefix));
    if (!match) return [];
    for (const crate of match[1]) touched.add(crate);
  }
  if (touched.size === 0) return [];
  return transitiveExclusions(touched);
}

/** Add `--exclude` for unaffected crates while preserving the unified workspace
 * feature graph so excluded crates' dependents never cold-recompile `mtg-compiler`/`mtg-sim`. */
export function scopedCargoArgs(baseArgs: readonly string[], excluded: readonly string[]): string[] {
  if (excluded.length === 0) return [...baseArgs];
  const args = [...baseArgs];
  const excludedSet = new Set(excluded);
  const kept = Object.keys(CRATE_DEPS).filter(c => !excludedSet.has(c));
  const fi = args.indexOf("--features");
  if (fi >= 0 && fi + 1 < args.length) {
    const feats = args[fi + 1].split(",").filter(Boolean);
    const keepScenario = !excludedSet.has("mtg-witness") && feats.includes("mtg-witness/scenario-capture");
    const needSim = kept.some(c => c === "mtg-sim" || CRATE_DEPS[c].includes("mtg-sim"));
    const needCore = kept.some(c => c === "mtg-core" || CRATE_DEPS[c].includes("mtg-core"));
    const needCompiler = kept.some(c => c === "mtg-compiler" || CRATE_DEPS[c].includes("mtg-compiler"));
    const needView = kept.some(c => c === "mtg-view" || CRATE_DEPS[c].includes("mtg-view"));
    const unified: string[] = [];
    // mtg-sim/testkit implies mtg-core/testkit + mtg-compiler/frozen-witness + mtg-view/test-intents.
    if (needSim) unified.push("mtg-sim/testkit");
    else {
      if (needCore) unified.push("mtg-core/testkit");
      else if (needView) unified.push("mtg-view/test-intents");
      if (needCompiler) unified.push("mtg-compiler/frozen-witness");
    }
    if (keepScenario) unified.push("mtg-witness/scenario-capture");
    if (unified.length) args[fi + 1] = unified.join(",");
    else args.splice(fi, 2);
  }
  const sep = args.indexOf("--");
  const extra = excluded.flatMap(crate => ["--exclude", crate]);
  if (sep < 0) args.push(...extra);
  else args.splice(sep, 0, ...extra);
  return args;
}

function gateCacheDir(env: NodeJS.ProcessEnv): string {
  if (env.MTG_ENGINE_GATE_CACHE_DIR) return path.resolve(env.MTG_ENGINE_GATE_CACHE_DIR);
  const base = env.XDG_CACHE_HOME || path.join(os.homedir(), ".cache");
  return path.join(base, "mtg-ecosystem", "gate-cache");
}

/**
 * Exact content key covering every file in RUST_AREA, rustc/clippy versions,
 * gate driver scripts and relevant Cargo/test environment overrides. Returns
 * null when probing fails. MTG_ENGINE_GATE_NO_CACHE=1 skips only the lookup, so
 * a forced uncached gate still seeds the cache for later unchanged reruns.
 */
export function rustGateCacheKey(
  root: string,
  env: NodeJS.ProcessEnv,
  scope: { excludedClippy?: readonly string[]; excludedTests?: readonly string[] } = {},
): string | null {
  const git = (...args: string[]) => {
    const r = spawnSync("git", ["--no-optional-locks", ...args], { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    return r.status === 0 ? r.stdout : null;
  };
  const rustc = spawnSync("rustc", ["-vV"], { cwd: root, env, encoding: "utf8" });
  const clippy = spawnSync("cargo-clippy", ["--version"], { cwd: root, env, encoding: "utf8" });
  if (rustc.status !== 0 || !rustc.stdout.includes("rustc ") || clippy.status !== 0) return null;
  const area = [...RUST_AREA];
  const tree = git("ls-tree", "-r", "-z", "HEAD", "--", ...area);
  const rawStatus = git("status", "--porcelain=v1", "-z", "--untracked-files=all", "--", ...area);
  const stagedDiff = git("diff", "--cached", "--raw", "-z", "--", ...area);
  const lsFiles = git("ls-files", "-v", "-z", "--", ...area);
  if (tree === null || rawStatus === null || stagedDiff === null || lsFiles === null) return null;
  const dirty: string[] = [];
  for (const entry of lsFiles.split("\0")) {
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
    if (xy.includes("R") || xy.includes("C")) {
      const original = entries[++i];
      if (original) dirty.push(original);
    }
  }
  const dirtyInventory = [...new Set(dirty)].sort().map(name => {
    const filename = path.join(root, name);
    let stat: fs.Stats;
    try { stat = fs.lstatSync(filename); } catch { return [name, "missing"]; }
    if (stat.isSymbolicLink()) return [name, "symlink", stat.mode & 0o777, digest(fs.readlinkSync(filename))];
    if (stat.isDirectory()) return [name, "dir", stat.mode & 0o777, ""];
    return [name, "file", stat.mode & 0o777, digest(fs.readFileSync(filename))];
  });
  const envSnapshot = Object.keys(env)
    .filter(k => k === "MTG_RECOVERY" || k === "UPDATE_FORMATS" || k === "RUSTFLAGS" || k === "CARGO_ENCODED_RUSTFLAGS" || k === "CARGO_BUILD_RUSTFLAGS" || k === "RUSTC_WRAPPER" || k.startsWith("CARGO_PROFILE_"))
    .sort()
    .map(k => [k, env[k] ?? ""]);
  const scripts = ["check-engine-driver.ts", "check-engine-fast-gate.ts"].map(name => {
    const p = fileURLToPath(new URL(name, import.meta.url));
    return fs.existsSync(p) ? digest(fs.readFileSync(p)) : "";
  });
  return digest(JSON.stringify({
    version: "rust-gate-v1",
    rustc: rustc.stdout.trim(),
    clippy: clippy.stdout.trim(),
    scripts,
    env: envSnapshot,
    excludedClippy: [...(scope.excludedClippy ?? [])].sort(),
    excludedTests: [...(scope.excludedTests ?? [])].sort(),
    tree,
    rawStatus,
    stagedDiff,
    dirty: dirtyInventory,
  }));
}

function readRustGateCache(cacheDir: string, key: string): boolean {
  const file = path.join(cacheDir, `${key}.json`);
  try {
    const record = JSON.parse(fs.readFileSync(file, "utf8"));
    if (record?.key !== key) return false;
    const now = new Date();
    try { fs.utimesSync(file, now, now); } catch { /* best effort LRU */ }
    return true;
  } catch {
    return false;
  }
}

function writeRustGateCache(cacheDir: string, key: string): void {
  try {
    fs.mkdirSync(cacheDir, { recursive: true });
    const file = path.join(cacheDir, `${key}.json`);
    const tmp = path.join(cacheDir, `.tmp-${key.slice(0, 16)}-${process.pid}.json`);
    fs.writeFileSync(tmp, JSON.stringify({ key, passed_at: new Date().toISOString() }) + "\n");
    fs.renameSync(tmp, file);
    const entries = fs.readdirSync(cacheDir)
      .filter(name => name.endsWith(".json") && !name.startsWith("."))
      .map(name => {
        const p = path.join(cacheDir, name);
        try { return { p, mtime: fs.statSync(p).mtimeMs }; } catch { return null; }
      })
      .filter((e): e is { p: string; mtime: number } => e !== null)
      .sort((a, b) => b.mtime - a.mtime);
    for (const stale of entries.slice(GATE_CACHE_KEEP)) {
      fs.rmSync(stale.p, { force: true });
    }
  } catch { /* caching is best-effort; never fail a passing gate */ }
}

// The repo inputs of each selectable non-Cargo phase. A phase absent from this
// map (the live guards, `format`) always runs.
const scriptsOnly = ["scripts"];
export const PHASE_AREAS: Readonly<Record<string, readonly string[]>> = {
  // Run only when the diff touches the SDK, protocol schema, wire types or consuming packages.
  "sdk-qualification-guard": [
    "packages/game-server/sdk",
    "packages/game-server/src/protocol.rs",
    "packages/game-server/src/protocol",
    "packages/game-engine/crates/view",
    "packages/game",
    "packages/multiverse",
  ],
  "parser-typecheck": ["tsconfig.base.json", "packages/oracle-parser", "scripts", "package.json", "package-lock.json"],
  // A wire change can break the client's tsc (packages/game).
  "client-typecheck": ["packages/game-server/sdk/schema", "packages/game-server/sdk/scripts", "packages/game-server/sdk/src"],
  "archive-parser": ["packages/oracle-parser", "packages/game-engine/tests/fixtures", "package.json", "package-lock.json"],
  "gate-typecheck": ["scripts", "tsconfig.base.json", "package.json", "package-lock.json"],
  "tooling-tests": ["scripts", "package.json", "package-lock.json", "rust-toolchain.toml", ".node-version", "packages/oracle-parser/package.json"],
  "storage-safety": scriptsOnly,
  "frozen-input-store": ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
  "structure-tests": scriptsOnly,
  "cache-tests": scriptsOnly,
  "check-cached-tests": scriptsOnly,
  "deck-harness-tests": ["scripts", "packages/game-engine/tests/fixtures"],
  "review-diff-tests": scriptsOnly,
  "archive-cut-tests": ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
  "stage-deck-tests": scriptsOnly,
  "blocker-probe-tests": scriptsOnly,
  "documentation-tests": scriptsOnly,
};

const within = (file: string, area: readonly string[]) => area.some(entry => file === entry || file.startsWith(`${entry}/`));

/** Paths changed since the merge base with origin/main, or null when there is none. */
export function changedPaths(root: string): string[] | null {
  const git = (...args: string[]) => {
    const result = spawnSync("git", ["--no-optional-locks", ...args], { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    return result.status === 0 ? result.stdout : null;
  };
  const base = git("merge-base", "HEAD", "refs/remotes/origin/main")?.trim();
  if (!base) return null;
  const committed = git("diff", "--name-only", "--no-renames", "-z", base, "HEAD");
  const status = git("status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all");
  if (committed === null || status === null) return null;
  const files = [...committed.split("\0"), ...status.split("\0").map(entry => entry.slice(3))].filter(Boolean);
  return [...new Set(files)].sort();
}

/** Gate phase labels to run for these changed paths (null: every phase). */
export function gateSelection(changed: readonly string[] | null) {
  const phases = engineCheckPlans.gate.phases.map(p => p.label);
  if (changed === null) return { rust: true, run: new Set(phases) };
  const rust = changed.some(file => within(file, RUST_AREA));
  const run = new Set(phases.filter(label =>
    RUST_PHASES.has(label) ? rust : PHASE_AREAS[label] ? changed.some(file => within(file, PHASE_AREAS[label])) : true));
  return { rust, run };
}

// Longest-first priority for parallel multi-binary test scheduling.
const HARNESS_PRIORITY: Record<string, number> = {
  cards: 100,
  mtg_sim: 90,
  recovery: 80,
  rules: 70,
  host: 60,
  mtg_env: 55,
  mtg_compiler: 40,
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
    abortSignal?: AbortSignal;
  },
): Promise<{ code: number | null; signal: NodeJS.Signals | null; cancelled: boolean }> {
  if (options.abortSignal?.aborted) return Promise.resolve({ code: 143, signal: "SIGTERM", cancelled: true });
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
  const cancel = (signal: NodeJS.Signals) => {
    cancelledSignal = signal;
    killGroup(signal);
    escalation ??= setTimeout(() => killGroup("SIGKILL"), 5000);
  };
  const detach = onCancelSignal(cancel);
  const onAbort = () => cancel("SIGTERM");
  options.abortSignal?.addEventListener("abort", onAbort, { once: true });
  return new Promise((resolve, reject) => {
    proc.once("error", error => {
      clearTimeout(escalation);
      options.abortSignal?.removeEventListener("abort", onAbort);
      detach();
      reject(error);
    });
    proc.once("close", (code, signal) => {
      clearTimeout(escalation);
      if (cancelledSignal) killGroup("SIGKILL");
      options.abortSignal?.removeEventListener("abort", onAbort);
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
export function missingExpectedTargets(
  binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[],
  expected: readonly (readonly [string, string])[] = expectedTestTargets,
): string[] {
  const present = new Set(binaries.map(targetId));
  return expected.map(([pkgName, name]) => targetId({ pkgName, name })).filter(id => !present.has(id));
}

export function validateHarnessResults(
  binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[],
  results: readonly TestBinaryResult[],
  expected: readonly (readonly [string, string])[] = expectedTestTargets,
): { ok: boolean; failed: string | null; reason: string | null } {
  const missingBuilt = missingExpectedTargets(binaries, expected);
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
  const expectedNames = new Set(expected.map(([, name]) => name));
  const zeroPassed = results.filter(r => r.passed <= 0).map(targetId);
  const passedNames = new Set(results.filter(r => r.passed > 0).map(r => r.name));
  const missingOrdinary = ordinaryHarnesses.filter(name => expectedNames.has(name) && !passedNames.has(name));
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
  const quiet = !options.verbose && !isVerboseEnv(options.env);
  let stderrOutput = "";
  const hbMs = quiet ? heartbeatIntervalMs(options.env ?? process.env) : 0;
  const heartbeat = hbMs > 0 ? setInterval(() => { process.stderr.write(`check:engine: workspace-tests-build running (${Math.round((performance.now() - started) / 1000)}s)...\n`); }, hbMs) : undefined;
  const result = await spawnManaged("cargo", args, {
    cwd: options.cwd,
    env: { ...(options.env ?? process.env), MTG_ENGINE_RAW_CARGO: "1" },
    stdio: ["inherit", "pipe", quiet ? "pipe" : "inherit"],
    abortSignal: options.abortSignal,
    onStderr: quiet ? chunk => { stderrOutput += chunk; } : undefined,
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
  }).finally(() => clearInterval(heartbeat));
  const wallSeconds = (performance.now() - started) / 1000;
  let code = result.code ?? 1;
  if (quiet && code !== 0 && !result.cancelled && stderrOutput) process.stderr.write(formatPhaseFailure("workspace-tests-build", stderrOutput, code, result.signal));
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
    abortSignal: options.abortSignal,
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
  expected: readonly (readonly [string, string])[] = expectedTestTargets,
): Promise<{ code: number; wallSeconds: number; failed: string | null }> {
  const started = performance.now();
  const preMissing = missingExpectedTargets(binaries, expected);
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
  const threadsFor = (name: string) => Math.min(totalThreads, ["recovery", "rules", "mtg_sim"].includes(name) ? 8 : 4);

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
  const validation = validateHarnessResults(binaries, all, expected);
  if (!validation.ok) {
    if (validation.reason) console.error(validation.reason);
    const failedBin = all.find(r => r.code !== 0);
    return { code: failedBin?.code ?? 1, wallSeconds, failed: validation.failed };
  }
  return { code: 0, wallSeconds, failed: null };
}

export async function runFastGate(
  options: MeasurementOptions,
  changed: readonly string[] | null,
): Promise<{ code: number; completed: string[]; failed: string | null }> {
  const completed: string[] = [];
  const env = options.env ?? process.env;
  const selection = gateSelection(changed);

  let cancelledSignal: NodeJS.Signals | null = null;
  const detachCancel = onCancelSignal(signal => { cancelledSignal = signal; });
  const isCancelled = () => cancelledSignal !== null;
  const cancelledCode = () => 128 + os.constants.signals[cancelledSignal!];
  const finish = (code: number, failed: string | null) => ({ code, completed, failed });

  try {
    const gatePhases = engineCheckPlans.gate.phases;
    options.record({
      kind: "selection",
      changed_files: changed?.length ?? null,
      rust: selection.rust,
      skipped: gatePhases.map(p => p.label).filter(label => !selection.run.has(label)),
    });
    // 0. Fail in the first second, not after Cargo, when client-typecheck's installs are missing.
    if (selection.run.has(clientTypecheck.label)) {
      const deps = await measuredCommand("client-deps", clientTypecheck.command, [...clientTypecheck.args, "--deps-only"], { ...options, env, lockFd: undefined });
      if (deps.code !== 0) return finish(deps.code ?? 1, "client-deps");
    }
    // 1. Cache preflight (must run under held lock fd 3 before Cargo).
    const preflight = await measuredCommand(cachePreflight.label, cachePreflight.command, [...cachePreflight.args], {
      ...options,
      lockFd: options.lockFd,
      env: options.lockFd !== undefined ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (preflight.code !== 0) return finish(preflight.code ?? 1, cachePreflight.label);
    completed.push(cachePreflight.label);

    const phase = (label: string) => gatePhases.find(p => p.label === label)!;
    const excludedClippy = clippyExclusions(changed);
    const excludedTests = testExclusions(changed);
    const clippyBase = phase("clippy");
    const clippyAllExcluded = excludedClippy.length === Object.keys(CRATE_DEPS).length;
    const clippyPhase: CheckPhase = excludedClippy.length
      ? { ...clippyBase, args: scopedCargoArgs(clippyBase.args, excludedClippy) }
      : clippyBase;
    const testsBase = phase("workspace-tests");
    const testsPhase: CheckPhase = excludedTests.length
      ? { ...testsBase, args: scopedCargoArgs(testsBase.args, excludedTests) }
      : testsBase;
    const expectedTargets = excludedTests.length
      ? expectedTestTargets.filter(([pkg]) => !excludedTests.includes(pkg))
      : expectedTestTargets;
    const skipDocTests = excludedTests.includes("mtg-core");
    const rustLane = [
      ...(clippyAllExcluded ? [] : [clippyPhase]),
      ...(skipDocTests ? [] : [phase("doc-tests")]),
    ];
    const reviewDiffBase = phase("review-diff");
    const reviewDiff: CheckPhase = excludedTests.includes("mtg-server")
      ? { ...reviewDiffBase, args: reviewDiffBase.args.map(arg => arg === "--built" ? "--cached" : arg) }
      : reviewDiffBase;
    // client-typecheck rebuilds the SDK, which sdk-qualification-guard may be
    // rebuilding in the pool, so it runs after the pool.
    const later = [clientTypecheck].filter(p => selection.run.has(p.label));
    const nonCargoPhases = gatePhases.filter(p => p.label !== cachePreflight.label && !RUST_PHASES.has(p.label) && selection.run.has(p.label) && !later.includes(p));
    const phaseEnv = (p: CheckPhase) => (p.env ? { ...env, ...p.env } : env);
    const stage0Abort = new AbortController();
    const stage1Abort = new AbortController();
    const stage0Fail: { first: { code: number; failed: string } | null } = { first: null };
    const stage1Fail: { first: { code: number; failed: string } | null } = { first: null };
    const failStage0 = (code: number, failed: string) => {
      stage0Fail.first ??= { code, failed };
      stage0Abort.abort();
    };
    const failStage1 = (code: number, failed: string) => {
      stage1Fail.first ??= { code, failed };
      stage1Abort.abort();
    };
    const stage0 = { ...options, env, lockFd: undefined, concurrency: "overlapped:stage0", abortSignal: stage0Abort.signal };
    const stage1 = { ...options, env, lockFd: undefined, concurrency: "overlapped:stage1", abortSignal: stage1Abort.signal };

    // Stage 0: Cargo test build IN PARALLEL with the non-Cargo lane.
    const runNonCargoLane = async (): Promise<{ code: number; failed: string | null }> => {
      let anyFailed = false;
      const results = await runPool(nonCargoPhases, 6, async p => {
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...stage0, env: phaseEnv(p) });
        const code = res.code ?? 1;
        if (code === 0) completed.push(p.label);
        else { anyFailed = true; failStage0(code, p.label); }
        return { label: p.label, code };
      }, () => anyFailed || stage0Abort.signal.aborted || isCancelled());
      if (stage0Fail.first) return stage0Fail.first;
      const failed = results.find(r => r.code !== 0);
      if (failed) return { code: failed.code, failed: failed.label };
      for (const p of later) {
        if (isCancelled() || stage0Abort.signal.aborted) return { code: cancelledCode(), failed: "cancelled" };
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...stage0, env: phaseEnv(p) });
        if (res.code !== 0) { failStage0(res.code ?? 1, p.label); return { code: res.code ?? 1, failed: p.label }; }
        completed.push(p.label);
      }
      return { code: 0, failed: null };
    };

    if (!selection.rust) {
      const nonCargoResult = await runNonCargoLane();
      if (isCancelled()) return finish(cancelledCode(), "cancelled");
      if (stage0Fail.first) return finish(stage0Fail.first.code, stage0Fail.first.failed);
      return finish(nonCargoResult.code, nonCargoResult.failed);
    }

    const cacheDir = gateCacheDir(env);
    const cacheScope = { excludedClippy, excludedTests };
    const preRustKey = rustGateCacheKey(options.cwd, env, cacheScope);
    if (preRustKey && env.MTG_ENGINE_GATE_NO_CACHE !== "1" && readRustGateCache(cacheDir, preRustKey)) {
      options.record({ kind: "rust-gate-cache", hit: true, key: preRustKey });
      console.error(`rust-gate-cache: unchanged Rust inputs ${preRustKey.slice(0, 16)} passed before; reused (MTG_ENGINE_GATE_NO_CACHE=1 to force)`);
      const cachedDiffArgs = reviewDiffBase.args.map(arg => arg === "--built" ? "--cached" : arg);
      const [nonCargoResult, diffRes] = await Promise.all([
        runNonCargoLane(),
        measuredCommand(reviewDiffBase.label, reviewDiffBase.command, cachedDiffArgs, { ...stage0, env: phaseEnv(reviewDiffBase) }).then(res => {
          if ((res.code ?? 1) !== 0) failStage0(res.code ?? 1, reviewDiffBase.label);
          return res;
        }),
      ]);
      if (isCancelled()) return finish(cancelledCode(), "cancelled");
      if (stage0Fail.first) return finish(stage0Fail.first.code, stage0Fail.first.failed);
      if (nonCargoResult.code !== 0) return finish(nonCargoResult.code, nonCargoResult.failed);
      if (diffRes.code !== 0) return finish(diffRes.code ?? 1, reviewDiffBase.label);
      completed.push("workspace-tests", "clippy", "doc-tests", reviewDiffBase.label);
      return finish(0, null);
    }
    if (preRustKey) options.record({ kind: "rust-gate-cache", hit: false, key: preRustKey });
    if (excludedTests.length) {
      options.record({ kind: "tests-scoped", excluded: excludedTests, expected: expectedTargets.map(([pkg, name]) => `${pkg}/${name}`) });
    }

    const runBuild = async () => {
      const res = await buildTestBinaries(testsPhase, stage0);
      if (res.code !== 0) failStage0(res.code, "workspace-tests-build");
      return res;
    };
    const [buildResult, nonCargoResult] = await Promise.all([
      runBuild(),
      runNonCargoLane(),
    ]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (stage0Fail.first) return finish(stage0Fail.first.code, stage0Fail.first.failed);
    if (buildResult.code !== 0) return finish(buildResult.code, "workspace-tests-build");
    if (nonCargoResult.code !== 0) return finish(nonCargoResult.code, nonCargoResult.failed);
    completed.push("workspace-tests-build");

    // Stage 1: compiled test binaries IN PARALLEL with Clippy and the full doc
    // tests, which share Cargo's lock in sequence.
    const runRustCheckLane = async (): Promise<{ code: number; failed: string | null }> => {
      if (clippyAllExcluded) {
        options.record({ kind: "clippy-scoped", excluded: excludedClippy, skipped: true });
        completed.push("clippy");
      }
      if (skipDocTests) {
        options.record({ kind: "doc-tests-scoped", skipped: true });
        completed.push("doc-tests");
      }
      for (const p of rustLane) {
        if (isCancelled() || stage1Abort.signal.aborted) return { code: cancelledCode(), failed: "cancelled" };
        // `doc-tests` keeps the sequential check that both authority examples ran.
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...stage1, env: phaseEnv(p) });
        if (res.code !== 0) { failStage1(res.code ?? 1, p.label); return { code: res.code ?? 1, failed: p.label }; }
        completed.push(p.label);
      }
      return { code: 0, failed: null };
    };

    const runReviewDiff = async () => {
      if (isCancelled() || stage1Abort.signal.aborted) return cancelledCode();
      const res = await measuredCommand(reviewDiff.label, reviewDiff.command, [...reviewDiff.args], { ...stage1, env: phaseEnv(reviewDiff) });
      if ((res.code ?? 1) !== 0) failStage1(res.code ?? 1, reviewDiff.label);
      return res.code ?? 1;
    };

    const runTests = async () => {
      const res = await runTestBinariesParallel(buildResult.binaries, stage1, () => isCancelled() || stage1Abort.signal.aborted, expectedTargets);
      if (res.code !== 0) failStage1(res.code, res.failed ?? "workspace-tests");
      return res;
    };

    const [testResult, checkResult, diffCode] = await Promise.all([
      runTests(),
      runRustCheckLane(),
      runReviewDiff(),
    ]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (stage1Fail.first) return finish(stage1Fail.first.code, stage1Fail.first.failed);
    if (testResult.code !== 0) return finish(testResult.code, testResult.failed);
    completed.push("workspace-tests");
    if (checkResult.code !== 0) return finish(checkResult.code, checkResult.failed);
    if (preRustKey && rustGateCacheKey(options.cwd, env, cacheScope) === preRustKey) {
      writeRustGateCache(cacheDir, preRustKey);
    }
    if (diffCode !== 0) return finish(diffCode, reviewDiff.label);
    completed.push(reviewDiff.label);
    return finish(0, null);
  } finally {
    detachCancel();
  }
}

/**
 * Overlapped `check:engine` mode: after cache-preflight under the held lock,
 * runs the non-Cargo guards in parallel alongside the sequential Cargo checks
 * (`rust-check`, then `production-check`). Coverage equals `engineCheckPlans.check`.
 */
export async function runFastCheck(
  options: MeasurementOptions,
  changed: readonly string[] | null = null,
): Promise<{ code: number; completed: string[]; failed: string | null }> {
  const completed: string[] = [];
  const env = options.env ?? process.env;
  let cancelledSignal: NodeJS.Signals | null = null;
  const detachCancel = onCancelSignal(signal => { cancelledSignal = signal; });
  const isCancelled = () => cancelledSignal !== null;
  const cancelledCode = () => 128 + os.constants.signals[cancelledSignal!];
  const finish = (code: number, failed: string | null) => ({ code, completed, failed });

  try {
    const preflight = await measuredCommand(cachePreflight.label, cachePreflight.command, [...cachePreflight.args], {
      ...options,
      lockFd: options.lockFd,
      env: options.lockFd !== undefined ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (preflight.code !== 0) return finish(preflight.code ?? 1, cachePreflight.label);
    completed.push(cachePreflight.label);

    const phases = engineCheckPlans.check.phases.filter(p => p.label !== cachePreflight.label);
    const cargoPhases = phases.filter(p => p.command === "cargo");
    const nonCargoPhases = phases.filter(p =>
      p.command !== "cargo" && (changed === null || !PHASE_AREAS[p.label] || changed.some(file => within(file, PHASE_AREAS[p.label]))));
    const phaseEnv = (p: CheckPhase) => (p.env ? { ...env, ...p.env } : env);
    const overlapped = { ...options, env, lockFd: undefined, concurrency: "overlapped:check" };

    const runCargoLane = async (): Promise<{ code: number; failed: string | null }> => {
      for (const p of cargoPhases) {
        if (isCancelled()) return { code: cancelledCode(), failed: "cancelled" };
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...overlapped, env: phaseEnv(p) });
        if (res.code !== 0) return { code: res.code ?? 1, failed: p.label };
        completed.push(p.label);
      }
      return { code: 0, failed: null };
    };
    const runGuardLane = async (): Promise<{ code: number; failed: string | null }> => {
      let anyFailed = false;
      const results = await runPool(nonCargoPhases, 6, async p => {
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...overlapped, env: phaseEnv(p) });
        const code = res.code ?? 1;
        if (code === 0) completed.push(p.label);
        else anyFailed = true;
        return { label: p.label, code };
      }, () => anyFailed || isCancelled());
      const failed = results.find(r => r.code !== 0);
      return failed ? { code: failed.code, failed: failed.label } : { code: 0, failed: null };
    };

    const [cargoResult, guardResult] = await Promise.all([runCargoLane(), runGuardLane()]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (guardResult.code !== 0) return finish(guardResult.code, guardResult.failed);
    if (cargoResult.code !== 0) return finish(cargoResult.code, cargoResult.failed);
    return finish(0, null);
  } finally {
    detachCancel();
  }
}
