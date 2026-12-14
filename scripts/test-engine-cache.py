import fcntl
import importlib.util
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('cache', Path(__file__).with_name('engine-cache.py'))
cache = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cache)


def git(*args):
    subprocess.run(['git', *args], check=True, capture_output=True)


class CacheTests(unittest.TestCase):
    def test_each_worktree_selects_its_own_target_without_rustc(self):
        # Only the worktree's top level is consulted; toolchains share Cargo's own
        # per-rustc metadata hashing inside one target.
        with patch.object(cache.subprocess, 'check_output', side_effect=['/worktree-a\n', '/worktree-b\n', '/worktree-a\n']) as calls:
            first = cache.cache_path(Path('/worktree-a/sub'), {})
            self.assertEqual(Path('/worktree-a/target/engine'), first)
            self.assertNotEqual(first, cache.cache_path(Path('/worktree-b'), {}))
            self.assertEqual(first, cache.cache_path(Path('/worktree-a'), {}))
        self.assertTrue(all(call.args[0][:2] == ['git', '-C'] for call in calls.call_args_list))

    def test_budget_failure_outside_the_owned_cache_preserves_executable(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / 'mtg-sim'
            binary.write_bytes(b'preserved executable')
            (Path(tmp) / 'CACHEDIR.TAG').write_text('Signature: 8a477f597d28d172789f06886806bc55\n')
            env = {'CARGO_TARGET_DIR': tmp, 'ENGINE_CACHE_MAX_GIB': '0', 'ENGINE_CACHE_MIN_FREE_GIB': '0',
                   'MTG_ENGINE_LOCK_DIR': str(Path(tmp) / 'locks')}
            self.assertTrue(cache.status(environ=env)['errors'])
            # A tagged directory that is not this checkout's target/engine is never evicted.
            self.assertIn('not this checkout', cache.check(environ=env)['errors'][-1])
            self.assertEqual(binary.read_bytes(), b'preserved executable')
            env['ENGINE_CACHE_MAX_GIB'] = 'nan'
            with self.assertRaises(ValueError):
                cache.status(environ=env)

    def cargo_target(self, tmp):
        root = Path(tmp)
        repo = root / 'worktree'
        git('init', '-q', str(repo))
        target = repo / 'target/engine'
        (target / 'debug/incremental/mtg_core-1').mkdir(parents=True)
        (target / 'debug/incremental/mtg_core-1/s.bin').write_bytes(b'x' * 65536)
        (target / 'debug/deps').mkdir()
        (target / 'debug/deps/mtg-sim').write_bytes(b'x' * 65536)
        (target / 'release/incremental').mkdir(parents=True)
        (target / 'release/mtg-sim').write_bytes(b'x' * 65536)
        (target / 'x86_64-unknown-linux-gnu/release/deps').mkdir(parents=True)
        (target / 'x86_64-unknown-linux-gnu/release/incremental').mkdir()
        (target / 'CACHEDIR.TAG').write_text('Signature: 8a477f597d28d172789f06886806bc55\n')
        evidence = repo / 'generated/receipt.json'
        evidence.parent.mkdir(parents=True)
        evidence.write_text('keep')
        env = {'CARGO_TARGET_DIR': str(target), 'ENGINE_CACHE_MIN_FREE_GIB': '0',
               'MTG_ENGINE_LOCK_DIR': str(root / 'locks'), 'ENGINE_CACHE_SEED': '0'}
        return repo, target, evidence, env

    def test_over_budget_check_evicts_in_stages_inside_the_owned_target_only(self):
        storage = cache.storage_module()
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, evidence, env = self.cargo_target(tmp)
            total = storage.usage(target)
            # Profiles the gate does not use go first; the gate's incremental state stays.
            env['ENGINE_CACHE_MAX_GIB'] = str((total - storage.usage(target / 'release') // 2) / cache.GIB)
            report = cache.check(repo, env)
            self.assertEqual([], report['errors'])
            self.assertEqual({'non-gate-profiles'}, {row['stage'] for row in report['evicted']})
            self.assertFalse((target / 'release').exists())
            self.assertFalse((target / 'x86_64-unknown-linux-gnu').exists())
            self.assertTrue((target / 'debug/incremental/mtg_core-1/s.bin').exists())
            # Next, incremental state; executables stay.
            incremental = storage.usage(target / 'debug/incremental')
            env['ENGINE_CACHE_MAX_GIB'] = str((storage.usage(target) - incremental // 2) / cache.GIB)
            report = cache.check(repo, env)
            self.assertEqual([], report['errors'])
            self.assertEqual({'incremental'}, {row['stage'] for row in report['evicted']})
            self.assertFalse((target / 'debug/incremental').exists())
            self.assertTrue((target / 'debug/deps/mtg-sim').exists())
            # Finally the whole target resets; the cache tag and siblings remain.
            env['ENGINE_CACHE_MAX_GIB'] = '0'
            report = cache.check(repo, env)
            self.assertEqual([], report['errors'])
            self.assertEqual(['CACHEDIR.TAG'], [entry.name for entry in target.iterdir()])
            self.assertEqual('keep', evidence.read_text())

    def test_check_never_evicts_while_a_cargo_builds_in_the_target(self):
        def listing(target):
            return sorted(str(p.relative_to(target)) for p in target.rglob('*') if not p.name.startswith('.cargo-'))
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_MAX_GIB'] = '0'
            # A bare cargo or rust-analyzer holds no engine lock, only its build directory's
            # .cargo-lock; one just starting has the lock file but no fingerprints yet.
            (target / 'starting').mkdir()
            for held in ('debug', 'x86_64-unknown-linux-gnu/release', 'starting'):
                before = listing(target)
                with (target / held / '.cargo-lock').open('a') as running:
                    fcntl.flock(running, fcntl.LOCK_EX)
                    report = cache.check(repo, env)
                self.assertIn(f'Cargo is building in {held}; nothing evicted', report['errors'])
                self.assertNotIn('evicted', report)
                self.assertEqual(before, listing(target))
            # Once Cargo is done, the same check evicts.
            self.assertEqual([], cache.check(repo, env)['errors'])
            self.assertEqual(['CACHEDIR.TAG'], [entry.name for entry in target.iterdir()])

    def test_unowned_targets_are_never_evicted(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, evidence, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_MAX_GIB'] = '0'
            elsewhere = []
            # A tagged cache under generated/, in external evidence, or a symlink to the real target.
            for path in (repo / 'generated/cache', Path(tmp) / 'evidence/cache'):
                (path / 'debug').mkdir(parents=True)
                (path / 'debug/keep').write_bytes(b'x' * 8192)
                (path / 'CACHEDIR.TAG').write_text('Signature: 8a477f597d28d172789f06886806bc55\n')
                elsewhere.append(path)
            link = Path(tmp) / 'link'
            link.symlink_to(target, target_is_directory=True)
            for path in [*elsewhere, link]:
                report = cache.check(repo, {**env, 'CARGO_TARGET_DIR': str(path)})
                self.assertIn('not this checkout', report['errors'][-1], path)
            for path in elsewhere:
                self.assertTrue((path / 'debug/keep').exists())
            # A symlinked ancestor below the checkout root (target -> elsewhere) refuses too.
            moved = Path(tmp) / 'moved-target'
            (repo / 'target').rename(moved)
            (repo / 'target').symlink_to(moved, target_is_directory=True)
            self.assertIn('not this checkout', cache.check(repo, env)['errors'][-1])
            self.assertTrue((moved / 'engine/debug/incremental').exists())
            self.assertEqual('keep', evidence.read_text())

    def test_inherited_descriptor_must_already_hold_the_exclusive_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_MAX_GIB'] = '0'
            lock = cache.lock_path(target, env)
            lock.parent.mkdir(parents=True)
            lock.write_text('')
            with lock.open('a') as idle:
                # An idle description would merely acquire a fresh lock: refused.
                report = cache.check(repo, {**env, 'MTG_ENGINE_LOCK_FD': str(idle.fileno())})
                self.assertIn('lock is busy', report['errors'][-1])
                # A shared-only holder does not prove exclusive ownership.
                fcntl.flock(idle, fcntl.LOCK_SH)
                report = cache.check(repo, {**env, 'MTG_ENGINE_LOCK_FD': str(idle.fileno())})
                self.assertIn('lock is busy', report['errors'][-1])
            self.assertTrue((target / 'debug/incremental').exists())

    def test_eviction_requires_a_verified_held_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_MAX_GIB'] = '0'
            lock = cache.lock_path(target, env)
            lock.parent.mkdir(parents=True)
            other = Path(tmp) / 'other.lock'
            other.write_text('')
            with lock.open('a') as holder, lock.open('a') as stranger, other.open('a') as wrong:
                fcntl.flock(holder, fcntl.LOCK_EX)
                # Busy without an inherited descriptor; an inherited descriptor of
                # another file, a garbage value, or an unlocked description of the
                # lock while someone else holds it are all refused.
                for extra in ({}, {'MTG_ENGINE_LOCK_FD': str(wrong.fileno())}, {'MTG_ENGINE_LOCK_FD': 'x'},
                              {'MTG_ENGINE_LOCK_FD': str(stranger.fileno())}):
                    report = cache.check(repo, {**env, **extra})
                    self.assertIn('lock is busy', report['errors'][-1], extra)
                self.assertTrue((target / 'debug/incremental').exists())
                # The description that holds the lock is verified and may evict.
                self.assertEqual([], cache.check(repo, {**env, 'MTG_ENGINE_LOCK_FD': str(holder.fileno())})['errors'])
            self.assertFalse((target / 'debug').exists())
            (target / 'debug').mkdir()
            (target / 'debug/x').write_bytes(b'x' * 65536)
            # With the lock idle, check takes it itself.
            self.assertEqual([], cache.check(repo, env)['errors'])
            self.assertFalse((target / 'debug').exists())

    # Post-build pruning and idle eviction.
    HOUR_NS = 3600 * 10 ** 9

    def unit(self, build, package, digest, kind, outputs, used_ns, target=1):
        """A Cargo unit: .fingerprint/<package>-<digest>/<kind>{,.json} plus outputs."""
        fingerprint = build / '.fingerprint' / f'{package}-{digest}'
        fingerprint.mkdir(parents=True)
        (fingerprint / kind).write_text(digest)
        (fingerprint / f'{kind}.json').write_text(json.dumps({'target': target, 'path': 7, 'compile_kind': 0,
                                                              'features': f'["{digest}"]', 'profile': 3}))
        for output in outputs:
            path = build / output.format(h=digest)
            path.parent.mkdir(parents=True, exist_ok=True)
            if output.endswith('/'):
                (path / 'out').mkdir(parents=True)
                (path / 'out/generated.rs').write_bytes(b'x' * 4096)
            else:
                path.write_bytes(b'x' * 4096)
        os.utime(fingerprint / kind, ns=(used_ns, used_ns))
        return fingerprint

    def test_prune_drops_superseded_and_unused_units_and_keeps_live_variants(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, evidence, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_IDLE_MINUTES'] = '0'
            build, now, hour = target / 'debug', cache.time.time_ns(), self.HOUR_NS
            lib = ['deps/libmtg_core-{h}.rlib', 'deps/libmtg_core-{h}.rmeta', 'deps/libmtg_core-{h}.d']
            old = self.unit(build, 'mtg-core', 'a' * 16, 'lib-mtg_core', lib, now - 10 * hour)
            new = self.unit(build, 'mtg-core', 'b' * 16, 'lib-mtg_core', lib, now - 1 * hour)
            # A `-p` feature variant used within the stale window stays beside it.
            variant = self.unit(build, 'mtg-core', 'c' * 16, 'lib-mtg_core', lib, now - 2 * hour)
            # A check-mode unit (rmeta only) has another identity: no newer sibling.
            check = self.unit(build, 'mtg-core', 'd' * 16, 'lib-mtg_core', ['deps/libmtg_core-{h}.rmeta'], now - 10 * hour)
            unused = self.unit(build, 'mtg-core', 'e' * 16, 'test-integration-test-rules', ['deps/rules-{h}'], now - 8 * 24 * hour)
            script_old = self.unit(build, 'mtg-core', 'f' * 16, 'run-build-script-build-script-build', ['build/mtg-core-{h}/'], now - 9 * hour)
            script_new = self.unit(build, 'mtg-core', '0' * 16, 'run-build-script-build-script-build', ['build/mtg-core-{h}/'], now)
            orphan = build / 'deps/libforeign-1111111111111111.rlib'
            orphan.write_bytes(b'x' * 4096)
            report = cache.prune(repo, env, now_ns=now)
            self.assertEqual([], report['errors'])
            self.assertEqual({f'debug/.fingerprint/mtg-core-{"a" * 16}': 'superseded',
                              f'debug/.fingerprint/mtg-core-{"e" * 16}': 'unused',
                              f'debug/.fingerprint/mtg-core-{"f" * 16}': 'superseded'},
                             {row['path']: row['reason'] for row in report['removed']})
            for gone in (old, unused, script_old, build / f'deps/libmtg_core-{"a" * 16}.rlib',
                         build / f'deps/libmtg_core-{"a" * 16}.d', build / f'deps/rules-{"e" * 16}', build / f'build/mtg-core-{"f" * 16}'):
                self.assertFalse(gone.exists(), gone)
            for kept in (new, variant, check, script_new, orphan, build / f'deps/libmtg_core-{"c" * 16}.rlib',
                         build / f'build/mtg-core-{"0" * 16}/out/generated.rs', target / 'debug/deps/mtg-sim'):
                self.assertTrue(kept.exists(), kept)
            self.assertGreater(report['freed_bytes'], 0)
            self.assertEqual('keep', evidence.read_text())
            # Arming keeps atime as the last use and mtime unchanged, and bumps ctime.
            usage = os.stat(new / 'lib-mtg_core')
            self.assertEqual((now - hour, now - hour), (usage.st_atime_ns, usage.st_mtime_ns))
            self.assertGreater(usage.st_ctime_ns, usage.st_atime_ns)
            # Without atime (noatime mount) no use is recorded: every unit stays.
            os.utime(new / 'lib-mtg_core', ns=(now - 30 * 24 * hour,) * 2)
            flags = os.statvfs(target)
            with patch.object(cache.os, 'fstatvfs', return_value=type('V', (), {'f_flag': flags.f_flag | os.ST_NOATIME})()):
                report = cache.prune(repo, env, now_ns=now)
            self.assertEqual([], report['removed'])
            self.assertTrue(new.exists())

    def test_prune_and_idle_wait_for_cargo_and_never_touch_unowned_targets(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            env['ENGINE_CACHE_IDLE_MINUTES'] = '0'
            crate = target / 'debug/incremental/mtg_core-2'
            for name in ('s-hoq1-aa-svh1', 's-hoq2-bb-svh2'):
                (crate / name).mkdir(parents=True)
            # A running Cargo holds .cargo-lock shared: nothing in debug/ is touched.
            with (target / 'debug/.cargo-lock').open('a') as running:
                fcntl.flock(running, fcntl.LOCK_SH)
                report = cache.prune(repo, env)
                self.assertIn('debug', report['busy'])
                self.assertEqual(2, len(list(crate.iterdir())))
                report = cache.idle(repo, env, now=True)
                self.assertIn('debug', report['busy'])
                self.assertTrue((target / 'debug/incremental').exists())
                # Other build directories are still handled.
                self.assertEqual(['release/incremental', 'x86_64-unknown-linux-gnu/release/incremental'],
                                 [row['path'] for row in report['removed']])
            # Elsewhere tagged caches and a busy target lock are skipped.
            other = Path(tmp) / 'elsewhere'
            (other / 'debug/incremental/x-1').mkdir(parents=True)
            (other / 'CACHEDIR.TAG').write_text('Signature: 8a477f597d28d172789f06886806bc55\n')
            for action in (cache.prune, lambda *a: cache.idle(*a, now=True)):
                self.assertIn('not this checkout', action(repo, {**env, 'CARGO_TARGET_DIR': str(other)})['skipped'])
            self.assertTrue((other / 'debug/incremental/x-1').exists())
            lock = cache.lock_path(target, env)
            with lock.open('a') as holder:
                fcntl.flock(holder, fcntl.LOCK_EX)
                self.assertIn('lock is busy', cache.idle(repo, env, now=True)['skipped'])
            self.assertTrue((target / 'debug/incremental').exists())

    def test_reaper_is_detached_single_and_evicts_once_quiet(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            env = {**env, 'ENGINE_CACHE_IDLE_MINUTES': '60', 'MTG_ENGINE_LOCK_FD': '9', 'HOME': tmp, 'PATH': os.environ['PATH']}
            self.assertEqual('disabled', cache.spawn_reaper(repo, {**env, 'ENGINE_CACHE_IDLE_MINUTES': '0'}))
            with patch.object(cache.shutil, 'which', return_value=None), patch.object(cache, 'toplevel', return_value=repo), \
                    patch.object(cache.subprocess, 'Popen') as popen:
                self.assertIn('new session', cache.spawn_reaper(repo, env))
            kwargs = popen.call_args.kwargs
            self.assertTrue(kwargs['start_new_session'])
            self.assertNotIn('MTG_ENGINE_LOCK_FD', kwargs['env'])
            self.assertNotIn('pass_fds', kwargs)
            with patch.object(cache.shutil, 'which', return_value='/usr/bin/systemd-run'), patch.object(cache, 'toplevel', return_value=repo), \
                    patch.object(cache.subprocess, 'run', return_value=subprocess.CompletedProcess([], 0)) as run:
                self.assertIn('mtg-engine-reap-', cache.spawn_reaper(repo, {**env, 'XDG_RUNTIME_DIR': tmp}))
                # The user manager may have another HOME: the caller's lock directory is passed.
                unset = {key: value for key, value in env.items() if key != 'MTG_ENGINE_LOCK_DIR'}
                cache.spawn_reaper(repo, {**unset, 'XDG_RUNTIME_DIR': tmp})
            self.assertEqual(['--user', '--quiet', '--collect'], run.call_args.args[0][1:4])
            self.assertIn(f'--setenv=MTG_ENGINE_LOCK_DIR={cache.lock_directory(unset)}', run.call_args.args[0])
            # The reaper itself: busy while another runs; evicts once quiet, then exits.
            reaper = cache.reaper_lock(cache.lock_path(target, env))
            reaper.parent.mkdir(parents=True, exist_ok=True)
            with reaper.open('a') as other:
                fcntl.flock(other, fcntl.LOCK_EX)
                self.assertEqual('running', cache.reap(repo, env))
                self.assertEqual('running', cache.spawn_reaper(repo, env))
            quiet = cache.time.time_ns() - 2 * self.HOUR_NS
            for build in ('debug', 'release', 'x86_64-unknown-linux-gnu/release'):
                for directory in [*(target / build / 'incremental').iterdir(), target / build / 'incremental']:
                    os.utime(directory, ns=(quiet, quiet))
            clean = {key: value for key, value in env.items() if key != 'MTG_ENGINE_LOCK_FD'}
            with patch.object(cache.time, 'sleep') as sleep:
                # A bounded run: the reaper never loops past its limit.
                self.assertEqual('nothing to evict', cache.reap(repo, {**clean, 'CARGO_TARGET_DIR': '/ignored'}, limit_s=5))
            self.assertFalse((target / 'debug/incremental').exists())
            self.assertFalse((target / 'release/incremental').exists())
            self.assertTrue((target / 'debug/deps/mtg-sim').exists())
            self.assertTrue(sleep.called)

    LOCK = ('[[package]]\nname = "mtg-core"\nversion = "0.1.0"\n\n'
            '[[package]]\nname = "serde"\nversion = "1.0.0"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n')

    def seeded_checkout(self, tmp, name):
        repo = Path(tmp) / name
        git('init', '-q', str(repo))
        (repo / 'crates/core').mkdir(parents=True)
        (repo / 'Cargo.toml').write_text('[workspace]\nmembers = ["crates/core"]\n')
        (repo / 'crates/core/Cargo.toml').write_text('[package]\nname = "mtg-core"\n')
        (repo / 'Cargo.lock').write_text(self.LOCK)
        (repo / 'rust-toolchain.toml').write_text('[toolchain]\nchannel = "1.99.0"\n')
        env = {'ENGINE_CACHE_MIN_FREE_GIB': '0', 'ENGINE_CACHE_IDLE_MINUTES': '0', 'HOME': tmp,
               'MTG_ENGINE_LOCK_DIR': str(Path(tmp) / 'locks'), 'ENGINE_CACHE_SEED_DIR': str(Path(tmp) / 'seed')}
        return repo, repo / 'target/engine', env

    def test_seed_links_rename_replaced_outputs_and_copies_files_cargo_rewrites(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, env = self.seeded_checkout(tmp, 'first')
            build, now, hour = target / 'debug', cache.time.time_ns(), self.HOUR_NS
            (target / 'debug').mkdir(parents=True)
            (target / 'CACHEDIR.TAG').write_bytes(cache.CARGO_TAG_TEXT)
            lib = ['deps/libserde-{h}.rlib', 'deps/libserde-{h}.rmeta', 'deps/libserde-{h}.d']
            serde = self.unit(build, 'serde', 'a' * 16, 'lib-serde', lib, now - hour)
            (serde / 'dep-lib-serde').write_text('dep-info')
            os.utime(serde / 'dep-lib-serde', ns=(now - 3 * hour,) * 2)
            self.unit(build, 'serde', 'b' * 16, 'run-build-script-build-script-build', ['build/serde-{h}/'], now - hour)
            core = self.unit(build, 'mtg-core', 'c' * 16, 'lib-mtg_core', ['deps/libmtg_core-{h}.rlib'], now - hour)
            # A path package outside the workspace (a tool building in this target) is never shared.
            self.unit(build, 'rulestxn-split', 'd' * 16, 'lib-rulestxn_split', ['deps/librulestxn_split-{h}.rlib'], now - hour)
            report = cache.prune(repo, env, now_ns=now)
            self.assertEqual(2, report['seed']['published_units'], report['seed'])
            generation = Path(tmp) / 'seed' / report['seed']['key'] / 'debug'
            self.assertEqual(sorted([f'serde-{"a" * 16}', f'serde-{"b" * 16}']), sorted(p.name for p in generation.iterdir()))
            rlib = build / f'deps/libserde-{"a" * 16}.rlib'
            seeded = generation / f'serde-{"a" * 16}/deps/libserde-{"a" * 16}.rlib'
            self.assertTrue(os.path.samefile(rlib, seeded))
            # rustc refuses to replace a read-only output when Cargo rebuilds a unit under its hash.
            self.assertTrue(os.stat(rlib).st_mode & stat.S_IWUSR, 'linked outputs keep their mode')
            # Files Cargo or rustc rewrite in place are private copies.
            self.assertFalse(os.path.samefile(build / f'deps/libserde-{"a" * 16}.d',
                                              generation / f'serde-{"a" * 16}/deps/libserde-{"a" * 16}.d'))
            self.assertFalse(os.path.samefile(serde / 'lib-serde', generation / f'serde-{"a" * 16}/fingerprint/lib-serde'))
            self.assertTrue((generation / f'serde-{"b" * 16}/build/serde-{"b" * 16}/out/generated.rs').is_file())
            self.assertTrue(core.exists())
            # A fresh checkout with the same inputs is seeded before its first build.
            other, fresh, other_env = self.seeded_checkout(tmp, 'second')
            report = cache.check(other, other_env)
            self.assertEqual([], report['errors'])
            self.assertIn('seeded 2 units', report['seed'])
            self.assertEqual(cache.CARGO_TAG_TEXT, (fresh / 'CACHEDIR.TAG').read_bytes())
            copy = fresh / f'debug/deps/libserde-{"a" * 16}.rlib'
            self.assertTrue(os.path.samefile(copy, seeded))
            dep_info = fresh / f'debug/.fingerprint/serde-{"a" * 16}/dep-lib-serde'
            self.assertEqual(now - 3 * hour, os.stat(dep_info).st_mtime_ns, 'Cargo compares dep-info mtimes')
            self.assertGreaterEqual(os.stat(fresh / f'debug/.fingerprint/serde-{"a" * 16}/lib-serde').st_atime_ns, now)
            self.assertTrue((fresh / f'debug/build/serde-{"b" * 16}/out/generated.rs').is_file())
            self.assertFalse((fresh / f'debug/.fingerprint/mtg-core-{"c" * 16}').exists())
            self.assertEqual('target already built', cache.check(other, other_env)['seed'])
            # A rebuild replaces the output by rename: the shared seed file is untouched.
            replacement = fresh / 'debug/deps/new.rlib'
            replacement.write_bytes(b'rebuilt')
            replacement.rename(copy)
            self.assertEqual(b'x' * 4096, seeded.read_bytes())
            # A dependent of that rebuilt unit stays out (rustc would see another SVH: E0460);
            # a dependent of a unit still shared with the seed goes in.
            value = lambda digest: int.from_bytes(bytes.fromhex(digest), 'little')
            for digest, dependency, target_id in (('e' * 16, 'a' * 16, 2), ('f' * 16, 'b' * 16, 3)):
                unit = self.unit(fresh / 'debug', 'serde', digest, 'lib-serde', ['deps/libserde-{h}.rlib'], now, target_id)
                info = json.loads((unit / 'lib-serde.json').read_text())
                (unit / 'lib-serde.json').write_text(json.dumps({**info, 'deps': [[0, 'serde', False, value(dependency)]]}))
            self.assertEqual(1, cache.prune(other, other_env, now_ns=now)['seed']['published_units'])
            self.assertEqual(sorted(f'serde-{c * 16}' for c in 'abf'), sorted(p.name for p in generation.iterdir()))
            # Other inputs select another generation; only the newest `keep` survive,
            # and none is retired while another worktree reads the seed.
            (repo / 'Cargo.lock').write_text(self.LOCK + '# changed\n')
            with (Path(tmp) / 'seed' / cache.SEED_TAG).open() as reader:
                fcntl.flock(reader, fcntl.LOCK_SH)
                report = cache.prune(repo, {**env, 'ENGINE_CACHE_SEED_KEEP': '1'}, now_ns=now)
            self.assertEqual(2, report['seed']['published_units'])
            self.assertEqual('skipped: the seed is in use', report['seed']['retired_generations'])
            self.assertTrue(generation.exists())
            report = cache.prune(repo, {**env, 'ENGINE_CACHE_SEED_KEEP': '1'}, now_ns=now)
            self.assertEqual([generation.parent.name], report['seed']['retired_generations'])
            self.assertFalse(generation.exists())
            self.assertTrue(os.path.samefile(copy.with_name(f'libserde-{"a" * 16}.rmeta'),
                                             build / f'deps/libserde-{"a" * 16}.rmeta'), 'worktree links outlive their generation')
            self.assertEqual(1, len(cache.seed_report({**env})['generations']))
            self.assertEqual('disabled', cache.prune(repo, {**env, 'ENGINE_CACHE_SEED': '0'}, now_ns=now)['seed'])
            # A seed root without its tag is never written or deleted in.
            (Path(tmp) / 'seed' / cache.SEED_TAG).unlink()
            descriptor = os.open(target, os.O_RDONLY | os.O_DIRECTORY)
            try:
                with self.assertRaises(cache.Refused):
                    cache.open_seed(Path(tmp) / 'seed', descriptor, False, repo, env)
            finally:
                os.close(descriptor)

    def test_evict_drops_superseded_units_before_live_incremental(self):
        storage = cache.storage_module()
        with tempfile.TemporaryDirectory() as tmp:
            repo, target, _, env = self.cargo_target(tmp)
            for stale in ('release', 'x86_64-unknown-linux-gnu'):
                for p in sorted((target / stale).rglob('*'), reverse=True):
                    p.unlink() if p.is_file() else p.rmdir()
                (target / stale).rmdir()
            now = __import__('time').time_ns() - 60 * cache.SECOND_NS
            build = target / 'debug'
            old = self.unit(build, 'mtg-core', '1' * 16, 'lib-mtg_core', ['deps/libmtg_core-{h}.rlib'], now - 10 * cache.SECOND_NS)
            (build / f'deps/libmtg_core-{"1" * 16}.rlib').write_bytes(b'x' * (256 * 1024))
            new = self.unit(build, 'mtg-core', '2' * 16, 'lib-mtg_core', ['deps/libmtg_core-{h}.rlib'], now)
            env['ENGINE_CACHE_MAX_GIB'] = str((storage.usage(target) - 128 * 1024) / cache.GIB)
            report = cache.check(repo, env)
            self.assertEqual([], report['errors'])
            self.assertEqual({'superseded'}, {row['stage'] for row in report['evicted']})
            self.assertFalse(old.exists())
            self.assertTrue(new.exists())
            self.assertTrue((target / 'debug/incremental/mtg_core-1/s.bin').exists())

if __name__ == '__main__':
    unittest.main()
