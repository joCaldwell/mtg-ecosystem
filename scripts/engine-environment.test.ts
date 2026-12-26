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
slot, sfd = ec.acquire_slot(q_root, 1, min_avail_mib=0)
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

test("engine-cargo quiets pass, inlines up to 15 warnings, caps errors at 60 lines, reports slot wait, and enforces RAM guard", t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "engine-cargo-quiet-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const fake = path.join(dir, "fake-cargo");
  fs.writeFileSync(fake, `#!/usr/bin/env python3
import os, sys, time
if os.environ.get("SLOW"): time.sleep(0.25)
print("   Compiling x v0.1.0", file=sys.stderr)
if os.environ.get("WARNS"):
    for i in range(1, int(os.environ["WARNS"]) + 1):
        print(f"warning: unused var w{i}\\n --> src/lib.rs:{i}:5", file=sys.stderr)
    print("warning: \`x\` (lib) generated 18 warnings", file=sys.stderr)
if os.environ.get("FAIL"):
    n = int(os.environ.get("FAIL_LINES", "0"))
    if n:
        for i in range(1, n + 1):
            print(f"error[E0308]: mismatch line {i}", file=sys.stderr)
    else:
        print("test a::ok_one ... ok\\ntest a::bad ... FAILED\\nerror[E0308]: mismatch", file=sys.stderr)
    sys.exit(101)
print("test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out")
`, { mode: 0o755 });
  const runCargo = (extra: NodeJS.ProcessEnv = {}, subcmd = "test") => spawnSync("python3", ["-B", path.join(root, "scripts/engine-cargo.py"), subcmd, "-p", "x"], { encoding: "utf8", env: { ...process.env, MTG_ENGINE_REAL_CARGO: fake, MTG_ENGINE_BUILD_SLOTS: "0", MTG_ENGINE_JOBSERVER: "0", ENGINE_CACHE_SEED: "0", MTG_VERBOSE: "", MTG_ENGINE_RAW_CARGO: "", ...extra } });
  assert.match(runCargo().stdout, /^cargo test: ok \(3 passed, /);
  // Up to 15 warnings inline with file:line, plus overflow count.
  const warned = runCargo({ WARNS: "18" });
  assert.equal(warned.status, 0);
  assert.match(warned.stdout, /18 warnings — full log:/);
  assert.match(warned.stdout, /warning: unused var w1 \(src\/lib\.rs:1:5\)/);
  assert.match(warned.stdout, /warning: unused var w15 \(src\/lib\.rs:15:5\)/);
  assert.doesNotMatch(warned.stdout, /unused var w16/);
  assert.match(warned.stdout, /\.\.\. \(\+3 more warnings\)/);
  // Short failure stays complete; >60 error lines are capped with omitted count.
  const bad = runCargo({ FAIL: "1" });
  assert.equal(bad.status, 101);
  assert.match(bad.stderr, /test a::bad \.\.\. FAILED[\s\S]*error\[E0308\]: mismatch[\s\S]*full log: .*mtg-command-logs\//);
  assert.doesNotMatch(bad.stderr, /test a::ok_one \.\.\. ok|Compiling x/);
  const bigBad = runCargo({ FAIL: "1", FAIL_LINES: "75" }, "build");
  assert.equal(bigBad.status, 101);
  assert.match(bigBad.stderr, /mismatch line 60/);
  assert.doesNotMatch(bigBad.stderr, /mismatch line 61/);
  assert.match(bigBad.stderr, /\.\.\. \(15 more lines omitted\)/);
  assert.match(runCargo({ SLOW: "1", MTG_HEARTBEAT_SECS: "0.08" }).stderr, /cargo test: running \(\d+s\)\.\.\./);
  assert.match(runCargo({ MTG_VERBOSE: "1" }).stderr, /Compiling x/);
  // Heavy build holds under memory pressure (one line) and fails cleanly at the limit.
  const locks = path.join(dir, "locks");
  const ramEnv: NodeJS.ProcessEnv = {
    ...process.env,
    MTG_ENGINE_REAL_CARGO: fake,
    MTG_ENGINE_BUILD_SLOT_DIR: locks,
    MTG_ENGINE_BUILD_SLOTS: "1",
    MTG_ENGINE_BUILD_MIN_AVAIL_MIB: "999999999",
    MTG_ENGINE_BUILD_MEM_WAIT_SECS: "0.15",
    MTG_ENGINE_JOBSERVER: "0",
    ENGINE_CACHE_SEED: "0",
    MTG_VERBOSE: "",
    MTG_ENGINE_RAW_CARGO: "",
  };
  delete ramEnv.MTG_ENGINE_BUILD_SLOT;
  const oom = spawnSync("python3", ["-B", path.join(root, "scripts/engine-cargo.py"), "build", "-p", "x"], { encoding: "utf8", env: ramEnv });
  assert.notEqual(oom.status, 0);
  const holdLines = oom.stderr.split("\n").filter(l => l.includes("holding heavy build until at least"));
  assert.equal(holdLines.length, 1, oom.stderr);
  assert.match(oom.stderr, /gave up holding heavy build after/);
  // Memory wait timer resets once memory recovers.
  const reset = spawnSync("python3", ["-B", "-c", `
import importlib.util, sys
spec = importlib.util.spec_from_file_location("ec", sys.argv[1]); ec = importlib.util.module_from_spec(spec); spec.loader.exec_module(ec)
st = {"start": None, "logged": False}
assert ec.hold_for_memory(100, 6144, 10.0, st) is True and st["start"] is not None
assert ec.hold_for_memory(8192, 6144, 10.0, st) is False and st["start"] is None
`, path.join(root, "scripts/engine-cargo.py")], { encoding: "utf8" });
  assert.equal(reset.status, 0, reset.stderr);
  // Slot wait reports waited seconds both on stderr and in quiet summary.
  const waited = spawnSync("python3", ["-B", "-c", `
import fcntl, os, subprocess, sys, threading, time
locks, script = sys.argv[1], sys.argv[2]
os.makedirs(locks, exist_ok=True)
fd = os.open(os.path.join(locks, "build-slot-0.lock"), os.O_RDWR | os.O_CREAT, 0o644)
fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
def release():
    time.sleep(0.2)
    os.close(fd)
t = threading.Thread(target=release); t.start()
r = subprocess.run(["python3", "-B", script, "build", "-p", "x"], capture_output=True, text=True)
t.join()
assert r.returncode == 0, (r.returncode, r.stdout, r.stderr)
assert "acquired build slot 0 after " in r.stderr, r.stderr
assert "waited " in r.stderr, r.stderr
`, locks, path.join(root, "scripts/engine-cargo.py")], { encoding: "utf8", env: { ...ramEnv, MTG_ENGINE_BUILD_MIN_AVAIL_MIB: "1" } });
  assert.equal(waited.status, 0, waited.stderr);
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
  ];
  const orig = binaryPaths(compiler, base.join("\n"));
  // Mutating server, sim and witness tests keeps captureKey identical.
  const unrelated = base.map(line => /game-server|crates\/sim|witness\/tests/.test(line) ? line.replace("blob ", "blob x") : line);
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

test("cargo wrapper routes check/clippy to light slots and hands off test runs to bounded test slots", t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "engine-cargo-slots-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const locks = path.join(dir, "locks");
  fs.mkdirSync(locks, { recursive: true });
  const fakeCargo = path.join(dir, "fake-cargo");
  fs.writeFileSync(fakeCargo, `#!/usr/bin/env python3
import fcntl, json, os, sys, time
args = sys.argv[1:]
if args[0] in ("check", "clippy"):
    print("SLOT=" + os.environ.get("MTG_ENGINE_BUILD_SLOT", ""))
    sys.exit(0)
if args[0] == "test":
    assert "--message-format=json-render-diagnostics" in args, args
    print(json.dumps({"reason": "compiler-artifact", "target": {"name": "demo"}}), flush=True)
    print(json.dumps({"reason": "build-finished", "success": True}), flush=True)
    def is_free(name):
        fd = os.open(os.path.join(os.environ["MTG_ENGINE_BUILD_SLOT_DIR"], name), os.O_RDWR | os.O_CREAT, 0o644)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return True
        except BlockingIOError:
            return False
        finally:
            os.close(fd)
    expect_handoff = os.environ.get("EXPECT_HANDOFF", "1") == "1"
    deadline = time.monotonic() + 2.0
    while time.monotonic() < deadline:
        b0_free, t0_free = is_free("build-slot-0.lock"), is_free("test-slot-0.lock")
        if expect_handoff and b0_free and not t0_free:
            break
        if not expect_handoff and not b0_free:
            break
        time.sleep(0.02)
    assert is_free("build-slot-0.lock") == expect_handoff, f"unexpected build-slot-0 state (expect_handoff={expect_handoff})"
    assert not is_free("test-slot-0.lock"), "test-slot-0 should be held"
    print(json.dumps({"reason": "compiler-artifact", "from": "test"}))
    print("test result: ok. 2 passed; 0 failed; 0 ignored; finished in 0.01s")
    sys.exit(int(os.environ.get("FAKE_TEST_EXIT", "0")))
sys.exit(2)
`, { mode: 0o755 });
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    MTG_ENGINE_REAL_CARGO: fakeCargo,
    MTG_ENGINE_BUILD_SLOT_DIR: locks,
    MTG_ENGINE_BUILD_SLOTS: "2",
    MTG_ENGINE_CHECK_SLOTS: "2",
    MTG_ENGINE_TEST_SLOTS: "2",
    MTG_ENGINE_CHECK_MIN_AVAIL_MIB: "1",
    MTG_ENGINE_JOBSERVER: "0",
    ENGINE_CACHE_SEED: "0",
    MTG_VERBOSE: "",
    MTG_ENGINE_RAW_CARGO: "",
  };
  delete env.MTG_ENGINE_BUILD_SLOT;
  // Hold both heavy build slots; `cargo check` must still run immediately on `check-0`.
  const holder = spawnSync("python3", ["-B", "-c", `
import fcntl, os, subprocess, sys
fds = []
for i in (0, 1):
    fd = os.open(os.path.join(sys.argv[1], f"build-slot-{i}.lock"), os.O_RDWR | os.O_CREAT, 0o644)
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    fds.append(fd)
env = dict(os.environ, MTG_ENGINE_RAW_CARGO="1")
r = subprocess.run(["python3", "-B", sys.argv[2], "check", "-p", "mtg-core"], env=env, capture_output=True, text=True)
for fd in fds: os.close(fd)
assert r.returncode == 0 and "SLOT=check-0" in r.stdout, (r.returncode, r.stdout, r.stderr)
`, locks, path.join(root, "scripts/engine-cargo.py")], { encoding: "utf8", env });
  assert.equal(holder.status, 0, holder.stderr);
  // Explicit-target `cargo test` hands off build-slot -> test-slot on build-finished and summarizes in quiet mode.
  const quietRun = spawnSync("python3", ["-B", path.join(root, "scripts/engine-cargo.py"), "test", "-p", "demo-pkg", "--test", "demo"], { encoding: "utf8", env });
  assert.equal(quietRun.status, 0, quietRun.stderr);
  assert.match(quietRun.stdout, /cargo test: ok \(2 passed/);
  // Raw mode strips Cargo JSON before build-finished, preserves JSON printed by tests after it, and returns Cargo's exit code.
  const rawFail = spawnSync("python3", ["-B", path.join(root, "scripts/engine-cargo.py"), "test", "-p", "demo-pkg", "--test", "demo"], { encoding: "utf8", env: { ...env, FAKE_TEST_EXIT: "101", MTG_ENGINE_RAW_CARGO: "1" } });
  assert.equal(rawFail.status, 101);
  assert.doesNotMatch(rawFail.stdout, /"reason": "build-finished"/);
  assert.match(rawFail.stdout, /"from": "test"/);
  // When both test slots are busy, keeps the heavy build slot without waiting.
  const testBusy = spawnSync("python3", ["-B", "-c", `
import fcntl, os, subprocess, sys
fds = []
for i in (0, 1):
    fd = os.open(os.path.join(sys.argv[1], f"test-slot-{i}.lock"), os.O_RDWR | os.O_CREAT, 0o644)
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    fds.append(fd)
env = dict(os.environ, EXPECT_HANDOFF="0", MTG_ENGINE_RAW_CARGO="1")
r = subprocess.run(["python3", "-B", sys.argv[2], "test", "-p", "demo-pkg", "--test", "demo"], env=env, capture_output=True, text=True)
for fd in fds: os.close(fd)
assert r.returncode == 0, (r.returncode, r.stdout, r.stderr)
`, locks, path.join(root, "scripts/engine-cargo.py")], { encoding: "utf8", env });
  assert.equal(testBusy.status, 0, testBusy.stderr);
});

test("engine-dev selects unified per-package features without invalid flags", t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "engine-dev-feats-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const fakeCargo = path.join(dir, "fake-cargo");
  fs.writeFileSync(fakeCargo, '#!/usr/bin/env python3\nimport json, sys\nprint(json.dumps(sys.argv[1:]))\n', { mode: 0o755 });
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    CARGO_TARGET_DIR: path.join(dir, "target"),
    MTG_ENGINE_LOCK_DIR: path.join(dir, "locks"),
    ENGINE_CACHE_MIN_FREE_GIB: "0",
    MTG_ENGINE_REAL_CARGO: fakeCargo,
    MTG_ENGINE_BUILD_SLOTS: "0",
    MTG_ENGINE_JOBSERVER: "0",
    ENGINE_CACHE_SEED: "0",
    MTG_ENGINE_RAW_CARGO: "1",
  };
  const cases: [string[], string[]][] = [
    [["check", "-p", "mtg-de"], ["check", "--locked", "-p", "mtg-de"]],
    [["check", "-p", "mtg-view"], ["check", "--locked", "--features", "mtg-view/test-intents", "-p", "mtg-view"]],
    [["check", "-p", "mtg-compiler"], ["check", "--locked", "--features", "mtg-compiler/frozen-witness", "-p", "mtg-compiler"]],
    [["build", "-p", "mtg-catalog"], ["build", "--locked", "--features", "mtg-compiler/frozen-witness", "-p", "mtg-catalog"]],
    [["check", "-p", "mtg-sim"], ["check", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "-p", "mtg-sim"]],
    [["test", "-p", "mtg-sim", "--lib", "--no-default-features"], ["test", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "-p", "mtg-sim", "--lib", "--no-default-features"]],
    [["test", "-p", "mtg-core", "--lib", "--features", "extra"], ["test", "--locked", "--features", "mtg-core/testkit", "-p", "mtg-core", "--lib", "--features", "extra"]],
    [["check", "-p", "mtg-server"], ["check", "--locked", "--features", "mtg-sim/testkit", "-p", "mtg-server"]],
    [["test", "-p", "mtg-witness", "--test", "cards", "--", "names::"], ["test", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "--workspace", "--test", "cards", "--", "names::"]],
    [["test", "-p", "mtg-witness", "-p", "mtg-core-tests", "--test", "cards", "--test", "rules"], ["test", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "--workspace", "--test", "cards", "--test", "rules"]],
    [["test", "-p", "mtg-witness", "--test", "declare"], ["test", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "--workspace", "--test", "declare"]],
    [["check", "--workspace", "--exclude", "mtg-env"], ["check", "--locked", "--features", "mtg-core/testkit", "--workspace", "--exclude", "mtg-env"]],
  ];
  for (const [args, expected] of cases) {
    const res = spawnSync("sh", [path.join(root, "scripts/engine-dev.sh"), ...args], { encoding: "utf8", env });
    assert.equal(res.status, 0, `${args.join(" ")}: ${res.stderr}`);
    assert.deepEqual(JSON.parse(res.stdout.trim()), expected, args.join(" "));
  }
  // Bare `check` scopes to changed crates + direct dependents and prints which scope ran.
  const repo = path.join(dir, "repo");
  fs.mkdirSync(path.join(repo, "scripts/engine-bin"), { recursive: true });
  for (const name of [".node-version", "rust-toolchain.toml", "scripts/engine-dev.sh", "scripts/engine-env.sh", "scripts/engine-cache.py", "scripts/engine-storage.py", "scripts/inputs.py", "scripts/engine-bin/cargo", "scripts/engine-cargo.py"]) {
    fs.copyFileSync(path.join(root, name), path.join(repo, name));
    fs.chmodSync(path.join(repo, name), fs.statSync(path.join(root, name)).mode);
  }
  fs.writeFileSync(path.join(repo, "Cargo.toml"), `[workspace]\nmembers = ["crates/a", "crates/b", "crates/c"]\n`);
  for (const [sub, name, dep] of [
    ["crates/a", "mtg-oracle-ast", ""],
    ["crates/b", "mtg-compiler", 'mtg-oracle-ast = { path = "../a" }\n'],
    ["crates/c", "mtg-sim", 'mtg-compiler = { path = "../b" }\n'],
  ]) {
    fs.mkdirSync(path.join(repo, sub, "src"), { recursive: true });
    fs.writeFileSync(path.join(repo, sub, "Cargo.toml"), `[package]\nname = "${name}"\nversion = "0.1.0"\n[dependencies]\n${dep}`);
    fs.writeFileSync(path.join(repo, sub, "src/lib.rs"), "");
  }
  const git = (...args: string[]) => assert.equal(spawnSync("git", args, { cwd: repo, encoding: "utf8" }).status, 0);
  git("init", "--quiet");
  git("add", ".");
  git("-c", "commit.gpgsign=false", "-c", "user.name=Test", "-c", "user.email=t@example.invalid", "commit", "--quiet", "-m", "init");
  // Clean tree -> falls back to whole workspace and prints scope.
  const cleanCheck = spawnSync("sh", [path.join(repo, "scripts/engine-dev.sh"), "check"], { encoding: "utf8", env });
  assert.equal(cleanCheck.status, 0, cleanCheck.stderr);
  assert.match(cleanCheck.stderr, /check scope: whole workspace/);
  assert.ok(JSON.parse(cleanCheck.stdout.trim()).includes("--workspace"));
  // Dirty mtg-oracle-ast -> checks mtg-oracle-ast + direct dependent mtg-compiler (not transitive mtg-sim).
  fs.writeFileSync(path.join(repo, "crates/a/src/lib.rs"), "// edit\n");
  const dirtyCheck = spawnSync("sh", [path.join(repo, "scripts/engine-dev.sh"), "check"], { encoding: "utf8", env });
  assert.equal(dirtyCheck.status, 0, dirtyCheck.stderr);
  assert.match(dirtyCheck.stderr, /check scope: changed crates \(mtg-oracle-ast\) \+ direct dependents \(mtg-compiler mtg-oracle-ast\)/);
  assert.deepEqual(JSON.parse(dirtyCheck.stdout.trim()), ["check", "--locked", "--features", "mtg-compiler/frozen-witness", "-p", "mtg-compiler", "-p", "mtg-oracle-ast"]);
  // Committed branch changes union with uncommitted edits; test edits add --tests.
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  git("add", "crates/a/src/lib.rs");
  git("-c", "commit.gpgsign=false", "-c", "user.name=Test", "-c", "user.email=t@example.invalid", "commit", "--quiet", "-m", "branch edit");
  fs.mkdirSync(path.join(repo, "crates/c/tests"), { recursive: true });
  fs.writeFileSync(path.join(repo, "crates/c/tests/t.rs"), "// test\n");
  const unionCheck = spawnSync("sh", [path.join(repo, "scripts/engine-dev.sh"), "check"], { encoding: "utf8", env });
  assert.equal(unionCheck.status, 0, unionCheck.stderr);
  assert.deepEqual(JSON.parse(unionCheck.stdout.trim()), ["check", "--locked", "--features", "mtg-sim/testkit,mtg-compiler/frozen-witness", "-p", "mtg-compiler", "-p", "mtg-oracle-ast", "-p", "mtg-sim", "--tests"]);
  // Shared fixtures fall back to the whole workspace.
  fs.mkdirSync(path.join(repo, "packages/game-engine/tests/fixtures/catalogs"), { recursive: true });
  fs.writeFileSync(path.join(repo, "packages/game-engine/tests/fixtures/catalogs/base.json"), "{}\n");
  const sharedCheck = spawnSync("sh", [path.join(repo, "scripts/engine-dev.sh"), "check"], { encoding: "utf8", env });
  assert.equal(sharedCheck.status, 0, sharedCheck.stderr);
  assert.match(sharedCheck.stderr, /check scope: whole workspace \(shared input changed/);
  assert.ok(JSON.parse(sharedCheck.stdout.trim()).includes("--workspace"));
  // Explicit --workspace checks whole workspace even when a single crate is dirty.
  const explicitWs = spawnSync("sh", [path.join(repo, "scripts/engine-dev.sh"), "check", "--workspace"], { encoding: "utf8", env });
  assert.equal(explicitWs.status, 0, explicitWs.stderr);
  assert.match(explicitWs.stderr, /check scope: whole workspace \(--workspace\)/);
  assert.ok(JSON.parse(explicitWs.stdout.trim()).includes("--workspace"));
});
