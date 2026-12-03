// Two-stage overlapped engine verification gate.
//
// Stage 0 (parallel, after cache-preflight under held lock fd 3):
//   - Lane 0A: `cargo test --no-run --message-format=json-render-diagnostics`
//     builds all test binaries and releases `.cargo-lock` on exit.
//   - Lane 0B: runs live `structure-guard` and `format`, plus all stale/cold
//     non-Cargo guards, parser checks and harness self-tests in a 6-way pool.
//     Stampable checks skip only when an exact closed-input + tool-version
//     SHA-256 stamp in `<CARGO_TARGET_DIR>/gate-stamps/` matches; stamps are
//     written atomically only after exit code 0. Any doubt about inputs runs
//     the check.
//
// Stage 1 (parallel, starts once Stage 0 passes and `.cargo-lock` is released):
//   - Lane 1A: executes all built test binaries directly (multi-binary parallel
//     pool, longest-first, `RUST_MIN_STACK=8388608`, zero `.cargo-lock`),
//     enforcing the expected harness inventory and >0 passed tests per binary.
//   - Lane 1B: verifies both `mtg_core` authority `compile_fail` doctests
//     directly with `rustc --emit=metadata` against the freshly built
//     `libmtg_core.rmeta` (asserting exact error codes E0599/E0308), then runs
//     `clippy -D warnings`, `production-check`, and conditional full
//     `cargo test --doc` whenever doc comments containing code blocks exist
//     outside the two authority blocks or have changed since the last pass.
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight,
  engineCheckPlans,
  expectedTestBinaries,
  measuredCommand,
  onCancelSignal,
  ordinaryHarnesses,
  RUST_MIN_STACK,
  type CheckPhase,
  type MeasurementOptions,
} from "./check-engine-driver.ts";

const STAMP_SCHEMA_VERSION = 1;
const DOC_STAMP_SCHEMA_VERSION = 1;

export type ToolKey = "node" | "python3" | "git" | "flock" | "rustc" | "typescript" | "@types/node";
export type ToolVersions = Record<ToolKey, string | null>;

export interface ClosedInputSpec {
  /** Repository-relative pathspecs covering the exact closed inputs. */
  paths: readonly string[];
  /** Tool versions that can change the check's outcome. */
  tools: readonly ToolKey[];
  /** Restrict content hashing to Markdown docs and `scripts/check-docs.py`. */
  filter?: "docs";
  /** Include the sorted set of existing non-ignored repo paths (for link checks). */
  includeRepoPathSet?: boolean;
}

