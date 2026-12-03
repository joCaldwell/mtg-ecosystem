#!/usr/bin/env python3
"""Select, inspect and bound per-worktree Cargo caches and their native locks.

`check` admits a native command. When the target exceeds its budget it evicts
inside that target only, while holding the target's lock: incremental state
first, then profile directories the gate does not use, then the whole target.
`prune` runs after each build: it drops superseded rustc sessions and Cargo
units. `idle` evicts incremental state once no compile has started for
ENGINE_CACHE_IDLE_MINUTES; `reap` is the background waiter that prune starts.
Only the checkout's own target/engine is touched, and only while its lock is
verifiably held. A target is a reproducible cache: nothing may reference a file
inside it, and generated/ output and external evidence are never touched."""
import argparse
import contextlib
import fcntl
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import time

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
GIB = 1024 ** 3
# Inside the worktree: removing the checkout reclaims it and no cache is shared.
DEFAULT_TARGET = Path('target/engine')
DEFAULT_MAX_GIB = '16'
# The single debug/test profile directory every gate command shares.
GATE_PROFILE = 'debug'


def digest(value):
    return hashlib.sha256(value.encode()).hexdigest()[:16]


def toplevel(root=ROOT):
    return Path(subprocess.check_output(['git', '-C', str(root), 'rev-parse', '--show-toplevel'], text=True).strip())


def cache_path(root=ROOT, environ=None):
    env = os.environ if environ is None else environ
    if env.get('CARGO_TARGET_DIR'):
        return Path(os.path.abspath(Path(env['CARGO_TARGET_DIR']).expanduser()))
    return (toplevel(root) / DEFAULT_TARGET).absolute()


def lock_directory(environ=None):
    env = os.environ if environ is None else environ
    if env.get('MTG_ENGINE_LOCK_DIR'):
        return Path(os.path.abspath(Path(env['MTG_ENGINE_LOCK_DIR']).expanduser()))
    return Path.home() / '.local/share/mtg-ecosystem/engine-verification/locks'


def lock_path(target, environ=None):
    """One advisory lock per canonical target: aliases of one cache share it."""
    return lock_directory(environ) / f'cargo-{digest(str(Path(target).resolve()))}.lock'


def worktree_lock(worktree, environ=None):
    """Lock of a worktree's default target, independent of CARGO_TARGET_DIR."""
    env = {key: value for key, value in (os.environ if environ is None else environ).items() if key != 'CARGO_TARGET_DIR'}
    return lock_path(cache_path(worktree, env), env)


def lock_state(filename):
    """Probe without creating: idle, busy or absent (never used)."""
    try:
        descriptor = os.open(filename, os.O_RDONLY | os.O_NOFOLLOW)
    except FileNotFoundError:
        return 'absent'
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return 'idle'
    except BlockingIOError:
        return 'busy'
    finally:
        os.close(descriptor)


def gib_setting(env, name, default):
    value = float(env.get(name, default))
    if not math.isfinite(value) or value < 0:
        raise ValueError(f'{name} must be a finite nonnegative GiB value')
    return int(value * GIB)


def storage_module():
    # Reuse the read-only allocated-byte walker; it never follows symlinks.
    spec = importlib.util.spec_from_file_location('engine_storage', ROOT / 'scripts/engine-storage.py')
    storage = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(storage)
    return storage


def status(root=ROOT, environ=None):
    env = os.environ if environ is None else environ
    path = cache_path(root, env)
    storage = storage_module()
    ancestor = path
    while not ancestor.exists():
        ancestor = ancestor.parent
    used = storage.usage(path.resolve()) if path.exists() else 0
    free = shutil.disk_usage(ancestor).free
    maximum = gib_setting(env, 'ENGINE_CACHE_MAX_GIB', DEFAULT_MAX_GIB)
    minimum = gib_setting(env, 'ENGINE_CACHE_MIN_FREE_GIB', '16')
    errors = []
    if path.exists() and not path.is_dir():
        errors.append('CARGO_TARGET_DIR exists but is not a directory')
    if used > maximum:
        errors.append('cache exceeds ENGINE_CACHE_MAX_GIB; run check under the target lock to evict it')
    if free < minimum:
        errors.append('free disk below ENGINE_CACHE_MIN_FREE_GIB; reclaim reviewed disposable output before compiling')
    lock = lock_path(path, env)
    # The launcher exports its selection; only a different path is an override.
    explicit = bool(env.get('CARGO_TARGET_DIR')) and path != cache_path(root, {})
    return {'target_dir': str(path), 'explicit_target': explicit,
            'lock': str(lock), 'lock_state': lock_state(lock),
            'allocated_bytes': used, 'filesystem_free_bytes': free, 'maximum_bytes': maximum,
            'minimum_free_bytes': minimum, 'incremental': env.get('CARGO_INCREMENTAL', 'profile default'),
            'build_jobs': env.get('CARGO_BUILD_JOBS') or ('shared jobserver' if env.get('CARGO_MAKEFLAGS') else 'cargo default'),
            'idle_eviction_minutes': number_setting(env, 'ENGINE_CACHE_IDLE_MINUTES', DEFAULT_IDLE_MINUTES),
            'reaper': {'busy': 'running', 'idle': 'stopped', 'absent': 'never started'}[lock_state(reaper_lock(lock))],
            'errors': errors, 'policy': 'over budget, check evicts within this target under its lock; nothing outside it is touched'}


