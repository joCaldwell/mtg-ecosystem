// Two-level engine verification:
// - `engine:end` (per task, before merge; also `check:engine:gate`): cached-base
//   all-card compare (`--cards-only` standalone), one unified build, `test:cards`,
//   `test:rules`, `test:recovery`, workspace compile, `format`, fast guards;
//   regen & client typecheck only when wire/TS changed; `--identical` for pure
//   rewrites. Writes a verified pass receipt reused by `check:engine:gate`.
// - `engine:batch` (on main after several merges / daily): all workspace tests
//   (with `MTG_RESTORE_EACH_STEP=1` on `cards`), Clippy, doc-tests,
//   `production-check`, `review-diff`, all client typechecks, parser & harness
//   self-tests, archive-cut check (`--cut-archive`), all-card diff vs remembered
//   `last_good_commit`, seeded games (base + new-card pods), and speed.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight, cachePrune, digest, engineCheckPlans, expectedTestTargets,
  nativeEnvironment, nativeLock, onCancelSignal, pinnedRust, sourceIdentity,
  testThreads, withAdvisoryLock, type MeasurementOptions,
} from "./check-engine-driver.ts";
import {
  cargoRuntimeEnv, changedPaths, parsePackageId, parsePassedCount,
  probeRustRuntime, runPool, RUST_AREA, validateHarnessResults,
  type BuiltArtifact, type RustRuntime, type TestBinaryResult,
} from "./check-engine-fast-gate.ts";

export const COMPILER_AREA = [
  "Cargo.toml", "Cargo.lock", "packages/game-engine/crates/de", "packages/game-engine/crates/contracts",
  "packages/game-engine/crates/oracle-ast", "packages/game-engine/crates/compiler",
  "packages/game-engine/crates/catalog", "packages/game-engine/crates/build-id",
  "packages/oracle-parser", "inputs.lock.json", "packages/game-engine/tests/fixtures/accepted-archives.json",
] as const;
export const REGEN_AREA = [
  "packages/game-engine/crates",
  "packages/game-server",
] as const;
const KNOWN_REGEN_FILES = new Set([
  "packages/game-engine/crates/oracle-ast/src/generated.rs",
  "packages/game-engine/crates/oracle-ast/src/printed.rs",
  "packages/game-engine/crates/oracle-ast/src/vocab.rs",
  "packages/game-engine/crates/oracle-ast/src/steps.rs",
  "packages/game-engine/crates/oracle-ast/src/field_inventory.rs",
  "packages/game-server/sdk/schema/protocol.schema.json",
  "packages/game-server/sdk/schema/bootstrap.schema.json",
  "packages/game-engine/crates/core/formats/work.shape",
  "packages/game-engine/crates/core/formats/capture.shape",
  "packages/game-engine/crates/core/formats/snapshot.shape",
]);
export const AST_GEN_AREA = [
  "packages/oracle-parser/src", "scripts/generate-rust-ast.ts", "scripts/generate-rust-step-visitor.ts",
  "scripts/generate-rust-field-inventory.ts", "packages/game-engine/crates/oracle-ast/src",
] as const;
export const CLIENT_AREA = ["packages/game-server/sdk", "packages/game", "packages/game-ui", "packages/multiverse", "packages/deck-builder", "packages/oracle-parser"] as const;
export const PARSER_ARCHIVE_AREA = [
  "packages/oracle-parser", "scripts/archive-parser.ts", "scripts/archive-r7.ts", "scripts/lib",
  "scripts/build-paper-evidence.ts", "scripts/generate-rust-ast.ts", "scripts/ingest-scryfall.ts", "scripts/validate-parser.ts",
] as const;
export const END_FAST_TESTS: readonly (readonly [string, string])[] = [
  ["mtg-witness", "cards"], ["mtg-core-tests", "rules"], ["mtg-core-tests", "recovery"],
];

const SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
const CHECK_SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit,mtg-witness/scenario-capture"];
const END_CACHE_KEEP = 200;
const NOISE_LINE = /^(?:\s*(?:Compiling|Checking|Fresh|Dirty|Updating|Locking|Downloading|Documenting|Blocking|Finished|Running|Doc-tests)\s+|test .+ \.\.\. (?:ok|ignored)\s*$|running \d+ tests?\s*$|✔ )/;
const ERROR_LINE = /(?:^|\s)(?:error(?:\[E\d+\]|\s+TS\d+)?:|FAIL\b|FAILED\b|AssertionError|panicked at|Diff in |exceed|missing target|missing anchor|not ok\b|✖|fatal runtime error)/;
const within = (file: string, area: readonly string[]) => area.some(e => file === e || file.startsWith(`${e}/`));
const sanitize = (s: string) => s.replace(/[^A-Za-z0-9_.-]+/g, "-");
const relPath = (root: string, file: string | null) => {
  if (!file) return "";
  const rel = path.relative(root, file);
  return rel && !rel.startsWith("..") ? rel : file;
};

export interface StepResult {
  label: string;
  status: "pass" | "fail" | "skip";
  code: number;
  secs: number;
  rerun: string;
  logFile: string | null;
  firstErrors: string[];
  reason?: string;
  stdout?: string;
}

export interface CardCompareSummary {
  skipped: boolean;
  reason?: string | null;
  base: string;
  head: string;
  base_cache?: string;
  main_count: number | null;
  head_count: number | null;
  gained_count: number;
  lost_count: number;
  lost_by_reason?: { reason: string; count: number; sample: string[] }[];
  changed_count: number;
  lost_sample: string[];
  gained_sample: string[];
  bulk_dir: string | null;
  manifest_sha256: string | null;
  secs: number;
  outDir: string;
}

export interface BatchState {
  last_good_commit: string;
  last_good_at: string;
  speed_decisions_per_sec: number | null;
  card_count: number | null;
  archive_sha256: string | null;
  pod_proofs: string[];
}

export function firstErrorLines(text: string, maxLines = 12): string[] {
  const clean = stripVTControlCharacters(text).replaceAll("\r\n", "\n").split("\n")
    .map(l => l.trimEnd()).filter(l => l.length > 0 && !NOISE_LINE.test(l));
  if (clean.length <= maxLines) return clean;
  const picked: string[] = [];
  for (let i = 0; i < clean.length && picked.length < maxLines; i++) {
    if (!ERROR_LINE.test(clean[i])) continue;
    for (let j = i; j < Math.min(clean.length, i + 3) && picked.length < maxLines; j++) {
      if (j > i && ERROR_LINE.test(clean[j])) break;
      picked.push(clean[j]);
    }
  }
  return picked.length ? picked : clean.slice(-maxLines);
}

function gitOut(root: string, ...args: string[]): string | null {
  const r = spawnSync("git", ["--no-optional-locks", ...args], { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  return r.status === 0 ? r.stdout.trim() : null;
}

function dirtyFileHashes(root: string): Map<string, string> {
  const map = new Map<string, string>();
  const status = spawnSync("git", ["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"], {
    cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024,
  });
  if (status.status !== 0) return map;
  const entries = status.stdout.split("\0");
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i];
    if (!entry) continue;
    const xy = entry.slice(0, 2);
    const file = entry.slice(3);
    if (file) {
      const full = path.join(root, file);
      let h = "missing";
      try {
        const st = fs.lstatSync(full);
        h = st.isSymbolicLink() ? `link:${fs.readlinkSync(full)}` : st.isDirectory() ? "dir" : digest(fs.readFileSync(full));
      } catch { /* missing */ }
      map.set(file, `${xy}:${h}`);
    }
    if (xy.includes("R") || xy.includes("C")) i++;
  }
  return map;
}

function diffFileMaps(before: Map<string, string>, after: Map<string, string>, ignore?: ReadonlySet<string>): string[] {
  const keys = new Set([...before.keys(), ...after.keys()]);
  const changed: string[] = [];
  for (const k of [...keys].sort()) {
    if (ignore?.has(k)) continue;
    if (before.get(k) !== after.get(k)) changed.push(k);
  }
  return changed;
}

export function resolveMergeBase(root: string, explicitBase?: string | null): string | null {
  if (!explicitBase) return gitOut(root, "merge-base", "HEAD", "refs/remotes/origin/main");
  const ref = gitOut(root, "rev-parse", "--verify", "--quiet", `${explicitBase}^{commit}`);
  if (!ref) throw new Error(`Base ref not found: ${explicitBase}`);
  return ref;
}

