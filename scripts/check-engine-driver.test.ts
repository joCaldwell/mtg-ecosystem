import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { testThreads, engineCheckPlans, expectedTestTargets, parseCheckArguments, runCheckPhases, measuredCommand, nativeEnvironment, nativeLock, sourceIdentity, withAdvisoryLock } from "./check-engine-driver.ts";
import { cargoRuntimeEnv, changedPaths, parsePackageId } from "./check-engine-fast-gate.ts";
import { endPassCacheKey, firstErrorLines, parseBatchArgs, parseEndArgs, readBatchState, readEndPassCache, runEngineBatch, runEngineEnd, writeBatchState, writeEndPassCache } from "./check-engine-end.ts";

const commitArgs = ["-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture"];

test("plans: one feature shape, cache admission under the lock, and package.json commands", () => {
  assert.equal(parseCheckArguments([]).mode, "check");
  assert.deepEqual(parseCheckArguments(["--gate", "--plan"]), { mode: "gate", planOnly: true, help: false, verbose: false });
  assert.throws(() => parseCheckArguments(["--gat"]), /Unknown/);
  assert.throws(() => parseCheckArguments(["--gate", "--check"]), /exactly one/);
  assert.equal(parseEndArgs(["--cards-only", "--cards"]).forceCards, true);
  assert.equal(parseBatchArgs(["--no-record", "--cut-archive"]).cutArchive, true);
  const shape = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
  const checkShape = ["--locked", "--workspace", "--features", "mtg-core/testkit,mtg-witness/scenario-capture"];
  const production = ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"];
  const cargo = (name: keyof typeof engineCheckPlans) => engineCheckPlans[name].phases.filter(phase => phase.command === "cargo").map(phase => phase.args);
  assert.deepEqual(cargo("check"), [["check", ...checkShape, "--lib", "--bins", "--tests", "--examples"], production]);
  assert.deepEqual(cargo("gate"), [
    ["check", ...shape, "--lib", "--bins", "--tests", "--examples"],
    ["test", ...shape, "--test", "cards", "--test", "rules", "--test", "recovery", "--", testThreads],
  ]);
  const labels = (mode: keyof typeof engineCheckPlans) => engineCheckPlans[mode].phases.map(phase => phase.label);
  const guards = ["structure-guard", "documentation-guard", "test-budget-guard", "generated-ast-guard",
    "generated-step-visitor-guard", "generated-field-inventory-guard", "sdk-qualification-guard"];
  const suites = ["gate-typecheck", "tooling-tests", "storage-safety", "frozen-input-store", "structure-tests", "cache-tests",
    "check-cached-tests", "deck-harness-tests", "review-diff-tests", "card-compare-tests", "archive-cut-tests", "stage-deck-tests",
    "blocker-probe-tests", "documentation-tests"];
  assert.deepEqual(labels("check"), ["cache-preflight", ...guards, "format", "rust-check", "production-check"]);
  assert.deepEqual(labels("gate"), ["cache-preflight", ...guards, "parser-typecheck", "client-typecheck", "format", "rust-check", "fast-tests"]);
  assert.deepEqual(labels("tooling"), [...suites, ...guards]);
  for (const [mode, plan] of Object.entries(engineCheckPlans)) {
    assert.equal(plan.needsCargo, mode !== "tooling");
    assert.deepEqual(plan.phases.filter(phase => phase.lock).map(phase => phase.label), mode !== "tooling" ? ["cache-preflight"] : []);
    assert.ok(!plan.phases.some(phase => phase.args.includes("--release") || phase.args.includes("--profile")));
  }
  for (const phase of engineCheckPlans.tooling.phases) {
    const script = phase.args.find(arg => arg.startsWith("scripts/") || arg.startsWith("packages/"))!;
    assert.ok(fs.existsSync(fileURLToPath(new URL(`../${script}`, import.meta.url))), script);
  }
  const scripts = JSON.parse(fs.readFileSync(new URL("../package.json", import.meta.url), "utf8")).scripts;
  assert.equal(scripts["engine:end"], "sh scripts/engine-env.sh node scripts/check-engine.ts --end");
  assert.equal(scripts["engine:batch"], "sh scripts/engine-env.sh node scripts/check-engine.ts --batch");
  for (const mode of ["gate", "tooling"]) assert.equal(scripts[`check:engine:${mode}`], `sh scripts/engine-env.sh node scripts/check-engine.ts --${mode}`);
  assert.equal(scripts["check:engine:slow"], undefined);
  assert.equal(scripts["check:engine:review-diff"], undefined);
});

