import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { inspectEngine } from "./engine-doctor.ts";
import { binaryPaths } from "./server-release.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
function fixture(t: { after: (fn: () => void) => void }) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "engine environment "));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  fs.mkdirSync(path.join(directory, "scripts"));
  fs.mkdirSync(path.join(directory, "packages/game-server/sdk"), { recursive: true });
  for (const name of ["packages/game-server/sdk/package-lock.json", ".node-version", "rust-toolchain.toml", "package.json", "package-lock.json", "scripts/engine-env.sh", "scripts/engine-bootstrap.sh", "scripts/engine-bootstrap-install.sh", "scripts/engine-doctor.ts"]) {
    fs.copyFileSync(path.join(root, name), path.join(directory, name));
  }
  return directory;
}
const versions: Record<string, string> = {
  node: "v26.11.1", rustc: "rustc 1.99.0 (test)", cargo: "cargo 1.99.0 (test)",
  npm: "12.2.1", rustfmt: "rustfmt 1.10.0", "cargo-clippy": "clippy 0.1.99", python3: "Python 3.14.9", flock: "flock 2.42.4",
};
function run(command: string, args: string[]) {
  if (command !== "git") return { status: 0, stdout: versions[command] ?? "" };
  if (args[0] === "--version") return { status: 0, stdout: "git version 2.56.0" };
  if (args[0] === "rev-list") return { status: 0, stdout: "0\t0\n" };
  return { status: 0, stdout: "local-reference" };
}
const freeBytes = () => 8 * 1024 ** 3;

test("preflight checks tools and disk without requiring or creating dependency/cache trees", t => {
  const directory = fixture(t);
  const before = fs.readdirSync(directory);
  const checks = inspectEngine({ root: directory, run, freeBytes, preflight: true });
  assert.equal(checks.some(check => check.status === "fail"), false);
  assert.deepEqual(fs.readdirSync(directory), before);
  assert.equal(fs.existsSync(path.join(directory, "target")), false);
});

test("wrong toolchain and exhausted disk give failures and repair instructions", t => {
  const directory = fixture(t);
  const checks = inspectEngine({ root: directory, preflight: true, freeBytes: () => 0,
    run: (command, args) => command === "rustc" ? { status: 0, stdout: "rustc 1.98.0" } : run(command, args) });
  for (const name of ["rustc", "worktree disk", "Cargo disk"]) {
    const check = checks.find(item => item.name === name);
    assert.equal(check?.status, "fail");
    assert.ok(check?.fix);
  }
});

test("missing, wrong-version and foreign-linked dependencies fail after installation preflight", t => {
  const checks = inspectEngine({ root: fixture(t), run, freeBytes });
  assert.deepEqual(checks.filter(check => check.name.startsWith("dependency ")).map(check => check.status), ["fail", "fail"]);
  assert.equal(checks.find(check => check.name === "workspace oracle-parser")?.status, "fail");
  assert.deepEqual(checks.filter(check => check.name.startsWith("SDK dependency ")).map(check => check.status), ["fail", "fail", "fail", "fail"]);
  const directory = fixture(t);
  fs.mkdirSync(path.join(directory, "node_modules/typescript"), { recursive: true });
  fs.writeFileSync(path.join(directory, "node_modules/typescript/package.json"), '{"version":"0.0.1"}');
  fs.mkdirSync(path.join(directory, "packages/oracle-parser"), { recursive: true });
  fs.mkdirSync(path.join(directory, "node_modules/@mtg-ecosystem"), { recursive: true });
  fs.symlinkSync(path.join(root, "packages/oracle-parser"), path.join(directory, "node_modules/@mtg-ecosystem/oracle-parser"));
  const linked = inspectEngine({ root: directory, run, freeBytes });
  assert.equal(linked.find(check => check.name === "dependency typescript")?.status, "fail");
  assert.equal(linked.find(check => check.name === "workspace oracle-parser")?.status, "fail");
});