const endCacheDir = (env: NodeJS.ProcessEnv) =>
  env.MTG_ENGINE_GATE_CACHE_DIR ? path.resolve(env.MTG_ENGINE_GATE_CACHE_DIR) : path.join(env.XDG_CACHE_HOME || path.join(os.homedir(), ".cache"), "mtg-ecosystem", "gate-cache");

/** Exact content key for an `engine:end` / `check:engine:gate` pass on this tree and base. */
export function endPassCacheKey(root: string, env: NodeJS.ProcessEnv, baseCommit: string | null = null): string | null {
  try {
    const id = sourceIdentity(root);
    const rustc = spawnSync("rustc", ["-vV"], { cwd: root, env, encoding: "utf8" });
    if (rustc.status !== 0 || !rustc.stdout.includes("rustc ")) return null;
    const drivers = ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts", "card-compare.py"].map(name => {
      const p = fileURLToPath(new URL(name, import.meta.url));
      return fs.existsSync(p) ? digest(fs.readFileSync(p)) : "";
    });
    const envSnap = Object.keys(env)
      .filter(k => k === "MTG_RESTORE_EACH_STEP" || k === "UPDATE_FORMATS" || k === "RUSTFLAGS" || k === "CARGO_ENCODED_RUSTFLAGS" || k === "CARGO_BUILD_RUSTFLAGS" || k === "RUSTC_WRAPPER" || k.startsWith("CARGO_PROFILE_"))
      .sort().map(k => [k, env[k] ?? ""]);
    return digest(JSON.stringify({ version: "engine-end-v2", base: baseCommit, inventory: id.worktree_inventory_sha256, rustc: rustc.stdout.trim(), node: process.version, drivers, env: envSnap }));
  } catch { return null; }
}

export function readEndPassCache(env: NodeJS.ProcessEnv, key: string): { passed_at: string; wall_seconds?: number } | null {
  if (env.MTG_ENGINE_GATE_NO_CACHE === "1") return null;
  const file = path.join(endCacheDir(env), `end-${key}.json`);
  try {
    const rec = JSON.parse(fs.readFileSync(file, "utf8"));
    if (rec?.key !== key) return null;
    try { fs.utimesSync(file, new Date(), new Date()); } catch { /* best effort */ }
    return rec;
  } catch { return null; }
}

export function writeEndPassCache(env: NodeJS.ProcessEnv, key: string, wallSeconds: number): void {
  try {
    const dir = endCacheDir(env);
    fs.mkdirSync(dir, { recursive: true });
    const file = path.join(dir, `end-${key}.json`);
    const tmp = path.join(dir, `.tmp-end-${key.slice(0, 16)}-${process.pid}.json`);
    fs.writeFileSync(tmp, JSON.stringify({ key, passed_at: new Date().toISOString(), wall_seconds: Number(wallSeconds.toFixed(2)) }) + "\n");
    fs.renameSync(tmp, file);
    const entries = fs.readdirSync(dir).filter(n => n.startsWith("end-") && n.endsWith(".json"))
      .map(n => { const p = path.join(dir, n); try { return { p, m: fs.statSync(p).mtimeMs }; } catch { return null; } })
      .filter((e): e is { p: string; m: number } => e !== null).sort((a, b) => b.m - a.m);
    for (const stale of entries.slice(END_CACHE_KEEP)) fs.rmSync(stale.p, { force: true });
  } catch { /* best effort */ }
}

const batchStatePath = (env: NodeJS.ProcessEnv) =>
  env.MTG_ENGINE_BATCH_STATE ? path.resolve(env.MTG_ENGINE_BATCH_STATE) : path.join(os.homedir(), ".local/share/mtg-ecosystem/engine-verification/batch-state.json");

export function readBatchState(env: NodeJS.ProcessEnv): BatchState | null {
  try {
    const raw = JSON.parse(fs.readFileSync(batchStatePath(env), "utf8"));
    return typeof raw?.last_good_commit === "string" && raw.last_good_commit.length >= 7 ? raw as BatchState : null;
  } catch { return null; }
}