CARGO_TAG = b'Signature: 8a477f597d28d172789f06886806bc55'
DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC


class Refused(Exception):
    """Eviction cannot proceed safely; nothing has been deleted."""


def open_owned_target(root, target, lock):
    """Pin this checkout's own target/engine as a directory descriptor.

    Ownership is positive: the configured path must be exactly
    `<checkout>/target/engine`; `target` and `engine` are opened with
    O_NOFOLLOW relative to the checkout, CACHEDIR.TAG must be a regular file
    (opened without following links) carrying Cargo's signature, and the lock
    must lie strictly outside the target. Every later read or delete is
    relative to the returned descriptor, so a swapped path cannot redirect it."""
    top = Path(os.path.abspath(toplevel(root)))
    expected = top / DEFAULT_TARGET
    if Path(os.path.abspath(Path(target))) != expected:
        raise Refused("target is not this checkout's own target/engine")
    # Every component from / is opened without following a link.
    descriptor = os.open('/', DIRECTORY)
    try:
        for part in expected.parts[1:]:
            try:
                child = os.open(part, DIRECTORY, dir_fd=descriptor)
            except OSError as error:
                raise Refused(f'{part}/ on the target path is missing, not a directory or a symlink') from error
            os.close(descriptor)
            descriptor = child
        try:
            # O_NONBLOCK: a FIFO tag can never block while the lock is held.
            tag = os.open('CACHEDIR.TAG', os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC,
                          dir_fd=descriptor)
        except OSError as error:
            raise Refused('CACHEDIR.TAG is missing or a symlink') from error
        try:
            if not stat.S_ISREG(os.fstat(tag).st_mode) or not os.read(tag, 64).startswith(CARGO_TAG):
                raise Refused('CACHEDIR.TAG is not a regular Cargo cache tag')
        finally:
            os.close(tag)
        pinned = os.path.realpath(f'/proc/self/fd/{descriptor}')
        for path in (os.path.realpath(lock), os.path.realpath(Path(lock).parent)):
            if path == pinned or path.startswith(pinned + os.sep):
                raise Refused('the target lock lies inside the target; refusing to delete it')
        return descriptor
    except BaseException:
        os.close(descriptor)
        raise


def entries(descriptor):
    """(name, is_real_directory) of a directory, never following links."""
    with os.scandir(descriptor) as listing:
        return sorted((entry.name, entry.is_dir(follow_symlinks=False)) for entry in listing)


def usage_at(descriptor, seen=None):
    """Allocated bytes below a pinned directory, without following links and
    counting each hard-linked inode once (as engine-storage.py usage does)."""
    seen = set() if seen is None else seen
    info = os.fstat(descriptor)
    if (info.st_dev, info.st_ino) in seen:
        return 0
    seen.add((info.st_dev, info.st_ino))
    total = info.st_blocks * 512
    for name, is_directory in entries(descriptor):
        if is_directory:
            child = os.open(name, DIRECTORY, dir_fd=descriptor)
            try:
                total += usage_at(child, seen)
            finally:
                os.close(child)
        else:
            info = os.stat(name, dir_fd=descriptor, follow_symlinks=False)
            if (info.st_dev, info.st_ino) not in seen:
                seen.add((info.st_dev, info.st_ino))
                total += info.st_blocks * 512
    return total


def remove_at(parent, name):
    """Delete parent/name; links are unlinked, never followed. Returns the
    allocated bytes freed: a file still linked elsewhere frees nothing."""
    info = os.stat(name, dir_fd=parent, follow_symlinks=False)
    if stat.S_ISDIR(info.st_mode):
        freed = info.st_blocks * 512
        child = os.open(name, DIRECTORY, dir_fd=parent)
        try:
            for entry, _ in entries(child):
                freed += remove_at(child, entry)
        finally:
            os.close(child)
        os.rmdir(name, dir_fd=parent)
        return freed
    os.unlink(name, dir_fd=parent)
    return info.st_blocks * 512 if info.st_nlink == 1 else 0


