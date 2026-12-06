import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { type CheckPhase, testThreads, engineCheckPlans, expectedTestTargets, parseCheckArguments, runCheckPhases, measuredCommand, nativeEnvironment, nativeLock, sourceIdentity, withAdvisoryLock } from "./check-engine-driver.ts";
import {
  CLOSED_INPUTS,
  cargoRuntimeEnv,
  commitGateStamps,
  computePhaseStamp,
  missingExpectedTargets,
  parsePackageId,
  parsePassedCount,
  probeStampContext,
  runFastGate,
  validateHarnessResults,
} from "./check-engine-fast-gate.ts";

test("one feature shape, a production-only dead-code check and no release build in any plan", () => {
  const { mode } = parseCheckArguments([]);
  assert.equal(mode, "check");
  const shape = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
  const cargo = (name: keyof typeof engineCheckPlans) => engineCheckPlans[name].phases.filter(phase => phase.command === "cargo").map(phase => phase.args);
  assert.deepEqual(cargo("check"), [
    ["check", ...shape, "--all-targets"],
    ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"],
  ]);
  assert.deepEqual(cargo("gate"), [
    ["clippy", ...shape, "--all-targets", "--", "-D", "warnings"],
    ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"],
    ["test", ...shape, "--tests", "--", testThreads],
    ["test", ...shape, "--doc", "--", testThreads],
  ]);
  assert.deepEqual(cargo("slow"), [
    ["test", "--locked", "-p", "mtg-sim", "--features", "testkit,mtg-core/testkit", "--lib", "--bins", "--", "--ignored", testThreads],
    ["test", ...shape, "--tests", "--", testThreads],
  ]);
  // Only the slow tier's full-recovery run selects the full matrix, and no
  // phase raises the 2 MiB test-thread stack production threads also get.
  for (const [mode, plan] of Object.entries(engineCheckPlans)) {
    const recovery = plan.phases
      .filter((phase: { env?: Record<string, string> }) => phase.env?.MTG_RECOVERY)
      .map(phase => [phase.label, (phase as { env?: Record<string, string> }).env?.MTG_RECOVERY]);
    assert.deepEqual(recovery, mode === "slow" ? [["full-recovery-tests", "full"]] : []);
    assert.ok(!plan.phases.some((phase: { env?: Record<string, string> }) => phase.env && "RUST_MIN_STACK" in phase.env));
  }
  const gate = engineCheckPlans.gate.phases;
  assert.deepEqual(gate.find(phase => phase.label === "archive-parser")?.args, ["--test", "packages/oracle-parser/test/engine-archive-agreement.test.ts"]);
  assert.deepEqual(gate.find(phase => phase.label === "parser-typecheck")?.args, ["-B", "scripts/check-cached.py", "parser-typecheck"]);
  for (const plan of Object.values(engineCheckPlans)) {
    assert.ok(!plan.phases.some(phase => phase.args.includes("--release") || phase.args.includes("run")));
    assert.ok(!plan.phases.some(phase => phase.args.includes("--profile")));
  }
  assert.equal(engineCheckPlans.tooling.phases.some(phase => phase.command === "cargo"), false);
});