test("launcher preserves argument boundaries and explicit environment, and defaults the target to target/engine", () => {
  const result = spawnSync("sh", [path.join(root, "scripts/engine-env.sh"), "node", "-e",
    'console.log(JSON.stringify({args:process.argv.slice(1), target:process.env.CARGO_TARGET_DIR, incremental:process.env.CARGO_INCREMENTAL, jobs:process.env.CARGO_BUILD_JOBS, rust:process.env.RUSTUP_TOOLCHAIN, auto:process.env.RUSTUP_AUTO_INSTALL, loader:process.env.LD_LIBRARY_PATH}))',
    "one two", "$(never-run)", "semi;colon"], {
    encoding: "utf8", env: { ...process.env, CARGO_TARGET_DIR: "/tmp/explicit engine target", CARGO_INCREMENTAL: "1", CARGO_BUILD_JOBS: "3", LD_LIBRARY_PATH: "/tmp/previous-loader-path" },
  });
  assert.equal(result.status, 0, result.stderr);
  const actual = JSON.parse(result.stdout);
  assert.deepEqual(actual.args, ["one two", "$(never-run)", "semi;colon"]);
  assert.equal(actual.target, "/tmp/explicit engine target");
  assert.equal(actual.incremental, "1");
  assert.equal(actual.jobs, "3");
  assert.equal(actual.rust, "1.99.0");
  assert.equal(actual.auto, "0");
  assert.ok(actual.loader.endsWith("/tmp/previous-loader-path"));
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env.CARGO_TARGET_DIR;
  delete env.RUST_MIN_STACK;
  const pinned = spawnSync("sh", [path.join(root, "scripts/engine-env.sh"), "node", "-e",
    'console.log(JSON.stringify({target:process.env.CARGO_TARGET_DIR, stack:process.env.RUST_MIN_STACK, pyo3:process.env.PYO3_PYTHON}))'], { encoding: "utf8", env });
  assert.equal(pinned.status, 0, pinned.stderr);
  assert.deepEqual(JSON.parse(pinned.stdout), { target: path.join(root, "target/engine"), pyo3: fs.existsSync("/usr/bin/python3") ? "/usr/bin/python3" : undefined });
  // Nested engine-env.sh (e.g. `sh scripts/engine-env.sh npm run check:engine:gate`) keeps engine-bin/cargo first in PATH.
  const nested = spawnSync("sh", [path.join(root, "scripts/engine-env.sh"), "sh", path.join(root, "scripts/engine-env.sh"), "sh", "-c", "command -v cargo"], { encoding: "utf8", env });
  assert.equal(nested.status, 0, nested.stderr);
  assert.equal(nested.stdout.trim(), path.join(root, "scripts/engine-bin/cargo"));
});