// Run the real CLI/driver/measurement wrapper inside a tiny Git repository.
// Phase executables record dispatch and reject native setup, admission or locks.
// This avoids recursive tooling tests while exercising the CLI's execution path.
function withCheckCli(work: (fixture: {
  root: string;
  home: string;
  run: (args: string[], extraEnv?: NodeJS.ProcessEnv) => {
    status: number | null; stdout: string; stderr: string; calls: any[]; records: any[];
  };
}) => void) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-cli-test-"));
  const root = path.join(directory, "repo");
  const home = path.join(directory, "home");
  const bin = path.join(directory, "bin");
  const trace = path.join(directory, "calls.jsonl");
  const python = spawnSync("python3", ["-c", "import sys; print(sys.executable)"], { encoding: "utf8" });
  assert.equal(python.status, 0, python.stderr);
  let sequence = 0;
  try {
    fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
    fs.mkdirSync(bin);
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts", "check-engine-command.py"]) {
      fs.copyFileSync(fileURLToPath(new URL(name, import.meta.url)), path.join(root, "scripts", name));
    }
    fs.writeFileSync(path.join(root, "rust-toolchain.toml"), 'channel = "1.99.0"\n');
    // A Python stand-in starts in ~15 ms where a Node one takes ~50 ms, and the
    // CLI runs launch two per phase.
    const proxy = `#!${python.stdout.trim()} -S\n` + String.raw`
import json, os, sys
command = os.path.basename(sys.argv[0])
args = sys.argv[1:]
if command == "python3" and args and args[0].endswith("/check-engine-command.py"):
    os.execv(os.environ["TEST_REAL_PYTHON"], [os.environ["TEST_REAL_PYTHON"], "-S", *args])
with open(os.environ["TEST_TRACE"], "a") as trace:
    trace.write(json.dumps({"command": command, "args": args}) + "\n")
if command in ("rustc", "cargo", "flock") or "scripts/engine-cache.py" in args:
    sys.exit(91)
if os.environ.get("TEST_MUTATE_PHASE") in args:
    with open("mutated-source", "w") as mutated:
        mutated.write("changed")
if os.environ.get("TEST_FAIL_PHASE") in args:
    print("FAIL: fixture boom", file=sys.stderr)
    sys.exit(7)
sys.exit(0)
`;
    for (const name of ["node", "python3", "rustc", "cargo", "flock"]) fs.writeFileSync(path.join(bin, name), proxy, { mode: 0o755 });
    for (const args of [["init", "--quiet"], ["add", "."], ["-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture"]]) {
      const result = spawnSync("git", args, { cwd: root, encoding: "utf8" });
      assert.equal(result.status, 0, result.stderr);
    }
    work({ root, home, run: (args, extraEnv = {}) => {
      const report = path.join(directory, `timing-${sequence++}.jsonl`);
      fs.writeFileSync(trace, "");
      const result = spawnSync(process.execPath, [path.join(root, "scripts/check-engine.ts"), ...args], {
        cwd: root, encoding: "utf8", timeout: 10000,
        env: { ...process.env, HOME: home, PATH: `${bin}${path.delimiter}${process.env.PATH}`, MTG_ENGINE_TIMING_FILE: report, TEST_TRACE: trace, TEST_REAL_PYTHON: python.stdout.trim(), ...extraEnv },
      });
      assert.ifError(result.error);
      const jsonLines = (filename: string) => fs.readFileSync(filename, "utf8").split("\n").filter(Boolean).map(line => JSON.parse(line));
      return { ...result, calls: jsonLines(trace), records: fs.existsSync(report) ? jsonLines(report) : [] };
    } });
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
}

