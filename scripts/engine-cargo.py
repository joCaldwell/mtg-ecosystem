#!/usr/bin/env python3
"""Fair FIFO build slots, fresh-target seeding, and leak-proof jobserver leases.

Invoked by `scripts/engine-bin/cargo` only for building Cargo subcommands
(build, check, test, clippy, doc, bench, rustc, rustdoc, install). Non-building
subcommands (`fmt`, `metadata`, `tree`, ...) exec real Cargo directly in sh.

1. Fair FIFO build slots (`MTG_ENGINE_BUILD_SLOTS`, default 3): waiters write a
   timestamped ticket under `$locks/queue/` and acquire a free slot in FIFO
   order, reaping dead-PID tickets. `MTG_ENGINE_BUILD_SLOT` already set (nested
   Cargo or server release) or `MTG_ENGINE_BUILD_SLOTS=0` skips the slot wait.
2. Fresh-target seeding: if the checkout's own `target/engine` has no
   `debug/.fingerprint` yet and `ENGINE_CACHE_SEED != 0`, hard-links external
   units from the shared seed before Cargo runs.
3. Per-invocation jobserver lease: unless `CARGO_BUILD_JOBS` is explicit,
   `MTG_ENGINE_JOBSERVER=0`, or already inside a leased Cargo, creates a private
   `leases/<id>.{lock,fifo}` managed by `engine-jobserver.py` (v2). When Cargo
   exits or is SIGKILLed, its lock drops and 100% of its tokens return to active
   builds immediately.
"""
import fcntl
import importlib.util
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]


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


def acquire_slot(locks_dir, slots):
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
        waited = False
        wait_started = time.monotonic()
        verbose_wait = str(os.environ.get('MTG_VERBOSE', '')).strip().lower() in ('1', 'true', 'yes', 'on')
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
                    lock_path = locks_dir / f'build-slot-{slot}.lock'
                    fd = os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o644)
                    try:
                        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        return slot, fd
                    except BlockingIOError:
                        os.close(fd)

            if not waited and (verbose_wait or time.monotonic() - wait_started >= 5.0):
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


def cargo_subcommand(args):
    for arg in args:
        if arg == '--':
            break
        if arg.startswith(('-', '+')):
            continue
        return arg
    return 'cargo'


def passthrough_output(args, env, quiet_mod):
    if quiet_mod.is_verbose(env) or env.get('MTG_ENGINE_RAW_CARGO') == '1':
        return True
    after_sep = False
    for arg in args:
        if arg == '--':
            after_sep = True
            continue
        if not after_sep:
            if arg in ('-v', '-vv', '-vvv', '--verbose', '-h', '--help', '-V', '--version'):
                return True
            if arg == '--message-format' or arg.startswith('--message-format='):
                return True
        else:
            if arg in ('--nocapture', '--show-output', '--list') or arg.startswith('--format'):
                return True
    return False


def main():
    real = os.environ.get('MTG_ENGINE_REAL_CARGO')
    if not real:
        raise SystemExit('engine-env.sh sets MTG_ENGINE_REAL_CARGO')
    args = sys.argv[1:]
    env = dict(os.environ)
    slots = int(env.get('MTG_ENGINE_BUILD_SLOTS', '3') or '3')
    locks_dir = Path(env.get('MTG_ENGINE_BUILD_SLOT_DIR') or Path.home() / '.local/share/mtg-ecosystem/engine-verification/locks')

    slot_fd = None
    lease = None
    child = None
    quiet_mod = load_module('quiet_output', 'quiet_output.py') if (ROOT / 'scripts/quiet_output.py').is_file() else None
    raw_mode = quiet_mod is None or passthrough_output(args, env, quiet_mod)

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
        if not env.get('MTG_ENGINE_BUILD_SLOT') and slots > 0:
            slot, slot_fd = acquire_slot(locks_dir, slots)
            env['MTG_ENGINE_BUILD_SLOT'] = str(slot)

        maybe_seed_fresh(env)
        lease = open_jobserver_lease(env)
        if lease is not None:
            _, fifo_path, _, _ = lease
            env['CARGO_MAKEFLAGS'] = f'-j --jobserver-auth=fifo:{fifo_path}'
            env['MTG_ENGINE_JOBSERVER_LEASE'] = str(fifo_path)

        started = time.monotonic()
        if raw_mode:
            child = subprocess.Popen([real, *args], env=env)
            while True:
                try:
                    rc = child.wait()
                    break
                except KeyboardInterrupt:
                    if child.poll() is None:
                        child.send_signal(signal.SIGINT)
            return (128 - rc) if rc < 0 else rc

        with tempfile.TemporaryFile(mode='w+b') as capture:
            child = subprocess.Popen([real, *args], env=env, stdout=capture, stderr=subprocess.STDOUT)
            while True:
                try:
                    rc = child.wait()
                    break
                except KeyboardInterrupt:
                    if child.poll() is None:
                        child.send_signal(signal.SIGINT)
            exit_code = (128 - rc) if rc < 0 else rc
            capture.seek(0)
            raw_output = capture.read().decode('utf-8', errors='replace')
        summary = quiet_mod.summarize_cargo(
            cargo_subcommand(args),
            args,
            raw_output,
            exit_code,
            time.monotonic() - started,
            env=env,
            root=ROOT,
        )
        stream = sys.stdout if exit_code == 0 else sys.stderr
        stream.write(summary)
        stream.flush()
        return exit_code
    finally:
        if lease is not None:
            lock_fd, _, base, js = lease
            try:
                os.close(lock_fd)
            except OSError:
                pass
            js.wake_daemon(base)
        if slot_fd is not None:
            try:
                os.close(slot_fd)
            except OSError:
                pass


if __name__ == '__main__':
    sys.exit(main())
