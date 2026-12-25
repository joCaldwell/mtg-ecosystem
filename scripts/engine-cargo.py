#!/usr/bin/env python3
"""Fair FIFO build slots, light check/test slots, fresh-target seeding, and leak-proof jobserver leases.

Invoked by `scripts/engine-bin/cargo` only for building Cargo subcommands
(build, check, test, clippy, doc, bench, rustc, rustdoc, install). Non-building
subcommands (`fmt`, `metadata`, `tree`, ...) exec real Cargo directly in sh.

1. Fair FIFO build slots (`MTG_ENGINE_BUILD_SLOTS`, default 3): waiters write a
   timestamped ticket under `$locks/queue/` and acquire a free slot in FIFO
   order, reaping dead-PID tickets. Heavy builds wait until host
   `MemAvailable >= MTG_ENGINE_BUILD_MIN_AVAIL_MIB` (default 6144 MiB), giving
   up after `MTG_ENGINE_BUILD_MEM_WAIT_SECS` (default 600s). `MTG_ENGINE_BUILD_SLOT`
   already set (nested Cargo or server release) or `MTG_ENGINE_BUILD_SLOTS=0`
   skips the slot wait. `cargo check` and `cargo clippy` use a separate light
   pool (`MTG_ENGINE_CHECK_SLOTS`, default 2, `check-queue/` + `check-slot-N.lock`)
   while host `MemAvailable >= MTG_ENGINE_CHECK_MIN_AVAIL_MIB` (default 8192
   MiB), falling back to a heavy build slot under memory pressure.
2. Slot handoff for explicit-target `cargo test`: runs one real Cargo process
   with `--message-format=json-render-diagnostics`, dropping Cargo's JSON lines
   until `{"reason":"build-finished","success":true}`. On `build-finished`, if
   `MemAvailable >= MTG_ENGINE_CHECK_MIN_AVAIL_MIB` and one of
   `MTG_ENGINE_TEST_SLOTS` (default 2) `test-slot-N.lock` locks is immediately
   free (non-blocking), releases the build slot and jobserver lease and holds
   the test slot until Cargo exits; otherwise keeps the build slot.
3. Fresh-target seeding: if the checkout's own `target/engine` has no
   `debug/.fingerprint` yet and `ENGINE_CACHE_SEED != 0`, hard-links external
   units from the shared seed before Cargo runs.
4. Per-invocation jobserver lease: unless `CARGO_BUILD_JOBS` is explicit,
   `MTG_ENGINE_JOBSERVER=0`, or already inside a leased Cargo, creates a private
   `leases/<id>.{lock,fifo}` managed by `engine-jobserver.py` (v2). When Cargo
   exits or is SIGKILLed, its lock drops and 100% of its tokens return to active
   builds immediately.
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
MAX_SUMMARY_WARNINGS = 15
MAX_SUMMARY_ERROR_LINES = 60
DEFAULT_BUILD_MIN_AVAIL_MIB = 6144
DEFAULT_BUILD_MEM_WAIT_SECS = 600.0


def quiet_subcommand(args, env):
    if str(env.get('MTG_VERBOSE', '')).strip().lower() in ('1', 'true', 'yes', 'on') or env.get('MTG_ENGINE_RAW_CARGO') == '1': return None
    subcmd, after = None, False
    for arg in args:
        if arg == '--': after = True
        elif not after and (arg in ('-v', '-vv', '-vvv', '--verbose', '-h', '--help', '-V', '--version', '--list', '--message-format') or arg.startswith('--message-format=')): return None
        elif after and (arg in ('--nocapture', '--show-output', '--list') or arg.startswith('--format')): return None
        elif not after and subcmd is None and not arg.startswith(('-', '+')): subcmd = arg
    return subcmd if subcmd in ('build', 'b', 'check', 'c', 'test', 't', 'clippy', 'doc', 'd') else None

def summarize_cargo(subcmd, raw, code, elapsed, slot_wait=0.0):
    def save_log():
        log_dir = Path(tempfile.gettempdir()) / 'mtg-command-logs'
        log_dir.mkdir(parents=True, exist_ok=True)
        path = log_dir / f'{time.strftime("%Y%m%d-%H%M%S")}-cargo-{subcmd}-{os.getpid()}.log'
        path.write_text(raw, encoding='utf-8', errors='replace')
        for stale in sorted(log_dir.glob('*.log'), reverse=True)[50:]: stale.unlink(missing_ok=True)
        return str(path)
    clean = ANSI_RE.sub('', raw).replace('\r\n', '\n').replace('\r', '\n')
    wait_note = f', waited {slot_wait:.1f}s' if slot_wait >= 0.1 else ''
    if code == 0:
        tests = [(int(m[1]), int(m[2])) for m in re.finditer(r'^test result: ok\. (\d+) passed; \d+ failed; (\d+) ignored;', clean, re.M)]
        parts = [f'{sum(p for p, _ in tests)} passed' + (f', {sum(i for _, i in tests)} ignored' if sum(i for _, i in tests) else '')] if tests else []
        parts.append(f'{elapsed:.1f}s')
        if slot_wait >= 0.1:
            parts.append(f'waited {slot_wait:.1f}s')
        lines = clean.splitlines()
        warn_lines = []
        for idx, ln in enumerate(lines):
            if re.match(r'^warning(?:\[[^\]]+\])?:', ln) and 'generated ' not in ln:
                loc = ''
                if idx + 1 < len(lines):
                    m = re.match(r'^\s*-->\s*(.+)$', lines[idx + 1])
                    if m:
                        loc = f' ({m.group(1).strip()})'
                warn_lines.append(f'{ln}{loc}')
        if warn_lines:
            w_label = 'warning' if len(warn_lines) == 1 else 'warnings'
            parts.append(f'{len(warn_lines)} {w_label} — full log: {save_log()}')
        header = f'cargo {subcmd}: ok ({", ".join(parts)})\n'
        if not warn_lines:
            return header
        shown = warn_lines[:MAX_SUMMARY_WARNINGS]
        rest = len(warn_lines) - len(shown)
        tail = f'... (+{rest} more warning{"s" if rest != 1 else ""})\n' if rest else ''
        return header + '\n'.join(shown) + '\n' + tail
    body = re.sub(r'\n{3,}', '\n\n', '\n'.join(ln for ln in clean.splitlines() if not NOISE_RE.match(ln))).strip() or '\n'.join(clean.splitlines()[-30:]).strip()
    if body:
        body_lines = body.splitlines()
        if len(body_lines) > MAX_SUMMARY_ERROR_LINES:
            omitted = len(body_lines) - MAX_SUMMARY_ERROR_LINES
            body = '\n'.join(body_lines[:MAX_SUMMARY_ERROR_LINES]) + f'\n... ({omitted} more lines omitted)'
    return (f'{body}\n' if body else '') + f'cargo {subcmd}: FAILED (exit {code}, {elapsed:.1f}s{wait_note}) — full log: {save_log()}\n'


CARGO_JSON_REASONS = frozenset({
    'compiler-artifact',
    'compiler-message',
    'build-script-executed',
    'build-finished',
    'timing-info',
})
TEST_VALUE_FLAGS = frozenset({
    '-p', '--package', '--exclude', '--bin', '--example', '--test', '--bench',
    '-F', '--features', '--target', '--target-dir', '--manifest-path',
    '--profile', '-j', '--jobs', '--color', '--config', '-Z', '--artifact-dir',
    '--lockfile-path', '-C',
})


def mem_available_mib():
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
        if arg.startswith(('-', '+')):
            continue
        return arg
    return None


def releasable_test_args(args):
    if parse_subcommand(args) not in ('test', 't'):
        return None
    if '--' in args:
        sep = args.index('--')
        pre, post = args[:sep], args[sep:]
    else:
        pre, post = list(args), []
    has_target = False
    seen_sub = False
    i = 0
    n = len(pre)
    while i < n:
        arg = pre[i]
        if not seen_sub:
            if not arg.startswith(('-', '+')):
                seen_sub = True
            i += 1
            continue
        if (
            arg in ('--no-run', '--doc', '-h', '--help', '-V', '--version')
            or arg == '--message-format'
            or arg.startswith('--message-format=')
        ):
            return None
        if arg in TEST_VALUE_FLAGS:
            if i + 1 >= n:
                return None
            if arg in ('--test', '--bin', '--example'):
                has_target = True
            i += 2
            continue
        if '=' in arg and arg.startswith('-'):
            if arg.split('=', 1)[0] in ('--test', '--bin', '--example'):
                has_target = True
        elif arg in ('--tests', '--lib', '--bins', '--examples'):
            has_target = True
        i += 1
    if not has_target:
        return None
    return [*pre, '--message-format=json-render-diagnostics', *post]


def try_acquire_test_slot(locks_dir, test_slots, min_avail_mib):
    if test_slots <= 0:
        return None
    avail = mem_available_mib()
    if avail is None or avail < min_avail_mib:
        return None
    locks_dir.mkdir(parents=True, exist_ok=True)
    for slot in range(test_slots):
        lock_path = locks_dir / f'test-slot-{slot}.lock'
        fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return fd
        except BlockingIOError:
            os.close(fd)
    return None


def acquire_check_slot(
    locks_dir,
    check_slots,
    build_slots,
    min_avail_mib,
    build_min_avail_mib=DEFAULT_BUILD_MIN_AVAIL_MIB,
    mem_wait_secs=DEFAULT_BUILD_MEM_WAIT_SECS,
):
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
        wait_start = time.monotonic()
        waited = False
        ram_wait_start = None
        ram_logged = False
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
                            if waited or ram_logged:
                                print(
                                    f'engine: acquired check slot check-{slot} after {time.monotonic() - wait_start:.1f}s',
                                    file=sys.stderr,
                                    flush=True,
                                )
                            return f'check-{slot}', fd
                        except BlockingIOError:
                            os.close(fd)
                elif build_min_avail_mib > 0 and avail is not None and avail < build_min_avail_mib:
                    now = time.monotonic()
                    if ram_wait_start is None:
                        ram_wait_start = now
                    if not ram_logged:
                        print(
                            f'engine: holding heavy build until at least {build_min_avail_mib} MiB memory is available (currently {avail} MiB; limit {mem_wait_secs:g}s)',
                            file=sys.stderr,
                            flush=True,
                        )
                        ram_logged = True
                    if now - ram_wait_start >= mem_wait_secs:
                        raise SystemExit(
                            f'engine: gave up holding heavy build after {now - ram_wait_start:.1f}s: only {avail} MiB memory available (need {build_min_avail_mib} MiB; override via MTG_ENGINE_BUILD_MIN_AVAIL_MIB or MTG_ENGINE_BUILD_MEM_WAIT_SECS)'
                        )
                    time.sleep(min(0.25, max(0.01, mem_wait_secs - (now - ram_wait_start))))
                    continue
                else:
                    for slot in range(build_slots):
                        lock_path = locks_dir / f'build-slot-{slot}.lock'
                        fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                        try:
                            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                            if waited or ram_logged:
                                print(
                                    f'engine: acquired check slot {slot} after {time.monotonic() - wait_start:.1f}s',
                                    file=sys.stderr,
                                    flush=True,
                                )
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


def load_module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'scripts' / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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
        # Verify path still refers to the exact inode we locked before unlinking.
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


def acquire_slot(
    locks_dir,
    slots,
    min_avail_mib=DEFAULT_BUILD_MIN_AVAIL_MIB,
    mem_wait_secs=DEFAULT_BUILD_MEM_WAIT_SECS,
):
    locks_dir.mkdir(parents=True, exist_ok=True)
    queue_dir = locks_dir / 'queue'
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
        wait_start = time.monotonic()
        waited = False
        ram_wait_start = None
        ram_logged = False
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
                avail = mem_available_mib() if min_avail_mib > 0 else None
                if min_avail_mib > 0 and avail is not None and avail < min_avail_mib:
                    now = time.monotonic()
                    if ram_wait_start is None:
                        ram_wait_start = now
                    if not ram_logged:
                        print(
                            f'engine: holding heavy build until at least {min_avail_mib} MiB memory is available (currently {avail} MiB; limit {mem_wait_secs:g}s)',
                            file=sys.stderr,
                            flush=True,
                        )
                        ram_logged = True
                    if now - ram_wait_start >= mem_wait_secs:
                        raise SystemExit(
                            f'engine: gave up holding heavy build after {now - ram_wait_start:.1f}s: only {avail} MiB memory available (need {min_avail_mib} MiB; override via MTG_ENGINE_BUILD_MIN_AVAIL_MIB or MTG_ENGINE_BUILD_MEM_WAIT_SECS)'
                        )
                    time.sleep(min(0.25, max(0.01, mem_wait_secs - (now - ram_wait_start))))
                    continue
                for slot in range(slots):
                    lock_path = locks_dir / f'build-slot-{slot}.lock'
                    fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                    try:
                        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        if waited or ram_logged:
                            print(
                                f'engine: acquired build slot {slot} after {time.monotonic() - wait_start:.1f}s',
                                file=sys.stderr,
                                flush=True,
                            )
                        return slot, fd
                    except BlockingIOError:
                        os.close(fd)

            if not waited:
                print(f'engine: all {slots} build slots are busy; waiting (MTG_ENGINE_BUILD_SLOTS)', file=sys.stderr, flush=True)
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


def main():
    real = os.environ.get('MTG_ENGINE_REAL_CARGO')
    if not real:
        raise SystemExit('engine-env.sh sets MTG_ENGINE_REAL_CARGO')
    args = sys.argv[1:]
    env = dict(os.environ)
    slots = int(env.get('MTG_ENGINE_BUILD_SLOTS', '3') or '3')
    check_slots = int(env.get('MTG_ENGINE_CHECK_SLOTS', '2') or '2')
    test_slots = int(env.get('MTG_ENGINE_TEST_SLOTS', '2') or '2')
    min_avail_mib = int(env.get('MTG_ENGINE_CHECK_MIN_AVAIL_MIB', '8192') or '8192')
    build_min_avail_mib = int(
        env.get('MTG_ENGINE_BUILD_MIN_AVAIL_MIB', str(DEFAULT_BUILD_MIN_AVAIL_MIB))
        or str(DEFAULT_BUILD_MIN_AVAIL_MIB)
    )
    build_mem_wait_secs = float(
        env.get('MTG_ENGINE_BUILD_MEM_WAIT_SECS', str(DEFAULT_BUILD_MEM_WAIT_SECS))
        or str(DEFAULT_BUILD_MEM_WAIT_SECS)
    )
    locks_dir = Path(env.get('MTG_ENGINE_BUILD_SLOT_DIR') or Path.home() / '.local/share/mtg-ecosystem/engine-verification/locks')

    slot_fd = None
    test_slot_fd = None
    lease = None
    child = None
    capture = None
    hb_stop = None

    def release_build():
        nonlocal lease, slot_fd
        if lease is not None:
            lock_fd, _, base, js = lease
            lease = None
            try:
                os.close(lock_fd)
            except OSError:
                pass
            js.wake_daemon(base)
        if slot_fd is not None:
            fd = slot_fd
            slot_fd = None
            try:
                os.close(fd)
            except OSError:
                pass

    def forward(signum, _frame):
        if child is not None and child.poll() is None:
            try:
                child.send_signal(signum)
            except OSError:
                pass
        else:
            raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, forward)
    signal.signal(signal.SIGINT, forward)
    signal.signal(signal.SIGHUP, forward)

    try:
        slot_wait = 0.0
        if not env.get('MTG_ENGINE_BUILD_SLOT') and slots > 0:
            wait_started = time.monotonic()
            if parse_subcommand(args) in ('check', 'c', 'clippy') and check_slots > 0:
                slot_id, slot_fd = acquire_check_slot(
                    locks_dir,
                    check_slots,
                    slots,
                    min_avail_mib,
                    build_min_avail_mib,
                    build_mem_wait_secs,
                )
                env['MTG_ENGINE_BUILD_SLOT'] = slot_id
            else:
                slot, slot_fd = acquire_slot(locks_dir, slots, build_min_avail_mib, build_mem_wait_secs)
                env['MTG_ENGINE_BUILD_SLOT'] = str(slot)
            slot_wait = time.monotonic() - wait_started

        maybe_seed_fresh(env)
        lease = open_jobserver_lease(env)
        if lease is not None:
            _, fifo_path, _, _ = lease
            env['CARGO_MAKEFLAGS'] = f'-j --jobserver-auth=fifo:{fifo_path}'
            env['MTG_ENGINE_JOBSERVER_LEASE'] = str(fifo_path)

        subcmd = quiet_subcommand(args, env)
        started = time.monotonic()
        heartbeat = float(env.get('MTG_HEARTBEAT_SECS', '15') or '15') if subcmd else 0
        capture = tempfile.TemporaryFile(mode='w+b') if subcmd else None
        test_args = releasable_test_args(args) if (slot_fd is not None and test_slots > 0) else None
        if test_args is None:
            child = subprocess.Popen([real, *args], env=env, stdout=capture, stderr=subprocess.STDOUT if capture else None)
            while True:
                try:
                    rc = child.wait(timeout=heartbeat if heartbeat > 0 else None)
                    break
                except subprocess.TimeoutExpired:
                    print(f'cargo {subcmd}: running ({int(time.monotonic() - started)}s)...', file=sys.stderr, flush=True)
                except KeyboardInterrupt:
                    if child.poll() is None:
                        child.send_signal(signal.SIGINT)
            code = (128 - rc) if rc < 0 else rc
            if capture is not None:
                capture.seek(0)
                print(summarize_cargo(subcmd, capture.read().decode('utf-8', errors='replace'), code, time.monotonic() - started, slot_wait), end='', file=sys.stdout if code == 0 and subcmd in ('test', 't') else sys.stderr, flush=True)
            return code

        if subcmd and heartbeat > 0:
            hb_stop = threading.Event()
            def _heartbeat():
                while not hb_stop.wait(heartbeat):
                    print(f'cargo {subcmd}: running ({int(time.monotonic() - started)}s)...', file=sys.stderr, flush=True)
            threading.Thread(target=_heartbeat, daemon=True).start()

        stdout_buf = bytearray() if capture is not None else None
        child = subprocess.Popen([real, *test_args], env=env, stdout=subprocess.PIPE, stderr=capture if capture is not None else None)
        build_done = False
        assert child.stdout is not None
        while True:
            line = child.stdout.readline()
            if not line:
                break
            if not build_done and line.startswith(b'{'):
                try:
                    msg = json.loads(line)
                except (ValueError, UnicodeDecodeError):
                    msg = None
                if isinstance(msg, dict) and msg.get('reason') in CARGO_JSON_REASONS:
                    if msg.get('reason') == 'build-finished':
                        build_done = True
                        if msg.get('success') is True:
                            test_slot_fd = try_acquire_test_slot(locks_dir, test_slots, min_avail_mib)
                            if test_slot_fd is not None:
                                release_build()
                    continue
            if stdout_buf is not None:
                stdout_buf.extend(line)
            else:
                sys.stdout.buffer.write(line)
                sys.stdout.buffer.flush()
        while True:
            try:
                rc = child.wait()
                break
            except KeyboardInterrupt:
                if child.poll() is None:
                    child.send_signal(signal.SIGINT)
        if hb_stop is not None:
            hb_stop.set()
        code = (128 - rc) if rc < 0 else rc
        if capture is not None:
            capture.seek(0)
            err_bytes = capture.read()
            sep = b'\n' if err_bytes and stdout_buf and not err_bytes.endswith(b'\n') else b''
            raw = (err_bytes + sep + bytes(stdout_buf)).decode('utf-8', errors='replace')
            print(summarize_cargo(subcmd, raw, code, time.monotonic() - started, slot_wait), end='', file=sys.stdout if code == 0 and subcmd in ('test', 't') else sys.stderr, flush=True)
        return code
    finally:
        if hb_stop is not None:
            hb_stop.set()
        if capture is not None: capture.close()
        release_build()
        if test_slot_fd is not None:
            try:
                os.close(test_slot_fd)
            except OSError:
                pass


if __name__ == '__main__':
    sys.exit(main())
