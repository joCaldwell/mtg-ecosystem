import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { testThreads, engineCheckPlans, expectedTestTargets, parseCheckArguments, runCheckPhases, measuredCommand, nativeEnvironment, nativeLock, sourceIdentity, withAdvisoryLock } from "./check-engine-driver.ts";
import { cargoRuntimeEnv, changedPaths, clippyExclusions, CRATE_DEPS, gateSelection, parsePackageId, runFastGate, rustGateCacheKey, testExclusions } from "./check-engine-fast-gate.ts";

const commitArgs = ["-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture"];

test("plans: one feature shape, cache admission under the lock, harness suites in gate, slow and tooling", () => {
  assert.equal(parseCheckArguments([]).mode, "check");
  assert.deepEqual(parseCheckArguments(["--gate", "--plan"]), { mode: "gate", planOnly: true, help: false, verbose: false });
  assert.throws(() => parseCheckArguments(["--gat"]), /Unknown/);
  assert.throws(() => parseCheckArguments(["--gate", "--check"]), /exactly one/);
  const shape = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
  const checkShape = ["--locked", "--workspace", "--features", "mtg-core/testkit,mtg-witness/scenario-capture"];
  const production = ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"];
  const cargo = (name: keyof typeof engineCheckPlans) => engineCheckPlans[name].phases.filter(phase => phase.command === "cargo").map(phase => phase.args);
  assert.deepEqual(cargo("check"), [["check", ...checkShape, "--lib", "--bins", "--tests", "--examples"], production]);
  assert.deepEqual(cargo("gate"), [
    ["clippy", ...checkShape, "--lib", "--bins", "--tests", "--examples", "--", "-D", "warnings"],
    ["test", ...shape, "--tests", "--", testThreads],
    ["test", "--locked", "-p", "mtg-core", "--features", "mtg-core/testkit", "--doc", "--", testThreads],
  ]);
  assert.deepEqual(cargo("slow"), [
    production,
    ["test", "--locked", "-p", "mtg-sim", "--features", "testkit,mtg-core/testkit", "--lib", "--bins", "--", "--ignored", testThreads],
    ["test", ...shape, "--tests", "--", testThreads],
  ]);
  const labels = (mode: keyof typeof engineCheckPlans) => engineCheckPlans[mode].phases.map(phase => phase.label);
  const guards = ["structure-guard", "documentation-guard", "test-budget-guard", "generated-ast-guard",
    "generated-step-visitor-guard", "generated-field-inventory-guard", "sdk-qualification-guard"];
  const suites = ["gate-typecheck", "tooling-tests", "storage-safety", "frozen-input-store", "structure-tests", "cache-tests",
    "check-cached-tests", "deck-harness-tests", "review-diff-tests", "archive-cut-tests", "stage-deck-tests",
    "blocker-probe-tests", "documentation-tests"];
  assert.deepEqual(labels("check"), ["cache-preflight", ...guards, "format", "rust-check", "production-check"]);
  assert.deepEqual(labels("gate"), ["cache-preflight", ...guards, "parser-typecheck", "archive-parser", "client-typecheck", "format", "clippy", "workspace-tests", "review-diff", "doc-tests", ...suites]);
  assert.deepEqual(labels("slow"), ["cache-preflight", ...guards, "production-check", ...suites, "slow-sim-tests", "full-recovery-tests"]);
  assert.deepEqual(labels("tooling"), [...suites, ...guards]);
  for (const [mode, plan] of Object.entries(engineCheckPlans)) {
    assert.equal(plan.needsCargo, mode !== "tooling");
    // Only cache admission receives the held lock; only the slow tier selects full recovery.
    assert.deepEqual(plan.phases.filter(phase => phase.lock).map(phase => phase.label), mode !== "tooling" ? ["cache-preflight"] : []);
    assert.deepEqual(plan.phases.filter(phase => (phase as { env?: Record<string, string> }).env?.MTG_RECOVERY).map(phase => phase.label), mode === "slow" ? ["full-recovery-tests"] : []);
    assert.ok(!plan.phases.some(phase => phase.args.includes("--release") || phase.args.includes("--profile")));
  }
  for (const phase of engineCheckPlans.tooling.phases) {
    const script = phase.args.find(arg => arg.startsWith("scripts/") || arg.startsWith("packages/"))!;
    assert.ok(fs.existsSync(fileURLToPath(new URL(`../${script}`, import.meta.url))), script);
  }
  const scripts = JSON.parse(fs.readFileSync(new URL("../package.json", import.meta.url), "utf8")).scripts;
  for (const mode of ["gate", "slow", "tooling"]) assert.equal(scripts[`check:engine:${mode}`], `sh scripts/engine-env.sh node scripts/check-engine.ts --${mode}`);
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
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-command.py"]) {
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
  const passed = await runCheckPhases(engineCheckPlans.slow.phases, { cwd: process.cwd(), record: () => {}, env: { CARGO_INCREMENTAL: "0" }, lockFd: 99 }, async (label, command, args, options) => {
    seen.push([label, options.env?.MTG_RECOVERY, options.env?.CARGO_INCREMENTAL, options.lockFd, options.env?.MTG_ENGINE_LOCK_FD]);
    return { code: 0, signal: null };
  });
  assert.equal(passed.code, 0);
  assert.ok(seen.every(([, , incremental]) => incremental === "0"));
  assert.deepEqual(seen.filter(([, recovery]) => recovery).map(([label]) => label), ["full-recovery-tests"]);
  assert.deepEqual(seen.filter(([, , , fd]) => fd !== undefined).map(([label, , , fd, env]) => [label, fd, env]), [["cache-preflight", 99, "3"]]);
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


test("gate selection: guards always run; Rust and other phases run only when their area changed", () => {
  const all = engineCheckPlans.gate.phases.map(phase => phase.label);
  assert.deepEqual([...gateSelection(null).run], all);
  const guards = ["cache-preflight", "structure-guard", "documentation-guard", "test-budget-guard", "generated-ast-guard",
    "generated-step-visitor-guard", "generated-field-inventory-guard", "format"];
  for (const files of [[], ["docs/play-table.md"]]) {
    assert.deepEqual(gateSelection(files), { rust: false, run: new Set(guards) });
  }
  const engine = gateSelection(["packages/game-engine/crates/core/src/lib.rs"]);
  assert.equal(engine.rust, true);
  assert.deepEqual([...engine.run], [...guards, "clippy", "workspace-tests", "review-diff", "doc-tests"]);
  assert.equal(engine.run.has("sdk-qualification-guard"), false);
  for (const sdkPath of [
    "packages/game/web/src/app.ts",
    "packages/multiverse/web/src/app/routes.ts",
    "packages/game-server/sdk/schema/protocol.schema.json",
    "packages/game-server/src/protocol.rs",
    "packages/game-engine/crates/view/src/model.rs",
  ]) {
    assert.ok(gateSelection([sdkPath]).run.has("sdk-qualification-guard"), sdkPath);
  }
  assert.ok(gateSelection(["packages/oracle-parser/src/a.ts"]).run.has("archive-parser"));
  assert.ok(gateSelection(["scripts/test-inputs.py"]).run.has("frozen-input-store"));
  assert.ok(gateSelection(["packages/game-server/sdk/schema/protocol.schema.json"]).run.has("client-typecheck"));
  assert.equal(gateSelection(["packages/game-server/sdk/schema/protocol.schema.json"]).rust, true);
  assert.equal(gateSelection(["packages/game-server/sdk/src/index.ts"]).rust, false);
  assert.ok(gateSelection(["packages/game-server/sdk/src/index.ts"]).run.has("client-typecheck"));
  assert.deepEqual(clippyExclusions(null), []);
  assert.deepEqual(clippyExclusions(["Cargo.toml"]), []);
  assert.ok(clippyExclusions(["packages/game-engine/crates/core/src/lib.rs"]).includes("mtg-oracle-ast"));
  assert.ok(!clippyExclusions(["packages/game-engine/crates/core/src/lib.rs"]).includes("mtg-core"));
  assert.ok(!clippyExclusions(["packages/game-engine/crates/core/src/lib.rs"]).includes("mtg-server"));
  // Inert scripts keep Clippy exclusions intact; lint config and build/gate/unknown scripts invalidate all crates.
  assert.deepEqual(
    clippyExclusions(["packages/game-engine/crates/core/src/lib.rs", "scripts/sym.py", "scripts/test-sym.py"]),
    clippyExclusions(["packages/game-engine/crates/core/src/lib.rs"]),
  );
  assert.deepEqual(clippyExclusions(["scripts/sym.py"]), Object.keys(CRATE_DEPS).sort());
  for (const cfg of ["clippy.toml", ".clippy.toml"]) {
    assert.equal(gateSelection([cfg]).rust, true, cfg);
    assert.deepEqual(clippyExclusions([cfg, "scripts/sym.py"]), [], cfg);
  }
  for (const buildScript of ["scripts/engine-cargo.py", "scripts/engine-env.sh", "scripts/engine-dev.sh", "scripts/check-engine-fast-gate.ts", "scripts/generate-rust-ast.ts", "scripts/unknown-new.py"]) {
    assert.deepEqual(clippyExclusions(["packages/game-engine/crates/core/src/lib.rs", buildScript]), [], buildScript);
  }
  // A forced uncached gate stores its pass under the same key a later cached rerun looks up.
  assert.equal(rustGateCacheKey(process.cwd(), { ...process.env, MTG_ENGINE_GATE_NO_CACHE: "1" }), rustGateCacheKey(process.cwd(), process.env));
  // Client fixture embedded by mtg-server triggers host tests; any member Cargo.toml forces unscoped tests & Clippy;
  // cache keys distinguish exclusion scopes.
  const openingFixture = "packages/game/fixtures/foundations-opening/opening-seat0.json";
  assert.equal(gateSelection([openingFixture]).rust, true);
  assert.equal(testExclusions([openingFixture, "packages/game-engine/crates/witness/tests/cards.rs"]).includes("mtg-server"), false);
  assert.deepEqual(testExclusions(["packages/game-engine/crates/witness/Cargo.toml"]), []);
  assert.deepEqual(clippyExclusions(["packages/game-engine/crates/witness/Cargo.toml"]), []);
  assert.notEqual(
    rustGateCacheKey(process.cwd(), process.env, { excludedTests: ["mtg-server"] }),
    rustGateCacheKey(process.cwd(), process.env, { excludedTests: [] }),
  );
  assert.notEqual(
    rustGateCacheKey(process.cwd(), process.env, { excludedClippy: ["mtg-server"] }),
    rustGateCacheKey(process.cwd(), process.env, { excludedClippy: [] }),
  );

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
  assert.deepEqual(parsePackageId("mtg-core 0.1.0 (path+file:///w/core)"), { name: "mtg-core", version: "0.1.0" });
  assert.equal(parsePackageId("not a package id"), null);
  const bin = { name: "recovery", kind: ["test"], pkgName: "mtg-core", pkgVersion: "1.2.3-beta.1", executable: "/t/debug/deps/recovery-abc", manifestPath: "/w/core/Cargo.toml" };
  // Matches what cargo test 1.99 exports to a test process (checked with a probe crate).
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

test("fast gate overlaps stages, enforces the test inventory, and skips Cargo for an unselected diff", async () => {
  const directory = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-fast-gate-")));
  const root = path.join(directory, "repo");
  const binDir = path.join(directory, "bin");
  const testBinDir = path.join(directory, "test-bins");
  const trace = path.join(directory, "trace.jsonl");
  const python = spawnSync("python3", ["-c", "import sys; print(sys.executable)"], { encoding: "utf8" }).stdout.trim();
  try {
    for (const dir of [root, binDir, testBinDir]) fs.mkdirSync(dir, { recursive: true });
    // Real package ids name the directory, and the package after `#` unless they match.
    const targets = expectedTestTargets.map(([pkg, name]) => {
      const crate = path.join(root, "crates", pkg === "mtg-server" ? pkg : pkg.replace(/^mtg-/, ""));
      fs.mkdirSync(crate, { recursive: true });
      const id = path.basename(crate) === pkg ? `path+file://${crate}#0.1.0` : `path+file://${crate}#${pkg}@0.1.0`;
      return { pkg, name, id, manifest: path.join(crate, "Cargo.toml") };
    });
    // Each fake test binary requires libtest's default stack and cargo test's runtime variables.
    for (const { pkg, name } of targets) {
      fs.writeFileSync(path.join(testBinDir, name), `#!${process.execPath}\n` + String.raw`
const fs = require("node:fs");
if ("RUST_MIN_STACK" in process.env) process.exit(88);
if (process.env.CARGO_PKG_NAME !== ${JSON.stringify(pkg)} || process.env.CARGO_PKG_VERSION !== "0.1.0" || process.cwd() !== process.env.CARGO_MANIFEST_DIR) process.exit(89);
fs.appendFileSync(${JSON.stringify(trace)}, JSON.stringify({ kind: "test", name: ${JSON.stringify(name)} }) + "\n");
if (process.env.TEST_CRASH_BIN === ${JSON.stringify(name)}) { console.log("fatal runtime error: stack overflow"); process.kill(process.pid, "SIGTERM"); setInterval(() => {}, 1000); }
else console.log("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out");
`, { mode: 0o755 });
    }

    const fakeBinScript = `#!${process.execPath}\n` + String.raw`
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const cmd = path.basename(process.argv[1]);
const args = process.argv.slice(2);
if (cmd === "python3" && args[0] && (args[0] === "-c" || args[0].endsWith("check-engine-command.py"))) {
  const r = spawnSync(process.env.TEST_REAL_PYTHON, args, { stdio: "inherit" });
  process.exit(r.status ?? 99);
}
if (cmd === "rustc") process.exit(1);
fs.appendFileSync(process.env.TEST_TRACE, JSON.stringify({ cmd, args }) + "\n");
if (cmd === "cargo" && args[0] === "test" && args.includes("--no-run")) {
  for (const { pkg, name, id, manifest } of JSON.parse(process.env.TEST_TARGETS)) {
    if (name === process.env.TEST_OMIT_BIN) continue;
    const packageId = name === process.env.TEST_MOVE_BIN ? id.replace(pkg, "mtg-sim") : id;
    console.log(JSON.stringify({ reason: "compiler-artifact", package_id: packageId, target: { name, kind: [name.startsWith("mtg_") ? "lib" : "test"] }, profile: { test: true }, executable: path.join(process.env.TEST_BIN_DIR, name), manifest_path: manifest }));
  }
  process.exit(0);
}
if (cmd === "cargo" && args[0] === "test" && args.includes("--doc")) {
  fs.writeSync(2, "Doc-tests mtg_core\n");
  fs.writeSync(1, "test src/engine/api/decision/model.rs - engine::api::decision::model::Rules (line 4) - compile fail ... ok\n");
  fs.writeSync(1, "test src/engine/player_session.rs - engine::player_session::PlayerSession (line 15) - compile fail ... ok\n");
  fs.writeSync(1, "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n");
  process.exit(0);
}
if (process.env.TEST_FAIL_ARG && args.includes(process.env.TEST_FAIL_ARG)) process.exit(9);
process.exit(0);
`;
    for (const name of ["node", "python3", "cargo", "rustc"]) fs.writeFileSync(path.join(binDir, name), fakeBinScript, { mode: 0o755 });

    const baseEnv: NodeJS.ProcessEnv = {
      ...process.env,
      PATH: `${binDir}${path.delimiter}${process.env.PATH}`,
      TEST_TRACE: trace,
      TEST_REAL_PYTHON: python,
      TEST_BIN_DIR: testBinDir,
      TEST_TARGETS: JSON.stringify(targets),
    };
    delete baseEnv.RUST_MIN_STACK;
    const runOnce = async (extraEnv: NodeJS.ProcessEnv = {}, changed: string[] | null = null) => {
      fs.writeFileSync(trace, "");
      const records: any[] = [];
      const res = await runFastGate({ cwd: root, env: { ...baseEnv, ...extraEnv }, record: r => records.push(r) }, changed);
      const calls = fs.readFileSync(trace, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l));
      return { res, records, calls };
    };

    // 1. No merge base: every phase runs, overlapped in two stages.
    const full = await runOnce();
    assert.equal(full.res.code, 0, JSON.stringify(full.res));
    assert.equal(full.calls.filter(c => c.kind === "test").length, expectedTestTargets.length);
    assert.equal(full.calls.filter(c => c.cmd === "cargo" && c.args.includes("--doc")).length, 1);
    assert.equal(full.records.find(r => r.label === "storage-safety").driver_command_concurrency, "overlapped:stage0");
    assert.equal(full.records.find(r => r.label === "review-diff").driver_command_concurrency, "overlapped:stage1");

    // 2. A TS-only diff runs the guards and no Cargo at all.
    const tsOnly = await runOnce({}, ["packages/game/web/src/app.ts"]);
    assert.equal(tsOnly.res.code, 0, JSON.stringify(tsOnly.res));
    assert.equal(tsOnly.calls.some(c => c.cmd === "cargo" || c.kind === "test"), false);
    assert.ok(tsOnly.calls.some(c => c.cmd === "python3" && c.args.includes("scripts/check-docs.py")));
    assert.deepEqual(tsOnly.records.find(r => r.kind === "selection").rust, false);

    // 2b. An inert-script-only diff keeps tests/doctests but skips redundant workspace Clippy.
    const inertOnly = await runOnce({}, ["scripts/sym.py"]);
    assert.equal(inertOnly.res.code, 0, JSON.stringify(inertOnly.res));
    assert.equal(inertOnly.calls.some(c => c.cmd === "cargo" && c.args[0] === "clippy"), false);
    assert.equal(inertOnly.calls.filter(c => c.cmd === "cargo" && c.args.includes("--doc")).length, 1);
    assert.ok(inertOnly.res.completed.includes("clippy"));

    // 3. A failing phase fails the gate.
    const diffFail = await runOnce({ TEST_FAIL_ARG: "scripts/review_diff.py" });
    assert.equal(diffFail.res.code, 9);
    assert.equal(diffFail.res.failed, "review-diff");

    // 4. The inventory is keyed by package: a missing or relocated target fails before tests run.
    for (const [extra, failed] of [[{ TEST_OMIT_BIN: "recovery" }, "missing:mtg-core-tests/recovery"], [{ TEST_MOVE_BIN: "rules" }, "missing:mtg-core-tests/rules"]] as const) {
      const run = await runOnce(extra);
      assert.equal(run.res.code, 1);
      assert.equal(run.res.failed, failed);
      assert.equal(run.calls.filter(c => c.kind === "test").length, 0);
    }

    // 5. A binary killed by a signal fails the gate and its output is shown.
    const shown: string[] = [];
    const write = process.stderr.write;
    process.stderr.write = ((chunk: string | Uint8Array) => { shown.push(String(chunk)); return true; }) as typeof process.stderr.write;
    let crash;
    try { crash = await runOnce({ TEST_CRASH_BIN: "recovery" }); } finally { process.stderr.write = write; }
    assert.equal(crash.res.code, 143);
    assert.equal(crash.res.failed, "test:recovery");
    assert.match(shown.join(""), /FAILED harness mtg-core-tests\/recovery \(SIGTERM\)[\s\S]*stack overflow/);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("finish mode selects area checks, protects main and unnamed files, logs failures, and retries idempotently", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-finish-test-"));
  const root = path.join(dir, "repo"), remote = path.join(dir, "origin.git"), bin = path.join(dir, "bin");
  const prState = path.join(dir, "pr.json"), ghLog = path.join(dir, "gh.jsonl"), body = path.join(dir, "body.md");
  const git = (args: string[], cwd = root) => { const r = spawnSync("git", args, { cwd, encoding: "utf8" }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  try {
    fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
    fs.mkdirSync(bin);
    for (const name of ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts"]) {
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
