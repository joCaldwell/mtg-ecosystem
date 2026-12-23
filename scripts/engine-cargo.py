#!/usr/bin/env python3
"""Fair FIFO build slots, light check slots, slot-releasing test runner,
fresh-target seeding, and leak-proof jobserver leases.

Invoked by `scripts/engine-bin/cargo` only for building Cargo subcommands
(build, check, test, clippy, doc, bench, rustc, rustdoc, install). Non-building
subcommands (`fmt`, `metadata`, `tree`, ...) exec real Cargo directly in sh.

1. Fair FIFO build slots (`MTG_ENGINE_BUILD_SLOTS`, default 3): heavy builds
   wait in `$locks/queue/` for `build-slot-{0..N-1}.lock`.
   `cargo check` and `cargo clippy` (metadata-only, no LLVM codegen or link)
   use a separate light slot pool (`MTG_ENGINE_CHECK_SLOTS`, default 2,
   `check-queue/` + `check-slot-{0..M-1}.lock`) whenever host `MemAvailable`
   is at least `MTG_ENGINE_CHECK_MIN_AVAIL_MIB` (default 8192 MiB), falling
   back to a heavy slot under memory pressure.
2. Slot-releasing `cargo test`: when `cargo test` has an explicit non-doc target
   selector (`--test`, `--tests`, `--lib`, `--bin`, `--bins`, `--example`,
   `--examples`) and no `--no-run`/`--doc`/`--message-format`, compiles with
   `--no-run --message-format=json-render-diagnostics` inside the heavy slot
   and jobserver lease, releases BOTH immediately after compilation finishes,
   and runs the compiled test binary(ies) directly with Cargo's runtime env.
3. Fresh-target seeding: if the checkout's own `target/engine` has no
   `debug/.fingerprint` yet and `ENGINE_CACHE_SEED != 0`, hard-links external
   units from the shared seed before Cargo runs.
4. Per-invocation jobserver lease: unless `CARGO_BUILD_JOBS` is explicit,
   `MTG_ENGINE_JOBSERVER=0`, or already inside a leased Cargo, creates a private
   `leases/<id>.{lock,fifo}` managed by `engine-jobserver.py` (v2).
"""
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
ANSI_RE = re.compile(r'\x1b\[[0-?]*[ -/]*[@-~]')
NOISE_RE = re.compile(r'^(?:\s*(?:Compiling|Checking|Fresh|Dirty|Updating|Locking|Downloading|Documenting|Blocking|Finished|Running|Doc-tests)\s+|test .+ \.\.\. (?:ok|ignored)\s*$|running \d+ tests?\s*$|test result: ok\. \d+ passed; 0 failed;)')


def quiet_subcommand(args, env):
    if str(env.get('MTG_VERBOSE', '')).strip().lower() in ('1', 'true', 'yes', 'on') or env.get('MTG_ENGINE_RAW_CARGO') == '1':
        return None
    subcmd, after = None, False
    for arg in args:
        if arg == '--':
            after = True
        elif not after and (arg in ('-v', '-vv', '-vvv', '--verbose', '-h', '--help', '-V', '--version', '--list', '--message-format') or arg.startswith('--message-format=')):
            return None
        elif after and (arg in ('--nocapture', '--show-output', '--list') or arg.startswith('--format')):
            return None
        elif not after and subcmd is None and not arg.startswith(('-', '+')):
            subcmd = arg
    return subcmd if subcmd in ('build', 'b', 'check', 'c', 'test', 't', 'clippy', 'doc', 'd') else None