def has_directory(descriptor, *parts):
    """Whether descriptor/parts... is a real directory, one O_NOFOLLOW step at a time."""
    current = os.dup(descriptor)
    try:
        for part in parts:
            try:
                child = os.open(part, DIRECTORY, dir_fd=current)
            except OSError:
                return False
            os.close(current)
            current = child
        return True
    finally:
        os.close(current)


def eviction_stages(target):
    """Relative candidate paths in eviction order, from the pinned target."""
    profiles = [name for name, is_directory in entries(target) if is_directory]
    nested = []
    for profile in profiles:
        child = os.open(profile, DIRECTORY, dir_fd=target)
        try:
            nested += [(profile, name) for name, is_directory in entries(child)
                       if is_directory and has_directory(child, name, 'deps')]
        finally:
            os.close(child)
    incremental = [(*path, 'incremental') for path in [(name,) for name in profiles] + nested
                   if has_directory(target, *path, 'incremental')]
    stale = [(name,) for name in profiles if name != GATE_PROFILE]
    everything = [(name,) for name, _ in entries(target) if name != 'CACHEDIR.TAG']
    return [('incremental', incremental), ('non-gate-profiles', stale), ('target-reset', everything)]


def open_relative(target, path):
    """Directory descriptor of target/path, one O_NOFOLLOW step at a time."""
    current = os.dup(target)
    try:
        for part in path:
            child = os.open(part, DIRECTORY, dir_fd=current)
            os.close(current)
            current = child
        return current
    except BaseException:
        os.close(current)
        raise


def remove_relative(target, path):
    parent = open_relative(target, path[:-1])
    try:
        return remove_at(parent, path[-1])
    finally:
        os.close(parent)


def evict(target, maximum):
    """Shrink the pinned target below maximum in stages; returns removed paths."""
    removed = []
    for index in range(3):
        if usage_at(target) <= maximum:
            break
        # Each stage lists what remains after the previous one.
        stage, candidates = eviction_stages(target)[index]
        for path in candidates:
            if any(part in ('', '.', '..') or os.sep in part for part in path):
                raise Refused(f'unsafe eviction candidate {path}')
            remove_relative(target, path)
            removed.append({'stage': stage, 'path': '/'.join(path)})
    return removed


def holds_exclusive_flock(descriptor, inode):
    """Whether this exact open file description holds an exclusive flock on
    inode, read from /proc/self/fdinfo without acquiring anything. Linux lists
    the description's locks as `lock: N: FLOCK ADVISORY WRITE <pid>
    <maj>:<min>:<ino> 0 EOF` (device numbers in hex). The pid may be the
    parent that took it, so it is not compared. Unreadable means no."""
    try:
        with open(f'/proc/self/fdinfo/{descriptor}') as info:
            lines = info.read().splitlines()
    except OSError:
        return False
    wanted = (os.major(inode.st_dev), os.minor(inode.st_dev), inode.st_ino)
    for line in lines:
        fields = line.split()
        if not fields or fields[0] != 'lock:' or '->' in fields:
            continue
        try:
            kind, _, mode, _, device = fields[2:7]
            major, minor, ino = device.split(':')
            found = (int(major, 16), int(minor, 16), int(ino))
        except ValueError:
            continue
        if kind == 'FLOCK' and mode == 'WRITE' and found == wanted:
            return True
    return False


@contextlib.contextmanager
def held_lock(lock, environ):
    """Yield whether this process verifiably holds the target's exclusive lock.

    A runner that holds it passes its descriptor's number in MTG_ENGINE_LOCK_FD.
    That descriptor must be the canonical lock inode, and /proc/self/fdinfo must
    show its own open file description holding an exclusive FLOCK on that
    inode; nothing here locks an inherited descriptor, so an idle, shared-only
    or contended descriptor can never turn into a fresh lock. Without one, this
    call takes the lock itself without waiting. Every failure fails closed."""
    try:
        canonical = os.lstat(lock)
    except FileNotFoundError:
        canonical = None
    if canonical is not None and not stat.S_ISREG(canonical.st_mode):
        yield False
        return
    inherited = environ.get('MTG_ENGINE_LOCK_FD')
    if inherited is not None:
        try:
            descriptor = int(inherited)
            held = os.fstat(descriptor)
        except (ValueError, OSError):
            yield False
            return
        yield (canonical is not None
               and (held.st_dev, held.st_ino) == (canonical.st_dev, canonical.st_ino)
               and holds_exclusive_flock(descriptor, canonical))
        return
    lock.parent.mkdir(parents=True, exist_ok=True)
    with lock.open('a') as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            yield False
            return
        yield True


