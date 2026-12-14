#!/usr/bin/env python3
"""Share one machine-wide pool of Cargo job tokens across every worktree.

Two compatible client modes share one daemon:
1. Per-invocation leased FIFOs (`leases/<id>.fifo` + `<id>.lock`, used by
   `scripts/engine-cargo.py`): each top-level building Cargo gets its own
   private FIFO and holds an exclusive flock on its `.lock` for its lifetime.
   The daemon balances `tokens` across active leases (lending unread idle
   tokens from frontend-bound builds to hungry parallel builds). When any Cargo
   exits or is SIGKILLed, its lock drops immediately and 100% of its assigned
   tokens return to active builds — eliminating permanent token leaks even when
   the machine never goes idle.
2. Legacy shared FIFO (`fifo`, printed by `ensure` for `engine-env.sh` and
   direct callers): resets whenever idle (no openers).

The daemon runs as a transient systemd user unit when possible, so it outlives
the agent session that started it. `status` reports the pool, `stop` ends the
daemon. MTG_ENGINE_JOBSERVER_DIR selects the directory and
MTG_ENGINE_JOBSERVER_TOKENS the size (default: half the CPUs)."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import signal
import stat
import struct
import subprocess
import sys
import termios
import time

sys.dont_write_bytecode = True

VERSION = 2
INTERVAL = float(os.environ.get('MTG_ENGINE_JOBSERVER_INTERVAL', '10'))
ACTIVE_TICK = float(os.environ.get('MTG_ENGINE_JOBSERVER_TICK', '0.2'))
BORROW_GRACE = float(os.environ.get('MTG_ENGINE_JOBSERVER_BORROW_GRACE', '0.5'))


def directory():
    configured = os.environ.get('MTG_ENGINE_JOBSERVER_DIR')
    return Path(configured) if configured else Path.home() / '.local/share/mtg-ecosystem/jobserver'


def default_tokens():
    configured = os.environ.get('MTG_ENGINE_JOBSERVER_TOKENS')
    if configured:
        tokens = int(configured)
        if tokens < 1:
            raise SystemExit('MTG_ENGINE_JOBSERVER_TOKENS must be at least 1')
        return tokens
    return max(2, (os.cpu_count() or 4) // 2)


def read_state(base):
    try:
        state = json.loads((base / 'daemon.json').read_text())
        os.kill(state['pid'], 0)
        cmdline = Path(f"/proc/{state['pid']}/cmdline").read_bytes()
        if b'engine-jobserver' in cmdline and b'serve' in cmdline:
            return state
    except (OSError, ValueError, KeyError):
        pass
    return None


def holders(fifo, own):
    """Processes other than the daemon with the FIFO open."""
    try:
        identity = os.stat(fifo)
    except FileNotFoundError:
        return []
    found = []
    for entry in os.scandir('/proc'):
        if not entry.name.isdigit() or int(entry.name) == own:
            continue
        try:
            for fd in os.scandir(f'/proc/{entry.name}/fd'):
                try:
                    target = os.stat(fd.path)
                except OSError:
                    continue
                if (target.st_dev, target.st_ino) == (identity.st_dev, identity.st_ino):
                    found.append(int(entry.name))
                    break
        except OSError:
            continue
    return found


def fionread(fd):
    try:
        buf = fcntl.ioctl(fd, termios.FIONREAD, struct.pack('i', 0))
        return max(0, struct.unpack('i', buf)[0])
    except OSError:
        return 0


def drain(fd, limit=None):
    count = 0
    while True:
        chunk_size = 4096 if limit is None else min(4096, limit - count)
        if chunk_size <= 0:
            return count
        try:
            chunk = os.read(fd, chunk_size)
        except BlockingIOError:
            return count
        if not chunk:
            return count
        count += len(chunk)


def lock_is_free(lock_path):
    try:
        fd = os.open(lock_path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    except FileNotFoundError:
        return True
    except OSError:
        return False
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return True
    except BlockingIOError:
        return False
    finally:
        os.close(fd)


def wake_daemon(base):
    state = read_state(base)
    if state and state.get('version') == VERSION:
        try:
            os.kill(state['pid'], signal.SIGUSR1)
        except OSError:
            pass


def serve(base, tokens):
    fifo = base / 'fifo'
    leases_dir = base / 'leases'
    leases_dir.mkdir(parents=True, exist_ok=True)
    # Read-write keeps the pipe alive between clients without blocking on open.
    legacy_fd = os.open(fifo, os.O_RDWR | os.O_NONBLOCK | os.O_CLOEXEC)
    log = open(base / 'daemon.log', 'a', buffering=1)
    wake_r, wake_w = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC)

    def on_wake(*_):
        try:
            os.write(wake_w, b'w')
        except OSError:
            pass

    def finish(*_):
        raise SystemExit(0)

    signal.signal(signal.SIGTERM, finish)
    signal.signal(signal.SIGINT, finish)
    signal.signal(signal.SIGUSR1, on_wake)

    active = {}
    legacy_assigned = 0
    legacy_has_holders = False
    legacy_idle_since = None
    free_tokens = tokens
    last_legacy_check = 0.0
    ready = False

    def close_lease(name, reason):
        nonlocal free_tokens
        rec = active.pop(name)
        leaked = max(0, rec['assigned'] - drain(rec['fd']))
        try:
            os.close(rec['fd'])
        except OSError:
            pass
        rec['fifo'].unlink(missing_ok=True)
        rec['lock'].unlink(missing_ok=True)
        free_tokens += rec['assigned']
        if leaked > 0:
            log.write(f'{time.strftime("%F %T")} lease {name} reclaimed {rec["assigned"]} tokens ({leaked} leaked) on {reason}\n')

    def sync_pool(woken=False):
        nonlocal free_tokens, legacy_assigned, legacy_has_holders, legacy_idle_since, last_legacy_check
        now_t = time.monotonic()
        check_interval = min(INTERVAL, 1.0) if (active or legacy_has_holders) else INTERVAL
        if not ready or woken or (now_t - last_legacy_check >= check_interval):
            last_legacy_check = now_t
            legacy_has_holders = bool(holders(fifo, os.getpid()))
            if not legacy_has_holders:
                avail = drain(legacy_fd)
                leaked = max(0, legacy_assigned - avail)
                free_tokens += legacy_assigned
                legacy_assigned = 0
                legacy_idle_since = None
                if ready and leaked > 0:
                    log.write(f'{time.strftime("%F %T")} idle pool held {tokens - leaked} of {tokens} tokens; reset\n')
            elif not ready:
                # Adopting a live shared FIFO on startup: assume all tokens are owned by it
                # until unread bytes are drained or legacy clients exit.
                legacy_assigned = tokens
                free_tokens = 0

        try:
            entries = sorted(os.scandir(leases_dir), key=lambda e: e.name)
        except OSError:
            entries = []
        for entry in entries:
            if not entry.name.endswith('.fifo') or entry.name.startswith('.'):
                continue
            name = entry.name[:-5]
            if name in active:
                continue
            fifo_path = leases_dir / entry.name
            lock_path = leases_dir / f'{name}.lock'
            try:
                if not stat.S_ISFIFO(os.lstat(fifo_path).st_mode):
                    continue
                if lock_is_free(lock_path) and not holders(fifo_path, os.getpid()):
                    fifo_path.unlink(missing_ok=True)
                    lock_path.unlink(missing_ok=True)
                    continue
                fd = os.open(fifo_path, os.O_RDWR | os.O_NONBLOCK | os.O_CLOEXEC)
                drain(fd)
                active[name] = {
                    'fd': fd,
                    'fifo': fifo_path,
                    'lock': lock_path,
                    'assigned': 0,
                    'created': now_t,
                    'idle_since': None,
                }
            except OSError:
                continue

        for name in list(active):
            rec = active[name]
            if lock_is_free(rec['lock']):
                if rec['assigned'] > 0:
                    got = drain(rec['fd'], rec['assigned'])
                    if got:
                        rec['assigned'] -= got
                        free_tokens += got
                if not holders(rec['fifo'], os.getpid()):
                    close_lease(name, 'exit')

        for entry in entries:
            if entry.name.endswith('.lock') and not entry.name.startswith('.'):
                name = entry.name[:-5]
                if name not in active and not (leases_dir / f'{name}.fifo').exists():
                    if lock_is_free(leases_dir / entry.name):
                        (leases_dir / entry.name).unlink(missing_ok=True)

        # Absorb any pre-restart returned tokens that exceed tracked assignments.
        legacy_avail = fionread(legacy_fd)
        if legacy_avail > legacy_assigned:
            drain(legacy_fd, legacy_avail - legacy_assigned)
            legacy_avail = fionread(legacy_fd)
        for rec in active.values():
            avail = fionread(rec['fd'])
            if avail > rec['assigned']:
                drain(rec['fd'], avail - rec['assigned'])

        if not active:
            if free_tokens > 0:
                give = min(tokens - legacy_assigned, free_tokens)
                if give > 0:
                    try:
                        written = os.write(legacy_fd, b'+' * give)
                    except BlockingIOError:
                        written = 0
                    legacy_assigned += written
                    free_tokens -= written
            return

        legacy_in_use = max(0, legacy_assigned - legacy_avail)
        want_legacy = legacy_has_holders or (legacy_in_use > 0)
        if not want_legacy and legacy_avail > 0:
            got = drain(legacy_fd, min(legacy_avail, legacy_assigned))
            legacy_assigned -= got
            legacy_avail -= got
            free_tokens += got
            legacy_idle_since = None

        ordered = sorted(active.items(), key=lambda kv: (kv[1]['created'], kv[0]))
        consumers = (['__legacy__'] if want_legacy else []) + [name for name, _ in ordered]
        m = len(consumers)
        fair_map = {key: (tokens // m + (1 if idx < tokens % m else 0)) for idx, key in enumerate(consumers)}
        legacy_target = fair_map.get('__legacy__', 0)

        avail_map = {name: fionread(rec['fd']) for name, rec in ordered}
        if want_legacy and legacy_avail > 1:
            if legacy_idle_since is None:
                legacy_idle_since = now_t
        else:
            legacy_idle_since = None
        for name, rec in ordered:
            if avail_map[name] > 1:
                if rec['idle_since'] is None:
                    rec['idle_since'] = now_t
            else:
                rec['idle_since'] = None

        if legacy_assigned > legacy_target and legacy_avail > 0:
            got = drain(legacy_fd, min(legacy_avail, legacy_assigned - legacy_target))
            if got:
                legacy_assigned -= got
                legacy_avail -= got
                free_tokens += got
                if legacy_avail <= 1:
                    legacy_idle_since = None

        for name, rec in ordered:
            avail = avail_map[name]
            excess = rec['assigned'] - fair_map[name]
            if excess > 0 and avail > 0:
                got = drain(rec['fd'], min(avail, excess))
                if got:
                    rec['assigned'] -= got
                    avail_map[name] -= got
                    free_tokens += got
                    if avail_map[name] <= 1:
                        rec['idle_since'] = None

        hungry_leases = [name for name, _ in ordered if avail_map[name] == 0]
        legacy_hungry = want_legacy and legacy_avail == 0 and legacy_assigned < legacy_target
        if (hungry_leases or legacy_hungry) and free_tokens == 0:
            if want_legacy and legacy_avail > 1 and legacy_idle_since is not None and (now_t - legacy_idle_since) >= BORROW_GRACE:
                got = drain(legacy_fd, min(legacy_avail - 1, legacy_assigned))
                if got:
                    legacy_assigned -= got
                    legacy_avail -= got
                    legacy_idle_since = None
                    free_tokens += got
            for name, rec in ordered:
                avail = avail_map[name]
                if avail > 1 and rec['idle_since'] is not None and (now_t - rec['idle_since']) >= BORROW_GRACE:
                    got = drain(rec['fd'], avail - 1)
                    if got:
                        rec['assigned'] -= got
                        avail_map[name] -= got
                        rec['idle_since'] = None
                        free_tokens += got

        if free_tokens > 0 and legacy_hungry:
            give = min(legacy_target - legacy_assigned, free_tokens)
            if give > 0:
                try:
                    written = os.write(legacy_fd, b'+' * give)
                except BlockingIOError:
                    written = 0
                legacy_assigned += written
                legacy_avail += written
                free_tokens -= written

        if free_tokens > 0:
            for name in hungry_leases:
                if free_tokens <= 0:
                    break
                rec = active[name]
                need = fair_map[name] - rec['assigned']
                if need > 0:
                    give = min(need, free_tokens)
                    try:
                        written = os.write(rec['fd'], b'+' * give)
                    except BlockingIOError:
                        written = 0
                    rec['assigned'] += written
                    avail_map[name] += written
                    free_tokens -= written

        if free_tokens > 0 and hungry_leases:
            idx = 0
            while free_tokens > 0:
                name = hungry_leases[idx % len(hungry_leases)]
                rec = active[name]
                try:
                    written = os.write(rec['fd'], b'+')
                except BlockingIOError:
                    break
                if written == 0:
                    break
                rec['assigned'] += written
                free_tokens -= written
                idx += 1

        if free_tokens > 0 and not hungry_leases:
            if want_legacy and legacy_assigned < legacy_target:
                give = min(legacy_target - legacy_assigned, free_tokens)
                if give > 0:
                    try:
                        written = os.write(legacy_fd, b'+' * give)
                    except BlockingIOError:
                        written = 0
                    legacy_assigned += written
                    free_tokens -= written
            for name, rec in ordered:
                if free_tokens <= 0:
                    break
                target = tokens if m == 1 else fair_map[name]
                need = target - rec['assigned']
                if need > 0:
                    give = min(need, free_tokens)
                    try:
                        written = os.write(rec['fd'], b'+' * give)
                    except BlockingIOError:
                        written = 0
                    rec['assigned'] += written
                    free_tokens -= written

    try:
        woken = False
        while True:
            sync_pool(woken=woken)
            if not ready:
                (base / 'daemon.json').write_text(json.dumps({
                    'version': VERSION,
                    'pid': os.getpid(),
                    'tokens': tokens,
                    'fifo': str(fifo),
                    'leases': str(leases_dir),
                }) + '\n')
                ready = True
            timeout = ACTIVE_TICK if (active or legacy_has_holders) else min(INTERVAL, 1.0)
            readable, _, _ = select.select([wake_r], [], [], timeout)
            woken = bool(readable)
            if readable:
                drain(wake_r)
    finally:
        for name in list(active):
            rec = active.pop(name)
            try:
                os.close(rec['fd'])
            except OSError:
                pass
            if lock_is_free(rec['lock']) and not holders(rec['fifo'], os.getpid()):
                rec['fifo'].unlink(missing_ok=True)
                rec['lock'].unlink(missing_ok=True)
        os.close(legacy_fd)
        os.close(wake_r)
        os.close(wake_w)
        (base / 'daemon.json').unlink(missing_ok=True)


def launch(base, tokens):
    """Start the daemon outside the caller's process tree and cgroup, so ending
    an agent session or sandbox does not end the pool; fall back to a detached
    session where no user systemd manager is reachable."""
    command = [sys.executable, '-B', os.path.abspath(__file__), 'serve', '--tokens', str(tokens)]
    settings = {
        'MTG_ENGINE_JOBSERVER_DIR': str(base),
        'MTG_ENGINE_JOBSERVER_INTERVAL': str(INTERVAL),
        'MTG_ENGINE_JOBSERVER_TICK': str(ACTIVE_TICK),
        'MTG_ENGINE_JOBSERVER_BORROW_GRACE': str(BORROW_GRACE),
    }
    systemd = shutil.which('systemd-run')
    if systemd and not os.environ.get('MTG_ENGINE_JOBSERVER_NO_SYSTEMD'):
        unit = f"mtg-engine-jobserver-{hashlib.sha256(str(base).encode()).hexdigest()[:12]}"
        started = subprocess.run([systemd, '--user', '--quiet', '--collect', f'--unit={unit}', '--working-directory=/',
                                  *(f'--setenv={key}={value}' for key, value in settings.items()), *command],
                                 stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if started.returncode == 0:
            return
    subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     start_new_session=True, close_fds=True, cwd='/', env={**os.environ, **settings})


def has_active_clients(base, daemon_pid):
    """Whether any lease lock or shared-FIFO client is currently active."""
    leases_dir = base / 'leases'
    if leases_dir.is_dir():
        for entry in leases_dir.glob('*.lock'):
            if not entry.name.startswith('.') and not lock_is_free(entry):
                return True
    fifo = base / 'fifo'
    return fifo.exists() and bool(holders(fifo, daemon_pid))


def ensure(base, tokens):
    if any(character.isspace() for character in str(base)):
        raise SystemExit('the jobserver directory must not contain whitespace (CARGO_MAKEFLAGS is split on it)')
    state = read_state(base)
    if state and state.get('tokens') == tokens and state.get('version') == VERSION:
        wake_daemon(base)
        return state
    base.mkdir(parents=True, exist_ok=True)
    with open(base / 'start.lock', 'w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        state = read_state(base)
        if state and (state.get('tokens') != tokens or state.get('version') != VERSION):
            if has_active_clients(base, state['pid']):
                wake_daemon(base)
                return state
            stop(base)
            state = None
        if not state:
            fifo = base / 'fifo'
            if fifo.exists() and not stat.S_ISFIFO(fifo.lstat().st_mode):
                raise SystemExit(f'{fifo} exists and is not a FIFO')
            if not fifo.exists():
                os.mkfifo(fifo, 0o600)
            (base / 'leases').mkdir(parents=True, exist_ok=True)
            (base / 'daemon.json').unlink(missing_ok=True)
            launch(base, tokens)
            deadline = time.monotonic() + 5
            while not (state := read_state(base)):
                if time.monotonic() > deadline:
                    raise SystemExit('jobserver daemon did not start; see daemon.log')
                time.sleep(0.05)
    return state


def stop(base):
    state = read_state(base)
    if state:
        os.kill(state['pid'], signal.SIGTERM)
        for _ in range(100):
            if not read_state(base):
                break
            time.sleep(0.05)
    return state


def status_report(base):
    state = read_state(base)
    fifo = base / 'fifo'
    leases_dir = base / 'leases'
    leases = []
    if leases_dir.is_dir():
        for entry in sorted(leases_dir.glob('*.fifo')):
            name = entry.name[:-5]
            lock = leases_dir / f'{name}.lock'
            try:
                fd = os.open(entry, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
                try:
                    avail = fionread(fd)
                finally:
                    os.close(fd)
            except OSError:
                avail = None
            leases.append({
                'name': name,
                'active': not lock_is_free(lock),
                'available_tokens': avail,
                'holders': holders(entry, state['pid']) if state else [],
            })
    legacy_avail = None
    if fifo.exists():
        try:
            fd = os.open(fifo, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
            try:
                legacy_avail = fionread(fd)
            finally:
                os.close(fd)
        except OSError:
            pass
    return {
        'running': bool(state),
        **(state or {}),
        'available_tokens': legacy_avail,
        'clients': holders(fifo, state['pid']) if state else [],
        'leases': leases,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('ensure', help='start the pool if needed; print the CARGO_MAKEFLAGS value')
    commands.add_parser('status', help='print the pool as JSON')
    commands.add_parser('stop', help='stop the daemon (running builds keep their open FIFO)')
    serve_parser = commands.add_parser('serve', help=argparse.SUPPRESS)
    serve_parser.add_argument('--tokens', type=int, required=True)
    args = parser.parse_args()
    base = directory()
    if args.command == 'serve':
        serve(base, args.tokens)
    elif args.command == 'ensure':
        state = ensure(base, default_tokens())
        print(f"-j --jobserver-auth=fifo:{state['fifo']}")
    elif args.command == 'status':
        print(json.dumps(status_report(base), indent=2))
    else:
        print(json.dumps({'stopped': bool(stop(base))}))


if __name__ == '__main__':
    main()