def summarize_cargo(subcmd, raw, code, elapsed):
    def save_log():
        log_dir = Path(tempfile.gettempdir()) / 'mtg-command-logs'
        log_dir.mkdir(parents=True, exist_ok=True)
        path = log_dir / f'{time.strftime("%Y%m%d-%H%M%S")}-cargo-{subcmd}-{os.getpid()}.log'
        path.write_text(raw, encoding='utf-8', errors='replace')
        for stale in sorted(log_dir.glob('*.log'), reverse=True)[50:]:
            stale.unlink(missing_ok=True)
        return str(path)
    clean = ANSI_RE.sub('', raw).replace('\r\n', '\n').replace('\r', '\n')
    if code == 0:
        tests = [(int(m[1]), int(m[2])) for m in re.finditer(r'^test result: ok\. (\d+) passed; \d+ failed; (\d+) ignored;', clean, re.M)]
        parts = [f'{sum(p for p, _ in tests)} passed' + (f', {sum(i for _, i in tests)} ignored' if sum(i for _, i in tests) else '')] if tests else []
        parts.append(f'{elapsed:.1f}s')
        warnings = sum(1 for ln in clean.splitlines() if re.match(r'^warning(?:\[[^\]]+\])?:', ln) and 'generated ' not in ln)
        if warnings:
            parts.append(f'{warnings} warnings — full log: {save_log()}')
        return f'cargo {subcmd}: ok ({", ".join(parts)})\n'
    body = re.sub(r'\n{3,}', '\n\n', '\n'.join(ln for ln in clean.splitlines() if not NOISE_RE.match(ln))).strip() or '\n'.join(clean.splitlines()[-30:]).strip()
    return (f'{body}\n' if body else '') + f'cargo {subcmd}: FAILED (exit {code}, {elapsed:.1f}s) — full log: {save_log()}\n'

# Cargo `test` flags before `--` that take a separate following argument.
TEST_VALUE_FLAGS = frozenset({
    '-p', '--package', '--exclude', '--bin', '--example', '--test', '--bench',
    '-F', '--features', '--target', '--target-dir', '--manifest-path',
    '--profile', '-j', '--jobs', '--color', '--config', '-Z', '--artifact-dir',
    '--lockfile-path', '-C',
})
# Cargo `test` boolean/standalone flags before `--` (no separate value arg).
TEST_BOOL_FLAGS = frozenset({
    '-q', '--quiet', '-v', '-vv', '--verbose', '--locked', '--offline',
    '--frozen', '--workspace', '--all', '--all-features',
    '--no-default-features', '--lib', '--bins', '--examples', '--tests',
    '--benches', '--all-targets', '--release', '--no-fail-fast',
    '--ignore-rust-version', '--keep-going', '--future-incompat-report',
    '--unit-graph', '--timings',
})
TARGET_SELECTOR_PREFIXES = (
    '--test', '--tests', '--lib', '--bin', '--bins', '--example', '--examples',
)


def load_module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'scripts' / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def mem_available_mib():
    """Return Linux MemAvailable in MiB, or None if unavailable."""
    try:
        with open('/proc/meminfo', 'r', encoding='utf-8') as f:
            for line in f:
                if line.startswith('MemAvailable:'):
                    return int(line.split()[1]) // 1024
    except OSError:
        return None
    return None


def parse_subcommand(args):
    for arg in args:
        if arg == '--':
            return None
        if arg.startswith('-') or arg.startswith('+'):
            continue
        return arg
    return None