def check(root=ROOT, environ=None):
    """Admit a native command; evict an over-budget target under its lock.

    The eviction decision uses the size measured through the pinned target
    descriptor, under the verified lock. The unlocked path-based status only
    reports, and may admit without eviction when another owner holds the lock."""
    env = os.environ if environ is None else environ
    report = status(root, env)
    maximum = report['maximum_bytes']
    budget_error = lambda error: 'ENGINE_CACHE_MAX_GIB' in error
    lock = Path(report['lock'])
    with held_lock(lock, env) as owned:
        if not owned:
            if env.get('MTG_ENGINE_LOCK_FD') is not None or report['allocated_bytes'] > maximum:
                report['errors'].append('target lock is busy or the inherited MTG_ENGINE_LOCK_FD does not hold it; nothing evicted')
            return report
        try:
            target = open_owned_target(root, report['target_dir'], lock)
        except Refused as error:
            if report['allocated_bytes'] > maximum:
                report['errors'].append(f"not this checkout's own Cargo cache: {error}; nothing evicted")
            return report
        try:
            pinned = usage_at(target)
            report['pinned_allocated_bytes'] = pinned
            if pinned <= maximum:
                report['errors'] = [e for e in report['errors'] if not budget_error(e)]
                return report
            removed = evict(target, maximum)
        finally:
            os.close(target)
    after = status(root, env)
    if any(row['stage'] == 'target-reset' for row in removed):
        # An emptied target holds only its tag: the budget cannot go lower.
        after['errors'] = [e for e in after['errors'] if not budget_error(e)]
    after['evicted'] = removed
    after['allocated_before_bytes'] = pinned
    return after


# Post-build pruning and idle eviction work like eviction: only in this
# checkout's own pinned target/engine, only while holding the target lock, and
# per build directory only while also holding Cargo's own locks there, so no
# Cargo-driven rustc can be reading or writing what they remove. Everything
# removed is a cache: the worst case of a wrong guess is one rebuild.

SECOND_NS = 10 ** 9
HOUR = 3600
DEFAULT_IDLE_MINUTES = '60'
DEFAULT_STALE_HOURS = '6'
DEFAULT_UNUSED_DAYS = '7'
# Cargo 1.99 flocks these in each build directory (debug/, release/) while it
# builds there; it opens them with create, so creating one here is harmless.
CARGO_LOCKS = ('.cargo-lock', '.cargo-build-lock', '.cargo-artifact-lock')
UNIT_DIRECTORY = re.compile(r'^(?P<package>.+)-(?P<hash>[0-9a-f]{16})$')
# deps/ and examples/ outputs carry the unit hash as -C extra-filename.
UNIT_FILE = re.compile(r'^.+-(?P<hash>[0-9a-f]{16})(?P<extension>\..*)?$')
# rustc incremental session directories: s-<time>-<random>-<svh|working>.
SESSION = re.compile(r'^s-(?P<time>[0-9a-z]+)-(?P<random>[0-9a-z]+)-(?P<state>[0-9a-z]+)$')


def number_setting(env, name, default):
    value = float(env.get(name, default))
    if not math.isfinite(value) or value < 0:
        raise ValueError(f'{name} must be a finite nonnegative number')
    return value


def build_directories(target):
    """Relative Cargo build directories: <profile> or <triple>/<profile>."""
    found = []
    for name, is_directory in entries(target):
        if not is_directory:
            continue
        if any(has_directory(target, name, part) for part in ('.fingerprint', 'incremental')):
            found.append((name,))
            continue
        child = os.open(name, DIRECTORY, dir_fd=target)
        try:
            found += [(name, nested) for nested, is_nested in entries(child)
                      if is_nested and any(has_directory(child, nested, part) for part in ('.fingerprint', 'incremental'))]
        finally:
            os.close(child)
    return found


@contextlib.contextmanager
def cargo_locks(build):
    """Take Cargo's own locks of one build directory without waiting; yields
    whether all are held. A running Cargo holds them, and a Cargo that starts
    meanwhile waits until they are released."""
    held = []
    try:
        for name in CARGO_LOCKS:
            descriptor = os.open(name, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC,
                                 0o644, dir_fd=build)
            held.append(descriptor)
            if not stat.S_ISREG(os.fstat(descriptor).st_mode):
                yield False
                return
            try:
                fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                yield False
                return
        yield True
    finally:
        for descriptor in held:
            os.close(descriptor)