test("tooling CLI dispatches every phase without a lock, propagates failure and rejects changed source", () => {
  withCheckCli(({ home, run }) => {
    const phases = engineCheckPlans.tooling.phases;
    const result = run(["--tooling"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /^check:engine:tooling: ok \(/);
    assert.deepEqual(result.calls, phases.map(({ command, args }) => ({ command, args })));
    assert.equal(result.records.some(record => record.kind === "lock"), false);
    assert.equal(fs.existsSync(home), false, "no native lock directory should be created");
    assert.equal(result.records.at(-1).unchanged, true);
    const plan = run(["--gate", "--plan"]);
    assert.deepEqual(JSON.parse(plan.stdout), { mode: "gate", ...engineCheckPlans.gate });
    assert.deepEqual(plan.calls, []);
    const failedIndex = phases.findIndex(phase => phase.args.includes("scripts/test-engine-cache.py"));
    const failed = run(["--tooling"], { TEST_FAIL_PHASE: "scripts/test-engine-cache.py" });
    assert.equal(failed.status, 7, failed.stderr);
    assert.match(failed.stderr, /FAIL: fixture boom[\s\S]*full log: .*mtg-command-logs\//);
    assert.equal(failed.calls.length, failedIndex + 1);
    assert.equal(failed.records.find(record => record.kind === "phases-complete").failed, phases[failedIndex].label);
    const changed = run(["--tooling"], { TEST_MUTATE_PHASE: "scripts/check-docs.py" });
    assert.equal(changed.status, 1, changed.stderr);
    assert.match(changed.stderr, /source changed during execution/);
  });
});

test("phase failure stops work; caller and phase variables pass through; only lock phases get fd 3", async () => {
  const calls: string[] = [];
  const failed = await runCheckPhases(engineCheckPlans.gate.phases, { cwd: process.cwd(), record: () => {} }, async label => {
    calls.push(label);
    return { code: 143, signal: null };
  });
  assert.deepEqual(failed, { code: 143, completed: [], failed: "cache-preflight" });
  assert.equal(calls.length, 1);
  const seen: any[] = [];
  const passed = await runCheckPhases(engineCheckPlans.check.phases, { cwd: process.cwd(), record: () => {}, env: { CARGO_INCREMENTAL: "0" }, lockFd: 99 }, async (label, command, args, options) => {
    seen.push([label, options.env?.CARGO_INCREMENTAL, options.lockFd, options.env?.MTG_ENGINE_LOCK_FD]);
    return { code: 0, signal: null };
  });
  assert.equal(passed.code, 0);
  assert.ok(seen.every(([, incremental]) => incremental === "0"));
  assert.deepEqual(seen.filter(([, , fd]) => fd !== undefined).map(([label, , fd, env]) => [label, fd, env]), [["cache-preflight", 99, "3"]]);
});

test("measurement retains exit, CPU, RSS and identities, and keeps a proxy invoked name", async () => {
  const records: any[] = [];
  const result = await measuredCommand("exit-seven", process.execPath, ["-e", "const until=Date.now()+100; while(Date.now()<until){}; process.exit(7)"], { cwd: process.cwd(), record: value => records.push(value) });
  assert.equal(result.code, 7);
  const report = records[0];
  assert.equal(report.usage.exit_code, 7);
  assert.equal(report.usage.signal, null);
  assert.ok(report.usage.wall_seconds > 0);
  assert.ok(report.dispatch_wall_seconds >= report.usage.wall_seconds);
  assert.ok(report.usage.user_seconds > 0);
  assert.ok(report.usage.system_seconds >= 0);
  assert.ok(report.usage.peak_rss_bytes > 0);
  assert.equal(report.usage.peak_rss_scope, "linux_wait4_largest_single_process_not_process_group_peak");
  assert.equal(report.executable.path, process.execPath);
  assert.equal(report.executable.resolved_path, fs.realpathSync(process.execPath));
  assert.match(report.executable.sha256, /^[0-9a-f]{64}$/);
  assert.equal(report.measurement_drivers.length, 3);
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-proxy-test-"));
  const proxy = path.join(directory, "cargo");
  records.length = 0;
  try {
    fs.symlinkSync(process.execPath, proxy);
    const result = await measuredCommand("proxy", "cargo", ["-e", "process.exit(require('node:path').basename(process.argv0)==='cargo'?0:19)"], {
      cwd: directory, env: { ...process.env, PATH: `${directory}${path.delimiter}${process.env.PATH}` }, record: value => records.push(value),
    });
    assert.equal(result.code, 0);
    assert.equal(records[0].executable.path, proxy);
    assert.equal(records[0].executable.resolved_path, fs.realpathSync(process.execPath));
    assert.equal(records[0].command, proxy);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("worktrees select isolated targets and locks; a shared target still serializes", async () => {
  const directory = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-native-test-")));
  const [first, second] = [path.join(directory, "first"), path.join(directory, "second")];
  const git = (...args: string[]) => assert.equal(spawnSync("git", args, { encoding: "utf8" }).status, 0);
  try {
    fs.mkdirSync(path.join(first, "scripts"), { recursive: true });
    for (const name of ["engine-cache.py", "engine-storage.py"]) fs.copyFileSync(fileURLToPath(new URL(name, import.meta.url)), path.join(first, "scripts", name));
    git("init", "--quiet", first);
    git("-C", first, "add", ".");
    git("-C", first, ...commitArgs);
    git("-C", first, "worktree", "add", "--quiet", "--detach", second);
    const base: NodeJS.ProcessEnv = { ...process.env, MTG_ENGINE_LOCK_DIR: path.join(directory, "locks") };
    delete base.CARGO_TARGET_DIR;
    delete base.CARGO_INCREMENTAL;
    const [envA, envB] = [first, second].map(root => nativeEnvironment(root, base));
    assert.equal(envA.CARGO_TARGET_DIR, path.join(first, "target/engine"));
    assert.equal(envB.CARGO_TARGET_DIR, path.join(second, "target/engine"));
    // Checks run tests at libtest's default stack even under an inherited override.
    assert.equal("RUST_MIN_STACK" in nativeEnvironment(first, { ...base, RUST_MIN_STACK: "16777216" }), false);
    assert.equal("CARGO_INCREMENTAL" in envA, false, "profiles choose incrementality; release stays non-incremental");
    const [lockA, lockB] = [nativeLock(first, envA), nativeLock(second, envB)];
    assert.notEqual(lockA, lockB);
    assert.equal(path.dirname(lockA), path.join(directory, "locks"));
    const shared = { ...base, CARGO_TARGET_DIR: path.join(directory, "shared") };
    assert.equal(nativeLock(first, nativeEnvironment(first, shared)), nativeLock(second, nativeEnvironment(second, shared)));
    // Holding one worktree's lock never delays another; the same target still waits.
    const records: any[] = [];
    await withAdvisoryLock(lockA, { cwd: directory, record: value => records.push(value) }, async () => {
      assert.equal(spawnSync("flock", ["--nonblock", lockA, "true"]).status, 1);
      await withAdvisoryLock(lockB, { cwd: directory, record: value => records.push(value) }, async () => {});
    });
    assert.equal(records.length, 2);
    assert.ok(records[1].wait_wall_seconds < 1);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("worktree identity detects unstaged and untracked source changes", () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-identity-test-"));
  const git = (...args: string[]) => {
    const result = spawnSync("git", args, { cwd: directory });
    assert.equal(result.status, 0, result.stderr.toString());
  };
  try {
    git("init", "--quiet");
    fs.writeFileSync(path.join(directory, "source.rs"), "original\n");
    git("add", "source.rs");
    git(...commitArgs);
    const original = sourceIdentity(directory);
    fs.writeFileSync(path.join(directory, "source.rs"), "changed\n");
    const unstaged = sourceIdentity(directory);
    assert.equal(original.git_head, unstaged.git_head);
    assert.notEqual(original.worktree_inventory_sha256, unstaged.worktree_inventory_sha256);
    // Staging a modified file while changing the worktree again changes the index diff.
    git("add", "source.rs");
    const staged = sourceIdentity(directory);
    assert.notEqual(unstaged.worktree_inventory_sha256, staged.worktree_inventory_sha256);
    fs.writeFileSync(path.join(directory, "new.rs"), "new\n");
    const untracked = sourceIdentity(directory);
    assert.notEqual(staged.worktree_inventory_sha256, untracked.worktree_inventory_sha256);
    // Dangling symlinks must hash their link target rather than collapsing to "missing".
    fs.symlinkSync("missing-a", path.join(directory, "dangling"));
    const linkA = sourceIdentity(directory);
    fs.unlinkSync(path.join(directory, "dangling"));
    fs.symlinkSync("missing-b", path.join(directory, "dangling"));
    const linkB = sourceIdentity(directory);
    assert.notEqual(linkA.worktree_inventory_sha256, linkB.worktree_inventory_sha256);
    // Git status hides assume-unchanged and skip-worktree edits; the identity must not.
    for (const flag of ["--assume-unchanged", "--skip-worktree"]) {
      git("add", "-A");
      git("-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", flag);
      git("update-index", flag, "source.rs");
      const hidden = sourceIdentity(directory);
      fs.writeFileSync(path.join(directory, "source.rs"), `edited under ${flag}\n`);
      assert.equal(spawnSync("git", ["status", "--porcelain"], { cwd: directory, encoding: "utf8" }).stdout, "");
      assert.notEqual(sourceIdentity(directory).worktree_inventory_sha256, hidden.worktree_inventory_sha256, flag);
      git("update-index", flag.replace("--", "--no-"), "source.rs");
    }
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("cancellation cannot become success when a command handles the signal", async () => {
  const records: any[] = [];
  const signal = setTimeout(() => process.emit("SIGTERM"), 300);
  try {
    const result = await measuredCommand("cancel", process.execPath, ["-e", "process.on('SIGTERM',()=>process.exit(0)); setInterval(()=>{},1000)"], { cwd: process.cwd(), record: value => records.push(value) });
    assert.equal(result.code, 143);
    assert.equal(result.signal, "SIGTERM");
    assert.equal(records[0].code, 143);
    if (records[0].usage !== null) assert.ok(records[0].usage.wrapper_received_signals.includes(15));
  } finally { clearTimeout(signal); }
});

test("Cargo must execute each named harness and both authority doctests", async () => {
  const names = ["cards", "host", "mtg_catalog", "mtg_compiler", "mtg_env", "mtg_sim", "recovery", "rules"];
  const summary = (passed: number, ignored = 0) =>
    `test result: ok. ${passed} passed; 0 failed; ${ignored} ignored; 0 measured; 0 filtered out`;
  const harness = (name: string, passed = 1) => [
    `Running ${name.startsWith("mtg_") ? "unittests src/lib.rs" : `tests/${name}/main.rs`} (target/debug/deps/${name}-abc123)`,
    summary(passed, name === "host" ? 1 : 0),
  ];
  const ordinary = names.flatMap(name => harness(name));
  const core = "Doc-tests mtg_core";
  const example = (file: string, type: string) =>
    `test src/engine/${file}.rs - engine::${file}::${type} (line 15) - compile fail ... ok`;
  const action = example("api::decision::model", "Rules");
  const session = example("player_session", "PlayerSession");
  const cases = [
    ["workspace-tests", ordinary, 0],
    ["workspace-tests", names.filter(n => n !== "recovery").flatMap(n => harness(n)), 1],
    ["workspace-tests", [...ordinary.slice(0, -2), ...harness("host")], 1],
    ["workspace-tests", names.flatMap(n => harness(n, n === "host" ? 0 : 1)), 1],
    ["workspace-tests", [...ordinary, summary(0)], 1],
    ["workspace-tests", [], 1],
    ["doc-tests", ["Doc-tests mtg_compiler", summary(0), core, action, session, summary(2)], 0],
    ["doc-tests", [core, action, summary(1)], 1],
    ["doc-tests", [core, session, session, summary(2)], 1],
    ["doc-tests", [core, action, session, summary(1)], 1],
  ] as const;
  // Match Cargo's real split streams, including the banner/result order.
  const emit = 'const fs = require("node:fs"); for (const line of JSON.parse(process.argv[1])) fs.writeSync(/^(Running|Doc-tests)/.test(line) ? 2 : 1, line + "\\n");';
  // Independent cases run five at a time (each holds three signal listeners).
  for (let start = 0; start < cases.length; start += 5) {
    const codes = await Promise.all(cases.slice(start, start + 5).map(([label, lines]) =>
      measuredCommand(label, process.execPath, ["-e", emit, JSON.stringify(lines)], { cwd: process.cwd(), record() {} }).then(result => result.code)));
    assert.deepEqual(codes, cases.slice(start, start + 5).map(([, , expected]) => expected));
  }
});


test("changedPaths lists committed, unstaged and untracked files since origin/main", () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-selection-"));
  const git = (...args: string[]) => assert.equal(spawnSync("git", args, { cwd: directory }).status, 0);
  try {
    git("init", "--quiet");
    fs.writeFileSync(path.join(directory, "base.txt"), "base\n");
    git("add", ".");
    git(...commitArgs);
    assert.equal(changedPaths(directory), null, "no origin/main: every phase runs");
    git("update-ref", "refs/remotes/origin/main", "HEAD");
    fs.writeFileSync(path.join(directory, "committed.txt"), "x\n");
    git("add", ".");
    git(...commitArgs);
    fs.writeFileSync(path.join(directory, "base.txt"), "edited\n");
    fs.writeFileSync(path.join(directory, "untracked.txt"), "x\n");
    assert.deepEqual(changedPaths(directory), ["base.txt", "committed.txt", "untracked.txt"]);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("Cargo package ids name the package, and direct test runs get cargo test's runtime variables", () => {
  assert.deepEqual(parsePackageId("path+file:///w/packages/game-engine/crates/core#mtg-core@0.1.0"), { name: "mtg-core", version: "0.1.0" });
  assert.deepEqual(parsePackageId("path+file:///w/packages/mtg-server#0.1.0"), { name: "mtg-server", version: "0.1.0" });
  assert.equal(parsePackageId("not a package id"), null);
  const bin = { name: "recovery", kind: ["test"], pkgName: "mtg-core", pkgVersion: "1.2.3-beta.1", executable: "/t/debug/deps/recovery-abc", manifestPath: "/w/core/Cargo.toml" };
  assert.deepEqual(cargoRuntimeEnv(bin, { cargo: "/usr/bin/cargo", hostLib: "/usr/lib/rustlib/x/lib" }, { LD_LIBRARY_PATH: "/opt/lib" }), {
    CARGO: "/usr/bin/cargo",
    CARGO_MANIFEST_DIR: "/w/core",
    CARGO_MANIFEST_PATH: "/w/core/Cargo.toml",
    CARGO_PKG_NAME: "mtg-core",
    CARGO_PKG_VERSION: "1.2.3-beta.1",
    CARGO_PKG_VERSION_MAJOR: "1",
    CARGO_PKG_VERSION_MINOR: "2",
    CARGO_PKG_VERSION_PATCH: "3",
    CARGO_PKG_VERSION_PRE: "beta.1",
    LD_LIBRARY_PATH: "/t/debug:/usr/lib/rustlib/x/lib:/opt/lib",
  });
});

test("engine:end pass cache, error extraction, and engine:batch state persistence", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-end-state-"));
  const repo = path.join(dir, "repo");
  const cacheDir = path.join(dir, "gate-cache");
  const stateFile = path.join(dir, "batch-state.json");
  const git = (...args: string[]) => assert.equal(spawnSync("git", args, { cwd: repo }).status, 0);
  try {
    fs.mkdirSync(repo, { recursive: true });
    git("init", "--quiet", "-b", "main");
    fs.writeFileSync(path.join(repo, "a.rs"), "fn a() {}\n");
    git("add", ".");
    git(...commitArgs);
    const env: NodeJS.ProcessEnv = { ...process.env, MTG_ENGINE_GATE_CACHE_DIR: cacheDir, MTG_ENGINE_BATCH_STATE: stateFile };
    // End pass cache round-trip and invalidation on file edit or NO_CACHE.
    const key = endPassCacheKey(repo, env);
    if (key) {
      assert.equal(readEndPassCache(env, key), null);
      writeEndPassCache(env, key, 12.3);
      assert.equal(readEndPassCache(env, key)?.wall_seconds, 12.3);
      assert.equal(readEndPassCache({ ...env, MTG_ENGINE_GATE_NO_CACHE: "1" }, key), null);
      fs.writeFileSync(path.join(repo, "a.rs"), "fn a() { let _ = 1; }\n");
      assert.notEqual(endPassCacheKey(repo, env), key);
    }
    // Batch state remembers last good commit and speed.
    assert.equal(readBatchState(env), null);
    writeBatchState(env, {
      last_good_commit: "abcdef1234567890",
      last_good_at: "2026-12-26T12:00:00Z",
      speed_decisions_per_sec: 610.5,
      card_count: 27500,
      archive_sha256: "0".repeat(64),
      pod_proofs: ["p1"],
    });
    const loaded = readBatchState(env);
    assert.equal(loaded?.last_good_commit, "abcdef1234567890");
    assert.equal(loaded?.speed_decisions_per_sec, 610.5);
    // Error extractor strips Cargo compile noise and keeps first real error.
    const errs = firstErrorLines("   Compiling mtg-core v0.1.0\nerror[E0425]: cannot find value `x`\n  --> src/lib.rs:3:5\n");
    assert.deepEqual(errs, ["error[E0425]: cannot find value `x`", "  --> src/lib.rs:3:5"]);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("engine:end keeps going after failures, prints one summary page, and gate reuses its pass", () => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-end-cli-")));
  const repo = path.join(dir, "repo");
  const bin = path.join(dir, "bin");
  const cacheDir = path.join(dir, "cache");
  const trace = path.join(dir, "trace.jsonl");
  const git = (args: string[]) => { const r = spawnSync("git", args, { cwd: repo, encoding: "utf8" }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  try {
    fs.mkdirSync(path.join(repo, "scripts"), { recursive: true });
    fs.mkdirSync(path.join(repo, "packages/game-engine/crates/core/src"), { recursive: true });
    fs.mkdirSync(bin, { recursive: true });
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts"]) {
      fs.copyFileSync(fileURLToPath(new URL(name, import.meta.url)), path.join(repo, "scripts", name));
    }
    fs.writeFileSync(path.join(repo, ".gitignore"), "generated/\n");
    fs.writeFileSync(path.join(repo, "rust-toolchain.toml"), 'channel = "1.99.0"\n');
    fs.writeFileSync(path.join(repo, "packages/game-engine/crates/core/src/lib.rs"), "pub fn ok() {}\n");
    for (const rel of [
      "packages/game/scripts/check-boundaries.ts",
      "packages/game-ui/scripts/check-boundaries.mjs",
      "packages/deck-builder/scripts/check-image-files.mjs",
    ]) {
      const p = path.join(repo, rel);
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.writeFileSync(p, "");
    }
    git(["init", "--quiet", "-b", "main"]);
    git(["add", "."]);
    git([...commitArgs]);
    git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(["checkout", "--quiet", "-b", "t3/demo"]);
    fs.writeFileSync(path.join(repo, "packages/game-engine/crates/core/src/lib.rs"), "pub fn ok() { let _ = 1; }\n");

    const testBinDir = path.join(dir, "test-bins");
    fs.mkdirSync(testBinDir, { recursive: true });
    const fastTargets = [["mtg-witness", "cards"], ["mtg-core-tests", "rules"], ["mtg-core-tests", "recovery"]];
    for (const [pkg, name] of fastTargets) {
      fs.writeFileSync(path.join(testBinDir, name), `#!${process.execPath}\n` + String.raw`
if (process.env.TEST_FAIL_BIN === ${JSON.stringify(name)}) { console.error("FAILED test::boom"); process.exit(101); }
console.log("test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out");
`, { mode: 0o755 });
    }
    const stub = `#!${process.execPath}\n` + String.raw`
const fs = require("node:fs"), path = require("node:path");
const cmd = path.basename(process.argv[1]), args = process.argv.slice(2);
fs.appendFileSync(process.env.TEST_TRACE, JSON.stringify({ cmd, args }) + "\n");
if (cmd === "rustc") {
  if (args.includes("--version")) { console.log("rustc 1.99.0 (fake)"); process.exit(0); }
  if (args.includes("-vV")) { console.log("rustc 1.99.0 (fake)\nhost: x86_64-unknown-linux-gnu"); process.exit(0); }
  if (args.includes("--print")) { console.log("/fake\nx86_64-unknown-linux-gnu"); process.exit(0); }
}
if (cmd === "python3" && args.includes("scripts/engine-cache.py")) {
  if (args.includes("path")) { console.log(path.join(process.env.TEST_REPO, "target/engine")); process.exit(0); }
  if (args.includes("lock")) { console.log(path.join(process.env.TEST_DIR, "target.lock")); process.exit(0); }
  process.exit(0);
}
if (cmd === "cargo" && args[0] === "test" && args.includes("--no-run")) {
  for (const [pkg, name] of JSON.parse(process.env.TEST_FAST_TARGETS)) {
    console.log(JSON.stringify({
      reason: "compiler-artifact",
      package_id: "path+file:///repo/crates/" + pkg + "#" + pkg + "@0.1.0",
      target: { name, kind: ["test"] },
      profile: { test: true },
      executable: path.join(process.env.TEST_BIN_DIR, name),
      manifest_path: path.join(process.env.TEST_REPO, "Cargo.toml"),
    }));
  }
  process.exit(0);
}
if (process.env.TEST_MUTATE_DURING_RUN === "1" && cmd === "cargo" && args[0] === "check") {
  fs.appendFileSync(path.join(process.env.TEST_REPO, "packages/game-engine/crates/core/src/lib.rs"), "// mutated during check\n");
}
if (process.env.TEST_FAIL_ARG && args.some(a => a.includes(process.env.TEST_FAIL_ARG))) {
  console.error("error: guard broken");
  process.exit(4);
}
process.exit(0);
`;
    for (const name of ["rustc", "cargo", "python3"]) fs.writeFileSync(path.join(bin, name), stub, { mode: 0o755 });
    const run = (args: string[], extraEnv: NodeJS.ProcessEnv = {}) => {
      fs.writeFileSync(trace, "");
      const res = spawnSync(process.execPath, [path.join(repo, "scripts/check-engine.ts"), ...args], {
        cwd: repo, encoding: "utf8",
        env: {
          ...process.env,
          PATH: `${bin}${path.delimiter}${process.env.PATH}`,
          MTG_ENGINE_GATE_CACHE_DIR: cacheDir,
          TEST_TRACE: trace,
          TEST_REPO: repo,
          TEST_DIR: dir,
          TEST_BIN_DIR: testBinDir,
          TEST_FAST_TARGETS: JSON.stringify(fastTargets),
          ...extraEnv,
        },
      });
      const calls = fs.readFileSync(trace, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l));
      return { ...res, calls };
    };

    // 1. Failure in one guard + one test binary still runs the other parts and reports BOTH on one page.
    const failed = run(["--end"], { TEST_FAIL_ARG: "check-docs.py", TEST_FAIL_BIN: "rules" });
    assert.equal(failed.status, 1);
    assert.match(failed.stderr, /FAIL \(2\):/);
    assert.match(failed.stderr, /docs .*rerun: npm run check:docs/);
    assert.match(failed.stderr, /test:rules[\s\S]*FAILED test::boom/);
    assert.match(failed.stderr, /PASS \(\d+\):.*test:cards/);

    // 2. Clean passing `engine:end` writes pass cache; immediate `--gate` reuses it with ZERO Cargo invocations!
    const ok = run(["--end"]);
    assert.equal(ok.status, 0, ok.stderr);
    assert.match(ok.stdout, /engine:end\s+branch=t3\/demo/);
    for (const lbl of ["test:cards", "test:rules", "test:recovery", "workspace-compile"]) {
      assert.ok(ok.stdout.includes(lbl), `expected ${lbl} in:\n${ok.stdout}`);
    }
    assert.ok(ok.calls.some(c => c.cmd === "cargo"));

    const gateReuse = run(["--gate"]);
    assert.equal(gateReuse.status, 0, gateReuse.stderr);
    assert.match(gateReuse.stdout, /check:engine:gate: ok \(reused verified engine:end pass/);
    assert.equal(gateReuse.calls.some(c => c.cmd === "cargo"), false, "gate must not repeat Cargo after engine:end");

    // 3. Fault 1: mid-run edit FAILS naming the changed file (and is NOT certified), and missing merge base fails explicitly.
    const edited = run(["--end"], { TEST_MUTATE_DURING_RUN: "1" });
    assert.notEqual(edited.status, 0);
    assert.match(edited.stderr, /source changed during run:.*packages\/game-engine\/crates\/core\/src\/lib\.rs/);
    const afterMutate = run(["--gate"]);
    assert.equal(afterMutate.status, 0, afterMutate.stderr);
    assert.ok(afterMutate.calls.some(c => c.cmd === "cargo"), "mid-run mutation must not be certified in gate cache");

    git(["update-ref", "-d", "refs/remotes/origin/main"]);
    const noBase = run(["--end"]);
    assert.equal(noBase.status, 2);
    assert.match(noBase.stderr, /missing merge base/);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("engine:batch remembers last_good_commit, lists commits since base, and only advances state on clean pass", () => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-batch-cli-")));
  const repo = path.join(dir, "repo");
  const stateFile = path.join(dir, "batch-state.json");
  const git = (args: string[]) => { const r = spawnSync("git", args, { cwd: repo, encoding: "utf8" }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  try {
    fs.mkdirSync(path.join(repo, "scripts"), { recursive: true });
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts"]) {
      fs.copyFileSync(fileURLToPath(new URL(name, import.meta.url)), path.join(repo, "scripts", name));
    }
    fs.writeFileSync(path.join(repo, ".gitignore"), "generated/\n");
    fs.mkdirSync(path.join(repo, "packages/game-engine/tests/fixtures"), { recursive: true });
    fs.writeFileSync(path.join(repo, "packages/game-engine/tests/fixtures/accepted-archives.json"), "[]\n");
    fs.writeFileSync(path.join(repo, "rust-toolchain.toml"), 'channel = "1.99.0"\n');
    git(["init", "--quiet", "-b", "main"]);
    git(["add", "."]);
    git([...commitArgs]);
    const baseSha = git(["rev-parse", "HEAD"]);
    writeBatchState({ MTG_ENGINE_BATCH_STATE: stateFile }, {
      last_good_commit: baseSha,
      last_good_at: "2026-12-26T00:00:00Z",
      speed_decisions_per_sec: 500,
      card_count: 27000,
      archive_sha256: null,
      pod_proofs: [],
    });
    fs.mkdirSync(path.join(repo, "packages/oracle-parser/src"), { recursive: true });
    fs.writeFileSync(path.join(repo, "packages/oracle-parser/src/a.ts"), "export const x = 1;\n");
    git(["add", "."]);
    git(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "--quiet", "-m", "merged parser task"]);
    const headSha = git(["rev-parse", "HEAD"]);

    const planRes = spawnSync(process.execPath, [path.join(repo, "scripts/check-engine.ts"), "--batch", "--plan"], {
      cwd: repo, encoding: "utf8",
      env: { ...process.env, MTG_ENGINE_BATCH_STATE: stateFile },
    });
    assert.equal(planRes.status, 0, planRes.stderr);
    const plan = JSON.parse(planRes.stdout);
    assert.equal(plan.last_good_commit, baseSha);
    assert.equal(plan.compare_base, baseSha);
    assert.equal(plan.head, headSha);
    assert.equal(plan.parser_changed_since_cut, true);
    assert.equal(plan.commits_since_base.length, 1);
    assert.match(plan.commits_since_base[0], /merged parser task/);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("finish mode selects area checks, protects main and unnamed files, logs failures, and retries idempotently", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-finish-test-"));
  const root = path.join(dir, "repo"), remote = path.join(dir, "origin.git"), bin = path.join(dir, "bin");
  const prState = path.join(dir, "pr.json"), ghLog = path.join(dir, "gh.jsonl"), body = path.join(dir, "body.md");
  const git = (args: string[], cwd = root) => { const r = spawnSync("git", args, { cwd, encoding: "utf8" }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  try {
    fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
    fs.mkdirSync(bin);
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts"]) {
      fs.copyFileSync(fileURLToPath(new URL(name, import.meta.url)), path.join(root, "scripts", name));
    }
    git(["init", "--bare", "--quiet", remote], dir);
    git(["init", "--quiet", "-b", "main"]);
    git(["add", "."]);
    git([...commitArgs]);
    git(["remote", "add", "origin", remote]);
    git(["push", "--quiet", "-u", "origin", "main"]);
    fs.writeFileSync(body, "PR body\n");
    const stub = `#!${process.execPath}\n` + String.raw`
const fs = require("node:fs"), path = require("node:path");
const cmd = path.basename(process.argv[1]), args = process.argv.slice(2);
if (cmd === "gh") {
  fs.appendFileSync(process.env.GH_LOG, JSON.stringify(args) + "\n");
  console.error("hint: gh notes go to stderr");
  if (args[1] === "view") { if (!fs.existsSync(process.env.PR_STATE)) process.exit(1); console.log(fs.readFileSync(process.env.PR_STATE, "utf8")); process.exit(0); }
  if (args[1] === "create") {
    if (process.env.FAIL_GH === "create") { console.error("error: transient gh failure"); process.exit(1); }
    fs.writeFileSync(process.env.PR_STATE, JSON.stringify({ number: 42, url: "https://example.invalid/pr/42", state: "OPEN" }));
    console.log("https://example.invalid/pr/42"); process.exit(0);
  }
  if (args[1] === "edit") { console.log("https://example.invalid/pr/42"); process.exit(0); }
  process.exit(9);
}
if (process.env.FAIL_ARG && args.some(a => a.includes(process.env.FAIL_ARG))) { console.log("noise\n".repeat(30) + "error: check broke here\n  --> detail"); process.exit(3); }
console.log("ok " + cmd);
`;
    for (const name of ["python3", "gh", "rustfmt"]) fs.writeFileSync(path.join(bin, name), stub, { mode: 0o755 });
    const run = (args: string[], extra: NodeJS.ProcessEnv = {}) => spawnSync(process.execPath, [path.join(root, "scripts/check-engine.ts"), "--finish", ...args], {
      cwd: root, encoding: "utf8", env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, PR_STATE: prState, GH_LOG: ghLog, ...extra },
    });

    // 1. Refuses main.
    const onMain = run(["--plan"]);
    assert.notEqual(onMain.status, 0);
    assert.match(onMain.stderr, /protected or detached branch: main/);

    // 2. Plan picks checks from changed files (docs-only vs Rust vs --gate).
    git(["checkout", "--quiet", "-b", "feat/sample"]);
    fs.mkdirSync(path.join(root, "docs"), { recursive: true });
    fs.writeFileSync(path.join(root, "docs/note.md"), "hello\n");
    fs.writeFileSync(path.join(root, "unnamed.txt"), "do not stage\n");
    const docsPlan = JSON.parse(run(["--plan", "-m", "Add note", "--", "docs/note.md"]).stdout);
    assert.deepEqual(docsPlan.checks, ["diff-check", "docs", "test-budget", "format"]);
    fs.mkdirSync(path.join(root, "packages/game-engine/crates/core/src"), { recursive: true });
    fs.writeFileSync(path.join(root, "packages/game-engine/crates/core/src/lib.rs"), "fn main() {}\n");
    const rustPlan = JSON.parse(run(["--plan", "-m", "Edit rust", "--", "packages/game-engine/crates/core/src/lib.rs"]).stdout);
    assert.deepEqual(rustPlan.checks, ["diff-check", "engine-check"]);
    const gatePlan = JSON.parse(run(["--plan", "--gate", "-m", "Edit rust", "--", "packages/game-engine/crates/core/src/lib.rs"]).stdout);
    assert.deepEqual(gatePlan.checks, ["diff-check", "engine-gate"]);
    assert.match(run(["--plan", "--gate", "-m", "Note", "--", "docs/note.md"]).stderr, /outside the commit.*lib\.rs/);
    fs.rmSync(path.join(root, "packages"), { recursive: true, force: true });

    // 3. Failed check stops before commit/push/PR, prints only first error, saves full log.
    const log1 = path.join(dir, "run1.log");
    const failRun = run(["-m", "Add note", "-b", body, "--log", log1, "--", "docs/note.md"], { FAIL_ARG: "check-docs.py" });
    assert.notEqual(failRun.status, 0);
    assert.match(failRun.stderr, /FAIL docs[\s\S]*error: check broke here/);
    assert.ok(!failRun.stderr.includes("noise\nnoise\nnoise"), "failure output must omit noise");
    assert.match(fs.readFileSync(log1, "utf8"), /noise/);
    assert.equal(git(["rev-list", "--count", "origin/main..HEAD"]), "0");

    // 4. Commit only named file, push without force, fail on gh create, then retry idempotently + update PR.
    const args = ["-m", "Add note", "-b", body, "--log", path.join(dir, "run2.log"), "--", "docs/note.md"];
    assert.notEqual(run(args, { FAIL_GH: "create" }).status, 0);
    assert.deepEqual(git(["show", "--name-only", "--pretty=", "HEAD"]).split("\n").filter(Boolean), ["docs/note.md"]);
    assert.match(git(["status", "--porcelain"]), /\?\? unnamed\.txt/);
    const retry = run(args);
    assert.equal(retry.status, 0, retry.stderr);
    assert.match(retry.stdout, /ok\s+commit \([^)]+\) .*already committed/);
    assert.match(retry.stdout, /ok\s+pr \([^)]+\) https:\/\/example\.invalid\/pr\/42 \(created draft\)/);
    const update = run(["-b", body, "--log", path.join(dir, "run3.log")]);
    assert.equal(update.status, 0, update.stderr);
    assert.match(update.stdout, /ok\s+pr \([^)]+\) #42 https:\/\/example\.invalid\/pr\/42 \(updated\)/);
    const ghCalls = fs.readFileSync(ghLog, "utf8").trim().split("\n").map(l => JSON.parse(l) as string[]);
    assert.ok(ghCalls.some(c => c[0] === "pr" && c[1] === "create" && c.includes("--draft")));
    assert.ok(ghCalls.some(c => c[0] === "pr" && c[1] === "edit" && c[2] === "42"));
    assert.ok(!ghCalls.some(c => c[1] === "merge" || c[1] === "ready"));
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