test("launcher shares one jobserver pool that refills tokens leaked by killed clients", t => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "engine-jobserver-"));
  const env: NodeJS.ProcessEnv = { ...process.env, CARGO_TARGET_DIR: "/tmp/explicit engine target",
    MTG_ENGINE_JOBSERVER_DIR: directory, MTG_ENGINE_JOBSERVER_TOKENS: "3", MTG_ENGINE_JOBSERVER_INTERVAL: "0.1" };
  delete env.CARGO_BUILD_JOBS;
  delete env.CARGO_MAKEFLAGS;
  delete env.MTG_ENGINE_JOBSERVER;
  const tool = (command: string) => spawnSync("python3", ["-B", path.join(root, "scripts/engine-jobserver.py"), command], { encoding: "utf8", env });
  t.after(() => { tool("stop"); fs.rmSync(directory, { recursive: true, force: true }); });
  const launch = () => spawnSync("sh", [path.join(root, "scripts/engine-env.sh"), "node", "-e",
    'console.log(JSON.stringify({jobs:process.env.CARGO_BUILD_JOBS ?? null, flags:process.env.CARGO_MAKEFLAGS}))'], { encoding: "utf8", env });
  const first = launch();
  assert.equal(first.status, 0, first.stderr);
  const fifo = path.join(directory, "fifo");
  assert.deepEqual(JSON.parse(first.stdout), { jobs: null, flags: `-j --jobserver-auth=fifo:${fifo}` });
  const pid = JSON.parse(tool("status").stdout).pid;
  assert.equal(JSON.parse(launch().stdout).flags, `-j --jobserver-auth=fifo:${fifo}`);
  assert.equal(JSON.parse(tool("status").stdout).pid, pid, "a second launch reuses the running pool");
  // A client that exits holding two tokens leaks them; the idle pool is reset.
  const leak = spawnSync("python3", ["-c", "import os,sys; fd=os.open(sys.argv[1], os.O_RDWR); assert len(os.read(fd, 2)) == 2", fifo], { encoding: "utf8" });
  assert.equal(leak.status, 0, leak.stderr);
  const count = "import os,sys,time; time.sleep(0.5); fd=os.open(sys.argv[1], os.O_RDWR | os.O_NONBLOCK); n=len(os.read(fd, 64)); os.write(fd, b'+' * n); print(n)";
  assert.equal(spawnSync("python3", ["-c", count, fifo], { encoding: "utf8" }).stdout.trim(), "3");
  // Per-invocation leased FIFOs share one budget with the legacy FIFO, survive daemon restart, and reclaim killed leases.
  const leaseTest = `
import fcntl, importlib.util, os, subprocess, sys, time
from pathlib import Path
base = Path(sys.argv[1])
js_path, cargo_path = Path(sys.argv[2]), Path(sys.argv[3])
spec = importlib.util.spec_from_file_location("js", js_path); js = importlib.util.module_from_spec(spec); spec.loader.exec_module(js)
spec2 = importlib.util.spec_from_file_location("ec", cargo_path); ec = importlib.util.module_from_spec(spec2); spec2.loader.exec_module(ec)
leases = base / "leases"
leases.mkdir(exist_ok=True)
def open_lease(name):
    lp, fp = leases / f"{name}.lock", leases / f"{name}.fifo"
    lfd = os.open(lp, os.O_RDWR | os.O_CREAT, 0o600)
    fcntl.flock(lfd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    os.mkfifo(fp, 0o600)
    js.wake_daemon(base)
    return lfd, os.open(fp, os.O_RDWR | os.O_NONBLOCK), fp, lp
def drain_some(fd):
    try: return os.read(fd, 64)
    except BlockingIOError: return b""
# 1. Single budget: legacy client holds 2 of 3 tokens; a lease gets at most 1 (never 3).
leg = os.open(base / "fifo", os.O_RDWR | os.O_NONBLOCK)
held = os.read(leg, 2)
assert len(held) == 2, len(held)
l1, f1, fp1, lp1 = open_lease("001-a")
time.sleep(0.5)
got_mixed = drain_some(f1)
assert len(got_mixed) <= 1, f"budget doubled: {len(got_mixed)}"
if got_mixed: os.write(f1, got_mixed)
os.write(leg, held); os.close(leg)
js.wake_daemon(base)
# 2. ensure() with mismatched tokens must not restart while l1 is held.
pid_before = js.read_state(base)["pid"]
assert js.ensure(base, 8)["pid"] == pid_before
# 3. Explicit stop() leaves locked lease files intact; restarted daemon adopts l1 and feeds tokens.
js.stop(base)
assert fp1.exists() and lp1.exists()
js.ensure(base, 3)
time.sleep(0.5)
got_adopted = drain_some(f1)
assert len(got_adopted) == 3, f"expected 3 after adoption, got {len(got_adopted)}"
# 4. Killed lease (l1 closes without returning its 3 tokens) reclaims all 3 to active lease l2.
l2, f2, _, _ = open_lease("002-b")
os.close(l1); os.close(f1)
js.wake_daemon(base)
time.sleep(0.6)
got_reclaimed = drain_some(f2)
os.write(f2, got_reclaimed)
os.close(l2); os.close(f2)
# 5. Flocked slot queue drops unlocked stale tickets even when PID is alive (PID reuse/zombie).
q_root = base / "slot-test"
(q_root / "queue").mkdir(parents=True)
stale = q_root / "queue" / f"00000000000000000001-{os.getpid()}"
stale.write_text(f"{os.getpid()}\\n")
slot, sfd = ec.acquire_slot(q_root, 1)
assert slot == 0 and not stale.exists()
os.close(sfd)
print(len(got_reclaimed))
`;
  assert.equal(spawnSync("python3", ["-B", "-c", leaseTest, directory, path.join(root, "scripts/engine-jobserver.py"), path.join(root, "scripts/engine-cargo.py")], { encoding: "utf8", env }).stdout.trim(), "3");
  assert.deepEqual(JSON.parse(tool("stop").stdout), { stopped: true });
  assert.equal(JSON.parse(tool("status").stdout).running, false);
  // CARGO_MAKEFLAGS is whitespace-split, so such a pool path falls back to per-build jobs.
  const spaced = spawnSync("sh", [path.join(root, "scripts/engine-env.sh"), "node", "-e",
    'console.log(JSON.stringify({jobs:process.env.CARGO_BUILD_JOBS ?? null, flags:process.env.CARGO_MAKEFLAGS ?? null}))'],
    { encoding: "utf8", env: { ...env, MTG_ENGINE_JOBSERVER_DIR: path.join(directory, "with space") } });
  assert.equal(JSON.parse(spaced.stdout).flags, null);
  assert.ok(Number(JSON.parse(spaced.stdout).jobs) >= 4);
});

test("launcher rejects a mismatched Node pin without executing the command", t => {
  const directory = fixture(t);
  fs.writeFileSync(path.join(directory, ".node-version"), "0.0.1\n");
  const result = spawnSync("sh", [path.join(directory, "scripts/engine-env.sh"), "node", "-e", 'console.log("should-not-run")'], { encoding: "utf8" });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /require Node 0.0.1/);
  assert.equal(result.stdout, "");
});