def parse_splittable_test(args):
    """If `args` is a Cargo `test` invocation that can safely compile under the
    build slot (`--no-run`) and run its test executable(s) after releasing the
    slot, return `(build_args, test_filters, test_args, no_fail_fast, quiet)`.
    Otherwise return None."""
    sub = parse_subcommand(args)
    if sub not in ('test', 't'):
        return None

    if '--' in args:
        sep = args.index('--')
        pre, test_args = args[:sep], args[sep + 1:]
    else:
        pre, test_args = list(args), []

    build_args = []
    test_filters = []
    has_target_selector = False
    no_fail_fast = False
    quiet = False
    seen_sub = False
    i = 0
    n = len(pre)
    while i < n:
        arg = pre[i]
        if not seen_sub:
            if not arg.startswith('-') and not arg.startswith('+'):
                seen_sub = True
            build_args.append(arg)
            i += 1
            continue

        # Never split if caller already requested no-run, doctests, custom
        # message-format, help, or version.
        if (
            arg in ('--no-run', '--doc', '-h', '--help', '-V', '--version')
            or arg == '--message-format'
            or arg.startswith('--message-format=')
        ):
            return None

        if arg == '--no-fail-fast':
            no_fail_fast = True
            i += 1
            continue

        if arg in ('-q', '--quiet'):
            quiet = True
            build_args.append(arg)
            i += 1
            continue

        if arg in TEST_VALUE_FLAGS:
            if i + 1 >= n:
                return None
            if arg in ('--test', '--bin', '--example'):
                has_target_selector = True
            build_args.append(arg)
            build_args.append(pre[i + 1])
            i += 2
            continue

        if '=' in arg and arg.startswith('-'):
            flag = arg.split('=', 1)[0]
            if flag in TEST_VALUE_FLAGS or flag == '--timings':
                if flag in ('--test', '--bin', '--example'):
                    has_target_selector = True
                build_args.append(arg)
                i += 1
                continue
            return None

        if arg in TEST_BOOL_FLAGS:
            if arg in TARGET_SELECTOR_PREFIXES:
                has_target_selector = True
            build_args.append(arg)
            i += 1
            continue

        # Compact short value flags like `-pmtg-core`, `-Ffeat`, `-j4`.
        if arg.startswith(('-p', '-F', '-j')) and len(arg) > 2:
            build_args.append(arg)
            i += 1
            continue

        if arg.startswith('-'):
            # Unknown flag: conservatively fall back to unsplit Cargo.
            return None

        # Positional test filter before `--`.
        test_filters.append(arg)
        i += 1

    if not has_target_selector:
        # Bare `cargo test` also runs doctests; leave unsplit.
        return None

    return build_args, test_filters, test_args, no_fail_fast, quiet


def parse_package_id(pkg_id):
    m = re.match(r'^[a-z+]+://[^#]*?([^/#]+)#(?:([^@#/]+)@)?([^@#/\s]+)$', pkg_id)
    if m:
        return (m.group(2) or m.group(1)), m.group(3)
    m = re.match(r'^(\S+)\s+(\S+)\s+\(.+\)$', pkg_id)
    if m:
        return m.group(1), m.group(2)
    return None