test("native plans admit the cache under their lock; gate and tooling retain every harness suite", () => {
  const suites = [
    ["tooling-tests", "node", ["--test", "scripts/check-engine-driver.test.ts", "scripts/engine-environment.test.ts"]],
    ["storage-safety", "python3", ["-B", "scripts/test-engine-storage.py"]],
    ["frozen-input-store", "python3", ["-B", "scripts/test-inputs.py"]],
    ["worktree-safety", "python3", ["-B", "scripts/test-engine-worktrees.py"]],
    ["structure-tests", "python3", ["-B", "scripts/test-engine-structure.py"]],
    ["cache-tests", "python3", ["-B", "scripts/test-engine-cache.py"]],
    ["check-cached-tests", "python3", ["-B", "scripts/test-check-cached.py"]],
    ["deck-harness-tests", "python3", ["-B", "scripts/test-engine-decks.py"]],
    ["rework-sweep-tests", "python3", ["-B", "scripts/test-rework-sweep.py"]],
    ["review-diff-tests", "python3", ["-B", "scripts/test-review-diff.py"]],
    ["archive-cut-tests", "python3", ["-B", "scripts/test-archive-cut.py"]],
    ["stage-deck-tests", "python3", ["-B", "scripts/test-stage-deck.py"]],
    ["blocker-probe-tests", "python3", ["-B", "scripts/test-blocker-probe.py"]],
    ["documentation-tests", "python3", ["-B", "scripts/test-check-docs.py"]],
  ];
  for (const [mode, plan] of Object.entries(engineCheckPlans)) {
    const native = mode !== "tooling";
    const selfTests = mode === "gate" || mode === "tooling";
    assert.equal(plan.needsCargo, native);
    assert.equal(plan.phases.filter(phase => phase.label === "cache-preflight").length, native ? 1 : 0);
    if (native) assert.deepEqual(plan.phases[0], { label: "cache-preflight", command: "python3", args: ["-B", "scripts/engine-cache.py", "check"], lock: true });
    // Only cache admission may receive the held lock descriptor.
    assert.deepEqual(plan.phases.filter(phase => phase.lock).map(phase => phase.label), native ? ["cache-preflight"] : []);
    assert.equal(plan.phases.filter(phase => phase.args.includes("scripts/engine-structure-check.py")).length, 1);
    assert.equal(plan.phases.filter(phase => phase.args.includes("scripts/check-docs.py")).length, 1);
    assert.deepEqual(plan.phases.filter(phase => suites.some(([label]) => label === phase.label)).map(phase => [phase.label, phase.command, phase.args]), selfTests ? suites : []);
  }
  for (const [, , args] of suites) {
    const script = (args as string[]).find(arg => arg.startsWith("scripts/"))!;
    assert.ok(fs.existsSync(fileURLToPath(new URL(`../${script}`, import.meta.url))), script);
  }
  const labels = (mode: keyof typeof engineCheckPlans) => engineCheckPlans[mode].phases.map(phase => phase.label);
  const guards = ["structure-guard", "documentation-guard", "generated-ast-guard",
    "generated-step-visitor-guard", "generated-field-inventory-guard", "sdk-qualification-guard"];
  assert.deepEqual(labels("check"), ["cache-preflight", ...guards, "format", "rust-check", "production-check"]);
  assert.deepEqual(labels("gate"), ["cache-preflight", ...guards, "parser-typecheck", "archive-parser", "format", "clippy", "production-check", "workspace-tests", "review-diff", "doc-tests", ...suites.map(([label]) => label)]);
  assert.deepEqual(labels("slow"), ["cache-preflight", ...guards, "slow-sim-tests", "full-recovery-tests"]);
  assert.deepEqual(labels("tooling"), [...suites.map(([label]) => label), ...guards]);
  const scripts = JSON.parse(fs.readFileSync(new URL("../package.json", import.meta.url), "utf8")).scripts;
  assert.equal(scripts["check:engine"], "sh scripts/engine-env.sh node scripts/check-engine.ts");
  assert.equal(scripts["check:engine:gate"], "sh scripts/engine-env.sh node scripts/check-engine.ts --gate");
  assert.equal(scripts["check:engine:slow"], "sh scripts/engine-env.sh node scripts/check-engine.ts --slow");
  assert.equal(scripts["check:engine:tooling"], "sh scripts/engine-env.sh node scripts/check-engine.ts --tooling");
  assert.equal(scripts["check:engine:review-diff"], "sh scripts/engine-env.sh python3 -B scripts/review_diff.py --build");
  assert.deepEqual(Object.keys(scripts).filter(name => name.startsWith("check:engine")).sort(), ["check:engine", "check:engine:gate", "check:engine:review-diff", "check:engine:slow", "check:engine:tooling"]);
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
sys.exit(7 if os.environ.get("TEST_FAIL_PHASE") in args else 0)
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

test("tooling CLI dispatches complete self-tests and guards without native setup or lock", () => {
  withCheckCli(({ home, run }) => {
    const result = run(["--tooling"]);
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(result.calls, engineCheckPlans.tooling.phases.map(({ command, args }) => ({ command, args })));
    assert.deepEqual(result.records.filter(record => record.kind === "command").map(record => record.label), engineCheckPlans.tooling.phases.map(phase => phase.label));
    assert.equal(result.records.some(record => record.kind === "lock"), false);
    assert.equal(fs.existsSync(home), false, "no native lock directory should be created");
    assert.equal(result.records[0].rust, null);
    assert.equal(result.records.at(-1).unchanged, true);
    assert.match(result.stderr, /Omitted: Rust formatting, compilation, Clippy and tests/);
  });
});

test("CLI plan/help execute no commands or native setup for any mode", () => {
  withCheckCli(({ home, run }) => {
    for (const [mode, plan] of Object.entries(engineCheckPlans)) {
      const result = run([`--${mode}`, "--plan"]);
      assert.equal(result.status, 0, result.stderr);
      assert.deepEqual(JSON.parse(result.stdout), { mode, ...plan });
      assert.deepEqual(result.calls, []);
      assert.deepEqual(result.records, []);
    }
    const implicit = run(["--plan"]);
    assert.equal(implicit.status, 0, implicit.stderr);
    assert.deepEqual(JSON.parse(implicit.stdout), { mode: "check", ...engineCheckPlans.check });
    assert.deepEqual(implicit.calls, []);
    assert.deepEqual(implicit.records, []);
    const help = run(["--tooling", "--help"]);
    assert.equal(help.status, 0, help.stderr);
    assert.match(help.stdout, /Default: --check/);
    assert.match(help.stdout, /--tooling/);
    assert.deepEqual(help.calls, []);
    assert.deepEqual(help.records, []);
    assert.equal(fs.existsSync(home), false);
  });
});

test("tooling CLI propagates suite/guard failures and rejects changed source", () => {
  withCheckCli(({ run }) => {
    // Every phase goes through one runCheckPhases loop, whose stop-on-failure
    // is unit-tested for each exit kind below; one CLI failure proves the exit
    // code and failed label reach the caller.
    for (const name of ["scripts/test-engine-cache.py"]) {
      const result = run(["--tooling"], { TEST_FAIL_PHASE: name });
      const failedIndex = engineCheckPlans.tooling.phases.findIndex(phase => phase.args.includes(name));
      assert.equal(result.status, 7, result.stderr);
      assert.deepEqual(result.calls, engineCheckPlans.tooling.phases.slice(0, failedIndex + 1).map(({ command, args }) => ({ command, args })));
      assert.equal(result.records.find(record => record.kind === "phases-complete").failed, engineCheckPlans.tooling.phases[failedIndex].label);
      assert.equal(result.records.at(-1).unchanged, true);
    }
    const changed = run(["--tooling"], { TEST_MUTATE_PHASE: "scripts/check-docs.py" });
    assert.equal(changed.status, 1, changed.stderr);
    assert.equal(changed.records.at(-1).unchanged, false);
    assert.match(changed.stderr, /source changed during execution/);
  });
});

test("mode selection rejects typos and conflicting modes before launching commands", () => {
  assert.deepEqual(parseCheckArguments(["--gate", "--plan"]), { mode: "gate", planOnly: true, help: false });
  assert.deepEqual(parseCheckArguments(["--tooling"]), { mode: "tooling", planOnly: false, help: false });
  for (const retired of ["--quick", "--fast", "--core", "--source", "--contracts", "--full", "--gat"]) assert.throws(() => parseCheckArguments([retired]), /Unknown/);
  assert.throws(() => parseCheckArguments(["--gate", "--check"]), /exactly one/);
  assert.throws(() => parseCheckArguments(["--gate", "--gate"]), /exactly one/);
});

test("phase failure stops subsequent work and the caller environment passes through", async () => {
  for (const code of [7, 143, null]) {
    const calls: any[] = [];
    const result = await runCheckPhases(engineCheckPlans.gate.phases, {
      cwd: process.cwd(), record: () => {}, env: { CARGO_INCREMENTAL: "0" },
    }, async (label, command, args, options) => {
      calls.push({ label, env: options.env });
      return { code, signal: null };
    });
    assert.equal(calls.length, 1);
    assert.equal(calls[0].env.CARGO_INCREMENTAL, "0");
    assert.deepEqual(result, { code: code ?? 1, completed: [], failed: "cache-preflight" });
  }
  const result = await runCheckPhases(engineCheckPlans.check.phases, { cwd: process.cwd(), record: () => {} }, async () => ({ code: 0, signal: null }));
  assert.deepEqual(result, { code: 0, completed: engineCheckPlans.check.phases.map(phase => phase.label), failed: null });
});

test("a phase's own variables reach only that phase, over the caller environment", async () => {
  const seen: [string, string | undefined, string | undefined][] = [];
  await runCheckPhases(engineCheckPlans.slow.phases, { cwd: process.cwd(), record: () => {}, env: { CARGO_INCREMENTAL: "0" } }, async (label, command, args, options) => {
    seen.push([label, options.env?.MTG_RECOVERY, options.env?.CARGO_INCREMENTAL]);
    return { code: 0, signal: null };
  });
  assert.deepEqual(seen.filter(([, recovery]) => recovery !== undefined), [["full-recovery-tests", "full", "0"]]);
  assert.ok(seen.every(([, , incremental]) => incremental === "0"));
});

test("only lock phases inherit the held descriptor, as a verifiable fd 3", async () => {
  const seen: any[] = [];
  await runCheckPhases(engineCheckPlans.check.phases, { cwd: process.cwd(), record: () => {}, env: {}, lockFd: 99 }, async (label, command, args, options) => {
    seen.push([label, options.lockFd, options.env?.MTG_ENGINE_LOCK_FD]);
    return { code: 0, signal: null };
  });
  assert.deepEqual(seen.filter(([, fd]) => fd !== undefined), [["cache-preflight", 99, "3"]]);
  assert.ok(seen.filter(([label]) => label !== "cache-preflight").every(([, fd, env]) => fd === undefined && env === undefined));
  // End to end: the measured child (through the rusage wrapper) receives the
  // exact held description and can re-flock it without blocking.
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-lockfd-test-"));
  const filename = path.join(directory, "cargo.lock");
  const probe = `import fcntl,os,sys\na,b=os.fstat(3),os.stat(sys.argv[1])\nassert (a.st_dev,a.st_ino)==(b.st_dev,b.st_ino)\nfcntl.flock(3,fcntl.LOCK_EX|fcntl.LOCK_NB)`;
  try {
    await withAdvisoryLock(filename, { cwd: directory, record: () => {} }, async descriptor => {
      const held = await measuredCommand("held", "python3", ["-c", probe, filename], { cwd: directory, record: () => {}, lockFd: descriptor });
      assert.equal(held.code, 0);
      const missing = await measuredCommand("missing", "python3", ["-c", probe, filename], { cwd: directory, record: () => {} });
      assert.notEqual(missing.code, 0);
    });
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("command measurement retains nonzero exit, CPU, scoped RSS and exact identities", async () => {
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
});

test("measurement preserves a proxy's invoked name and uses the command environment PATH", async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-proxy-test-"));
  const proxy = path.join(directory, "cargo");
  const records: any[] = [];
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

test("advisory lock remains owned across commands and releases on failure", async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-lock-test-"));
  const filename = path.join(directory, "cargo.lock");
  const records: any[] = [];
  try {
    await assert.rejects(withAdvisoryLock(filename, { cwd: directory, record: value => records.push(value) }, async () => {
      assert.equal(spawnSync("flock", ["--nonblock", filename, "true"]).status, 1);
      throw new Error("focused failure");
    }), /focused failure/);
    assert.equal(records[0].kind, "lock");
    assert.ok(records[0].wait_wall_seconds >= 0);
    assert.equal(spawnSync("flock", ["--nonblock", filename, "true"]).status, 0);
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
    git("-C", first, "-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture");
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
    git("-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture");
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

test("cancellation while waiting for a lock never starts protected work", async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-lock-cancel-"));
  const filename = path.join(directory, "cargo.lock");
  const ready = path.join(directory, "ready");
  // Stay in the gate's cancellation group, and exec the fixture in-place so
  // normal cleanup has exactly one process to terminate (no orphan interval).
  const holder = spawn("flock", ["--exclusive", "--no-fork", filename, process.execPath, "-e", `require('node:fs').writeFileSync(${JSON.stringify(ready)},'ready'); setInterval(()=>{},1000)`], { stdio: "ignore" });
  let signal: NodeJS.Timeout | undefined;
  let entered = false;
  const records: any[] = [];
  try {
    const deadline = Date.now() + 3000;
    while (!fs.existsSync(ready)) {
      assert.ok(Date.now() < deadline, "lock holder should start");
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    const group = (pid: number) => fs.readFileSync(`/proc/${pid}/stat`, "utf8").split(")").at(-1)!.trim().split(/\s+/)[2];
    assert.equal(group(holder.pid!), group(process.pid));
    signal = setTimeout(() => process.emit("SIGTERM"), 100);
    await assert.rejects(withAdvisoryLock(filename, { cwd: directory, record: value => records.push(value) }, async () => { entered = true; }), /Lock acquisition interrupted/);
    assert.equal(entered, false);
    assert.equal(records[0].code, 143);
    assert.equal(records[0].signal, "SIGTERM");
  } finally {
    clearTimeout(signal);
    holder.kill("SIGTERM");
    await new Promise(resolve => holder.once("close", resolve));
    fs.rmSync(directory, { recursive: true, force: true });
  }
});

test("Cargo must execute each named harness and both authority doctests", async () => {
  const names = ["cards", "host", "mtg_compiler", "mtg_contracts", "mtg_core", "mtg_env", "mtg_observe", "mtg_view", "mtg_server", "mtg_sim", "recovery", "rules"];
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


test("closed-input stamps key inputs, tools, installed packages, ambient env and worktree; null on doubt", () => {
  const gate = engineCheckPlans.gate.phases;
  const rustLabels = new Set(["cache-preflight", "clippy", "production-check", "workspace-tests", "review-diff", "doc-tests"]);
  const liveAlways = new Set(["structure-guard", "format", "documentation-guard", "sdk-qualification-guard"]);
  assert.deepEqual(Object.keys(CLOSED_INPUTS).sort(), gate.filter(p => !rustLabels.has(p.label) && !liveAlways.has(p.label)).map(p => p.label).sort());

  const directory = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-stamp-test-")));
  const [first, second, bin] = ["first", "second", "bin"].map(name => path.join(directory, name));
  const phase = (label: string) => gate.find(p => p.label === label)!;
  const storage = phase("storage-safety");
  const typecheck = phase("parser-typecheck");
  const lockfile = path.join(first, "node_modules/.package-lock.json");
  try {
    for (const root of [first, second]) {
      fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
      fs.mkdirSync(path.join(root, "node_modules"), { recursive: true });
      fs.writeFileSync(path.join(root, ".gitignore"), "node_modules/\n");
      fs.writeFileSync(path.join(root, "scripts/test-engine-storage.py"), "print('ok')\n");
      fs.writeFileSync(path.join(root, "node_modules/.package-lock.json"), '{"packages":{}}\n');
      assert.equal(spawnSync("git", ["init", "--quiet"], { cwd: root }).status, 0);
    }
    const key = (target: CheckPhase, root = first, env: NodeJS.ProcessEnv = process.env) => computePhaseStamp(probeStampContext(root, env), target);
    const base = key(storage);
    assert.ok(base);
    assert.equal(key(storage), base);
    // Live phases, unlisted phases, missing tools and an unkeyable npm inventory all run.
    const context = probeStampContext(first);
    for (const label of ["structure-guard", "format", "documentation-guard", "sdk-qualification-guard"]) assert.equal(computePhaseStamp(context, phase(label)), null);
    assert.equal(computePhaseStamp(context, { ...storage, label: "unlisted-future-check" }), null);
    assert.equal(computePhaseStamp({ ...context, tools: { ...context.tools, python3: null } }, storage), null);
    const installed = key(typecheck);
    assert.ok(installed);
    fs.rmSync(lockfile);
    assert.equal(key(typecheck), null);
    // Installing another package (an @types global, say) changes Node phase keys only.
    fs.writeFileSync(lockfile, '{"packages":{"node_modules/@types/react":{}}}\n');
    assert.notEqual(key(typecheck), installed);
    assert.equal(key(storage), base);
    // Contents, ambient variables, the executable a tool name resolves to and the worktree all count.
    fs.writeFileSync(path.join(first, "scripts/test-engine-storage.py"), "print('changed')\n");
    assert.notEqual(key(storage), base);
    fs.writeFileSync(path.join(first, "scripts/test-engine-storage.py"), "print('ok')\n");
    assert.equal(key(storage), base);
    assert.notEqual(key(storage, first, { ...process.env, PYTHONPATH: "/elsewhere" }), base);
    assert.equal(key(storage, first, { ...process.env, MTG_ENGINE_TIMING_FILE: "/elsewhere.jsonl" }), base);
    fs.mkdirSync(bin);
    const python = spawnSync("python3", ["-c", "import sys; print(sys.executable)"], { encoding: "utf8" }).stdout.trim();
    fs.writeFileSync(path.join(bin, "python3"), `#!/bin/sh\nexec ${python} "$@"\n`, { mode: 0o755 });
    assert.notEqual(key(storage, first, { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}` }), base);
    assert.notEqual(key(storage, second), base);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});

test("parallel test runner enforces every expected (package, target) and >0 passed tests", () => {
  const allBins = expectedTestTargets.map(([pkgName, name]) => ({ pkgName, name, kind: [name.startsWith("mtg_") ? "lib" : "test"] }));
  assert.deepEqual(missingExpectedTargets(allBins), []);
  assert.deepEqual(missingExpectedTargets(allBins.filter(b => b.name !== "recovery")), ["mtg-core/recovery"]);
  // Another package's target of the same name does not stand in for the expected one.
  assert.deepEqual(missingExpectedTargets(allBins.map(b => (b.name === "rules" ? { ...b, pkgName: "mtg-sim" } : b))), ["mtg-core/rules"]);

  const okResults = allBins.map(b => ({ ...b, code: 0, signal: null, passed: 2, wallSeconds: 0.1 }));
  assert.equal(validateHarnessResults(allBins, okResults).ok, true);
  // Missing a built binary fails immediately.
  assert.equal(validateHarnessResults(allBins.filter(b => b.name !== "cards"), okResults.filter(r => r.name !== "cards")).ok, false);
  // Zero passed tests in any binary (including non-ordinary harnesses) fails.
  const zeroField = okResults.map(r => (r.name === "field_inventory" ? { ...r, passed: 0 } : r));
  assert.equal(validateHarnessResults(allBins, zeroField).failed, "missing:mtg-oracle-ast/field_inventory");
  // Nonzero exit reports the failing harness rather than a spurious missing error.
  const failedCards = okResults.map(r => (r.name === "cards" ? { ...r, code: 101, passed: 0 } : r));
  const failure = validateHarnessResults(allBins, failedCards);
  assert.equal(failure.ok, false);
  assert.equal(failure.failed, "test:cards");
  // parsePassedCount takes the last summary line (enclosing libtest over subprocess output).
  assert.equal(parsePassedCount("test result: ok. 1 passed; 0 failed;\ntest result: ok. 7 passed; 0 failed;\n"), 7);
});

test("Cargo package ids name the package, and direct test runs get cargo test's runtime variables", () => {
  assert.deepEqual(parsePackageId("path+file:///w/packages/game-engine/crates/core#mtg-core@0.1.0"), { name: "mtg-core", version: "0.1.0" });
  assert.deepEqual(parsePackageId("path+file:///w/packages/mtg-server#0.1.0"), { name: "mtg-server", version: "0.1.0" });
  assert.deepEqual(parsePackageId("registry+https://github.com/rust-lang/crates.io-index#serde@1.0.229"), { name: "serde", version: "1.0.229" });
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

test("fast gate overlaps stages, always runs doc tests, and stamps only what stayed unchanged", async () => {
  const directory = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "mtg-engine-fast-gate-")));
  const root = path.join(directory, "repo");
  const targetDir = path.join(directory, "target-engine");
  const binDir = path.join(directory, "bin");
  const testBinDir = path.join(directory, "test-bins");
  const trace = path.join(directory, "trace.jsonl");
  const stampDir = path.join(targetDir, "gate-stamps");
  const python = spawnSync("python3", ["-c", "import sys; print(sys.executable)"], { encoding: "utf8" }).stdout.trim();
  const git = (...args: string[]) => assert.equal(spawnSync("git", args, { cwd: root }).status, 0);
  try {
    for (const dir of ["scripts", "packages/oracle-parser/src", "packages/game-engine/crates/oracle-ast/src", "packages/game-engine/tests/fixtures", "packages/game-server/src", "node_modules"]) {
      fs.mkdirSync(path.join(root, dir), { recursive: true });
    }
    fs.mkdirSync(binDir, { recursive: true });
    fs.mkdirSync(testBinDir, { recursive: true });
    for (const [name, text] of [
      [".gitignore", "node_modules/\n"],
      ["package.json", "{}\n"],
      ["package-lock.json", "{}\n"],
      ["tsconfig.base.json", "{}\n"],
      ["inputs.lock.json", "{}\n"],
      ["rust-toolchain.toml", 'channel = "1.99.0"\n'],
      [".node-version", "26.11.1\n"],
      ["packages/oracle-parser/package.json", "{}\n"],
      ["node_modules/.package-lock.json", '{"packages":{}}\n'],
      ["scripts/test-engine-storage.py", "print('ok')\n"],
    ]) fs.writeFileSync(path.join(root, name), text);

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
if (args[0] === "--version") {
  console.log(cmd + " 1.0.0");
  process.exit(0);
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
  if (process.env.TEST_DOC_FAIL) {
    // A crate-level #![doc = include_str!(..)] example: only rustdoc finds it.
    fs.writeSync(2, "Doc-tests mtg_view\n");
    fs.writeSync(1, "test packages/game-engine/crates/view/src/lib.rs - (line 1) ... FAILED\n");
    fs.writeSync(1, "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n");
    process.exit(101);
  }
  process.exit(0);
}
if (process.env.TEST_FAIL_ARG && args.includes(process.env.TEST_FAIL_ARG)) process.exit(9);
process.exit(0);
`;
    for (const name of ["node", "python3", "cargo", "rustc", "flock"]) {
      fs.writeFileSync(path.join(binDir, name), fakeBinScript, { mode: 0o755 });
    }
    git("init", "--quiet");
    git("add", ".");
    git("-c", "commit.gpgsign=false", "-c", "user.name=Focused test", "-c", "user.email=focused@example.invalid", "commit", "--quiet", "-m", "fixture");

    const baseEnv: NodeJS.ProcessEnv = {
      ...process.env,
      PATH: `${binDir}${path.delimiter}${process.env.PATH}`,
      CARGO_TARGET_DIR: targetDir,
      TEST_TRACE: trace,
      TEST_REAL_PYTHON: python,
      TEST_BIN_DIR: testBinDir,
      TEST_TARGETS: JSON.stringify(targets),
    };
    delete baseEnv.RUST_MIN_STACK;
    // The final gate runs these tests under MTG_ENGINE_GATE_NO_CACHE=1; the warm
    // rerun below needs stamps read, so the nested gate never inherits it.
    delete baseEnv.MTG_ENGINE_GATE_NO_CACHE;
    const stampable = Object.keys(CLOSED_INPUTS).sort();

    // Commit stamps as check-engine.ts does once the source identity held.
    const runOnce = async (extraEnv: NodeJS.ProcessEnv = {}, beforeCommit = () => {}) => {
      fs.writeFileSync(trace, "");
      const records: any[] = [];
      const env = { ...baseEnv, ...extraEnv };
      const res = await runFastGate({ cwd: root, env, record: r => records.push(r) });
      beforeCommit();
      const committed = commitGateStamps(root, res.pendingStamps, env);
      const calls = fs.readFileSync(trace, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l));
      const docRuns = calls.filter(c => c.cmd === "cargo" && c.args.includes("--doc")).length;
      return { res, records, calls, committed, docRuns };
    };

    // 1. A failing phase is never stamped.
    const failRun = await runOnce({ TEST_FAIL_ARG: "scripts/test-check-docs.py" });
    assert.equal(failRun.res.code, 9);
    assert.equal(failRun.res.failed, "documentation-tests");
    assert.ok(!failRun.res.pendingStamps.some(s => s.label === "documentation-tests"));
    assert.equal(fs.existsSync(path.join(stampDir, "documentation-tests.json")), false);

    // 2. Cold run: everything runs and every stampable phase is committed.
    fs.rmSync(stampDir, { recursive: true, force: true });
    const cold = await runOnce();
    assert.equal(cold.res.code, 0, JSON.stringify(cold.res));
    assert.equal(cold.calls.filter(c => c.kind === "test").length, expectedTestTargets.length);
    assert.equal(cold.docRuns, 1);
    assert.deepEqual([...cold.committed.written].sort(), stampable);
    assert.deepEqual(cold.committed.stale, []);
    assert.equal(cold.records.find(r => r.label === "storage-safety").driver_command_concurrency, "overlapped:stage0");
    assert.equal(cold.records.find(r => r.label === "doc-tests").driver_command_concurrency, "overlapped:stage1");
    assert.equal(cold.records.find(r => r.label === "review-diff").driver_command_concurrency, "overlapped:stage1");

    // 3. Warm rerun: every stampable phase hits; live guards and full doc tests still run.
    const warm = await runOnce();
    assert.equal(warm.res.code, 0, JSON.stringify(warm.res));
    assert.deepEqual(warm.records.filter(r => r.cache_hit === true).map(r => r.label).sort(), stampable);
    assert.equal(warm.docRuns, 1);
    assert.equal(warm.calls.filter(c => c.cmd === "python3" && c.args.join(" ") === "-B scripts/check-cached.py format").length, 1);
    for (const script of ["scripts/engine-structure-check.py", "scripts/check-docs.py"]) {
      assert.equal(warm.calls.filter(c => c.cmd === "python3" && c.args.includes(script)).length, 1, script);
    }

    // The merge-base comparison is never stamped: it runs on every gate, and its failure fails the gate.
    assert.equal(warm.calls.filter(c => c.cmd === "python3" && c.args.join(" ") === "-B scripts/review_diff.py --built").length, 1);
    const diffFail = await runOnce({ TEST_FAIL_ARG: "scripts/review_diff.py" });
    assert.equal(diffFail.res.code, 9);
    assert.equal(diffFail.res.failed, "review-diff");

    // 4. Regression: a doctest that no hand scanner sees still runs, and fails the gate.
    const docFail = await runOnce({ TEST_DOC_FAIL: "1" });
    assert.equal(docFail.res.code, 101);
    assert.equal(docFail.res.failed, "doc-tests");

    // 5. An input edited while the gate ran leaves that phase unstamped.
    fs.rmSync(stampDir, { recursive: true, force: true });
    const edited = await runOnce({}, () => fs.writeFileSync(path.join(root, "scripts/test-engine-storage.py"), "print('edited mid-run')\n"));
    assert.equal(edited.res.code, 0);
    assert.ok(edited.committed.stale.includes("storage-safety"));
    assert.ok(edited.committed.written.includes("generated-step-visitor-guard"));
    assert.equal(fs.existsSync(path.join(stampDir, "storage-safety.json")), false);

    // 6. The inventory is keyed by package: a missing or relocated target fails before tests run.
    for (const [extra, failed] of [[{ TEST_OMIT_BIN: "recovery" }, "missing:mtg-core/recovery"], [{ TEST_MOVE_BIN: "rules" }, "missing:mtg-core/rules"]] as const) {
      const run = await runOnce(extra);
      assert.equal(run.res.code, 1);
      assert.equal(run.res.failed, failed);
      assert.equal(run.calls.filter(c => c.kind === "test").length, 0);
    }

    // 7. A binary killed by a signal fails the gate and its output is shown.
    const shown: string[] = [];
    const write = process.stderr.write;
    process.stderr.write = ((chunk: string | Uint8Array) => { shown.push(String(chunk)); return true; }) as typeof process.stderr.write;
    let crash;
    try { crash = await runOnce({ TEST_CRASH_BIN: "recovery" }); } finally { process.stderr.write = write; }
    assert.equal(crash.res.code, 143);
    assert.equal(crash.res.failed, "test:recovery");
    assert.match(shown.join(""), /FAILED harness mtg-core\/recovery \(SIGTERM\)[\s\S]*stack overflow/);
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});