def read_small(directory, name, limit=1 << 20):
    descriptor = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC, dir_fd=directory)
    try:
        if not stat.S_ISREG(os.fstat(descriptor).st_mode):
            raise OSError(f'{name} is not a regular file')
        return os.read(descriptor, limit)
    finally:
        os.close(descriptor)


def prune_sessions(build, now_ns, stale_ns):
    """Drop superseded rustc incremental sessions and stale crate directories.

    rustc starts each compile from a crate directory's newest finalized
    session and deletes the older ones itself on its next compile, so until
    then a previous session doubles the directory. Working sessions belong to
    a compile and are never touched. A crate directory with no session
    started for stale_ns (a superseded unit, or one only a gate phase uses)
    goes whole; its next compile is non-incremental."""
    removed, freed = 0, 0
    if not has_directory(build, 'incremental'):
        return removed, freed
    incremental = os.open('incremental', DIRECTORY, dir_fd=build)
    try:
        for crate, is_directory in entries(incremental):
            if not is_directory:
                continue
            if now_ns - os.stat(crate, dir_fd=incremental, follow_symlinks=False).st_mtime_ns > stale_ns:
                freed += remove_at(incremental, crate)
                removed += 1
                continue
            directory = os.open(crate, DIRECTORY, dir_fd=incremental)
            try:
                finalized = sorted((int(match['time'], 36), name, match) for name, is_session in entries(directory)
                                   if is_session and (match := SESSION.match(name)) and match['state'] != 'working')
                for _, name, match in finalized[:-1]:
                    freed += remove_at(directory, name)
                    with contextlib.suppress(FileNotFoundError):
                        freed += remove_at(directory, f"s-{match['time']}-{match['random']}.lock")
                    removed += 1
            finally:
                os.close(directory)
    finally:
        os.close(incremental)
    return removed, freed


def unit_outputs(build):
    """{unit hash: [(directory, name)]}: hash-named deps/ and examples/
    outputs, and build/<package>-<hash> script directories."""
    outputs = {}
    for directory, pattern in (('deps', UNIT_FILE), ('examples', UNIT_FILE), ('build', UNIT_DIRECTORY)):
        if not has_directory(build, directory):
            continue
        descriptor = os.open(directory, DIRECTORY, dir_fd=build)
        try:
            for name, _ in entries(descriptor):
                match = pattern.match(name)
                if match:
                    outputs.setdefault(match['hash'], []).append((directory, name))
        finally:
            os.close(descriptor)
    return outputs


def units(build, outputs):
    """Fingerprinted units of one build directory with identity and last use.

    A unit's directory is .fingerprint/<package>-<hash>, holding one hash file
    named after its kind and target (lib-mtg_core, test-integration-test-rules)
    and that file's .json. Identity is what survives a rebuild with new
    inputs: package, kind, target, source path, compile kind and output
    shape (rmeta-only check, rlib+rmeta build, executable); features,
    dependencies, profile, flags and rustc are what supersede. Cargo reads
    the hash file on every freshness check, so its atime (or its mtime when
    rewritten) is the unit's last use. Unrecognised layouts are skipped."""
    rows = []
    if not has_directory(build, '.fingerprint'):
        return rows
    fingerprints = os.open('.fingerprint', DIRECTORY, dir_fd=build)
    try:
        for name, is_directory in entries(fingerprints):
            match = UNIT_DIRECTORY.match(name)
            if not is_directory or not match:
                continue
            directory = os.open(name, DIRECTORY, dir_fd=fingerprints)
            try:
                files = {entry for entry, is_child in entries(directory) if not is_child}
                kinds = [entry for entry in files if entry + '.json' in files]
                if len(kinds) != 1:
                    continue
                kind = kinds[0]
                try:
                    info = json.loads(read_small(directory, kind + '.json'))
                    usage = os.stat(kind, dir_fd=directory, follow_symlinks=False)
                except (OSError, ValueError):
                    continue
                if not isinstance(info, dict) or not stat.S_ISREG(usage.st_mode):
                    continue
                shape = sorted({UNIT_FILE.match(output)['extension'] or '' for folder, output in outputs.get(match['hash'], [])
                                if folder != 'build'} - {'.d'})
                identity = json.dumps([match['package'], kind, info.get('target'), info.get('path'),
                                       info.get('compile_kind'), shape], sort_keys=True)
                rows.append({'unit': name, 'hash': match['hash'], 'kind': kind, 'identity': identity,
                             'used_ns': max(usage.st_atime_ns, usage.st_mtime_ns), 'mtime_ns': usage.st_mtime_ns})
            finally:
                os.close(directory)
    finally:
        os.close(fingerprints)
    return rows