// Exact closed input closures for stampable non-Cargo gate phases.
// `structure-guard` (inspects the Git index) and `format` (all Rust sources)
// always run live in Stage 0. Any phase absent from this map also runs live.
export const CLOSED_INPUTS: Readonly<Record<string, ClosedInputSpec>> = {
  "documentation-guard": {
    paths: ["."],
    filter: "docs",
    includeRepoPathSet: true,
    tools: ["python3", "git"],
  },
  "generated-ast-guard": {
    paths: [
      "scripts/generate-rust-ast.ts",
      "scripts/generate-rust-ast.legacy-decoder.sha256",
      "packages/oracle-parser/src",
      "packages/game-engine/crates/oracle-ast/src/generated.rs",
      "packages/game-engine/crates/oracle-ast/src/printed.rs",
      "packages/game-engine/crates/oracle-ast/src/vocab.rs",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node", "typescript"],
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
    paths: [
      "tsconfig.base.json",
      "packages/oracle-parser",
      "scripts",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node", "typescript", "@types/node"],
  },
  "archive-parser": {
    paths: [
      "packages/oracle-parser",
      "packages/game-engine/tests/fixtures",
      "package.json",
      "package-lock.json",
    ],
    tools: ["node"],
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
    tools: ["node", "python3", "git", "flock"],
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

export interface AuthorityDoctestSpec {
  readonly name: string;
  readonly relPath: string;
  readonly expectedError: string;
}

export const AUTHORITY_DOCTESTS: readonly AuthorityDoctestSpec[] = [
  {
    name: "engine::player_session::PlayerSession",
    relPath: "packages/game-engine/crates/core/src/engine/player_session.rs",
    expectedError: "E0599",
  },
  {
    name: "engine::api::decision::model::Rules",
    relPath: "packages/game-engine/crates/core/src/engine/api/decision/model.rs",
    expectedError: "E0308",
  },
];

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
  name: string;
  kind: string[];
  pkgName: string;
  executable: string;
  manifestDir: string;
}

export interface TestBinaryResult {
  name: string;
  kind: string[];
  code: number;
  signal: NodeJS.Signals | null;
  passed: number;
  wallSeconds: number;
}

export interface DocCodeBlock {
  path: string;
  kind: "fenced" | "indented" | "block-doc" | "doc-attr";
  info: string;
  content: string;
}

export interface WorkspaceDocInventory {
  digest: string | null;
  blocks: DocCodeBlock[];
  otherDocBlocks: DocCodeBlock[];
  unknown: boolean;
}

function hostSnapshot() {
  return {
    load_average: os.loadavg(),
    free_memory_bytes: os.freemem(),
    logical_cpus: os.availableParallelism(),
  };
}

function probeCommandVersion(command: string, args: string[], env: NodeJS.ProcessEnv): string | null {
  const result = spawnSync(command, args, { env, encoding: "utf8" });
  if (result.status !== 0) return null;
  const text = `${result.stdout ?? ""}${result.stderr ?? ""}`.trim();
  return text ? text.split("\n")[0].trim() : null;
}

function readPackageVersion(root: string, pkgName: string): string | null {
  try {
    const raw = fs.readFileSync(path.join(root, "node_modules", pkgName, "package.json"), "utf8");
    const parsed = JSON.parse(raw);
    return typeof parsed.version === "string" && parsed.version ? parsed.version : null;
  } catch {
    return null;
  }
}

export function probeToolVersions(root: string, env: NodeJS.ProcessEnv = process.env): ToolVersions {
  return {
    node: process.version,
    python3: probeCommandVersion("python3", ["--version"], env),
    git: probeCommandVersion("git", ["--version"], env),
    flock: probeCommandVersion("flock", ["--version"], env),
    rustc: probeCommandVersion("rustc", ["--version"], env),
    typescript: readPackageVersion(root, "typescript"),
    "@types/node": readPackageVersion(root, "@types/node"),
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
 * Compute an exact closed-input SHA-256 stamp for a non-Cargo phase, or `null`
 * if the phase has no closed specification or any input/tool cannot be verified.
 * Returning `null` forces the check to execute.
 */
export function computePhaseStamp(
  root: string,
  phase: CheckPhase,
  tools: ToolVersions,
  fileCache = new Map<string, string>(),
): string | null {
  const spec = CLOSED_INPUTS[phase.label];
  if (!spec) return null;
  for (const tool of spec.tools) {
    if (!tools[tool]) return null;
  }
  const listed = gitLsFiles(root, ["--cached", "--others", "--exclude-standard", "--", ...spec.paths]);
  if (!listed) return null;

  let files = listed;
  let existingRepoPaths: string[] | null = null;
  if (spec.includeRepoPathSet) {
    const deleted = gitLsFiles(root, ["--deleted"]);
    if (!deleted) return null;
    const deletedSet = new Set(deleted);
    existingRepoPaths = listed.filter(name => !deletedSet.has(name));
  }
  if (spec.filter === "docs") {
    files = listed.filter(name => name === "scripts/check-docs.py" || /\.(md|markdown|mdx)$/i.test(name));
  }

  const h = createHash("sha256");
  h.update(`stamp-v${STAMP_SCHEMA_VERSION}\0`);
  h.update(JSON.stringify({
    label: phase.label,
    command: phase.command,
    args: phase.args,
    env: phase.env ?? null,
    paths: spec.paths,
    tools: spec.tools.map(tool => [tool, tools[tool]]),
  }));
  h.update("\0");
  for (const rel of files) {
    h.update(hashFileEntry(root, rel, fileCache));
    h.update("\0");
  }
  if (existingRepoPaths) {
    h.update("repo-paths\0");
    for (const rel of existingRepoPaths) {
      h.update(rel);
      h.update("\0");
    }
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
 * Scan one Rust source file for doc comments containing code blocks or
 * non-standard doc carriers (`/**`, `/*!`, `#[doc`).
 */
export function scanRustDocCodeBlocks(relPath: string, text: string): DocCodeBlock[] {
  const blocks: DocCodeBlock[] = [];
  const lines = text.split("\n");
  if (/\/\*(?:\*(?!\/)|!)/.test(text)) {
    blocks.push({ path: relPath, kind: "block-doc", info: "", content: text });
    return blocks;
  }
  for (let i = 0; i < lines.length; i++) {
    if (/#\s*\[\s*doc\b/.test(lines[i])) {
      blocks.push({ path: relPath, kind: "doc-attr", info: `line:${i + 1}`, content: lines[i] });
    }
  }

  let fenceChar = "";
  let fenceLen = 0;
  let fenceInfo = "";
  let fenceLines: string[] = [];
  let prevBlankOrStart = true;

  for (let i = 0; i < lines.length; i++) {
    const match = /^\s*(\/\/\/|\/\/!)(.*)$/.exec(lines[i]);
    if (!match) {
      if (fenceChar) {
        // Unclosed fence inside a doc block: record conservatively.
        blocks.push({ path: relPath, kind: "fenced", info: `unclosed:${fenceInfo}`, content: fenceLines.join("\n") });
        fenceChar = "";
        fenceLen = 0;
        fenceInfo = "";
        fenceLines = [];
      }
      prevBlankOrStart = true;
      continue;
    }
    const rawBody = match[2];
    const trimmed = rawBody.trim();
    if (!fenceChar) {
      const open = /^(`{3,}|~{3,})(.*)$/.exec(trimmed);
      if (open) {
        fenceChar = open[1][0];
        fenceLen = open[1].length;
        fenceInfo = open[2].trim();
        fenceLines = [];
        prevBlankOrStart = false;
        continue;
      }
      // CommonMark indented code block inside a doc comment (4+ spaces after the
      // conventional single leading space, or a tab).
      if (prevBlankOrStart && (rawBody.startsWith("     ") || rawBody.startsWith("\t") || rawBody.startsWith(" \t"))) {
        blocks.push({ path: relPath, kind: "indented", info: `line:${i + 1}`, content: rawBody });
      }
      prevBlankOrStart = trimmed === "";
    } else {
      const close = /^(`{3,}|~{3,})\s*$/.exec(trimmed);
      if (close && close[1][0] === fenceChar && close[1].length >= fenceLen) {
        blocks.push({ path: relPath, kind: "fenced", info: fenceInfo, content: fenceLines.join("\n") });
        fenceChar = "";
        fenceLen = 0;
        fenceInfo = "";
        fenceLines = [];
        prevBlankOrStart = false;
      } else {
        fenceLines.push(rawBody.startsWith(" ") ? rawBody.slice(1) : rawBody);
      }
    }
  }
  if (fenceChar) {
    blocks.push({ path: relPath, kind: "fenced", info: `unclosed:${fenceInfo}`, content: fenceLines.join("\n") });
  }
  return blocks;
}

function parseWorkspaceMembers(cargoToml: string): string[] | null {
  const section = /\[workspace\][\s\S]*?^members\s*=\s*\[([\s\S]*?)\]/m.exec(cargoToml);
  if (!section) return null;
  const members = [...section[1].matchAll(/"([^"]+)"/g)].map(m => m[1]);
  return members.length ? members : null;
}

function collectRustSources(root: string, dir: string, out: string[]) {
  let entries: fs.Dirent[];
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return;
  }
  entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  for (const entry of entries) {
    if (["target", "generated", "tests", "examples", "benches", "node_modules", ".git"].includes(entry.name)) {
      continue;
    }
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      collectRustSources(root, full, out);
    } else if (entry.isFile() && entry.name.endsWith(".rs") && entry.name !== "build.rs") {
      out.push(path.relative(root, full).split(path.sep).join("/"));
    }
  }
}

/**
 * Inspect all workspace library Rust sources for doc comments containing code
 * blocks and compute a deterministic digest covering doc-code-block content,
 * workspace/member manifests, and rustc version.
 */
export function workspaceDocCodeInventory(root: string, rustcVersion: string | null): WorkspaceDocInventory {
  if (!rustcVersion) return { digest: null, blocks: [], otherDocBlocks: [], unknown: true };
  let rootManifest: string;
  let toolchain: string;
  try {
    rootManifest = fs.readFileSync(path.join(root, "Cargo.toml"), "utf8");
    toolchain = fs.readFileSync(path.join(root, "rust-toolchain.toml"), "utf8");
  } catch {
    return { digest: null, blocks: [], otherDocBlocks: [], unknown: true };
  }
  const members = parseWorkspaceMembers(rootManifest);
  if (!members) return { digest: null, blocks: [], otherDocBlocks: [], unknown: true };

  const h = createHash("sha256");
  h.update(`doc-stamp-v${DOC_STAMP_SCHEMA_VERSION}\0${rustcVersion}\0`);
  h.update(rootManifest);
  h.update("\0");
  h.update(toolchain);
  h.update("\0");

  const rustFiles: string[] = [];
  for (const member of [...members].sort()) {
    const memberDir = path.join(root, member);
    try {
      h.update(member);
      h.update("\0");
      h.update(fs.readFileSync(path.join(memberDir, "Cargo.toml")));
      h.update("\0");
    } catch {
      return { digest: null, blocks: [], otherDocBlocks: [], unknown: true };
    }
    collectRustSources(root, memberDir, rustFiles);
  }
  rustFiles.sort();

  const authorityPaths = new Set(AUTHORITY_DOCTESTS.map(spec => spec.relPath));
  const authorityCounts = new Map<string, number>();
  const blocks: DocCodeBlock[] = [];
  const otherDocBlocks: DocCodeBlock[] = [];

  for (const rel of rustFiles) {
    const text = fs.readFileSync(path.join(root, rel), "utf8");
    const found = scanRustDocCodeBlocks(rel, text);
    for (const block of found) {
      blocks.push(block);
      h.update(JSON.stringify(block));
      h.update("\0");
      const isExpectedAuthority = authorityPaths.has(rel) && block.kind === "fenced" && block.info === "compile_fail";
      if (isExpectedAuthority) {
        const count = (authorityCounts.get(rel) ?? 0) + 1;
        authorityCounts.set(rel, count);
        if (count > 1) otherDocBlocks.push(block);
      } else {
        otherDocBlocks.push(block);
      }
    }
  }
  // If either authority block disappeared, force full doc-tests (and direct check will also fail).
  const missingAuthority = AUTHORITY_DOCTESTS.some(spec => authorityCounts.get(spec.relPath) !== 1);
  return {
    digest: h.digest("hex"),
    blocks,
    otherDocBlocks,
    unknown: missingAuthority,
  };
}

export function extractCompileFailBlock(filename: string): string {
  const text = fs.readFileSync(filename, "utf8");
  const blocks = scanRustDocCodeBlocks(filename, text).filter(b => b.kind === "fenced" && b.info === "compile_fail");
  if (blocks.length !== 1) {
    throw new Error(`Expected exactly 1 compile_fail doc example in ${filename}, found ${blocks.length}`);
  }
  return `${blocks[0].content}\n`;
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
    stdinData?: string;
    onStdoutLine?: (line: string) => void;
    onStdout?: (chunk: string) => void;
    onStderr?: (chunk: string) => void;
  },
): Promise<{ code: number | null; signal: NodeJS.Signals | null }> {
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
  if (proc.stdin && options.stdinData !== undefined) {
    proc.stdin.end(options.stdinData);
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
  return new Promise<{ code: number | null; signal: NodeJS.Signals | null }>((resolve, reject) => {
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

export function missingExpectedBinaries(binaries: readonly Pick<BuiltArtifact, "name">[]): string[] {
  const present = new Set(binaries.map(b => b.name));
  return expectedTestBinaries.filter(name => !present.has(name));
}

export function validateHarnessResults(
  binaries: readonly Pick<BuiltArtifact, "name" | "kind">[],
  results: readonly TestBinaryResult[],
): { ok: boolean; failed: string | null; reason: string | null } {
  const missingBuilt = missingExpectedBinaries(binaries);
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
  const zeroPassed = results.filter(r => r.passed <= 0).map(r => r.name);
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

async function buildTestBinaries(options: MeasurementOptions): Promise<{
  code: number;
  signal: NodeJS.Signals | null;
  binaries: BuiltArtifact[];
  coreRmeta: string | null;
  wallSeconds: number;
}> {
  const started = performance.now();
  const host = hostSnapshot();
  const env = { ...(options.env ?? process.env), RUST_MIN_STACK: options.env?.RUST_MIN_STACK || RUST_MIN_STACK };
  const args = [
    "test", "--locked", "--workspace", "--features", "mtg-core/testkit",
    "--tests", "--no-run", "--message-format=json-render-diagnostics",
  ];
  const binaries: BuiltArtifact[] = [];
  let coreRmeta: string | null = null;
  const result = await spawnManaged("cargo", args, {
    cwd: options.cwd,
    env,
    stdio: ["inherit", "pipe", "inherit"],
    onStdoutLine: line => {
      if (!line.startsWith("{")) return;
      try {
        const msg = JSON.parse(line);
        if (msg.reason !== "compiler-artifact") return;
        const kind: string[] = Array.isArray(msg.target?.kind) ? msg.target.kind : [];
        if (typeof msg.executable === "string" && msg.profile?.test) {
          const pkgId = typeof msg.package_id === "string" ? msg.package_id : "";
          const pkgMatch = /\/([^/#@]+)[#@]/.exec(pkgId) ?? /^([^\s]+)/.exec(pkgId);
          binaries.push({
            name: msg.target.name,
            kind,
            pkgName: pkgMatch ? pkgMatch[1] : msg.target.name,
            executable: msg.executable,
            manifestDir: typeof msg.manifest_path === "string" ? path.dirname(msg.manifest_path) : options.cwd,
          });
        }
        if (msg.target?.name === "mtg_core" && kind.includes("lib")) {
          const files = (msg.filenames as string[] | undefined) ?? [];
          const meta = files.find(f => f.endsWith(".rmeta")) ?? files.find(f => f.endsWith(".rlib"));
          if (meta) coreRmeta = meta;
        }
      } catch {
        // Ignore non-JSON diagnostic fragments.
      }
    },
  });
  const wallSeconds = (performance.now() - started) / 1000;
  const code = result.code ?? 1;
  options.record({
    kind: "command",
    label: "workspace-tests-build",
    stage: 0,
    code,
    signal: result.signal,
    dispatch_wall_seconds: wallSeconds,
    host,
    binaries: binaries.length,
  });
  return { code, signal: result.signal, binaries, coreRmeta, wallSeconds };
}

export async function runDirectAuthorityDoctests(
  coreRmeta: string,
  options: MeasurementOptions,
): Promise<{ code: number; signal: NodeJS.Signals | null; wallSeconds: number }> {
  const started = performance.now();
  const host = hostSnapshot();
  const depsDir = path.dirname(coreRmeta);
  const env = options.env ?? process.env;
  let signal: NodeJS.Signals | null = null;
  const results = await Promise.all(AUTHORITY_DOCTESTS.map(async spec => {
    let snippet: string;
    try {
      snippet = extractCompileFailBlock(path.join(options.cwd, spec.relPath));
    } catch (error) {
      console.error(`doc-tests (${spec.name}): ${error instanceof Error ? error.message : String(error)}`);
      return false;
    }
    let stderr = "";
    const res = await spawnManaged("rustc", [
      "--edition=2024", "--crate-type=lib", "--emit=metadata", "-o", "/dev/null",
      "--extern", `mtg_core=${coreRmeta}`, "-L", `dependency=${depsDir}`, "-",
    ], {
      cwd: options.cwd,
      env,
      stdio: ["pipe", "pipe", "pipe"],
      stdinData: snippet,
      onStderr: chunk => { stderr += chunk; },
    });
    if (res.signal) {
      signal ??= res.signal;
      return false;
    }
    const ok = res.code !== 0 && stderr.includes(`error[${spec.expectedError}]`);
    if (!ok) {
      console.error(`doc-tests (${spec.name}): expected compile_fail ${spec.expectedError}, got code=${res.code}\n${stderr}`);
    }
    return ok;
  }));
  const wallSeconds = (performance.now() - started) / 1000;
  const code = signal ? 128 + os.constants.signals[signal] : results.every(Boolean) ? 0 : 1;
  options.record({
    kind: "command",
    label: "doc-tests-direct",
    stage: 1,
    code,
    signal,
    dispatch_wall_seconds: wallSeconds,
    host,
    verified: AUTHORITY_DOCTESTS.map(s => ({ name: s.name, expected_error: s.expectedError })),
  });
  return { code, signal, wallSeconds };
}

async function runOneTestBinary(
  bin: BuiltArtifact,
  threads: number,
  options: MeasurementOptions,
): Promise<TestBinaryResult> {
  const started = performance.now();
  const host = hostSnapshot();
  const env: NodeJS.ProcessEnv = {
    ...(options.env ?? process.env),
    RUST_MIN_STACK: options.env?.RUST_MIN_STACK || RUST_MIN_STACK,
    CARGO_MANIFEST_DIR: bin.manifestDir,
    CARGO_PKG_NAME: bin.pkgName,
  };
  let stdout = "";
  let output = "";
  const res = await spawnManaged(bin.executable, [`--test-threads=${threads}`, "-q"], {
    cwd: bin.manifestDir,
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
  const code = res.code ?? 1;
  const passed = parsePassedCount(stdout);
  if (code !== 0 && !res.signal) {
    process.stderr.write(`--- FAILED harness ${bin.name} ---\n${output}\n`);
  }
  options.record({
    kind: "command",
    label: `test:${bin.name}`,
    stage: 1,
    target_kind: bin.kind,
    code,
    signal: res.signal,
    passed,
    threads,
    dispatch_wall_seconds: wallSeconds,
    host,
  });
  return { name: bin.name, kind: bin.kind, code, signal: res.signal, passed, wallSeconds };
}

async function runTestBinariesParallel(
  binaries: BuiltArtifact[],
  options: MeasurementOptions,
  isCancelled: () => boolean,
): Promise<{ code: number; wallSeconds: number; failed: string | null }> {
  const started = performance.now();
  const preMissing = missingExpectedBinaries(binaries);
  if (preMissing.length) {
    console.error(`workspace-tests: missing expected test binaries: ${preMissing.join(", ")}`);
    return { code: 1, wallSeconds: 0, failed: `missing:${preMissing.join(",")}` };
  }

  const sorted = [...binaries].sort((a, b) => (HARNESS_PRIORITY[b.name] ?? 10) - (HARNESS_PRIORITY[a.name] ?? 10));
  const cards = sorted.filter(b => b.name === "cards");
  const rest = sorted.filter(b => b.name !== "cards");
  const totalThreads = Math.min(os.availableParallelism(), 16);
  const cardsThreads = totalThreads;
  const restConcurrency = Math.min(4, Math.max(1, Math.floor(os.availableParallelism() / 4)));
  const threadsFor = (name: string) => Math.min(totalThreads, ["recovery", "rules", "mtg_core", "mtg_sim"].includes(name) ? 8 : 4);

  let anyFailed = false;
  const runOne = async (bin: BuiltArtifact, threads: number) => {
    const res = await runOneTestBinary(bin, threads, options);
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
): Promise<{ code: number; completed: string[]; failed: string | null }> {
  const completed: string[] = [];
  const baseEnv = options.env ?? process.env;
  const env: NodeJS.ProcessEnv = { ...baseEnv, RUST_MIN_STACK: baseEnv.RUST_MIN_STACK || RUST_MIN_STACK };
  const targetDir = env.CARGO_TARGET_DIR ?? path.join(options.cwd, "target/engine");
  const stampDir = path.join(targetDir, "gate-stamps");
  fs.mkdirSync(stampDir, { recursive: true });
  const noCache = env.MTG_ENGINE_GATE_NO_CACHE === "1";

  let cancelledSignal: NodeJS.Signals | null = null;
  const detachCancel = onCancelSignal(signal => { cancelledSignal = signal; });
  const isCancelled = () => cancelledSignal !== null;

  try {
    // 1. Cache preflight (must run under held lock fd 3 before Cargo).
    const preflight = await measuredCommand(cachePreflight.label, cachePreflight.command, [...cachePreflight.args], {
      ...options,
      lockFd: options.lockFd,
      env: options.lockFd !== undefined ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (preflight.code !== 0) return { code: preflight.code ?? 1, completed, failed: cachePreflight.label };
    completed.push(cachePreflight.label);

    const gatePhases = engineCheckPlans.gate.phases;
    const rustLabels = new Set(["cache-preflight", "clippy", "production-check", "workspace-tests", "doc-tests"]);
    const nonCargoPhases = gatePhases.filter(p => !rustLabels.has(p.label));
    const clippyPhase = gatePhases.find(p => p.label === "clippy")!;
    const prodPhase = gatePhases.find(p => p.label === "production-check")!;
    const docPhase = gatePhases.find(p => p.label === "doc-tests")!;

    const tools = probeToolVersions(options.cwd, env);
    const fileCache = new Map<string, string>();
    const stageOptions = { ...options, env, lockFd: undefined };

    // Stage 0: Cargo test build IN PARALLEL with content-stamped non-Cargo lane.
    const runNonCargoLane = async (): Promise<{ code: number; failed: string | null; cacheHits: number; ran: number }> => {
      const toRun: { phase: CheckPhase; stampFile: string | null; digest: string | null }[] = [];
      let cacheHits = 0;
      for (const phase of nonCargoPhases) {
        const inputHash = computePhaseStamp(options.cwd, phase, tools, fileCache);
        const stampFile = inputHash ? path.join(stampDir, `${phase.label}.json`) : null;
        if (!noCache && inputHash && stampFile && readMatchingStamp(stampFile, inputHash)) {
          options.record({
            kind: "command",
            label: phase.label,
            stage: 0,
            cache_hit: true,
            input_sha256: inputHash,
            code: 0,
            dispatch_wall_seconds: 0,
          });
          completed.push(phase.label);
          cacheHits++;
          continue;
        }
        toRun.push({ phase, stampFile, digest: inputHash });
      }

      let anyFailed = false;
      const results = await runPool(toRun, 6, async ({ phase, stampFile, digest: inputHash }) => {
        const phaseEnv = phase.env ? { ...env, ...phase.env } : env;
        const res = await measuredCommand(phase.label, phase.command, [...phase.args], { ...stageOptions, env: phaseEnv });
        const code = res.code ?? 1;
        if (code === 0) {
          if (stampFile && inputHash) {
            writeStampAtomic(stampFile, {
              schema_version: STAMP_SCHEMA_VERSION,
              label: phase.label,
              input_sha256: inputHash,
              passed: true,
            });
          }
          completed.push(phase.label);
        } else {
          anyFailed = true;
        }
        return { label: phase.label, code };
      }, () => anyFailed || isCancelled());
      const failed = results.find(r => r.code !== 0);
      return { code: failed?.code ?? 0, failed: failed?.label ?? null, cacheHits, ran: toRun.length };
    };

    const [buildResult, nonCargoResult] = await Promise.all([
      buildTestBinaries(stageOptions),
      runNonCargoLane(),
    ]);
    if (isCancelled()) return { code: 128 + os.constants.signals[cancelledSignal!], completed, failed: "cancelled" };
    if (buildResult.code !== 0) return { code: buildResult.code, completed, failed: "workspace-tests-build" };
    if (nonCargoResult.code !== 0) return { code: nonCargoResult.code, completed, failed: nonCargoResult.failed };
    if (!buildResult.coreRmeta) {
      console.error("workspace-tests-build: missing mtg_core .rmeta/.rlib artifact");
      return { code: 1, completed, failed: "missing-core-rmeta" };
    }
    completed.push("workspace-tests-build");

    // Stage 1: Execute compiled test binaries IN PARALLEL with direct authority
    // doctests, clippy, production-check, and conditional full `cargo test --doc`.
    const docInventory = workspaceDocCodeInventory(options.cwd, tools.rustc);
    const docStampFile = path.join(stampDir, "doc-tests-full.json");

    const runRustCheckLane = async (): Promise<{ code: number; failed: string | null }> => {
      const docRes = await runDirectAuthorityDoctests(buildResult.coreRmeta!, stageOptions);
      if (docRes.code !== 0) return { code: docRes.code, failed: "doc-tests" };
      if (isCancelled()) return { code: 128 + os.constants.signals[cancelledSignal!], failed: "cancelled" };

      const clippyRes = await measuredCommand(clippyPhase.label, clippyPhase.command, [...clippyPhase.args], stageOptions);
      if (clippyRes.code !== 0) return { code: clippyRes.code ?? 1, failed: clippyPhase.label };
      completed.push(clippyPhase.label);
      if (isCancelled()) return { code: 128 + os.constants.signals[cancelledSignal!], failed: "cancelled" };

      const prodRes = await measuredCommand(prodPhase.label, prodPhase.command, [...prodPhase.args], stageOptions);
      if (prodRes.code !== 0) return { code: prodRes.code ?? 1, failed: prodPhase.label };
      completed.push(prodPhase.label);
      if (isCancelled()) return { code: 128 + os.constants.signals[cancelledSignal!], failed: "cancelled" };

      const canSkipFullDocs = !noCache
        && !docInventory.unknown
        && docInventory.otherDocBlocks.length === 0
        && docInventory.digest !== null
        && readMatchingStamp(docStampFile, docInventory.digest);

      if (canSkipFullDocs) {
        options.record({
          kind: "command",
          label: "doc-tests",
          stage: 1,
          mode: "direct-authority",
          cache_hit: true,
          input_sha256: docInventory.digest,
          code: 0,
          dispatch_wall_seconds: docRes.wallSeconds,
        });
        completed.push("doc-tests");
        return { code: 0, failed: null };
      }

      const fullDocEnv = docPhase.env ? { ...env, ...docPhase.env } : env;
      const fullDocRes = await measuredCommand(docPhase.label, docPhase.command, [...docPhase.args], { ...stageOptions, env: fullDocEnv });
      if (fullDocRes.code !== 0) return { code: fullDocRes.code ?? 1, failed: docPhase.label };
      if (!docInventory.unknown && docInventory.otherDocBlocks.length === 0 && docInventory.digest !== null) {
        writeStampAtomic(docStampFile, {
          schema_version: STAMP_SCHEMA_VERSION,
          doc_schema_version: DOC_STAMP_SCHEMA_VERSION,
          label: "doc-tests-full",
          input_sha256: docInventory.digest,
          passed: true,
        });
      }
      completed.push("doc-tests");
      return { code: 0, failed: null };
    };

    const [testResult, checkResult] = await Promise.all([
      runTestBinariesParallel(buildResult.binaries, stageOptions, isCancelled),
      runRustCheckLane(),
    ]);
    if (isCancelled()) return { code: 128 + os.constants.signals[cancelledSignal!], completed, failed: "cancelled" };
    if (testResult.code !== 0) return { code: testResult.code, completed, failed: testResult.failed };
    completed.push("workspace-tests");
    if (checkResult.code !== 0) return { code: checkResult.code, completed, failed: checkResult.failed };
    return { code: 0, completed, failed: null };
  } finally {
    detachCancel();
  }
}