export function writeBatchState(env: NodeJS.ProcessEnv, state: BatchState): void {
  const file = batchStatePath(env);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.tmp-${process.pid}`;
  fs.writeFileSync(tmp, JSON.stringify(state, null, 2) + "\n", "utf8");
  fs.renameSync(tmp, file);
}

/** Atomically advance `batch-state.json` under an exclusive lock, only when `head`
 * is on `origin/main` and descends from any already-stored `last_good_commit`. */
export async function recordBatchStateIfForward(root: string, env: NodeJS.ProcessEnv, state: BatchState): Promise<{ recorded: boolean; reason: string }> {
  const isAnc = (a: string, b: string) => spawnSync("git", ["--no-optional-locks", "merge-base", "--is-ancestor", a, b], { cwd: root }).status === 0;
  if (!isAnc(state.last_good_commit, "refs/remotes/origin/main")) {
    return { recorded: false, reason: `${state.last_good_commit.slice(0, 12)} is not on origin/main` };
  }
  const lockFile = `${batchStatePath(env)}.lock`;
  let outcome = { recorded: false, reason: "" };
  await withAdvisoryLock(lockFile, { cwd: root, env, record: () => {} } satisfies MeasurementOptions, async () => {
    const cur = readBatchState(env);
    if (cur && cur.last_good_commit !== state.last_good_commit && !isAnc(cur.last_good_commit, state.last_good_commit)) {
      outcome = { recorded: false, reason: `refusing to move last_good_commit backwards from ${cur.last_good_commit.slice(0, 12)}` };
      return;
    }
    writeBatchState(env, state);
    outcome = { recorded: true, reason: `recorded last_good_commit=${state.last_good_commit.slice(0, 12)} (${batchStatePath(env)})` };
  });
  return outcome;
}

function spawnCapture(
  command: string,
  args: readonly string[],
  opts: { cwd: string; env: NodeJS.ProcessEnv; lockFd?: number; onStdoutLine?: (line: string) => void },
): Promise<{ code: number; signal: NodeJS.Signals | null; stdout: string; combined: string; secs: number }> {
  const started = performance.now();
  return new Promise(resolve => {
    const proc = spawn(command, [...args], { cwd: opts.cwd, env: opts.env, detached: true, stdio: ["ignore", "pipe", "pipe", ...(opts.lockFd === undefined ? [] : [opts.lockFd])] });
    const out: Buffer[] = [], all: Buffer[] = [];
    if (proc.stdout && opts.onStdoutLine) createInterface({ input: proc.stdout }).on("line", opts.onStdoutLine);
    proc.stdout?.on("data", c => { out.push(c); all.push(c); });
    proc.stderr?.on("data", c => { all.push(c); });
    let cancelled: NodeJS.Signals | undefined;
    let esc: NodeJS.Timeout | undefined;
    const killGroup = (sig: NodeJS.Signals) => { if (proc.pid) try { process.kill(-proc.pid, sig); } catch (e: any) { if (e.code !== "ESRCH") throw e; } };
    const detach = onCancelSignal(sig => { cancelled = sig; killGroup(sig); esc ??= setTimeout(() => killGroup("SIGKILL"), 5000); });
    proc.once("error", err => { clearTimeout(esc); detach(); resolve({ code: 1, signal: null, stdout: "", combined: `${err.message}\n`, secs: (performance.now() - started) / 1000 }); });
    proc.once("close", (code, signal) => {
      clearTimeout(esc);
      if (cancelled) killGroup("SIGKILL");
      detach();
      const sig = cancelled ?? signal;
      const finalCode = cancelled ? 128 + os.constants.signals[cancelled] : (code ?? (sig ? 128 + os.constants.signals[sig] : 1));
      resolve({ code: finalCode, signal: sig, stdout: Buffer.concat(out).toString("utf8"), combined: Buffer.concat(all).toString("utf8"), secs: (performance.now() - started) / 1000 });
    });
  });
}

async function runStep(
  label: string, command: string, args: readonly string[], rerun: string,
  ctx: { cwd: string; env: NodeJS.ProcessEnv; logDir: string; lockFd?: number; extraEnv?: Record<string, string> },
): Promise<StepResult> {
  const logFile = path.join(ctx.logDir, `${sanitize(label)}.log`);
  const res = await spawnCapture(command, args, { cwd: ctx.cwd, env: ctx.extraEnv ? { ...ctx.env, ...ctx.extraEnv } : ctx.env, lockFd: ctx.lockFd });
  fs.writeFileSync(logFile, res.combined, "utf8");
  return { label, status: res.code === 0 ? "pass" : "fail", code: res.code, secs: res.secs, rerun, logFile, firstErrors: res.code === 0 ? [] : firstErrorLines(res.combined), stdout: res.stdout };
}

async function buildArtifacts(
  label: string, cargoArgs: readonly string[], rerun: string,
  ctx: { cwd: string; env: NodeJS.ProcessEnv; logDir: string },
): Promise<{ step: StepResult; binaries: BuiltArtifact[] }> {
  const logFile = path.join(ctx.logDir, `${sanitize(label)}.log`);
  const binaries: BuiltArtifact[] = [];
  const res = await spawnCapture("cargo", [...cargoArgs, "--no-run", "--message-format=json-render-diagnostics"], {
    cwd: ctx.cwd,
    env: { ...ctx.env, MTG_ENGINE_RAW_CARGO: "1" },
    onStdoutLine: line => {
      if (!line.startsWith("{")) return;
      let msg: any;
      try { msg = JSON.parse(line); } catch { return; }
      if (msg.reason !== "compiler-artifact" || typeof msg.executable !== "string" || !msg.profile?.test) return;
      const pkg = typeof msg.package_id === "string" ? parsePackageId(msg.package_id) : null;
      if (!pkg || typeof msg.manifest_path !== "string") return;
      binaries.push({ name: msg.target.name, kind: Array.isArray(msg.target?.kind) ? msg.target.kind : [], pkgName: pkg.name, pkgVersion: pkg.version, executable: msg.executable, manifestPath: msg.manifest_path });
    },
  });
  const diag = res.combined.split("\n").filter(l => !l.startsWith('{"reason":')).join("\n") || res.combined;
  fs.writeFileSync(logFile, diag, "utf8");
  return { step: { label, status: res.code === 0 ? "pass" : "fail", code: res.code, secs: res.secs, rerun, logFile, firstErrors: res.code === 0 ? [] : firstErrorLines(diag) }, binaries };
}

async function runTestBinaryDirect(
  bin: BuiltArtifact, threads: number, runtime: RustRuntime,
  ctx: { env: NodeJS.ProcessEnv; logDir: string; extraEnv?: Record<string, string> },
): Promise<{ step: StepResult; raw: TestBinaryResult }> {
  const label = `test:${bin.name}`;
  const logFile = path.join(ctx.logDir, `${sanitize(label)}.log`);
  const env: NodeJS.ProcessEnv = { ...ctx.env, ...cargoRuntimeEnv(bin, runtime, ctx.env), ...(ctx.extraEnv ?? {}) };
  const res = await spawnCapture(bin.executable, [`--test-threads=${threads}`, "-q"], { cwd: path.dirname(bin.manifestPath), env });
  fs.writeFileSync(logFile, res.combined, "utf8");
  const passed = parsePassedCount(res.stdout);
  const code = res.code !== 0 ? res.code : (passed > 0 ? 0 : 1);
  const flag = bin.kind.includes("lib") ? "--lib" : `--test ${bin.name}`;
  const prefix = ctx.extraEnv?.MTG_RESTORE_EACH_STEP ? `MTG_RESTORE_EACH_STEP=${ctx.extraEnv.MTG_RESTORE_EACH_STEP} ` : "";
  const rerun = `${prefix}sh scripts/engine-env.sh npm run engine:dev -- test -p ${bin.pkgName} ${flag}`;
  const firstErrors = code === 0 ? [] : (res.code === 0 ? [`${bin.pkgName}/${bin.name}: expected passing tests, got 0`] : firstErrorLines(res.combined));
  return {
    step: { label, status: code === 0 ? "pass" : "fail", code, secs: res.secs, rerun, logFile, firstErrors },
    raw: { name: bin.name, pkgName: bin.pkgName, kind: bin.kind, code, signal: res.signal, passed, wallSeconds: res.secs },
  };
}

const fastGuards = (): { label: string; command: string; args: readonly string[]; rerun: string }[] => [
  { label: "format", command: "python3", args: ["-B", "scripts/check-cached.py", "format"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py format" },
  { label: "docs", command: "python3", args: ["-B", "scripts/check-docs.py"], rerun: "npm run check:docs" },
  { label: "test-budget", command: "python3", args: ["-B", "scripts/check-test-budget.py"], rerun: "npm run check:tests" },
  { label: "structure", command: "python3", args: ["-B", "scripts/engine-structure-check.py"], rerun: "python3 -B scripts/engine-structure-check.py" },
  { label: "seats", command: "python3", args: ["-B", "scripts/check-seats.py"], rerun: "python3 -B scripts/check-seats.py" },
  { label: "formats", command: "python3", args: ["-B", "scripts/check-formats.py"], rerun: "python3 -B scripts/check-formats.py" },
  { label: "boundaries", command: "sh", args: ["-ec", "node packages/game/scripts/check-boundaries.ts && node packages/game-ui/scripts/check-boundaries.mjs"], rerun: "node packages/game/scripts/check-boundaries.ts && node packages/game-ui/scripts/check-boundaries.mjs" },
  { label: "image-files", command: "node", args: ["packages/deck-builder/scripts/check-image-files.mjs"], rerun: "node packages/deck-builder/scripts/check-image-files.mjs" },
];

function writeTimingFile(mode: string, steps: StepResult[], code: number, wallSecs: number) {
  if (!process.env.MTG_ENGINE_TIMING_FILE) return;
  const tf = path.resolve(process.env.MTG_ENGINE_TIMING_FILE);
  fs.mkdirSync(path.dirname(tf), { recursive: true });
  const recs = steps.map(s => JSON.stringify({ kind: "command", label: s.label, code: s.code, status: s.status, dispatch_wall_seconds: s.secs }));
  recs.push(JSON.stringify({ kind: "phases-complete", mode, code, wall_seconds: wallSecs }));
  fs.writeFileSync(tf, `${recs.join("\n")}\n`, "utf8");
}

function printSummaryPage(p: {
  title: string; headerMeta: string; commits?: string[]; steps: StepResult[];
  cards: CardCompareSummary | null; gamesLines?: string[]; extraFooter?: string[];
  root: string; wallSecs: number; logDir: string;
}) {
  const passed = p.steps.filter(s => s.status === "pass");
  const failed = p.steps.filter(s => s.status === "fail");
  const skipped = p.steps.filter(s => s.status === "skip");
  const lines = [`${p.title}  ${p.headerMeta}  wall=${p.wallSecs.toFixed(1)}s  logs=${relPath(p.root, p.logDir)}`];
  if (p.commits?.length) {
    lines.push(`COMMITS (${p.commits.length}):`, ...p.commits.slice(0, 10).map(c => `  ${c}`));
    if (p.commits.length > 10) lines.push(`  ... (+${p.commits.length - 10} more)`);
  }
  if (p.cards) {
    const c = p.cards;
    if (c.skipped) lines.push(`CARDS vs ${c.base.slice(0, 10)}: unchanged (${c.reason ?? "compiler inputs unchanged"}${c.main_count !== null ? `, ${c.main_count} compiled` : ""})`);
    else {
      lines.push(`CARDS vs ${c.base.slice(0, 10)} (${c.secs.toFixed(1)}s, base=${c.base_cache ?? "cache"}): ${c.main_count} -> ${c.head_count} (+${c.gained_count} gained, -${c.lost_count} lost, ~${c.changed_count} changed)`);
      if (c.lost_count > 0) {
        lines.push(`  LOST (${c.lost_count}) by refusal reason (full list: ${relPath(p.root, path.join(c.outDir, "lost.txt"))}):`);
        if (c.lost_by_reason?.length) {
          for (const g of c.lost_by_reason.slice(0, 10)) {
            const more = g.count > g.sample.length ? ` (+${g.count - g.sample.length} more)` : "";
            lines.push(`    ${g.count}x ${g.reason} (${g.sample.join(", ")}${more})`);
          }
          if (c.lost_by_reason.length > 10) lines.push(`    ... (+${c.lost_by_reason.length - 10} more reasons)`);
        } else if (c.lost_sample.length) {
          lines.push(`    ${c.lost_sample.join(", ")}${c.lost_count > c.lost_sample.length ? ` (+${c.lost_count - c.lost_sample.length} more)` : ""}`);
        }
      }
      if (c.gained_sample.length) lines.push(`  GAINED (${c.gained_count}): ${c.gained_sample.join(", ")}${c.gained_count > c.gained_sample.length ? ` (+${c.gained_count - c.gained_sample.length} more)` : ""}`);
      lines.push(`  files: ${relPath(p.root, path.join(c.outDir, "gained.txt"))}, ${relPath(p.root, path.join(c.outDir, "lost.txt"))}, ${relPath(p.root, path.join(c.outDir, "changed.txt"))}`);
    }
  }
  lines.push(`PASS (${passed.length}): ${passed.map(s => `${s.label} (${s.secs.toFixed(1)}s)`).join(", ") || "none"}`);
  if (skipped.length) lines.push(`SKIP (${skipped.length}): ${skipped.map(s => `${s.label}${s.reason ? ` [${s.reason}]` : ""}`).join(", ")}`);
  if (failed.length) {
    lines.push(`FAIL (${failed.length}):`);
    for (const f of failed) {
      lines.push(`  ${f.label} (${f.secs.toFixed(1)}s, exit ${f.code}) — rerun: ${f.rerun}`, ...f.firstErrors.slice(0, 8).map(e => `    ${e}`));
      if (f.logFile) lines.push(`    log: ${relPath(p.root, f.logFile)}`);
    }
  }
  if (p.gamesLines?.length) lines.push(...p.gamesLines);
  if (p.extraFooter?.length) lines.push(...p.extraFooter);
  (failed.length ? process.stderr : process.stdout).write(`${lines.join("\n")}\n`);
}

async function runCardCompare(
  baseRef: string, simBin: string, cardsDir: string,
  opts: { cwd: string; env: NodeJS.ProcessEnv; logDir: string; force: boolean; keepBulk: boolean },
): Promise<{ step: StepResult; summary: CardCompareSummary | null }> {
  const args = [
    "-B", "scripts/card-compare.py", "compare", "--base", baseRef, "--sim", simBin, "--out", cardsDir,
    ...(opts.force ? ["--force"] : []),
    ...(opts.keepBulk ? ["--keep-bulk"] : []),
  ];
  const step = await runStep("card-compare", "python3", args, `sh scripts/engine-env.sh npm run engine:end -- --cards-only --base ${baseRef}`, { cwd: opts.cwd, env: opts.env, logDir: opts.logDir });
  let summary: CardCompareSummary | null = null;
  if (step.status === "pass" && step.stdout) {
    try { summary = { ...JSON.parse(step.stdout.trim().split("\n").at(-1)!), outDir: cardsDir }; } catch { /* ignore */ }
  }
  return { step, summary };
}

function summarizePodRun(rawStdout: string, opts: { failOnStopLimit?: boolean; seedStart?: number } = {}) {
  const report = JSON.parse(rawStdout);
  const rows: any[] = report.rows ?? [];
  const proofsRaw: any[] = report.proofs ?? [];
  const proofs = proofsRaw.map(p => `${p.state_sha256 ?? ""}:${p.journal_sha256 ?? ""}`);
  const decisions = Number(report.decisions ?? rows.reduce((a, r) => a + Number(r.decisions ?? 0), 0));
  const secs = typeof report.wall_ns === "number" ? report.wall_ns / 1e9 : 0;
  const decisionsPerSec = typeof report.decisions_per_second === "number" ? report.decisions_per_second : (secs > 0 ? decisions / secs : 0);
  const faults: { msg: string; seed: number }[] = [];
  const seedBase = opts.seedStart ?? Number(report.seed_start ?? 0);
  const okOutcomes = opts.failOnStopLimit
    ? new Set(["win", "draw", "finished", "turn_limit"])
    : new Set(["win", "draw", "finished", "turn_limit", "decision_limit", "step_limit", "budget_capped"]);
  for (const p of proofsRaw) {
    if (p?.error) faults.push({ msg: `proof: ${p.error}`, seed: seedBase + Number(p.case?.seed_index ?? 0) });
  }
  for (const r of rows) {
    const out = String(r.outcome ?? "").toLowerCase();
    if (r.error || (out && !okOutcomes.has(out))) {
      const msg = `${r.error ?? r.outcome}${r.detail ? ` (${r.detail})` : ""}`;
      faults.push({ msg, seed: seedBase + Number(r.case?.seed_index ?? 0) });
    }
  }
  return { games: Number(report.games ?? rows.length), decisions, secs, decisionsPerSec, proofs, faults, errors: faults.map(f => `seed ${f.seed}: ${f.msg}`) };
}

// ---------- `npm run engine:end` (per-task fast check & gate) ----------------

export function parseEndArgs(argv: string[]) {
  const o = { cardsOnly: false, forceCards: false, noRegen: false, verbose: false, base: null as string | null, outDir: null as string | null, planOnly: false, help: false };
  const bools: Record<string, "cardsOnly" | "forceCards" | "noRegen" | "verbose" | "planOnly" | "help"> = {
    "--cards-only": "cardsOnly", "--cards": "forceCards", "--no-regen": "noRegen",
    "--verbose": "verbose", "-v": "verbose", "--plan": "planOnly", "-h": "help", "--help": "help",
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a in bools) o[bools[a]] = true;
    else if (a === "--base" || a === "--out") {
      if (++i >= argv.length) throw new Error(`${a} requires a value`);
      if (a === "--base") o.base = argv[i]; else o.outDir = argv[i];
    } else throw new Error(`Unknown engine:end argument: ${a}`);
  }
  return o;
}

export async function runEngineEnd(argv: string[], root: string, extra: { fromGate?: boolean } = {}): Promise<number> {
  const started = performance.now();
  let opts: ReturnType<typeof parseEndArgs>;
  try { opts = parseEndArgs(argv); } catch (err) { console.error(`engine:end: ${(err as Error).message}`); return 2; }
  if (opts.help) {
    console.log("Usage: npm run engine:end -- [--cards-only] [--cards] [--no-regen] [--base REF] [--out DIR] [--plan]");
    console.log("Per-task end check (<3 min): cached-base card compare, compile, test:cards/rules/recovery, format, fast guards; regen & client typecheck when core/view/server/TS changed.");
    return 0;
  }
  const noRegen = opts.noRegen || Boolean(extra.fromGate);
  const branch = gitOut(root, "branch", "--show-current") || "(detached)";
  const baseCommit = resolveMergeBase(root, opts.base);
  if (!baseCommit) {
    console.error("engine:end: missing merge base with origin/main; run `git fetch origin main` or pass --base REF");
    return 2;
  }
  const changed = changedPaths(root, baseCommit);
  const touches = (area: readonly string[]) => changed === null || changed.some(f => within(f, area));
  const rustChanged = touches(RUST_AREA), compilerChanged = touches(COMPILER_AREA), regenChanged = touches(REGEN_AREA);
  const astChanged = touches(AST_GEN_AREA), clientChanged = touches(CLIENT_AREA);
  const parserChanged = touches(["packages/oracle-parser"]);
  const scriptsChanged = touches(["scripts", "tsconfig.base.json", "package.json", "package-lock.json"]);

  if (opts.planOnly) {
    console.log(JSON.stringify({
      mode: opts.cardsOnly ? "cards-only" : (extra.fromGate ? "gate" : "end"),
      branch, base: baseCommit, changed_count: changed?.length ?? null,
      rustChanged, compilerChanged, regenChanged, astChanged, clientChanged, parserChanged, scriptsChanged,
      noRegen,
      fast_tests: rustChanged && !opts.cardsOnly ? END_FAST_TESTS.map(([p, t]) => `${p}/${t}`) : [],
    }, null, 2));
    return 0;
  }

  const env = nativeEnvironment(root);
  const preKey = endPassCacheKey(root, env, baseCommit);
  const preHead = gitOut(root, "rev-parse", "HEAD");
  const preFiles = dirtyFileHashes(root);
  if (extra.fromGate && !opts.cardsOnly && !opts.forceCards) {
    if (preKey && readEndPassCache(env, preKey)) {
      console.log(`check:engine:gate: ok (reused verified engine:end pass ${preKey.slice(0, 12)}, ${((performance.now() - started) / 1000).toFixed(1)}s)`);
      return 0;
    }
  }

  pinnedRust(root);
  const stamp = `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}`;
  const logDir = opts.outDir ? path.resolve(root, opts.outDir) : path.join(root, "generated", "engine-end", opts.cardsOnly ? `cards-${stamp}` : stamp);
  fs.mkdirSync(logDir, { recursive: true });
  const targetDir = env.CARGO_TARGET_DIR ?? path.join(root, "target/engine");
  const steps: StepResult[] = [];
  let cardsSummary: CardCompareSummary | null = null;
  let exitCode = 0;

  await withAdvisoryLock(nativeLock(root, env), { cwd: root, env, record: () => {} } satisfies MeasurementOptions, async lockFd => {
    const preflight = await runStep(cachePreflight.label, cachePreflight.command, cachePreflight.args, "sh scripts/engine-env.sh python3 -B scripts/engine-cache.py check", { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } });
    steps.push(preflight);
    if (preflight.status === "fail") { exitCode = preflight.code; return; }

    const simBin = path.join(targetDir, "debug/mtg-sim");
    const serverBin = path.join(targetDir, "debug/mtg-server");
    const cardsDir = path.join(logDir, "cards");
    const prune = () => runStep(cachePrune.label, cachePrune.command, cachePrune.args, "python3 -B scripts/engine-cache.py prune", { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } }).catch(() => undefined);

    if (opts.cardsOnly) {
      if (compilerChanged || opts.forceCards || !fs.existsSync(simBin)) {
        const b = await runStep("build-sim", "cargo", ["build", ...SHAPE, "--bin", "mtg-sim"], "sh scripts/engine-env.sh cargo build --locked --workspace --features mtg-core/testkit --bin mtg-sim", { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir });
        steps.push(b);
        if (b.status === "fail") { exitCode = b.code; return; }
      }
      const cmp = await runCardCompare(baseCommit, simBin, cardsDir, { cwd: root, env, logDir, force: opts.forceCards || compilerChanged, keepBulk: false });
      steps.push(cmp.step);
      cardsSummary = cmp.summary;
      exitCode = cmp.step.status === "fail" ? cmp.step.code : 0;
      await prune();
      return;
    }

    if (astChanged) {
      for (const [label, script] of [["generated-ast", "scripts/generate-rust-ast.ts"], ["generated-step-visitor", "scripts/generate-rust-step-visitor.ts"], ["generated-field-inventory", "scripts/generate-rust-field-inventory.ts"]] as const) {
        const chk = await runStep(label, "node", [script, "--check"], `node ${script}`, { cwd: root, env, logDir });
        steps.push(chk.status === "fail" && !noRegen ? await runStep(`${label}-regen`, "node", [script], `node ${script}`, { cwd: root, env, logDir }) : chk);
      }
    }

    const guards = [
      ...fastGuards(),
      ...(parserChanged ? [{ label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py parser-typecheck" }] : []),
      ...(scriptsChanged ? [{ label: "gate-typecheck", command: "node", args: ["node_modules/typescript/bin/tsc", "-p", "scripts/tsconfig.json"], rerun: "node node_modules/typescript/bin/tsc -p scripts/tsconfig.json" }] : []),
    ];

    let builtTests: BuiltArtifact[] = [];
    let buildOk = !rustChanged;
    const needSim = compilerChanged || opts.forceCards;
    const needServer = regenChanged;

    await Promise.all([
      (async () => {
        if (!rustChanged) return;
        const tb = await buildArtifacts("build-fast-tests", ["test", ...SHAPE, "--test", "cards", "--test", "rules", "--test", "recovery"], "sh scripts/engine-env.sh cargo test --locked --workspace --features mtg-core/testkit --test cards --test rules --test recovery --no-run", { cwd: root, env, logDir });
        steps.push(tb.step);
        builtTests = tb.binaries;
        buildOk = tb.step.status === "pass";
        if (buildOk && (needSim || needServer)) {
          const binArgs = ["build", ...SHAPE, ...(needSim ? ["--bin", "mtg-sim"] : []), ...(needServer ? ["--bin", "mtg-server"] : [])];
          const bb = await runStep("build-bins", "cargo", binArgs, `sh scripts/engine-env.sh cargo ${binArgs.join(" ")}`, { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir });
          steps.push(bb);
          if (bb.status === "fail") buildOk = false;
        }
      })(),
      runPool(guards, 6, g => runStep(g.label, g.command, g.args, g.rerun, { cwd: root, env, logDir })).then(r => { steps.push(...r); }),
    ]);

    // Any core/view/server edit checks/refreshes exported schema and shape fingerprints without a hand-made wire path list.
    let schemaChanged = false;
    if (regenChanged && buildOk && fs.existsSync(serverBin)) {
      const schemaFiles = ["packages/game-server/sdk/schema/protocol.schema.json", "packages/game-server/sdk/schema/bootstrap.schema.json"];
      const before = schemaFiles.map(f => fs.existsSync(path.join(root, f)) ? digest(fs.readFileSync(path.join(root, f))) : "");
      if (!noRegen) {
        steps.push(await runStep("regen-schema", process.execPath, ["packages/game-server/sdk/scripts/refresh-schema.mjs"], "node packages/game-server/sdk/scripts/refresh-schema.mjs", { cwd: root, env, logDir, extraEnv: { MTG_SERVER_BIN: serverBin } }));
        const after = schemaFiles.map(f => fs.existsSync(path.join(root, f)) ? digest(fs.readFileSync(path.join(root, f))) : "");
        schemaChanged = before.some((b, i) => b !== after[i]);
      } else {
        const ops: [string, string][] = [["schema", schemaFiles[0]], ["bootstrap-schema", schemaFiles[1]]];
        let mismatch: string | null = null;
        for (const [op, file] of ops) {
          const r = spawnSync(serverBin, [op], { cwd: root, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
          if (r.status !== 0) { mismatch = `mtg-server ${op} failed`; break; }
          const tracked = fs.existsSync(path.join(root, file)) ? fs.readFileSync(path.join(root, file), "utf8") : "";
          if (r.stdout !== tracked) { mismatch = `${file} differs from mtg-server ${op}; run npm run engine:end`; schemaChanged = true; break; }
        }
        steps.push({ label: "schema-sync", status: mismatch ? "fail" : "pass", code: mismatch ? 1 : 0, secs: 0.1, rerun: "npm run engine:end", logFile: null, firstErrors: mismatch ? [mismatch] : [] });
      }
      if (!noRegen) {
        const rec = builtTests.find(b => b.pkgName === "mtg-core-tests" && b.name === "recovery");
        if (rec) {
          const rt = probeRustRuntime(env);
          const sf = await runStep("regen-shapes", rec.executable, ["shape_fingerprint"], "UPDATE_FORMATS=1 sh scripts/engine-env.sh npm run engine:dev -- test -p mtg-core-tests --test recovery shape_fingerprint", { cwd: path.dirname(rec.manifestPath), env: { ...env, ...cargoRuntimeEnv(rec, rt, env), UPDATE_FORMATS: "1" }, logDir });
          if (sf.status === "pass" && parsePassedCount(sf.stdout ?? "") <= 0) {
            sf.status = "fail"; sf.code = 1; sf.firstErrors = ["shape_fingerprint filter matched 0 tests"];
          }
          steps.push(sf);
        }
      }
    }

    const runClients = clientChanged || schemaChanged;
    const stage1: Promise<void>[] = [];
    if (rustChanged && buildOk) {
      stage1.push((async () => {
        const rt = probeRustRuntime(env);
        const wanted = END_FAST_TESTS.map(([p, n]) => builtTests.find(b => b.pkgName === p && b.name === n)).filter((b): b is BuiltArtifact => Boolean(b));
        const missing = END_FAST_TESTS.filter(([p, n]) => !wanted.some(b => b.pkgName === p && b.name === n));
        if (missing.length) steps.push({ label: "fast-tests-inventory", status: "fail", code: 1, secs: 0, rerun: "sh scripts/engine-env.sh npm run engine:end", logFile: null, firstErrors: [`missing built test targets: ${missing.map(([p, n]) => `${p}/${n}`).join(", ")}`] });
        const maxT = Math.min(os.availableParallelism(), 16);
        const res = await Promise.all(wanted.map(b => runTestBinaryDirect(b, b.name === "cards" ? maxT : Math.min(8, maxT), rt, { env, logDir })));
        steps.push(...res.map(r => r.step));
      })());
    }
    if (rustChanged) {
      stage1.push(runStep("workspace-compile", "cargo", ["check", ...SHAPE, "--lib", "--bins", "--tests", "--examples"], "sh scripts/engine-env.sh npm run engine:dev -- check --workspace", { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir }).then(s => { steps.push(s); }));
    } else {
      steps.push({ label: "rust", status: "skip", code: 0, secs: 0, rerun: "", logFile: null, firstErrors: [], reason: "no Rust files changed" });
    }
    if (compilerChanged || opts.forceCards) {
      if (buildOk || !rustChanged) stage1.push(runCardCompare(baseCommit, simBin, cardsDir, { cwd: root, env, logDir, force: opts.forceCards, keepBulk: false }).then(c => { steps.push(c.step); cardsSummary = c.summary; }));
    } else {
      steps.push({ label: "card-compare", status: "skip", code: 0, secs: 0, rerun: "npm run engine:end -- --cards-only", logFile: null, firstErrors: [], reason: "compiler inputs unchanged" });
    }
    if (runClients) {
      stage1.push((async () => {
        steps.push(await runStep("client-typecheck", process.execPath, ["scripts/check-client-typecheck.ts", "--all"], "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all", { cwd: root, env, logDir }));
        if (schemaChanged || touches(["packages/game-server/sdk", "packages/game", "packages/multiverse"])) {
          steps.push(await runStep("sdk-qualification", process.execPath, ["packages/game/scripts/check-sdk-qualification.mjs"], "sh scripts/engine-env.sh node packages/game/scripts/check-sdk-qualification.mjs", { cwd: root, env, logDir }));
        }
      })());
    } else {
      steps.push({ label: "client-typecheck", status: "skip", code: 0, secs: 0, rerun: "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all", logFile: null, firstErrors: [], reason: "wire schema and client TS unchanged" });
    }
    await Promise.all(stage1);

    await prune();
    // Fail explicitly if source files changed during execution (ignoring known regen outputs when regen ran).
    const postHead = gitOut(root, "rev-parse", "HEAD");
    const postFiles = dirtyFileHashes(root);
    const unexpected = diffFileMaps(preFiles, postFiles, noRegen ? undefined : KNOWN_REGEN_FILES);
    const postKey = endPassCacheKey(root, env, baseCommit);
    const headMoved = postHead !== preHead;
    if (headMoved || unexpected.length > 0 || (noRegen && preKey && postKey !== preKey)) {
      const detail = headMoved
        ? [`HEAD changed during run (${preHead?.slice(0, 12)} -> ${postHead?.slice(0, 12)})`, ...unexpected]
        : (unexpected.length ? unexpected : ["working tree or index changed during run"]);
      steps.push({
        label: "source-unchanged",
        status: "fail",
        code: 1,
        secs: 0,
        rerun: "sh scripts/engine-env.sh npm run engine:end",
        logFile: null,
        firstErrors: [`source changed during run: ${detail.slice(0, 10).join(", ")}${detail.length > 10 ? ` (+${detail.length - 10} more)` : ""}`],
      });
    }
    exitCode = steps.some(s => s.status === "fail") ? 1 : 0;
    // Certify only when the tree and base after checks still equal the frozen pre-check key.
    if (exitCode === 0 && preKey && postKey === preKey) {
      writeEndPassCache(env, preKey, (performance.now() - started) / 1000);
    }
  });

  const wallSecs = (performance.now() - started) / 1000;
  writeTimingFile(extra.fromGate ? "gate" : "end", steps, exitCode, wallSecs);
  printSummaryPage({ title: extra.fromGate ? "check:engine:gate" : (opts.cardsOnly ? "engine:end (cards-only)" : "engine:end"), headerMeta: `branch=${branch}  base=${baseCommit ? baseCommit.slice(0, 10) : "none"}`, steps, cards: cardsSummary, root, wallSecs, logDir });
  return exitCode;
}

// ---------- `npm run engine:batch` (main batch verification) -----------------

export function parseBatchArgs(argv: string[]) {
  const o = { base: null as string | null, noRecord: false, cutArchive: false, verbose: false, outDir: null as string | null, planOnly: false, help: false };
  const bools: Record<string, "noRecord" | "cutArchive" | "verbose" | "planOnly" | "help"> = {
    "--no-record": "noRecord", "--cut-archive": "cutArchive", "--verbose": "verbose", "-v": "verbose", "--plan": "planOnly", "-h": "help", "--help": "help",
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a in bools) o[bools[a]] = true;
    else if (a === "--base" || a === "--out") {
      if (++i >= argv.length) throw new Error(`${a} requires a value`);
      if (a === "--base") o.base = argv[i]; else o.outDir = argv[i];
    } else throw new Error(`Unknown engine:batch argument: ${a}`);
  }
  return o;
}

export async function runEngineBatch(argv: string[], root: string): Promise<number> {
  const started = performance.now();
  let opts: ReturnType<typeof parseBatchArgs>;
  try { opts = parseBatchArgs(argv); } catch (err) { console.error(`engine:batch: ${(err as Error).message}`); return 2; }
  if (opts.help) {
    console.log("Usage: npm run engine:batch -- [--base REF] [--no-record] [--cut-archive] [--out DIR] [--plan]");
    console.log("Runs full deferred verification on main (all tests with MTG_RESTORE_EACH_STEP=1 on cards, Clippy, doc-tests, production-check, review-diff, all clients, tooling, archive cut, all-card diff, seeded games + new-card pods, speed).");
    return 0;
  }
  const prevState = readBatchState(process.env);
  const head = gitOut(root, "rev-parse", "HEAD") ?? "HEAD";
  const branch = gitOut(root, "branch", "--show-current") || "(detached)";
  const baseCommit = opts.base
    ? resolveMergeBase(root, opts.base)
    : (prevState && gitOut(root, "cat-file", "-e", `${prevState.last_good_commit}^{commit}`) !== null
      ? prevState.last_good_commit
      : null);
  if (!baseCommit) {
    console.error(`engine:batch: no recorded last_good_commit in ${batchStatePath(process.env)}; pass --base REF for the first batch`);
    return 2;
  }
  const commits = baseCommit !== head ? (gitOut(root, "log", "--oneline", `${baseCommit}..HEAD`) ?? "").split("\n").filter(Boolean) : [];
  // Detect parser changes since the last registered archive cut, not just since the last batch.
  const lastCutCommit = gitOut(root, "log", "-1", "--format=%H", "--", "packages/game-engine/tests/fixtures/accepted-archives.json");
  const parserDiffFiles = lastCutCommit && lastCutCommit !== head
    ? (gitOut(root, "diff", "--name-only", "--no-renames", lastCutCommit, "HEAD") ?? "").split("\n").filter(Boolean)
    : [];
  const parserChangedSinceCut = parserDiffFiles.some(f => within(f, PARSER_ARCHIVE_AREA));

  if (opts.planOnly) {
    console.log(JSON.stringify({ mode: "batch", branch, head, last_good_commit: prevState?.last_good_commit ?? null, compare_base: baseCommit, commits_since_base: commits, last_archive_cut_commit: lastCutCommit, parser_changed_since_cut: parserChangedSinceCut, state_file: batchStatePath(process.env), will_record: !opts.noRecord }, null, 2));
    return 0;
  }
  const dirtyStart = gitOut(root, "status", "--porcelain=v1", "--untracked-files=all");
  if (dirtyStart) {
    console.error("engine:batch: working tree is dirty; commit or stash edits before running a batch");
    return 2;
  }

  const env = nativeEnvironment(root);
  pinnedRust(root);
  const logDir = opts.outDir ? path.resolve(root, opts.outDir) : path.join(root, "generated", "engine-batch", `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}`);
  fs.mkdirSync(logDir, { recursive: true });
  const targetDir = env.CARGO_TARGET_DIR ?? path.join(root, "target/engine");
  const steps: StepResult[] = [];
  let cardsSummary: CardCompareSummary | null = null;
  const gamesLines: string[] = [];
  let measuredSpeed: number | null = null;
  let measuredProofs: string[] = [];
  let exitCode = 0;

  await withAdvisoryLock(nativeLock(root, env), { cwd: root, env, record: () => {} } satisfies MeasurementOptions, async lockFd => {
    const preflight = await runStep(cachePreflight.label, cachePreflight.command, cachePreflight.args, "sh scripts/engine-env.sh python3 -B scripts/engine-cache.py check", { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } });
    steps.push(preflight);
    if (preflight.status === "fail") { exitCode = preflight.code; return; }

    let builtTests: BuiltArtifact[] = [];
    let buildOk = false;
    const simBin = path.join(targetDir, "debug/mtg-sim");
    const guardLabels = new Set(["structure-guard", "documentation-guard", "test-budget-guard", "generated-ast-guard", "generated-step-visitor-guard", "generated-field-inventory-guard", "sdk-qualification-guard"]);
    const nonCargo = [
      ...fastGuards(),
      { label: "generated-ast", command: "python3", args: ["-B", "scripts/check-cached.py", "generated-ast"], rerun: "node scripts/generate-rust-ast.ts --check" },
      { label: "generated-step-visitor", command: "node", args: ["scripts/generate-rust-step-visitor.ts", "--check"], rerun: "node scripts/generate-rust-step-visitor.ts --check" },
      { label: "generated-field-inventory", command: "node", args: ["scripts/generate-rust-field-inventory.ts", "--check"], rerun: "node scripts/generate-rust-field-inventory.ts --check" },
      { label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py parser-typecheck" },
      { label: "archive-parser", command: "node", args: ["--test", "packages/oracle-parser/test/engine-archive-agreement.test.ts"], rerun: "node --test packages/oracle-parser/test/engine-archive-agreement.test.ts" },
      ...engineCheckPlans.tooling.phases.filter(p => !guardLabels.has(p.label)).map(p => ({ label: p.label, command: p.command, args: p.args, rerun: `${p.command} ${p.args.join(" ")}` })),
    ];

    await Promise.all([
      (async () => {
        const tb = await buildArtifacts("build-all-tests", ["test", ...SHAPE, "--tests"], "sh scripts/engine-env.sh cargo test --locked --workspace --features mtg-core/testkit --tests --no-run", { cwd: root, env, logDir });
        steps.push(tb.step);
        builtTests = tb.binaries;
        buildOk = tb.step.status === "pass";
        if (buildOk) {
          const bb = await runStep("build-bins", "cargo", ["build", ...SHAPE, "--bin", "mtg-sim"], "sh scripts/engine-env.sh cargo build --locked --workspace --features mtg-core/testkit --bin mtg-sim", { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir });
          steps.push(bb);
          if (bb.status === "fail") buildOk = false;
        }
      })(),
      runPool(nonCargo, 6, s => runStep(s.label, s.command, s.args, s.rerun, { cwd: root, env, logDir })).then(r => { steps.push(...r); }),
    ]);

    // Run the archive cut whenever parser sources changed since the last cut (uses `archive-cut.py refresh` from #2283 when available).
    if (parserChangedSinceCut) {
      const cutScript = path.join(root, "scripts/archive-cut.py");
      const hasRefresh = fs.existsSync(cutScript) && /\brefresh\b/.test(fs.readFileSync(cutScript, "utf8"));
      if (hasRefresh) {
        steps.push(await runStep("archive-cut", "python3", ["-B", "scripts/archive-cut.py", "refresh"], "python3 -B scripts/archive-cut.py refresh", { cwd: root, env, logDir }));
      } else if (opts.cutArchive) {
        const cut = `batch-${new Date().toISOString().slice(0, 10).replaceAll("-", "")}`;
        steps.push(await runStep("archive-cut", "python3", ["-B", "scripts/archive-cut.py", "build", cut], `python3 -B scripts/archive-cut.py build ${cut}`, { cwd: root, env, logDir }));
      } else {
        steps.push({ label: "archive-cut", status: "skip", code: 0, secs: 0, rerun: "npm run engine:batch -- --cut-archive", logFile: null, firstErrors: [], reason: "parser changed since last cut; pass --cut-archive (or merge #2283 refresh) before advancing last_good_commit" });
      }
    }

    const runtime = probeRustRuntime(env);
    const maxT = Math.min(os.availableParallelism(), 16);
    const cardsDir = path.join(logDir, "cards");

    await Promise.all([
      // 1. All workspace test binaries in parallel (`MTG_RESTORE_EACH_STEP=1` on `cards`).
      (async () => {
        if (!buildOk) return;
        const missing = expectedTestTargets.filter(([p, n]) => !builtTests.some(b => b.pkgName === p && b.name === n));
        if (missing.length) steps.push({ label: "test-inventory", status: "fail", code: 1, secs: 0, rerun: "sh scripts/engine-env.sh npm run engine:batch", logFile: null, firstErrors: [`missing test binaries: ${missing.map(([p, n]) => `${p}/${n}`).join(", ")}`] });
        const prio: Record<string, number> = { cards: 100, mtg_sim: 90, recovery: 80, rules: 70, host: 60, mtg_env: 55, mtg_compiler: 40 };
        const sorted = [...builtTests].sort((a, b) => (prio[b.name] ?? 10) - (prio[a.name] ?? 10));
        const cardsBins = sorted.filter(b => b.name === "cards");
        const restBins = sorted.filter(b => b.name !== "cards");
        const restConc = Math.min(4, Math.max(1, Math.floor(os.availableParallelism() / 4)));
        const [cRes, rRes] = await Promise.all([
          Promise.all(cardsBins.map(b => runTestBinaryDirect(b, maxT, runtime, { env, logDir, extraEnv: { MTG_RESTORE_EACH_STEP: "1" } }))),
          runPool(restBins, restConc, b => runTestBinaryDirect(b, Math.min(maxT, ["recovery", "rules", "mtg_sim"].includes(b.name) ? 8 : 4), runtime, { env, logDir })),
        ]);
        const allRes = [...cRes, ...rRes];
        steps.push(...allRes.map(r => r.step));
        const v = validateHarnessResults(builtTests, allRes.map(r => r.raw), expectedTestTargets);
        if (!v.ok && v.reason) steps.push({ label: "test-inventory-check", status: "fail", code: 1, secs: 0, rerun: "npm run engine:batch", logFile: null, firstErrors: [v.reason] });
      })(),
      // 2. Cargo lane: full Clippy, doc-tests, production-check.
      (async () => {
        const cargoSteps: [string, string[], string][] = [
          ["clippy", ["clippy", ...CHECK_SHAPE, "--lib", "--bins", "--tests", "--examples", "--", "-D", "warnings"], "sh scripts/engine-env.sh npm run engine:dev -- clippy --workspace --all-targets -- -D warnings"],
          ["doc-tests", ["test", "--locked", "-p", "mtg-core", "--features", "mtg-core/testkit", "--doc", "--", testThreads], "sh scripts/engine-env.sh cargo test --locked -p mtg-core --features mtg-core/testkit --doc"],
          ["production-check", ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"], "sh scripts/engine-env.sh cargo check --locked -p mtg-server -p mtg-sim"],
        ];
        for (const [label, args, rerun] of cargoSteps) {
          steps.push(await runStep(label, "cargo", args, rerun, { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir }));
        }
      })(),
      // 3. All 4 client typechecks, SDK qualification, and review-diff.
      (async () => {
        steps.push(await runStep("client-typecheck", process.execPath, ["scripts/check-client-typecheck.ts", "--all"], "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all", { cwd: root, env, logDir }));
        steps.push(await runStep("sdk-qualification", process.execPath, ["packages/game/scripts/check-sdk-qualification.mjs"], "sh scripts/engine-env.sh node packages/game/scripts/check-sdk-qualification.mjs", { cwd: root, env, logDir }));
        if (buildOk) steps.push(await runStep("review-diff", "python3", ["-B", "scripts/review_diff.py", "--built", "--base", baseCommit], `sh scripts/engine-env.sh python3 -B scripts/review_diff.py --built --base ${baseCommit}`, { cwd: root, env, logDir }));
      })(),
      // 4. All-card compare vs last good + seeded games (base + new-card pods) + speed.
      (async () => {
        if (!buildOk || !fs.existsSync(simBin)) return;
        const cmp = await runCardCompare(baseCommit, simBin, cardsDir, { cwd: root, env, logDir, force: true, keepBulk: true });
        steps.push(cmp.step);
        cardsSummary = cmp.summary;
        const basePod = await runStep("seeded-games-base", simBin, ["bench-pods", "commander-foundations-v1", "--games", "4", "--threads", "2", "--seed-start", "0"], `${simBin} bench-pods commander-foundations-v1 --games 4 --threads 2 --seed-start 0`, { cwd: root, env, logDir });
        if (basePod.status === "pass" && basePod.stdout) {
          try {
            const p = summarizePodRun(basePod.stdout);
            measuredSpeed = p.decisionsPerSec > 0 ? Number(p.decisionsPerSec.toFixed(1)) : null;
            measuredProofs = p.proofs;
            if (p.errors.length) { basePod.status = "fail"; basePod.code = 1; basePod.firstErrors = p.errors; }
            const pct = prevState?.speed_decisions_per_sec && measuredSpeed ? ((measuredSpeed / prevState.speed_decisions_per_sec - 1) * 100) : null;
            const delta = pct !== null ? ` (${pct >= 0 ? "+" : ""}${pct.toFixed(1)}% vs last good ${prevState!.speed_decisions_per_sec}/s)` : "";
            gamesLines.push(`SEEDED GAMES (base): ${p.games} games, ${p.decisions} decisions in ${p.secs.toFixed(1)}s (${measuredSpeed ?? "?"}/s${delta})`);
          } catch (err) { basePod.status = "fail"; basePod.code = 1; basePod.firstErrors = [`failed to parse bench-pods output: ${(err as Error).message}`]; }
        }
        steps.push(basePod);

        const cs = cardsSummary as CardCompareSummary | null;
        if (cs && cs.gained_count > 0 && cs.bulk_dir && cs.manifest_sha256) {
          const podsDir = path.join(logDir, "new-card-pods");
          const mk = await runStep("make-new-card-pods", "python3", ["-B", "scripts/card-compare.py", "make-new-card-pods", "--bulk", cs.bulk_dir, "--compare", path.join(cardsDir, "compare.json"), "--out-dir", podsDir, "--seats", "2,4,6"], `python3 -B scripts/card-compare.py make-new-card-pods --bulk ${cs.bulk_dir} --compare ${path.join(cardsDir, "compare.json")} --out-dir ${podsDir}`, { cwd: root, env, logDir });
          steps.push(mk);
          if (mk.status === "pass" && mk.stdout) {
            const info = JSON.parse(mk.stdout.trim().split("\n").at(-1)!) as { pods: { file: string; seats: number }[]; gained_included: number; eligible_gained: number; total_gained: number };
            if (info.eligible_gained > 0 && info.gained_included === 0) {
              mk.status = "fail"; mk.code = 1; mk.firstErrors = [`0 of ${info.eligible_gained} eligible gained cards included in new-card pods`];
            } else {
              // Play as many 2p/4p/6p new-card games as fit in ~3 minutes using free cores beside other parts,
              // with a per-game decision limit so bot loops surface as faults.
              const budgetSecs = Number(env.MTG_BATCH_NEW_GAME_BUDGET_SECS ?? 180);
              const decisionLimit = Number(env.MTG_BATCH_NEW_GAME_DECISION_LIMIT ?? 12000);
              const threads = Math.max(2, Math.min(8, Math.floor(os.availableParallelism() / 4)));
              const gamesPerBatch = Math.max(4, threads);
              const tGames = performance.now();
              const grouped = new Map<string, { count: number; pod: string; seats: number; seed: number }>();
              let totalGames = 0, totalFaults = 0, seedCursor = 0, runFailed = false;
              const podLogs: string[] = [];
              for (let wave = 0; wave < 40; wave++) {
                let ranAny = false;
                for (let i = 0; i < info.pods.length; i++) {
                  if (wave > 0 && (performance.now() - tGames) / 1000 >= budgetSecs) break;
                  const pod = info.pods[i];
                  const seedStart = seedCursor;
                  seedCursor += gamesPerBatch;
                  ranAny = true;
                  const ps = await spawnCapture(simBin, [
                    "bench-pods", "--bulk-artifact", cs.bulk_dir, "--manifest-sha", cs.manifest_sha256,
                    "--pod-decks", pod.file, "--games", String(gamesPerBatch), "--threads", String(threads),
                    "--seed-start", String(seedStart), "--decision-limit", String(decisionLimit),
                  ], { cwd: root, env });
                  podLogs.push(`=== wave=${wave} pod=${path.basename(pod.file)} (${pod.seats}p) seed_start=${seedStart} rc=${ps.code} (${ps.secs.toFixed(1)}s) ===\n${ps.combined}`);
                  if (ps.code !== 0) {
                    runFailed = true;
                    totalFaults++;
                    const msg = firstErrorLines(ps.combined, 1)[0] ?? `exit ${ps.code}`;
                    const g = grouped.get(msg);
                    if (g) g.count++; else grouped.set(msg, { count: 1, pod: path.basename(pod.file), seats: pod.seats, seed: seedStart });
                  } else {
                    try {
                      const parsed = summarizePodRun(ps.stdout, { failOnStopLimit: true, seedStart });
                      totalGames += parsed.games;
                      for (const f of parsed.faults) {
                        totalFaults++;
                        const g = grouped.get(f.msg);
                        if (g) g.count++; else grouped.set(f.msg, { count: 1, pod: path.basename(pod.file), seats: pod.seats, seed: f.seed });
                      }
                    } catch (err) {
                      runFailed = true; totalFaults++;
                      const msg = `parse error: ${(err as Error).message}`;
                      const g = grouped.get(msg);
                      if (g) g.count++; else grouped.set(msg, { count: 1, pod: path.basename(pod.file), seats: pod.seats, seed: seedStart });
                    }
                  }
                }
                if (!ranAny || (performance.now() - tGames) / 1000 >= budgetSecs) break;
              }
              const secs = (performance.now() - tGames) / 1000;
              const newLog = path.join(logDir, "seeded-games-new.log");
              fs.writeFileSync(newLog, podLogs.join("\n"), "utf8");
              const faultLines = [...grouped.entries()]
                .sort((a, b) => b[1].count - a[1].count)
                .map(([msg, info]) => `${info.count}x ${msg} [replay: ${info.seats}p ${info.pod}, seed ${info.seed}]`);
              steps.push({
                label: "seeded-games-new",
                status: totalFaults > 0 || runFailed ? "fail" : "pass",
                code: totalFaults > 0 || runFailed ? 1 : 0,
                secs,
                rerun: `sh scripts/engine-env.sh npm run engine:batch -- --base ${baseCommit}`,
                logFile: newLog,
                firstErrors: faultLines,
              });
              const seatsDesc = [...new Set(info.pods.map(p => `${p.seats}p`))].join("/");
              gamesLines.push(`SEEDED GAMES (new cards): ${totalGames} games across ${info.pods.length} pods (${seatsDesc}; ${info.gained_included}/${info.eligible_gained} gained cards, limit=${decisionLimit}) in ${secs.toFixed(1)}s${totalFaults ? ` — ${totalFaults} FAULTS in ${grouped.size} groups` : " — ok"}`);
            }
          }
        } else {
          gamesLines.push(`SEEDED GAMES (new cards): skipped (0 newly gained cards since ${baseCommit.slice(0, 10)})`);
        }
        if (cs?.bulk_dir) fs.rmSync(cs.bulk_dir, { recursive: true, force: true });
      })(),
    ]);

    await runStep(cachePrune.label, cachePrune.command, cachePrune.args, "python3 -B scripts/engine-cache.py prune", { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } }).catch(() => undefined);
    const endHead = gitOut(root, "rev-parse", "HEAD");
    const dirtyEnd = gitOut(root, "status", "--porcelain=v1", "--untracked-files=all");
    if (endHead !== head || dirtyEnd) {
      const files = dirtyEnd ? dirtyEnd.split("\n").map(l => l.slice(3)).filter(Boolean) : [];
      steps.push({ label: "source-unchanged", status: "fail", code: 1, secs: 0, rerun: "npm run engine:batch", logFile: null, firstErrors: [`working tree changed during batch: ${endHead !== head ? `HEAD ${head.slice(0, 12)} -> ${endHead?.slice(0, 12)}` : files.slice(0, 10).join(", ")}`] });
    }
    exitCode = steps.some(s => s.status === "fail") ? 1 : 0;
  });

  const extraFooter: string[] = [];
  const cutSkipped = steps.some(s => s.label === "archive-cut" && s.status === "skip");
  if (exitCode === 0 && !opts.noRecord && !cutSkipped) {
    const ar = spawnSync("python3", ["-B", "scripts/inputs.py", "current-archive"], { cwd: root, encoding: "utf8" });
    const archiveSha = ar.status === 0 && fs.existsSync(ar.stdout.trim()) ? path.basename(ar.stdout.trim()) : null;
    const fc = cardsSummary as CardCompareSummary | null;
    const rec = await recordBatchStateIfForward(root, env, { last_good_commit: head, last_good_at: new Date().toISOString(), speed_decisions_per_sec: measuredSpeed, card_count: fc?.head_count ?? null, archive_sha256: archiveSha, pod_proofs: measuredProofs });
    extraFooter.push(`BATCH STATE: ${rec.reason}`);
  } else if (exitCode === 0) {
    extraFooter.push(`BATCH STATE: unchanged (${opts.noRecord ? "--no-record" : "archive-cut skipped"})`);
  } else {
    extraFooter.push(`BATCH STATE: kept last_good_commit=${prevState?.last_good_commit?.slice(0, 12) ?? "none"} (batch had failures)`);
  }

  const wallSecs = (performance.now() - started) / 1000;
  writeTimingFile("batch", steps, exitCode, wallSecs);
  printSummaryPage({ title: "engine:batch", headerMeta: `branch=${branch}  head=${head.slice(0, 10)}  vs=${baseCommit ? baseCommit.slice(0, 10) : "none"}`, commits, steps, cards: cardsSummary, gamesLines, extraFooter, root, wallSecs, logDir });
  return exitCode;
}