def stale_units(rows, now_ns, stale_ns, unused_ns):
    """Units to drop: superseded (a same-identity unit was used more recently
    and this one not for stale_ns) or unused for unused_ns. A live variant,
    such as a `-p` feature set beside the workspace one, keeps its files while
    either is used within stale_ns."""
    newest = {}
    for row in rows:
        newest[row['identity']] = max(newest.get(row['identity'], 0), row['used_ns'])
    for row in rows:
        quiet = now_ns - row['used_ns']
        if quiet > unused_ns:
            yield row, 'unused'
        elif quiet > stale_ns and row['used_ns'] < newest[row['identity']]:
            yield row, 'superseded'


def remove_unit(build, row, outputs):
    """Fingerprint first: if anything below fails, Cargo sees no fingerprint
    and rebuilds the unit instead of trusting partial outputs."""
    freed = remove_relative(build, ('.fingerprint', row['unit']))
    for folder, name in outputs.get(row['hash'], []):
        with contextlib.suppress(FileNotFoundError):
            freed += remove_relative(build, (folder, name))
    return freed


def arm_usage(build, rows):
    """Keep atime the last use (it never moves back) and bump ctime, so under
    relatime the next read records itself; mtime, which Cargo compares, is
    unchanged. Emulates nightly Cargo's -Z mtime-on-use without writing."""
    if not rows:
        return
    fingerprints = os.open('.fingerprint', DIRECTORY, dir_fd=build)
    try:
        for row in rows:
            with contextlib.suppress(OSError):
                directory = os.open(row['unit'], DIRECTORY, dir_fd=fingerprints)
                try:
                    os.utime(row['kind'], ns=(row['used_ns'], row['mtime_ns']), dir_fd=directory, follow_symlinks=False)
                finally:
                    os.close(directory)
    finally:
        os.close(fingerprints)


def owned_target_report(root, env, action):
    path = cache_path(root, env)
    return {'action': action, 'target_dir': str(path), 'lock': str(lock_path(path, env)),
            'removed': [], 'freed_bytes': 0, 'busy': [], 'skipped': None, 'errors': []}


def prune(root=ROOT, environ=None, now_ns=None):
    """After a build: drop superseded incremental sessions and units."""
    env = os.environ if environ is None else environ
    now_ns = time.time_ns() if now_ns is None else now_ns
    stale_ns = int(number_setting(env, 'ENGINE_CACHE_STALE_HOURS', DEFAULT_STALE_HOURS) * HOUR * SECOND_NS)
    unused_ns = int(number_setting(env, 'ENGINE_CACHE_UNUSED_DAYS', DEFAULT_UNUSED_DAYS) * 24 * HOUR * SECOND_NS)
    report = owned_target_report(root, env, 'prune')
    lock = Path(report['lock'])
    incremental = False
    with held_lock(lock, env) as owned:
        if not owned:
            report['skipped'] = 'target lock is busy or the inherited MTG_ENGINE_LOCK_FD does not hold it'
            return report
        try:
            target = open_owned_target(root, report['target_dir'], lock)
        except Refused as error:
            report['skipped'] = f"not this checkout's own Cargo cache: {error}"
            return report
        try:
            # Without atime there is no record of use: keep every unit.
            tracked = not os.fstatvfs(target).f_flag & os.ST_NOATIME
            report['usage_tracking'] = 'atime' if tracked else 'off (noatime mount): units kept'
            for path in build_directories(target):
                build = open_relative(target, path)
                try:
                    with cargo_locks(build) as free:
                        if not free:
                            report['busy'].append('/'.join(path))
                            continue
                        sessions, freed = prune_sessions(build, now_ns, stale_ns)
                        report['removed_sessions'] = report.get('removed_sessions', 0) + sessions
                        report['freed_bytes'] += freed
                        if tracked:
                            outputs = unit_outputs(build)
                            rows = units(build, outputs)
                            dropped = set()
                            for row, reason in stale_units(rows, now_ns, stale_ns, unused_ns):
                                try:
                                    report['freed_bytes'] += remove_unit(build, row, outputs)
                                except OSError as error:
                                    report['errors'].append(f"{'/'.join(path)}/.fingerprint/{row['unit']}: {error}")
                                dropped.add(row['unit'])
                                report['removed'].append({'path': '/'.join((*path, '.fingerprint', row['unit'])), 'reason': reason})
                            arm_usage(build, [row for row in rows if row['unit'] not in dropped])
                        incremental = incremental or has_directory(build, 'incremental')
                finally:
                    os.close(build)
        finally:
            os.close(target)
    if incremental:
        report['reaper'] = spawn_reaper(root, env)
    return report