def probe_rust_runtime(env, real_cargo):
    try:
        out = subprocess.check_output(
            ['rustc', '--print', 'sysroot', '--print', 'host-tuple'],
            env=env,
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip().splitlines()
        if len(out) >= 2:
            sysroot, host = out[0], out[1]
            host_lib = str(Path(sysroot) / 'lib' / 'rustlib' / host / 'lib')
            return real_cargo, host_lib
    except Exception:
        pass
    return real_cargo, None


def cargo_runtime_env(artifact, cargo_bin, host_lib, inherited):
    exe = Path(artifact['executable'])
    manifest = Path(artifact['manifest_path'])
    version = artifact['pkg_version']
    m = re.match(r'^(\d+)\.(\d+)\.(\d+)(?:-([^+]*))?', version)
    lib_parts = [str(exe.parent.parent)]
    if host_lib:
        lib_parts.append(host_lib)
    if inherited.get('LD_LIBRARY_PATH'):
        lib_parts.append(inherited['LD_LIBRARY_PATH'])
    env = dict(inherited)
    env.update({
        'CARGO': cargo_bin,
        'CARGO_MANIFEST_DIR': str(manifest.parent),
        'CARGO_MANIFEST_PATH': str(manifest),
        'CARGO_PKG_NAME': artifact['pkg_name'],
        'CARGO_PKG_VERSION': version,
        'CARGO_PKG_VERSION_MAJOR': m.group(1) if m else '',
        'CARGO_PKG_VERSION_MINOR': m.group(2) if m else '',
        'CARGO_PKG_VERSION_PATCH': m.group(3) if m else '',
        'CARGO_PKG_VERSION_PRE': (m.group(4) or '') if m else '',
        'LD_LIBRARY_PATH': os.pathsep.join(lib_parts),
    })
    return env


def format_running_line(artifact):
    cwd = Path.cwd()
    exe = Path(artifact['executable'])
    try:
        rel_exe = exe.relative_to(cwd)
    except ValueError:
        rel_exe = exe
    src = Path(artifact['src_path'])
    manifest_dir = Path(artifact['manifest_path']).parent
    try:
        rel_src = os.path.relpath(src, manifest_dir)
    except ValueError:
        rel_src = str(src)
    kinds = artifact.get('kind') or []
    if 'test' in kinds:
        src_str = str(rel_src)
        prefix = '' if src_str.startswith('tests/') else 'tests/'
        return f'     Running {prefix}{src_str} ({rel_exe})'
    return f'     Running unittests {rel_src} ({rel_exe})'


def reap_if_unlocked(path):
    """Unlink a dead waiter's queue ticket if its exclusive flock is free.

    Returns True when the ticket was dead/gone and does not block waiters behind it."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    except FileNotFoundError:
        return True
    except OSError:
        return False
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
        try:
            st_fd = os.fstat(fd)
            st_path = os.lstat(path)
            if (st_fd.st_dev, st_fd.st_ino) == (st_path.st_dev, st_path.st_ino):
                os.unlink(path)
        except OSError:
            pass
        return True
    finally:
        os.close(fd)


def acquire_slot(locks_dir, slots, queue_name='queue', slot_prefix='build-slot', label='build'):
    locks_dir.mkdir(parents=True, exist_ok=True)
    queue_dir = locks_dir / queue_name
    queue_dir.mkdir(parents=True, exist_ok=True)
    name = f'{time.time_ns():020d}-{os.getpid()}'
    tmp_ticket = queue_dir / f'.tmp-{name}'
    ticket = queue_dir / name
    # Acquire an exclusive flock while hidden so scanners never see an unlocked ticket.
    ticket_fd = os.open(tmp_ticket, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_CLOEXEC, 0o600)
    published = False
    try:
        fcntl.flock(ticket_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        os.write(ticket_fd, f'{os.getpid()}\n'.encode())
        os.replace(tmp_ticket, ticket)
        published = True
        waited = False
        while True:
            alive_ahead = 0
            try:
                entries = sorted(os.scandir(queue_dir), key=lambda e: e.name)
            except OSError:
                entries = []
            for entry in entries:
                if entry.name.startswith('.'):
                    continue
                if entry.name == ticket.name:
                    break
                if reap_if_unlocked(entry.path):
                    continue
                alive_ahead += 1

            if alive_ahead == 0:
                for slot in range(slots):
                    lock_path = locks_dir / f'{slot_prefix}-{slot}.lock'
                    fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                    try:
                        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        return slot, fd
                    except BlockingIOError:
                        os.close(fd)

            if not waited:
                env_name = 'MTG_ENGINE_CHECK_SLOTS' if label == 'check' else 'MTG_ENGINE_BUILD_SLOTS'
                print(f'engine: all {slots} {label} slots are busy; waiting ({env_name})', file=sys.stderr, flush=True)
                waited = True
            time.sleep(0.1 if alive_ahead == 0 else 0.25)
    finally:
        if published:
            ticket.unlink(missing_ok=True)
        else:
            tmp_ticket.unlink(missing_ok=True)
        try:
            os.close(ticket_fd)
        except OSError:
            pass


def acquire_check_slot(locks_dir, check_slots, build_slots, min_avail_mib):
    """Acquire a light check slot when MemAvailable >= min_avail_mib; otherwise
    wait until either memory recovers or a heavy build slot is free."""
    locks_dir.mkdir(parents=True, exist_ok=True)
    queue_dir = locks_dir / 'check-queue'
    queue_dir.mkdir(parents=True, exist_ok=True)
    name = f'{time.time_ns():020d}-{os.getpid()}'
    tmp_ticket = queue_dir / f'.tmp-{name}'
    ticket = queue_dir / name
    ticket_fd = os.open(tmp_ticket, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_CLOEXEC, 0o600)
    published = False
    try:
        fcntl.flock(ticket_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        os.write(ticket_fd, f'{os.getpid()}\n'.encode())
        os.replace(tmp_ticket, ticket)
        published = True
        waited = False
        while True:
            alive_ahead = 0
            try:
                entries = sorted(os.scandir(queue_dir), key=lambda e: e.name)
            except OSError:
                entries = []
            for entry in entries:
                if entry.name.startswith('.'):
                    continue
                if entry.name == ticket.name:
                    break
                if reap_if_unlocked(entry.path):
                    continue
                alive_ahead += 1

            if alive_ahead == 0:
                avail = mem_available_mib()
                if avail is not None and avail >= min_avail_mib:
                    for slot in range(check_slots):
                        lock_path = locks_dir / f'check-slot-{slot}.lock'
                        fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                        try:
                            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                            return f'check-{slot}', fd
                        except BlockingIOError:
                            os.close(fd)
                else:
                    # Low memory: only proceed when a heavy build slot is free.
                    for slot in range(build_slots):
                        lock_path = locks_dir / f'build-slot-{slot}.lock'
                        fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                        try:
                            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                            return str(slot), fd
                        except BlockingIOError:
                            os.close(fd)

            if not waited:
                print(
                    f'engine: waiting for a check slot (MTG_ENGINE_CHECK_SLOTS={check_slots}, min_avail={min_avail_mib} MiB)',
                    file=sys.stderr,
                    flush=True,
                )
                waited = True
            time.sleep(0.1 if alive_ahead == 0 else 0.25)
    finally:
        if published:
            ticket.unlink(missing_ok=True)
        else:
            tmp_ticket.unlink(missing_ok=True)
        try:
            os.close(ticket_fd)
        except OSError:
            pass


def maybe_seed_fresh(env):
    if env.get('ENGINE_CACHE_SEED', '1') == '0':
        return
    target = env.get('CARGO_TARGET_DIR')
    if not target:
        return
    target_path = Path(target)
    if (target_path / 'debug/.fingerprint').is_dir():
        return
    cache_script = ROOT / 'scripts/engine-cache.py'
    if not cache_script.is_file():
        return
    try:
        cache = load_module('engine_cache', 'engine-cache.py')
        if Path(os.path.abspath(target_path)) != Path(os.path.abspath(cache.toplevel(ROOT) / cache.DEFAULT_TARGET)):
            return
        lock = Path(cache.lock_path(target_path, env))
        with cache.held_lock(lock, env) as owned:
            if owned:
                cache.seed_fresh_target(ROOT, env, str(target_path), lock)
    except Exception:
        pass


def open_jobserver_lease(env):
    if env.get('CARGO_BUILD_JOBS') or env.get('MTG_ENGINE_JOBSERVER', '1') == '0' or env.get('MTG_ENGINE_JOBSERVER_LEASE'):
        return None
    js = load_module('engine_jobserver', 'engine-jobserver.py')
    base = js.directory()
    existing = env.get('CARGO_MAKEFLAGS', '')
    if existing and f'fifo:{base}/' not in existing:
        return None
    if any(ch.isspace() for ch in str(base)):
        return None
    try:
        state = js.ensure(base, js.default_tokens())
    except BaseException:
        return None
    if not state or state.get('version') != js.VERSION:
        return None
    leases_dir = base / 'leases'
    leases_dir.mkdir(parents=True, exist_ok=True)
    name = f'{time.time_ns():020d}-{os.getpid()}'
    tmp_lock = leases_dir / f'.tmp-{name}.lock'
    lock_path = leases_dir / f'{name}.lock'
    fifo_path = leases_dir / f'{name}.fifo'
    tmp_fifo = leases_dir / f'.tmp-{name}.fifo'
    lock_fd = os.open(tmp_lock, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_CLOEXEC, 0o600)
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        os.replace(tmp_lock, lock_path)
        os.mkfifo(tmp_fifo, 0o600)
        os.replace(tmp_fifo, fifo_path)
    except BaseException:
        os.close(lock_fd)
        tmp_lock.unlink(missing_ok=True)
        tmp_fifo.unlink(missing_ok=True)
        fifo_path.unlink(missing_ok=True)
        lock_path.unlink(missing_ok=True)
        return None
    js.wake_daemon(base)
    return lock_fd, fifo_path, base, js


def release_resources(lease_ref, slot_ref):
    if lease_ref[0] is not None:
        lock_fd, _, base, js = lease_ref[0]
        lease_ref[0] = None
        try:
            os.close(lock_fd)
        except OSError:
            pass
        js.wake_daemon(base)
    if slot_ref[0] is not None:
        fd = slot_ref[0]
        slot_ref[0] = None
        try:
            os.close(fd)
        except OSError:
            pass


def main():
    real = os.environ.get('MTG_ENGINE_REAL_CARGO')
    if not real:
        raise SystemExit('engine-env.sh sets MTG_ENGINE_REAL_CARGO')
    args = sys.argv[1:]
    env = dict(os.environ)
    slots = int(env.get('MTG_ENGINE_BUILD_SLOTS', '3') or '3')
    check_slots = int(env.get('MTG_ENGINE_CHECK_SLOTS', '2') or '2')
    check_min_avail_mib = int(env.get('MTG_ENGINE_CHECK_MIN_AVAIL_MIB', '8192') or '8192')
    locks_dir = Path(env.get('MTG_ENGINE_BUILD_SLOT_DIR') or Path.home() / '.local/share/mtg-ecosystem/engine-verification/locks')

    subcommand = parse_subcommand(args)
    split_test = parse_splittable_test(args) if env.get('MTG_ENGINE_SPLIT_TEST', '1') != '0' else None

    slot_ref = [None]
    lease_ref = [None]
    active_child = [None]
    capture = None
    hb_stop = None

    def forward(signum, _frame):
        proc = active_child[0]
        if proc is not None and proc.poll() is None:
            try:
                proc.send_signal(signum)
            except OSError:
                pass
        else:
            raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, forward)
    signal.signal(signal.SIGINT, forward)
    signal.signal(signal.SIGHUP, forward)

    try:
        if not env.get('MTG_ENGINE_BUILD_SLOT') and slots > 0:
            if subcommand in ('check', 'c', 'clippy') and check_slots > 0:
                slot_id, fd = acquire_check_slot(locks_dir, check_slots, slots, check_min_avail_mib)
                slot_ref[0] = fd
                env['MTG_ENGINE_BUILD_SLOT'] = slot_id
            else:
                slot, fd = acquire_slot(locks_dir, slots)
                slot_ref[0] = fd
                env['MTG_ENGINE_BUILD_SLOT'] = str(slot)

        maybe_seed_fresh(env)
        lease = open_jobserver_lease(env)
        if lease is not None:
            lease_ref[0] = lease
            _, fifo_path, _, _ = lease
            env['CARGO_MAKEFLAGS'] = f'-j --jobserver-auth=fifo:{fifo_path}'
            env['MTG_ENGINE_JOBSERVER_LEASE'] = str(fifo_path)

        subcmd = quiet_subcommand(args, env)
        started = time.monotonic()
        heartbeat = float(env.get('MTG_HEARTBEAT_SECS', '15') or '15') if subcmd else 0
        capture = tempfile.TemporaryFile(mode='w+b') if subcmd else None
        hb_stop = threading.Event()
        hb_thread = None
        if subcmd and heartbeat > 0:
            def _heartbeat():
                while not hb_stop.wait(heartbeat):
                    print(f'cargo {subcmd}: running ({int(time.monotonic() - started)}s)...', file=sys.stderr, flush=True)
            hb_thread = threading.Thread(target=_heartbeat, daemon=True)
            hb_thread.start()

        def wait_child(proc):
            while True:
                try:
                    return proc.wait()
                except KeyboardInterrupt:
                    if proc.poll() is None:
                        proc.send_signal(signal.SIGINT)

        def finish_quiet(code):
            hb_stop.set()
            if capture is not None:
                capture.seek(0)
                raw = capture.read().decode('utf-8', errors='replace')
                print(
                    summarize_cargo(subcmd, raw, code, time.monotonic() - started),
                    end='',
                    file=sys.stdout if code == 0 and subcmd in ('test', 't') else sys.stderr,
                    flush=True,
                )
            return code

        if split_test is None:
            proc = subprocess.Popen(
                [real, *args],
                env=env,
                stdout=capture,
                stderr=subprocess.STDOUT if capture else None,
            )
            active_child[0] = proc
            rc = wait_child(proc)
            return finish_quiet((128 - rc) if rc < 0 else rc)

        # Split-phase `cargo test`: compile inside build slot + jobserver lease,
        # then release both before running compiled test executable(s).
        build_args, test_filters, test_args, no_fail_fast, quiet = split_test
        compile_cmd = [real, *build_args, '--no-run', '--message-format=json-render-diagnostics']
        proc = subprocess.Popen(
            compile_cmd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=capture if capture is not None else None,
            text=True,
        )
        active_child[0] = proc
        artifacts = []
        assert proc.stdout is not None
        for line in proc.stdout:
            if line.startswith('{'):
                try:
                    msg = json.loads(line)
                except ValueError:
                    if capture is not None:
                        capture.write(line.encode('utf-8', errors='replace'))
                    else:
                        sys.stdout.write(line)
                    continue
                if msg.get('reason') == 'compiler-artifact' and isinstance(msg.get('executable'), str) and (msg.get('profile') or {}).get('test'):
                    pkg = parse_package_id(str(msg.get('package_id', '')))
                    target = msg.get('target') or {}
                    if pkg and isinstance(msg.get('manifest_path'), str):
                        artifacts.append({
                            'pkg_name': pkg[0],
                            'pkg_version': pkg[1],
                            'name': target.get('name', ''),
                            'kind': target.get('kind') or [],
                            'src_path': target.get('src_path', ''),
                            'executable': msg['executable'],
                            'manifest_path': msg['manifest_path'],
                        })
            else:
                if capture is not None:
                    capture.write(line.encode('utf-8', errors='replace'))
                else:
                    sys.stdout.write(line)
        rc = wait_child(proc)
        active_child[0] = None
        if rc != 0:
            return finish_quiet((128 - rc) if rc < 0 else rc)

        # Compilation succeeded: release build slot and jobserver lease immediately
        # so other lanes can compile while test binaries execute.
        release_resources(lease_ref, slot_ref)
        run_env_base = dict(os.environ)
        cargo_bin, host_lib = probe_rust_runtime(run_env_base, real)
        final_rc = 0
        for art in artifacts:
            if not quiet:
                running_line = format_running_line(art) + '\n'
                if capture is not None:
                    capture.write(running_line.encode('utf-8'))
                    capture.flush()
                else:
                    sys.stderr.write(running_line)
                    sys.stderr.flush()
            bin_env = cargo_runtime_env(art, cargo_bin, host_lib, run_env_base)
            bin_cmd = [art['executable'], *test_filters, *test_args]
            tproc = subprocess.Popen(
                bin_cmd,
                cwd=str(Path(art['manifest_path']).parent),
                env=bin_env,
                stdout=capture,
                stderr=subprocess.STDOUT if capture else None,
            )
            active_child[0] = tproc
            trc = wait_child(tproc)
            active_child[0] = None
            if trc != 0:
                code = (128 - trc) if trc < 0 else 101
                if not no_fail_fast:
                    return finish_quiet(code)
                if final_rc == 0:
                    final_rc = code
        return finish_quiet(final_rc)
    finally:
        if hb_stop is not None:
            hb_stop.set()
        if capture is not None:
            capture.close()
        release_resources(lease_ref, slot_ref)


if __name__ == '__main__':
    sys.exit(main())
