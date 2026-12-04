#!/usr/bin/env python3
"""Share one machine-wide pool of Cargo job tokens across every worktree.

`ensure` starts the pool when absent and prints the CARGO_MAKEFLAGS value that
makes Cargo, rustc and build scripts take tokens from it (GNU make's named-pipe
jobserver protocol, which Cargo and rustc read from CARGO_MAKEFLAGS:
https://www.gnu.org/software/make/manual/html_node/POSIX-Jobserver.html and
https://doc.rust-lang.org/cargo/reference/environment-variables.html).
A lone build then uses the whole pool, and concurrent builds share it, so the
machine-wide count of compiler jobs, and with it peak memory, stays bounded.
Each client also runs one job on its implicit token.

The pool is a FIFO held open by one small daemon. A client killed while holding
tokens never returns them, so whenever no other process has the FIFO open the
daemon drains it and writes the configured count back; a new daemon fills it at
start. The daemon runs as a transient systemd user unit when possible, so it
outlives the agent session that started it. `status` reports the
pool, `stop` ends the daemon. MTG_ENGINE_JOBSERVER_DIR selects the directory and
MTG_ENGINE_JOBSERVER_TOKENS the size (default: half the CPUs, the total that
two concurrent jobs-8 builds used on 32 threads/30 GiB)."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import stat
import subprocess
import sys
import time

sys.dont_write_bytecode = True

INTERVAL = float(os.environ.get('MTG_ENGINE_JOBSERVER_INTERVAL', '10'))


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


def drain(fd):
    count = 0
    while True:
        try:
            chunk = os.read(fd, 4096)
        except BlockingIOError:
            return count
        if not chunk:
            return count
        count += len(chunk)


def serve(base, tokens):
    fifo = base / 'fifo'
    # Read-write keeps the pipe alive between clients without blocking on open.
    fd = os.open(fifo, os.O_RDWR | os.O_NONBLOCK | os.O_CLOEXEC)
    log = open(base / 'daemon.log', 'a', buffering=1)

    def finish(*_):
        raise SystemExit(0)
    signal.signal(signal.SIGTERM, finish)
    signal.signal(signal.SIGINT, finish)
    ready = False
    try:
        while True:
            # Fill at start even with clients open: a FIFO that lost every
            # opener lost its tokens, and its clients would otherwise run on
            # implicit tokens until the machine idles. Any oversubscription
            # from tokens still in flight ends at the next idle reset.
            if not ready or not holders(fifo, os.getpid()):
                available = drain(fd)
                os.write(fd, b'+' * tokens)
                if ready and available != tokens:
                    log.write(f'{time.strftime("%F %T")} idle pool held {available} of {tokens} tokens; reset\n')
            if not ready:
                (base / 'daemon.json').write_text(json.dumps({'pid': os.getpid(), 'tokens': tokens, 'fifo': str(fifo)}) + '\n')
                ready = True
            time.sleep(INTERVAL)
    finally:
        (base / 'daemon.json').unlink(missing_ok=True)


def launch(base, tokens):
    """Start the daemon outside the caller's process tree and cgroup, so ending
    an agent session or sandbox does not end the pool; fall back to a detached
    session where no user systemd manager is reachable."""
    command = [sys.executable, '-B', os.path.abspath(__file__), 'serve', '--tokens', str(tokens)]
    settings = {'MTG_ENGINE_JOBSERVER_DIR': str(base), 'MTG_ENGINE_JOBSERVER_INTERVAL': str(INTERVAL)}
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


def ensure(base, tokens):
    if any(character.isspace() for character in str(base)):
        raise SystemExit('the jobserver directory must not contain whitespace (CARGO_MAKEFLAGS is split on it)')
    state = read_state(base)
    if state and state['tokens'] == tokens:
        return state
    base.mkdir(parents=True, exist_ok=True)
    with open(base / 'start.lock', 'w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        state = read_state(base)
        if state and state['tokens'] != tokens:
            stop(base)
            state = None
        if not state:
            fifo = base / 'fifo'
            if fifo.exists() and not stat.S_ISFIFO(fifo.lstat().st_mode):
                raise SystemExit(f'{fifo} exists and is not a FIFO')
            if not fifo.exists():
                os.mkfifo(fifo, 0o600)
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
        state = read_state(base)
        fifo = base / 'fifo'
        print(json.dumps({'running': bool(state), **(state or {}),
                          'clients': holders(fifo, state['pid']) if state else []}, indent=2))
    else:
        print(json.dumps({'stopped': bool(stop(base))}))


if __name__ == '__main__':
    main()