def incremental_activity_at(build):
    """Newest start of a rustc session in build/incremental: rustc creates a
    session directory inside its crate directory on every compile."""
    directory = os.open('incremental', DIRECTORY, dir_fd=build)
    try:
        return max([os.fstat(directory).st_mtime_ns] +
                   [os.stat(name, dir_fd=directory, follow_symlinks=False).st_mtime_ns
                    for name, is_directory in entries(directory) if is_directory])
    finally:
        os.close(directory)


def incremental_activity(target):
    """Newest session start under any build directory, or None without one."""
    times = []
    for path in build_directories(target):
        if has_directory(target, *path, 'incremental'):
            build = open_relative(target, path)
            try:
                times.append(incremental_activity_at(build))
            finally:
                os.close(build)
    return max(times, default=None)


def idle(root=ROOT, environ=None, now=False, now_ns=None):
    """Evict incremental/ once no rustc session started there for
    ENGINE_CACHE_IDLE_MINUTES (0 disables; now=True ignores the wait).
    The first edit after that compiles the edited crates non-incrementally."""
    env = os.environ if environ is None else environ
    now_ns = time.time_ns() if now_ns is None else now_ns
    minutes = number_setting(env, 'ENGINE_CACHE_IDLE_MINUTES', DEFAULT_IDLE_MINUTES)
    report = owned_target_report(root, env, 'idle')
    lock = Path(report['lock'])
    if not now and not minutes:
        report['skipped'] = 'ENGINE_CACHE_IDLE_MINUTES=0 disables idle eviction'
        return report
    with held_lock(lock, env) as owned:
        if not owned:
            report['skipped'] = 'target lock is busy or the inherited MTG_ENGINE_LOCK_FD does not hold it'
            return report
        try:
            target = open_owned_target(root, report['target_dir'], lock)
        except Refused as error:
            report['skipped'] = f"not this checkout's own Cargo cache: {error}"
            return report
        try:
            for path in build_directories(target):
                if not has_directory(target, *path, 'incremental'):
                    continue
                build = open_relative(target, path)
                try:
                    with cargo_locks(build) as free:
                        if not free:
                            report['busy'].append('/'.join(path))
                            continue
                        # Decided under Cargo's locks: no session can start meanwhile.
                        last = incremental_activity_at(build)
                        if not now and now_ns - last < minutes * 60 * SECOND_NS:
                            report['active'] = report.get('active', []) + ['/'.join(path)]
                            continue
                        report['freed_bytes'] += remove_at(build, 'incremental')
                        report['removed'].append({'path': '/'.join((*path, 'incremental')), 'reason': 'idle'})
                finally:
                    os.close(build)
        finally:
            os.close(target)
    return report


def reaper_lock(lock):
    return Path(lock).with_suffix('.reaper')


def spawn_reaper(root, env):
    """Start this target's idle reaper unless it runs or is disabled.

    Agents run in systemd scopes that are stopped with them, so the reaper is
    a transient `systemd-run --user` service when available (visible as
    mtg-engine-reap-<digest>), else a new session that may die with the
    caller's scope. It inherits no descriptor, so never the target lock."""
    minutes = number_setting(env, 'ENGINE_CACHE_IDLE_MINUTES', DEFAULT_IDLE_MINUTES)
    if not minutes:
        return 'disabled'
    target = cache_path(root, env)
    if lock_state(reaper_lock(lock_path(target, env))) == 'busy':
        return 'running'
    checkout = toplevel(root)
    command = [sys.executable, '-B', str(Path(__file__).resolve()), 'reap']
    keep = {key: env[key] for key in ('MTG_ENGINE_LOCK_DIR', 'ENGINE_CACHE_IDLE_MINUTES') if env.get(key)}
    quiet = {'stdin': subprocess.DEVNULL, 'stdout': subprocess.DEVNULL, 'stderr': subprocess.DEVNULL}
    systemd = shutil.which('systemd-run')
    if systemd and env.get('XDG_RUNTIME_DIR'):
        unit = f'mtg-engine-reap-{digest(str(target.resolve()))}'
        with contextlib.suppress(OSError, subprocess.TimeoutExpired):
            if subprocess.run([systemd, '--user', '--quiet', '--collect', f'--unit={unit}',
                               f'--working-directory={checkout}', *[f'--setenv={key}={value}' for key, value in keep.items()],
                               *command], timeout=10, **quiet).returncode == 0:
                return f'started {unit}.service'
    base = {key: env[key] for key in ('HOME', 'PATH', 'XDG_CACHE_HOME') if env.get(key)}
    subprocess.Popen(command, cwd=checkout, env={**base, **keep}, start_new_session=True, **quiet)
    return 'started in a new session'