test("server-release capture cache key ignores non-capture paths and tracks capture inputs", () => {
  const compiler = "rustc 1.99.0 (test)";
  const row = (hash: string, file: string) => `100644 blob ${hash}\t${file}`;
  const base = [
    row("1", "Cargo.toml"),
    row("2", "packages/game-engine/crates/core/src/lib.rs"),
    row("3", "packages/game-engine/crates/witness/bin/scenario-capture.rs"),
    row("4", "packages/game-engine/crates/witness/tests/cards/a.rs"),
    row("5", "packages/game-engine/crates/sim/src/lib.rs"),
    row("6", "packages/game-server/src/main.rs"),
    row("7", "packages/game-engine/tests/fixtures/cards/a.json"),
    row("8", "packages/game-engine/tests/fixtures/witness-only/cards/b.json"),
  ];
  const orig = binaryPaths(compiler, base.join("\n"));
  // Mutating server, sim, witness tests and witness-only card fixtures keeps captureKey identical.
  const unrelated = base.map(line => /game-server|crates\/sim|witness\/tests|witness-only\/cards/.test(line) ? line.replace("blob ", "blob x") : line);
  const afterUnrelated = binaryPaths(compiler, unrelated.join("\n"));
  assert.notEqual(afterUnrelated.engineKey, orig.engineKey);
  assert.equal(afterUnrelated.captureKey, orig.captureKey);
  assert.equal(afterUnrelated.capture, orig.capture);
  // Mutating any capture input invalidates captureKey.
  for (const target of ["crates/core/src/lib.rs", "scenario-capture.rs", "fixtures/cards/a.json"]) {
    const mutated = base.map(line => line.includes(target) ? line.replace("blob ", "blob y") : line);
    assert.notEqual(binaryPaths(compiler, mutated.join("\n")).captureKey, orig.captureKey, target);
  }
});

test("quiet_output summarizes pass, caps repeated errors and warnings with a log path, and shows full failures in CI", t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mtg-quiet-test-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const script = `
import os, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import quiet_output as q
root = Path(sys.argv[2])
# 1. Success with 5 warnings caps at 3 distinct + log path.
warns = "\\n".join(f"warning: unused variable w{i}\\n --> src/lib.rs:{i}:9\\n  |\\n{i} | let w{i} = 1;" for i in range(5))
ok = q.summarize_cargo("check", [], "   Compiling foo v0.1.0\\n" + warns + "\\n    Finished dev in 0.5s\\n", 0, 0.5, env={}, root=root)
assert ok.startswith("cargo check: ok (0.5s, 5 warnings)\\n"), ok
assert "full log: generated/command-logs/" in ok and "+2 more warnings" in ok, ok
# 2. Failure with 8 repeated E0308 + 1 distinct E0425 caps repeats, keeps distinct, writes log.
errs = "\\n\\n".join([f"error[E0308]: mismatched types\\n --> src/a.rs:{i}:5\\n  |\\n{i} | bad" for i in range(8)] + ["error[E0425]: cannot find value x\\n --> src/b.rs:1:1\\n  |\\n1 | x"])
fail = q.summarize_cargo("check", [], errs + "\\nerror: could not compile\\n", 101, 1.2, env={}, root=root)
assert fail.count("error[E0308]") == 3, fail  # 2 full blocks + 1 in summary count
assert "error[E0425]" in fail and "+6 more errors" in fail and "exit 101" in fail, fail
log_rel = fail.split("full log: ")[1].strip()
assert (root / log_rel).read_text().count("error[E0308]") == 8
# 3. Unparsed failure (linker/crash) falls back to tail and never hides output.
crash = q.summarize_cargo("build", [], "   Compiling a\\nld: undefined symbol foo\\n", 1, 0.3, env={}, root=root)
assert "ld: undefined symbol foo" in crash and "exit 1" in crash, crash
# 4. CI prints full failure inline.
ci = q.summarize_cargo("check", [], errs, 101, 1.2, env={"CI": "true"}, root=root)
assert ci.count("error[E0308]") == 8 and "FAILED (exit 101" in ci, ci
print("OK")
`;
  const res = spawnSync("python3", ["-B", "-c", script, path.join(root, "scripts"), dir], { encoding: "utf8" });
  assert.equal(res.status, 0, res.stderr + res.stdout);
  assert.equal(res.stdout.trim(), "OK");
});