def reap(root=ROOT, environ=None, limit_s=7 * 24 * HOUR):
    """Sleep until this checkout's target has had no rustc session for
    ENGINE_CACHE_IDLE_MINUTES, evict incremental/, and exit. One per target
    (reaper lock); exits when nothing is left, the checkout or target is
    gone, or after limit_s, so a reaper never outlives its use."""
    env = {key: value for key, value in (os.environ if environ is None else environ).items() if key != 'CARGO_TARGET_DIR'}
    minutes = number_setting(env, 'ENGINE_CACHE_IDLE_MINUTES', DEFAULT_IDLE_MINUTES)
    if not minutes:
        return 'disabled'
    target_path = cache_path(root, env)
    lock = lock_path(target_path, env)
    reaper = reaper_lock(lock)
    reaper.parent.mkdir(parents=True, exist_ok=True)
    with reaper.open('a') as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return 'running'
        deadline = time.monotonic() + limit_s
        while time.monotonic() < deadline:
            try:
                target = open_owned_target(root, target_path, lock)
            except (Refused, OSError, subprocess.CalledProcessError):
                return 'target gone'
            try:
                last = incremental_activity(target)
            finally:
                os.close(target)
            if last is None:
                return 'nothing to evict'
            wait = (last + minutes * 60 * SECOND_NS - time.time_ns()) / SECOND_NS
            if wait <= 0:
                idle(root, env)
                wait = 60
            time.sleep(min(max(wait, 1), HOUR))
    return 'time limit'


def listing(root=ROOT, environ=None):
    """Read-only per-worktree visibility: default target size and lock state."""
    env = {key: value for key, value in (os.environ if environ is None else environ).items() if key != 'CARGO_TARGET_DIR'}
    storage = storage_module()
    rows = []
    for worktree in storage.worktrees(root):
        target = worktree / DEFAULT_TARGET
        lock = lock_path(target, env)
        state = lock_state(lock)
        if target.is_dir() and not target.is_symlink() or state != 'absent':
            rows.append({'worktree': str(worktree), 'target_dir': str(target), 'lock_state': state,
                         'allocated_bytes': storage.usage(target) if target.is_dir() and not target.is_symlink() else 0})
    cache_home = Path(env.get('XDG_CACHE_HOME', str(Path.home() / '.cache'))).expanduser()
    legacy = [{'target_dir': str(entry), 'allocated_bytes': storage.usage(entry)}
              for entry in sorted((cache_home / 'mtg-ecosystem/cargo').glob('*/*')) if entry.is_dir() and not entry.is_symlink()]
    legacy_lock = Path.home() / '.local/share/mtg-ecosystem/engine-verification/cargo.lock'
    return {'worktrees': sorted(rows, key=lambda row: -row['allocated_bytes']),
            'total_bytes': sum(row['allocated_bytes'] for row in rows),
            'legacy_shared_caches': legacy, 'legacy_shared_lock_state': lock_state(legacy_lock),
            'note': 'Legacy shared caches and the legacy global lock are no longer selected by default; review ownership before reclaiming.'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=['path', 'lock', 'status', 'check', 'list', 'prune', 'idle', 'reap'])
    parser.add_argument('--now', action='store_true', help='idle: evict incremental/ without waiting')
    args = parser.parse_args()
    try:
        if args.command in ('prune', 'idle'):
            report = prune() if args.command == 'prune' else idle(now=args.now)
            print(json.dumps(report, indent=2))
            return bool(report['errors'])
        if args.command == 'reap':
            print(reap())
            return 0
        if args.command == 'path':
            print(cache_path())
            return 0
        if args.command == 'lock':
            print(lock_path(cache_path()))
            return 0
        if args.command == 'list':
            print(json.dumps(listing(), indent=2))
            return 0
        report = check() if args.command == 'check' else status()
        print(json.dumps(report, indent=2))
        return bool(report['errors']) if args.command == 'check' else 0
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'Engine cache: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
