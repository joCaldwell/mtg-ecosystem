// Build and publish the `multiverse-server` download (docs/self-hosted-server.md).
//
//   npm run engine:bin-fill -- [--commit REV]
//   npm run engine:frames -- [--commit REV] [--scenario FILE] --out DIR
//   sh scripts/engine-env.sh node scripts/server-release.mjs build [--commit REV] [--out DIR] [--unpack-to DIR]
//   sh scripts/engine-env.sh node scripts/server-release.mjs publish --out DIR
//   sh scripts/engine-env.sh node scripts/server-release.mjs ship [--commit REV] [--dry-run] [--skip-witness]
//
// `build` checks out REV (default HEAD) into a persistent clean worktree at
// BUILD_ROOT/source (preserving unchanged file mtimes for incremental Cargo
// builds, with an exact-input engine binary cache), reuses lockfile-keyed
// hard-linked node_modules and cached SDK/Node runtimes, bundles the server
// and automated seats with esbuild, bundles the bulk card catalog (built by
// mtg-sim from the registered archive, cached per engine input), and writes
// multiverse-server-linux-x64.tar.gz, playable.json (the Oracle IDs the
// release plays, for the site), build.json, SHA256SUMS and release.json to DIR
// (default generated/server-release/<commit>). `publish` reads build.json from inside
// the archive, refuses an unapproved or non-newer build, creates the GitHub
// release `server-<commit12>` and writes packages/game/server/release.json.
// `ship` builds, witnesses in parallel with the pre-promotion snapshot and
// draft GitHub release upload, commits the approval on top of the shipped
// commit, merges it to release and to main, waits for Railway, and verifies
// /api/health + protocol hash. A non-dry-run ship holds SHIP_LOCK (flock), as
// scripts/ship-watch.sh does.
import { execFile, execFileSync, spawn, spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { chmodSync, closeSync, constants, cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { schemaSha256 } from '../packages/game-server/sdk/scripts/protocol-schema.mjs';

const repo = fileURLToPath(new URL('../', import.meta.url));
const REPOSITORY = 'joCaldwell/mtg-ecosystem';
const ASSET = 'multiverse-server-linux-x64.tar.gz';
const NODE = { version: '26.11.1', input: 'node-v26.11.1-linux-x64.tar.gz', url: 'https://nodejs.org/dist/v26.11.1/node-v26.11.1-linux-x64.tar.gz' };
const PROFILE = 'commander-dynamic';
const PLAYABLE = 'playable.json';
// Fixed paths keep esbuild output and Cargo fingerprints stable across builds.
const BUILD_ROOT = process.env.MULTIVERSE_SERVER_BUILD_ROOT || '/var/tmp/multiverse-server-build';
const CACHE_ROOT = join(BUILD_ROOT, 'cache');
const STATE_ROOT = join(homedir(), '.local/share/mtg-ecosystem/agent-state/self-hosted-server');
const SHIP_LOCK = join(homedir(), '.local/share/mtg-ecosystem/agent-state/coordinator/ship.lock');
const RAILWAY = ['--project', '2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8', '--environment', 'production', '--service', 'deck-builder'];
const SITE = 'https://deck-builder-production-00d7.up.railway.app';
const RAILWAY_KEY = join(homedir(), '.ssh/training_app_railway_setup');
const QUALIFIED = /^const approvedServerBuilds: readonly ServerBuildIdentity\[\] = \[(?:\]|[\s\S]*?\n\]);$/m;
const SCHEMA = 'packages/game-server/sdk/schema/protocol.schema.json';
const RELEASE_JSON = 'packages/game/server/release.json';
const QUALIFICATION_TS = 'packages/game/web/src/session/qualification.ts';
const DOCKER_PATHS = [
  'package.json', 'package-lock.json', 'tsconfig.base.json', '.dockerignore',
  'packages/deck-builder', 'packages/multiverse', 'packages/game-ui', 'packages/game',
  'packages/game-server/sdk', 'packages/game-server/tools',
];
const CATALOG_INPUT_PATHS = [
  'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml',
  'packages/game-engine/crates', 'packages/game-engine/tests/fixtures',
];
const ENGINE_INPUT_PATHS = [
  ...CATALOG_INPUT_PATHS,
  'packages/game-server/Cargo.toml', 'packages/game-server/build.rs', 'packages/game-server/src',
  'packages/game-server/tools/pool-symbols.json',
  'packages/game-server/tools/client-artifacts.ts', 'packages/game-server/tools/presentation.schema.json',
];
const SDK_INPUT_PATHS = [
  'packages/game-server/sdk/package.json', 'packages/game-server/sdk/package-lock.json',
  'packages/game-server/sdk/tsconfig.json', 'packages/game-server/sdk/schema',
  'packages/game-server/sdk/src', 'packages/game-server/sdk/scripts',
  'packages/game-server/tools/client-artifacts.ts', 'packages/game-server/tools/presentation.schema.json',
];

const CAPTURE_CRATES = new Set(['de', 'oracle-ast', 'contracts', 'compiler', 'view', 'observe', 'core', 'witness']);
const isTestOnlySource = file => file.split('/').some(part => {
  const stem = part.endsWith('.rs') ? part.slice(0, -3) : part;
  return stem === 'tests' || stem.endsWith('_tests');
});

export const filterReleaseTree = listing => listing.split('\n').filter(line => {
  const file = line.split('\t')[1];
  if (!file) return false;
  if (file.startsWith('packages/game-engine/crates/witness/') || file.startsWith('packages/game-engine/crates/core-tests/')) return false;
  if (file.startsWith('packages/game-engine/crates/') && /\/(tests|examples|benches)\//.test(file)) return false;
  return true;
}).join('\n');

// Exact compile inputs of `mtg-witness --bin scenario-capture`: excludes
// packages/game-server, crates outside its normal dep closure (sim, env,
// build-id, core-tests), test/example/bench sources, and witness-only card
// fixtures that compiler/build.rs skips.
export const filterCaptureTree = listing => listing.split('\n').filter(line => {
  const file = line.split('\t')[1];
  if (!file) return false;
  if (file === 'Cargo.toml' || file === 'Cargo.lock' || file === 'rust-toolchain.toml') return true;
  if (file.startsWith('packages/game-engine/tests/fixtures/')) {
    return !file.startsWith('packages/game-engine/tests/fixtures/witness-only/cards/');
  }
  if (file.startsWith('packages/game-engine/crates/')) {
    const crate = file.slice('packages/game-engine/crates/'.length).split('/', 1)[0];
    if (!CAPTURE_CRATES.has(crate)) return false;
    if (/\/(tests|examples|benches)\//.test(file) || isTestOnlySource(file)) return false;
    return true;
  }
  return false;
}).join('\n');

const checkout = async root => ({
  ...await import(pathToFileURL(join(root, 'packages/game/server/self-hosted-update.ts')).href),
  ...await import(pathToFileURL(join(root, 'packages/game/web/src/session/qualification.ts')).href),
});
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const delay = ms => new Promise(done => setTimeout(done, ms));
const files = directory => readdirSync(directory, { withFileTypes: true, recursive: true })
  .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort();
const run = (file, args, options = {}) => {
  const result = spawnSync(file, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  if (result.error || result.status !== 0) throw new Error(`${file} ${args.join(' ')} failed`);
};
const text = (file, args, options = {}) => execFileSync(file, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options }).trim();
const textAsync = (file, args, options = {}) => new Promise((resolveOut, reject) => {
  execFile(file, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options }, (error, stdout, stderr) => {
    if (error) reject(new Error(`${file} ${args.join(' ')} failed${stderr ? `:\n${stderr.trim()}` : ''}`));
    else resolveOut(stdout.trim());
  });
});
const runAsync = (file, args, options = {}) => new Promise((resolveOut, reject) => {
  const child = spawn(file, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  child.on('error', reject);
  child.on('close', code => code === 0 ? resolveOut() : reject(new Error(`${file} ${args.join(' ')} failed (exit ${code})`)));
});
// Worktrees share one .git, so a concurrent fetch elsewhere can briefly hold
// the origin ref locks ("cannot lock ref"); retry instead of failing the ship.
const fetchOrigin = async repo => {
  for (let attempt = 1; ; attempt++) {
    try { return await runAsync('git', ['-C', repo, 'fetch', '--quiet', 'origin', 'main', 'release']); }
    catch (error) {
      if (attempt >= 4) throw error;
      await new Promise(resolveWait => setTimeout(resolveWait, 2000 * attempt));
    }
  }
};
const hardlinkCopy = async (src, dst) => {
  mkdirSync(dirname(dst), { recursive: true });
  try { await runAsync('cp', ['-al', src, dst], { stdio: 'ignore' }); }
  catch { await runAsync('cp', ['-a', src, dst], { stdio: 'ignore' }); }
};
const moveDir = (src, dst) => {
  rmSync(dst, { recursive: true, force: true });
  mkdirSync(dirname(dst), { recursive: true });
  try { renameSync(src, dst); }
  catch { cpSync(src, dst, { recursive: true }); rmSync(src, { recursive: true, force: true }); }
};
// The protocol a commit's site speaks: the hash of its tracked schema blob (raw bytes).
const protocolAt = rev => schemaSha256(execFileSync('git', ['-C', repo, 'show', `${rev}:${SCHEMA}`], { maxBuffer: 64 << 20 }));
/** release.json for a build: the archive, and the playable list (for the deck builder), by URL, SHA-256 and size. */
const releaseOf = (build, time, archive, playable) => {
  const download = name => `https://github.com/${REPOSITORY}/releases/download/server-${build.slice(0, 12)}/${name}`;
  return { build, release: time, url: download(ASSET), sha256: sha256(archive), bytes: archive.length, playable: { url: download(PLAYABLE), sha256: sha256(playable), bytes: playable.length } };
};
const sumsOf = release => `${release.sha256}  ${ASSET}\n${release.playable.sha256}  ${PLAYABLE}\n`;
/** An existing GitHub release holds every asset: an upload cut short leaves some out. */
const releaseAssets = async tag => {
  const names = new Set(JSON.parse(await textAsync('gh', ['release', 'view', tag, '--repo', REPOSITORY, '--json', 'assets'])).assets.map(asset => asset.name));
  if (![ASSET, PLAYABLE, 'SHA256SUMS'].every(name => names.has(name))) throw new Error(`GitHub release ${tag} is missing assets; delete it and ship again`);
};

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
const { values, positionals } = isMain
  ? parseArgs({ allowPositionals: true, options: {
    scenario: { type: 'string' }, commit: { type: 'string' }, out: { type: 'string' }, 'unpack-to': { type: 'string' },
    'dry-run': { type: 'boolean' }, 'skip-witness': { type: 'boolean' },
  } })
  : { values: {}, positionals: [] };
const command = positionals[0];
if (isMain && (positionals.length !== 1 || !['build', 'publish', 'ship', 'fill', 'frames'].includes(command))) {
  throw new Error('Usage: server-release.mjs build|publish|ship|fill|frames (see the header)');
}

/** The pinned Node archive from the input store, downloading it once. */
function nodeArchive(scratch) {
  const stored = () => text('python3', ['-B', join(repo, 'scripts/inputs.py'), 'path', NODE.input], { stdio: ['ignore', 'pipe', 'ignore'] });
  try { return stored(); } catch { /* not in the store yet */ }
  const download = join(scratch, NODE.input);
  run('curl', ['-fsSL', '--proto', '=https', '-o', download, NODE.url]);
  run('python3', ['-B', join(repo, 'scripts/inputs.py'), 'import', download, '--name', NODE.input]);
  return stored();
}

/** Persistent unpacked Node runtime in BUILD_ROOT so we never untar 50 MB twice. */
function ensureNodeRuntime(scratch) {
  const dir = join(BUILD_ROOT, `node-v${NODE.version}`);
  const ready = join(dir, 'digests.json');
  if (existsSync(ready)) return { dir, digests: JSON.parse(readFileSync(ready, 'utf8')) };
  const tmp = join(BUILD_ROOT, `.node-tmp-${process.pid}-${randomUUID().slice(0, 8)}`);
  mkdirSync(tmp, { recursive: true });
  try {
    run('tar', ['-xzf', nodeArchive(scratch), '-C', tmp, '--strip-components=1',
      `node-v${NODE.version}-linux-x64/bin/node`, `node-v${NODE.version}-linux-x64/LICENSE`]);
    chmodSync(join(tmp, 'bin/node'), 0o755);
    const digests = {
      'bin/node': sha256(readFileSync(join(tmp, 'bin/node'))),
      'NODE-LICENSE': sha256(readFileSync(join(tmp, 'LICENSE'))),
    };
    writeFileSync(join(tmp, 'digests.json'), JSON.stringify(digests) + '\n');
    try { renameSync(tmp, dir); } catch { rmSync(tmp, { recursive: true, force: true }); }
  } catch (error) {
    rmSync(tmp, { recursive: true, force: true });
    throw error;
  }
  return { dir, digests: JSON.parse(readFileSync(ready, 'utf8')) };
}

// In-process deduplication so parallel worktree + build never run npm ci / SDK build twice.
const inFlightModules = new Map();
const inFlightSdk = new Map();

/** Hard-link node_modules from a lockfile-keyed cache, installing once on miss. */
async function ensureNodeModules(root, pkg, logFile) {
  const pkgDir = join(root, pkg);
  const lockHash = sha256(readFileSync(join(pkgDir, 'package-lock.json'))).slice(0, 16);
  const dest = join(pkgDir, 'node_modules'), stamp = join(dest, '.release-lock-sha');
  if (existsSync(stamp) && readFileSync(stamp, 'utf8') === lockHash) return 'current';
  const slug = pkg.replaceAll('/', '_'), key = `${slug}-${lockHash}`;
  const cacheDir = join(CACHE_ROOT, 'node-modules', key), ready = join(cacheDir, '.ready');
  if (!existsSync(ready)) {
    let pending = inFlightModules.get(key);
    if (!pending) {
      pending = (async () => {
        if (existsSync(ready)) return;
        mkdirSync(join(CACHE_ROOT, 'node-modules'), { recursive: true });
        rmSync(dest, { recursive: true, force: true });
        await loggedRun(logFile, 'npm', ['--prefix', pkgDir, 'ci', '--workspaces=false', '--ignore-scripts', '--no-audit', '--no-fund']);
        const tmp = join(CACHE_ROOT, 'node-modules', `.tmp-${key}-${process.pid}-${randomUUID().slice(0, 8)}`);
        try {
          await hardlinkCopy(dest, tmp);
          writeFileSync(join(tmp, '.ready'), lockHash + '\n');
          try { renameSync(tmp, cacheDir); } catch { rmSync(tmp, { recursive: true, force: true }); }
        } catch (error) { rmSync(tmp, { recursive: true, force: true }); throw error; }
        writeFileSync(stamp, lockHash);
      })();
      inFlightModules.set(key, pending);
      try { await pending; } finally { inFlightModules.delete(key); }
      if (existsSync(stamp) && readFileSync(stamp, 'utf8') === lockHash) return 'installed';
    } else {
      await pending;
    }
  }
  rmSync(dest, { recursive: true, force: true });
  await hardlinkCopy(cacheDir, dest);
  rmSync(join(dest, '.ready'), { force: true });
  writeFileSync(stamp, lockHash);
  return 'cached';
}

/** Restore or build packages/game-server/sdk/{generated,dist}, cached by git input tree. */
async function ensureSdk(root, commit, logFile) {
  const treeListing = await textAsync('git', ['-C', repo, 'ls-tree', '-r', commit, '--', ...SDK_INPUT_PATHS]);
  const sdkKey = sha256(treeListing).slice(0, 20);
  const sdkDir = join(root, 'packages/game-server/sdk');
  const cacheDir = join(CACHE_ROOT, 'sdk', sdkKey), ready = join(cacheDir, '.ready');
  if (!existsSync(ready)) {
    let pending = inFlightSdk.get(sdkKey);
    if (!pending) {
      pending = (async () => {
        if (existsSync(ready)) return;
        mkdirSync(join(CACHE_ROOT, 'sdk'), { recursive: true });
        await loggedRun(logFile, process.execPath, [join(sdkDir, 'scripts/build.mjs')], { cwd: root });
        const tmp = join(CACHE_ROOT, 'sdk', `.tmp-${sdkKey}-${process.pid}-${randomUUID().slice(0, 8)}`);
        mkdirSync(tmp, { recursive: true });
        try {
          await hardlinkCopy(join(sdkDir, 'generated'), join(tmp, 'generated'));
          await hardlinkCopy(join(sdkDir, 'dist'), join(tmp, 'dist'));
          writeFileSync(join(tmp, '.ready'), sdkKey + '\n');
          try { renameSync(tmp, cacheDir); } catch { rmSync(tmp, { recursive: true, force: true }); }
        } catch (error) { rmSync(tmp, { recursive: true, force: true }); throw error; }
      })();
      inFlightSdk.set(sdkKey, pending);
      try { await pending; } finally { inFlightSdk.delete(sdkKey); }
      return 'built';
    }
    await pending;
  }
  for (const sub of ['generated', 'dist']) {
    const target = join(sdkDir, sub);
    rmSync(target, { recursive: true, force: true });
    await hardlinkCopy(join(cacheDir, sub), target);
  }
  return 'cached';
}

async function loggedRun(logFile, file, args, options = {}) {
  if (!logFile) return runAsync(file, args, options);
  const fd = openSync(logFile, 'a');
  try {
    await new Promise((resolveOut, reject) => {
      const child = spawn(file, args, { stdio: ['ignore', fd, fd], ...options });
      child.on('error', reject);
      child.on('close', code => {
        if (code === 0) resolveOut();
        else {
          const tail = readFileSync(logFile, 'utf8').split('\n').slice(-30).join('\n');
          reject(new Error(`${file} ${args.join(' ')} failed (${logFile}):\n${tail}`));
        }
      });
    });
  } finally { closeSync(fd); }
}

/** One build at a time owns BUILD_ROOT; its Cargo home, target and source worktree persist. */
async function withBuildLock(fn) {
  mkdirSync(BUILD_ROOT, { recursive: true, mode: 0o700 });
  const lock = join(BUILD_ROOT, 'lock');
  try { closeSync(openSync(lock, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL, 0o600)); }
  catch (error) { throw error.code === 'EEXIST' ? new Error(`Another release build holds ${lock}; delete it if none is running`) : error; }
  try { return await fn(); } finally { rmSync(lock, { force: true }); }
}

/** Keep a persistent detached worktree at BUILD_ROOT/source so unchanged .rs files keep their mtimes. */
async function syncBuildSource(commit) {
  const source = join(BUILD_ROOT, 'source');
  let valid = false;
  if (existsSync(source)) {
    try { valid = (await textAsync('git', ['-C', source, 'rev-parse', '--is-inside-work-tree'])) === 'true'; }
    catch { valid = false; }
  }
  if (!valid) {
    rmSync(source, { recursive: true, force: true });
    await runAsync('git', ['-C', repo, 'worktree', 'prune']);
    await runAsync('git', ['-C', repo, 'worktree', 'add', '--quiet', '--detach', source, commit]);
  } else {
    await runAsync('git', ['-C', source, 'checkout', '--quiet', '--force', '--detach', commit]);
    // Clean untracked and stale ignored files, preserving cached node_modules and SDK outputs.
    await runAsync('git', ['-C', source, 'clean', '-fdxq',
      '-e', 'packages/game-server/sdk/node_modules',
      '-e', 'packages/game-server/sdk/generated',
      '-e', 'packages/game-server/sdk/dist',
      '-e', 'packages/game/node_modules',
    ]);
  }
  return source;
}

/** Keep at most `limit` newest entries in a binary cache directory. */
function pruneCache(dir, limit = 5) {
  if (!existsSync(dir)) return;
  const entries = readdirSync(dir, { withFileTypes: true })
    .filter(entry => entry.isDirectory() && !entry.name.startsWith('.'))
    .map(entry => ({ path: join(dir, entry.name), mtime: statSync(join(dir, entry.name)).mtimeMs }))
    .sort((a, b) => b.mtime - a.mtime);
  for (const stale of entries.slice(limit)) rmSync(stale.path, { recursive: true, force: true });
}

const BIN_CACHE = join(BUILD_ROOT, 'bin-cache');
const CAPTURE_CACHE = join(BUILD_ROOT, 'capture-cache');
const RELEASE_BINS = ['mtg-server', 'mtg-sim'];
const CAPTURE = 'scenario-capture';
const BINARY_PROFILE = 'release-opt2-lto-off-strip-v2';
const key = input => sha256(input).slice(0, 24);
const engineTree = commit => textAsync('git', ['-C', repo, 'ls-tree', '-r', commit, '--', ...ENGINE_INPUT_PATHS]);
const releaseKey = (compiler, tree) => key(`${compiler}\n${BINARY_PROFILE}\n${filterReleaseTree(tree)}`);

// Release binaries and scenario-capture live in independent content-addressed
// caches: server/sim/test-only changes never invalidate a cached capture binary.
export function binaryPaths(compiler, tree) {
  const engineKey = releaseKey(compiler, tree);
  const captureKey = key(`${compiler}\n${BINARY_PROFILE}\n${filterCaptureTree(tree)}`);
  return {
    engineKey,
    captureKey,
    dir: join(BIN_CACHE, engineKey),
    capture: join(CAPTURE_CACHE, captureKey),
  };
}

function manifest(dir) {
  try {
    const data = JSON.parse(readFileSync(join(dir, 'binaries.json'), 'utf8'));
    return data?.key === basename(dir) ? data : null;
  } catch { return null; }
}

function verified(dir, bin, expected) {
  try {
    const path = join(dir, bin);
    const stat = statSync(path);
    return stat.isFile() && (stat.mode & 0o100) !== 0 && expected === sha256(readFileSync(path));
  } catch { return false; }
}

// Writers hold withBuildLock. Install each binary by rename and publish the
// receipt last. A reader racing a replacement validates its own copies.
function install(dir, compiler, target, bins) {
  mkdirSync(dir, { recursive: true });
  const hashes = {};
  for (const bin of bins) {
    const tmp = join(dir, `.${bin}-${randomUUID()}`);
    cpSync(join(target, 'release', bin), tmp);
    chmodSync(tmp, 0o755);
    hashes[bin] = sha256(readFileSync(tmp));
    renameSync(tmp, join(dir, bin));
  }
  const tmp = join(dir, `.receipt-${randomUUID()}`);
  writeFileSync(tmp, JSON.stringify({ key: basename(dir), compiler, hashes }) + '\n');
  renameSync(tmp, join(dir, 'binaries.json'));
}

async function buildBinaries(commit, source, { fill = false, logFile } = {}) {
  const [compiler, catalogTree, tree] = await Promise.all([
    textAsync('sh', ['scripts/engine-env.sh', 'rustc', '--version'], { cwd: source }),
    textAsync('git', ['-C', repo, 'ls-tree', '-r', commit, '--', ...CATALOG_INPUT_PATHS]),
    engineTree(commit),
  ]);
  const catalogKey = releaseKey(compiler, catalogTree);
  const { engineKey, captureKey, dir, capture } = binaryPaths(compiler, tree);
  const target = join(BUILD_ROOT, 'target');
  const env = {
    ...process.env,
    CARGO_HOME: join(BUILD_ROOT, 'cargo'),
    CARGO_TARGET_DIR: target,
    CARGO_INCREMENTAL: '1',
    CARGO_PROFILE_RELEASE_OPT_LEVEL: '2',
    CARGO_PROFILE_RELEASE_LTO: 'off',
    CARGO_PROFILE_RELEASE_STRIP: 'symbols',
  };
  // Only the release pipeline bypasses the lane build queue.
  if (!fill) env.MTG_ENGINE_BUILD_SLOT = 'release';
  for (const name of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'RUSTC_WRAPPER', 'CARGO_BUILD_RUSTC_WRAPPER']) delete env[name];
  const ensure = async (directory, bins) => {
    const receipt = manifest(directory);
    const hit = receipt?.compiler === compiler
      && bins.every(bin => verified(directory, bin, receipt.hashes?.[bin]));
    if (!hit) {
      const args = bins.flatMap(bin => bin === CAPTURE
        ? ['-p', 'mtg-witness', '--all-features', '--bin', bin]
        : ['-p', bin, '--bin', bin]);
      await loggedRun(logFile, 'sh', ['scripts/engine-env.sh', 'cargo', 'build', '--locked', '--release', ...args], { cwd: source, env });
      install(directory, compiler, target, bins);
    }
    const now = new Date();
    utimesSync(directory, now, now);
    return hit;
  };
  const catalogCached = existsSync(join(BUILD_ROOT, 'catalog-cache', catalogKey, 'manifest.json'));
  const engineCacheHit = await ensure(dir, fill || !catalogCached ? RELEASE_BINS : ['mtg-server']);
  // Never unify the witness crate's testkit features with a release build.
  const captureCacheHit = fill && await ensure(capture, [CAPTURE]);
  if (fill) pruneCache(CAPTURE_CACHE);
  pruneCache(BIN_CACHE);
  return { engineKey, captureKey, catalogKey, engineCacheHit, captureCacheHit };
}

const scenarioCommit = () => text('git', ['-C', repo, 'rev-parse', '--verify', '--end-of-options', `${values.commit ?? 'origin/main'}^{commit}`]);

async function fill() {
  const commit = scenarioCommit();
  const result = await withBuildLock(async () => buildBinaries(commit, await syncBuildSource(commit), { fill: true }));
  console.log(JSON.stringify({ commit, ...result }));
}

// Read-only client path. Recover the compiler version from the build receipt,
// then recompute both keys from Git. No local Rust installation is required.
async function fetchBinaries(commit, dest) {
  const tree = await engineTree(commit);
  const toolchain = text('git', ['-C', repo, 'show', `${commit}:rust-toolchain.toml`]);
  const channel = /^channel\s*=\s*"([^"]+)"/m.exec(toolchain)?.[1];
  const miss = () => new Error(`Missing or stale binaries for ${commit}. Engine lane: npm run engine:bin-fill -- --commit ${commit}`);
  for (const entry of existsSync(BIN_CACHE) ? readdirSync(BIN_CACHE) : []) {
    if (!/^[a-f0-9]{24}$/.test(entry)) continue;
    const receipt = manifest(join(BIN_CACHE, entry));
    if (!channel || typeof receipt?.compiler !== 'string' || !receipt.compiler.startsWith(`rustc ${channel} `)) continue;
    const { engineKey, dir, capture } = binaryPaths(receipt.compiler, tree);
    if (entry !== engineKey) continue;
    const variant = manifest(capture);
    if (variant?.compiler !== receipt.compiler) continue;
    for (const bin of [...RELEASE_BINS, CAPTURE]) {
      const source = bin === CAPTURE ? capture : dir;
      const expected = (bin === CAPTURE ? variant : receipt).hashes?.[bin];
      const path = join(source, bin);
      if (!statSync(path, { throwIfNoEntry: false })?.isFile()) throw miss();
      try {
        cpSync(path, join(dest, bin));
      } catch (e) {
        if (e.code === 'ENOENT') throw miss();
        throw e;
      }
      if (!verified(dest, bin, expected)) throw miss();
    }
    return engineKey;
  }
  throw miss();
}

async function frames() {
  if (!values.out) throw new Error('Specify a new output directory with --out DIR');
  const commit = scenarioCommit();
  const out = resolve(values.out);
  if (existsSync(out)) throw new Error(`${out} exists; pass a new --out`);
  const tmp = `${out}.tmp-${randomUUID()}`;
  mkdirSync(tmp, { recursive: true, mode: 0o700 });
  try {
    const engineKey = await fetchBinaries(commit, tmp);
    if (values.scenario) {
      const scenario = JSON.parse(readFileSync(values.scenario, 'utf8'));
      if (!Array.isArray(scenario.cards)) throw new Error('Expected cards as an array of fixture UUIDs');
      scenario.cards = scenario.cards.map(id => {
        if (typeof id !== 'string' || !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(id)) throw new Error('Expected a card fixture UUID');
        return text('git', ['-C', repo, 'show', `${commit}:packages/game-engine/tests/fixtures/cards/${id}.json`]);
      });
      const fd = openSync(join(tmp, 'frames.json'), 'wx', 0o600);
      try {
        execFileSync(join(tmp, CAPTURE), [], { input: JSON.stringify(scenario), stdio: ['pipe', fd, 'inherit'] });
      } finally { closeSync(fd); }
    }
    renameSync(tmp, out);
    console.log(JSON.stringify({ commit, engineKey, out }));
  } finally { rmSync(tmp, { recursive: true, force: true }); }
}

async function build() {
  const commit = text('git', ['-C', repo, 'rev-parse', '--verify', `${values.commit ?? 'HEAD'}^{commit}`]);
  const out = resolve(values.out ?? join(repo, 'generated/server-release', commit));
  if (existsSync(out)) throw new Error(`${out} exists; pass a new --out`);
  mkdirSync(out, { recursive: true });
  const unpackTo = values['unpack-to'] ? resolve(values['unpack-to']) : undefined;
  const result = await withBuildLock(() => buildIn(commit, out, { unpackTo }));
  console.log(JSON.stringify(result.summary, null, 2));
}

async function buildIn(commit, out, { unpackTo, logFile } = {}) {
  const timings = {};
  const timed = async (name, fn) => {
    const t0 = performance.now();
    const res = await fn();
    timings[name] = Math.round(performance.now() - t0);
    return res;
  };

  const work = join(BUILD_ROOT, 'work');
  rmSync(work, { recursive: true, force: true });
  const root = join(work, 'multiverse-server');
  mkdirSync(join(root, 'bin'), { recursive: true });
  mkdirSync(join(root, 'app'), { recursive: true });

  const source = await timed('build_sync_source', () => syncBuildSource(commit));

  const { engineKey, catalogKey, engineCacheHit } = await timed('build_engine',
    () => buildBinaries(commit, source, { logFile }));
  cpSync(join(BIN_CACHE, engineKey, 'mtg-server'), join(root, 'bin/mtg-server'));
  chmodSync(join(root, 'bin/mtg-server'), 0o755);
  // The site speaks the commit's tracked snapshot; verify the commit's Rust
  // DTOs emit it with the `schema` feature while keeping `schemars` out of the
  // shipped release binary.
  const schemaEnv = {
    ...process.env,
    CARGO_HOME: join(BUILD_ROOT, 'cargo'),
    CARGO_TARGET_DIR: join(BUILD_ROOT, 'target'),
    MTG_ENGINE_BUILD_SLOT: 'release',
  };
  for (const name of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'RUSTC_WRAPPER', 'CARGO_BUILD_RUSTC_WRAPPER']) delete schemaEnv[name];
  const served = schemaSha256(execFileSync(
    'sh', ['scripts/engine-env.sh', 'cargo', 'run', '--locked', '--quiet', '-p', 'mtg-server', '--features', 'schema', '--bin', 'mtg-server', '--', 'schema'],
    { cwd: source, env: schemaEnv, maxBuffer: 64 << 20 },
  ));
  if (served !== schemaSha256(readFileSync(join(source, SCHEMA)))) {
    throw new Error(`mtg-server speaks protocol ${served}, but ${SCHEMA} at ${commit.slice(0, 12)} differs; refresh the snapshot (packages/game-server/sdk/AGENTS.md)`);
  }

  // The bulk catalog beside the engine (`catalog/`, where mtg-server looks),
  // compiled once per engine input (excluding packages/game-server/) from the
  // commit's registered archive.
  await timed('build_catalog', async () => {
    const cacheDir = join(BUILD_ROOT, 'catalog-cache', catalogKey);
    if (!existsSync(join(cacheDir, 'manifest.json'))) {
      const archive = await textAsync('python3', ['-B', 'scripts/inputs.py', 'current-archive'], { cwd: source });
      // Staging lives outside the cache, so a failed compile leaves nothing there.
      const staging = join(BUILD_ROOT, 'catalog-staging');
      rmSync(staging, { recursive: true, force: true });
      mkdirSync(staging, { recursive: true });
      try {
        await loggedRun(logFile, join(BUILD_ROOT, 'bin-cache', engineKey, 'mtg-sim'), ['catalog', 'build-ir', archive, '--out', join(staging, 'catalog')]);
        mkdirSync(dirname(cacheDir), { recursive: true });
        renameSync(join(staging, 'catalog'), cacheDir);
      } finally { rmSync(staging, { recursive: true, force: true }); }
    }
    try { const now = new Date(); utimesSync(cacheDir, now, now); } catch { /* best effort LRU */ }
    pruneCache(join(BUILD_ROOT, 'catalog-cache'), 3);
    cpSync(cacheDir, join(root, 'catalog'), { recursive: true });
  });
  // The shipped engine reads its own catalog: no override from this shell.
  const installEnv = { ...process.env };
  delete installEnv.MULTIVERSE_CATALOG_DIR;

  // Run profile query, playable list, node_modules sync, and cached Node runtime in parallel.
  const [profileRaw, playableRaw, , nodeRuntime] = await Promise.all([
    timed('build_profile', () => textAsync(join(root, 'bin/mtg-server'), ['lifecycle-profile', PROFILE], { env: installEnv })),
    timed('build_playable', () => textAsync(join(root, 'bin/mtg-server'), ['playable'], { env: installEnv })),
    timed('build_deps', () => Promise.all([
      ensureNodeModules(source, 'packages/game-server/sdk', logFile),
      ensureNodeModules(source, 'packages/game', logFile),
    ])),
    timed('build_node_runtime', async () => ensureNodeRuntime(work)),
  ]);
  const profile = JSON.parse(profileRaw);
  const identity = { catalog_sha256: profile.catalog_sha256, profile: profile.profile, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };

  await timed('build_sdk', () => ensureSdk(source, commit, logFile));

  await timed('build_bundle', async () => {
    const { build: bundle } = await import(pathToFileURL(join(source, 'packages/game-server/sdk/node_modules/esbuild/lib/main.js')).href);
    await bundle({
      entryPoints: [join(source, 'packages/game/server/self-hosted-main.ts')],
      absWorkingDir: source, outdir: join(root, 'app'), outExtension: { '.js': '.mjs' }, bundle: true, platform: 'node', format: 'esm', target: 'node26',
      external: ['@multiverse/game-server-sdk/presentation-producer'], legalComments: 'none', logLevel: 'warning',
    });
    const sdk = join(root, 'app/node_modules/@multiverse/game-server-sdk');
    mkdirSync(join(sdk, 'dist'), { recursive: true });
    for (const file of ['presentation-producer.js', 'presentation.schema.json']) cpSync(join(source, 'packages/game-server/sdk/dist', file), join(sdk, 'dist', file));
    writeFileSync(join(sdk, 'package.json'), JSON.stringify({ name: '@multiverse/game-server-sdk', private: true, type: 'module', exports: { './presentation-producer': './dist/presentation-producer.js' } }, null, 2) + '\n');
  });

  // Assemble the launcher + cached Node runtime + build.json.
  cpSync(join(nodeRuntime.dir, 'bin/node'), join(root, 'bin/node'));
  cpSync(join(nodeRuntime.dir, 'LICENSE'), join(root, 'NODE-LICENSE'));
  writeFileSync(join(root, 'multiverse-server'), `#!/bin/sh
# Multiverse Server: run the bundled server with the bundled Node runtime.
set -eu
here=$(dirname -- "$(readlink -f -- "$0")")
build="$here"
if [ -L "$here/current" ]; then build="$here/current"; fi
exec "$build/bin/node" "$build/app/self-hosted-main.mjs" "$here" "$@"
`);
  for (const file of ['multiverse-server', 'bin/node', 'bin/mtg-server']) chmodSync(join(root, file), 0o755);

  const { payloadDigest, isQualifiedServerBuild } = await checkout(source);
  const [time, contents] = await timed('build_manifest', async () => {
    const commitTime = Number(await textAsync('git', ['-C', repo, 'show', '-s', '--format=%ct', commit]));
    const rows = files(root).map(path => {
      const rel = relative(root, path);
      return { path: rel, sha256: nodeRuntime.digests[rel] ?? sha256(readFileSync(path)) };
    });
    return [commitTime, rows];
  });
  const payload_sha256 = payloadDigest(contents);
  const built = { build: commit, release: time, identity, payload_sha256, node: NODE.version, files: contents };
  const buildJson = JSON.stringify(built, null, 2) + '\n';
  writeFileSync(join(root, 'build.json'), buildJson);

  // Deterministic ustar archive (gzip -n -1: ~10x faster than -9, standard gunzipSync).
  const archive = join(out, ASSET);
  await timed('build_archive', () => runAsync('sh', [
    '-c', 'tar --format=ustar --sort=name --mtime="@$1" --owner=0 --group=0 --numeric-owner --mode=go-w,u+w -C "$2" -cf - multiverse-server | gzip -n -1 > "$3"',
    'tar', String(time), work, archive,
  ]));
  const playable = Buffer.from(playableRaw + '\n');
  const release = releaseOf(commit, time, readFileSync(archive), playable);
  const unpacked_bytes = files(root).reduce((total, path) => total + statSync(path).size, 0);
  writeFileSync(join(out, 'build.json'), buildJson);
  writeFileSync(join(out, PLAYABLE), playable);
  writeFileSync(join(out, 'SHA256SUMS'), sumsOf(release));
  // release.json is written last as the completion marker.
  writeFileSync(join(out, 'release.json'), JSON.stringify(release, null, 2) + '\n');

  if (unpackTo) moveDir(root, join(unpackTo, 'multiverse-server'));
  rmSync(work, { recursive: true, force: true });

  return {
    built, release, archive, engineCacheHit, timings,
    summary: { archive, ...release, unpacked_bytes, identity, payload_sha256, engine_cache_hit: engineCacheHit, qualified: isQualifiedServerBuild(identity, payload_sha256) },
  };
}

async function publish() {
  if (!values.out) throw new Error('Pass --out with the build directory');
  await publishFrom(repo, resolve(values.out));
  console.log('Commit packages/game/server/release.json and deploy the site so servers are offered it.');
}

/** Publish the archive in `out`, approved by `root`'s qualification.ts, and
 * write `root`'s release.json. An existing release must hold the same bytes. */
async function publishFrom(root, out) {
  const { readArchive, verifyPackage, isQualifiedServerBuild: qualified } = await checkout(root);
  const archive = join(out, ASSET), bytes = readFileSync(archive);
  const built = verifyPackage(readArchive(bytes)), { identity, payload_sha256 } = built;
  const release = releaseOf(built.build, built.release, bytes, readFileSync(join(out, PLAYABLE)));
  if (!qualified(identity, payload_sha256)) throw new Error('The product approves no server on this build; qualify it first (packages/game/web/src/session/qualification.ts)');
  const tracked = join(root, RELEASE_JSON), current = JSON.parse(readFileSync(tracked, 'utf8'));
  if (current && current.release >= release.release) throw new Error(`release.json already offers release ${current.release}; publish only a newer commit`);
  const sums = sumsOf(release);
  writeFileSync(join(out, 'SHA256SUMS'), sums);
  const tag = `server-${release.build.slice(0, 12)}`;
  const existing = spawnSync('gh', ['release', 'download', tag, '--repo', REPOSITORY, '--pattern', 'SHA256SUMS', '--output', '-'], { encoding: 'utf8' });
  if (existing.status === 0) {
    if (existing.stdout !== sums) throw new Error(`GitHub release ${tag} exists with other bytes; delete it or ship another commit`);
    await releaseAssets(tag);
    console.log(`GitHub release ${tag} already holds this archive.`);
  } else {
    run('gh', ['release', 'create', tag, '--repo', REPOSITORY, '--target', release.build, '--title', `Multiverse Server ${release.build.slice(0, 12)}`,
      '--notes', `Linux x64. Engine ${identity.engine_build_id}, server ${identity.server_build_id}, catalog ${identity.catalog_sha256}, payload ${payload_sha256}.`, archive, join(out, PLAYABLE), join(out, 'SHA256SUMS')]);
  }
  writeFileSync(tracked, JSON.stringify(release, null, 2) + '\n');
  console.log(`Published ${tag}.`);
  return { tag, release };
}

function renderQualification(source, short, built, archiveSha, protocol) {
  if (!QUALIFIED.test(source)) throw new Error(`approvedServerBuilds not found in ${QUALIFICATION_TS}`);
  const { identity, payload_sha256 } = built;
  return source.replace(QUALIFIED, `const approvedServerBuilds: readonly ServerBuildIdentity[] = [
  // Build ${short} (release ${built.release}), archive sha256 ${archiveSha}.
  {
    profile: ${JSON.stringify(identity.profile)},
    catalog_sha256: ${JSON.stringify(identity.catalog_sha256)},
    engine_build_id: ${JSON.stringify(identity.engine_build_id)},
    server_build_id: ${JSON.stringify(identity.server_build_id)},
    payload_sha256: ${JSON.stringify(payload_sha256)},
    protocol_schema_sha256: ${JSON.stringify(protocol)},
  },
];`);
}

function gitBlob(content) {
  return execFileSync('git', ['-C', repo, 'hash-object', '-w', '--stdin'], { input: content, encoding: 'utf8' }).trim();
}

/** Build, witness, snapshot, publish, approve the shipped commit (merged into release and main), and
 * deploy to Railway. `--dry-run` runs through witness and prints timings
 * without touching GitHub releases, git remotes, the DB snapshot or Railway. */
async function ship() {
  const dryRun = !!values['dry-run'];
  const skipWitness = !!values['skip-witness'];
  if (skipWitness && !dryRun) throw new Error('--skip-witness is only allowed with --dry-run');
  if (!dryRun && !process.env.MTG_SHIP_LOCKED) {
    // Re-run under flock(1) so a manual ship never overlaps ship-watch.sh.
    mkdirSync(dirname(SHIP_LOCK), { recursive: true });
    const locked = spawnSync('flock', ['-n', '-o', '-E', '75', SHIP_LOCK, process.execPath, ...process.argv.slice(1)], { stdio: 'inherit', env: { ...process.env, MTG_SHIP_LOCKED: '1' } });
    if (locked.status === 75) throw new Error(`Another ship holds ${SHIP_LOCK}`);
    process.exit(locked.status ?? 1);
  }

  const totalStart = performance.now();
  const timings = {};
  const timed = async (name, fn) => {
    const t0 = performance.now();
    const res = await fn();
    timings[name] = Math.round(performance.now() - t0);
    return res;
  };

  // Preflight and git fetch in parallel.
  await timed('preflight_and_fetch', async () => {
    const tasks = [fetchOrigin(repo)];
    if (!dryRun) {
      tasks.push(
        textAsync('gh', ['auth', 'status']),
        textAsync('railway', ['whoami']),
      );
      if (!existsSync(RAILWAY_KEY)) throw new Error(`${RAILWAY_KEY} is missing (railway ssh key)`);
    }
    await Promise.all(tasks);
  });

  const commit = text('git', ['-C', repo, 'rev-parse', '--verify', `${values.commit ?? (dryRun ? 'HEAD' : 'origin/main')}^{commit}`]);
  const short = commit.slice(0, 12);
  if (!dryRun && spawnSync('git', ['-C', repo, 'merge-base', '--is-ancestor', commit, 'origin/main']).status !== 0) {
    throw new Error(`${short} is not on origin/main; releases come from merged main`);
  }

  const state = join(STATE_ROOT, dryRun ? `dry-run-${short}` : short), logs = join(state, 'logs');
  if (!dryRun && existsSync(join(state, 'ship.json'))) throw new Error(`${short} already shipped (${join(state, 'ship.json')})`);
  if (dryRun) rmSync(state, { recursive: true, force: true });
  mkdirSync(logs, { recursive: true });
  const say = line => console.log(`[${dryRun ? 'dry-run' : 'ship'} ${short}] ${line}`);

  // railway ssh signs with the registered key, not the 1Password agent.
  const bin = join(state, 'bin');
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, 'ssh'), '#!/bin/sh\nexec /usr/bin/ssh -o IdentityAgent=none "$@"\n', { mode: 0o755 });
  const sshEnv = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
  const containerAsync = commandStr => textAsync('railway', ['ssh', '-i', RAILWAY_KEY, ...RAILWAY, '--', commandStr], { env: sshEnv });

  const protocol = protocolAt(commit);

  const tree = join(state, 'worktree');
  const out = join(state, 'build'), archive = join(out, ASSET), unpacked = join(state, 'unpacked');

  // Stage 1: prepare the witness worktree (hard-linked node_modules + cached SDK)
  // in parallel with building the release archive.
  const prepareTree = async () => {
    await timed('worktree_setup', async () => {
      await runAsync('git', ['-C', repo, 'worktree', 'prune']);
      if (existsSync(tree)) await runAsync('git', ['-C', tree, 'checkout', '--quiet', '--force', '--detach', commit]);
      else await runAsync('git', ['-C', repo, 'worktree', 'add', '--quiet', '--detach', tree, commit]);
    });
    await timed('bootstrap_deps', async () => {
      await Promise.all(['packages/game-server/sdk', 'packages/game-ui', 'packages/deck-builder', 'packages/game', 'packages/multiverse']
        .map(pkg => ensureNodeModules(tree, pkg, join(logs, 'bootstrap.log'))));
    });
    await timed('sdk_sync', () => ensureSdk(tree, commit, join(logs, 'sdk.log')));
  };

  let built, release, engineCacheHit = false, buildTimings = {};
  const prepareBuild = async () => {
    await timed('build_total', async () => {
      if (existsSync(join(out, 'release.json')) && existsSync(join(out, 'build.json')) && existsSync(join(out, PLAYABLE)) && existsSync(archive)) {
        built = JSON.parse(readFileSync(join(out, 'build.json'), 'utf8'));
        release = JSON.parse(readFileSync(join(out, 'release.json'), 'utf8'));
        if (built.build !== commit) throw new Error(`${out} holds build ${built.build}, not ${commit}`);
        if (sha256(readFileSync(join(out, PLAYABLE))) !== release.playable?.sha256) throw new Error(`${out}/${PLAYABLE} does not match release.json; delete ${out} and ship again`);
        if (!existsSync(join(unpacked, 'multiverse-server/multiverse-server'))) {
          rmSync(unpacked, { recursive: true, force: true }); mkdirSync(unpacked, { recursive: true });
          await runAsync('tar', ['-xzf', archive, '-C', unpacked]);
        }
        say('reusing existing build');
        return;
      }
      say('building release (engine, bundle, archive)');
      rmSync(out, { recursive: true, force: true });
      mkdirSync(out, { recursive: true });
      const res = await withBuildLock(() => buildIn(commit, out, { unpackTo: unpacked, logFile: join(logs, 'build.log') }));
      built = res.built;
      release = res.release;
      engineCacheHit = res.engineCacheHit;
      buildTimings = res.timings;
    });
  };

  await timed('stage1_prepare_and_build', async () => {
    // allSettled ensures buildIn's withBuildLock releases its lock even if prepareTree fails.
    const settled = await Promise.allSettled([prepareTree(), prepareBuild()]);
    const failure = settled.find(item => item.status === 'rejected');
    if (failure) throw failure.reason;
  });
  Object.assign(timings, buildTimings);

  const tag = `server-${short}`;
  const sums = sumsOf(release);

  // Fail fast before witness / upload / snapshot if main or release already offers a newer build.
  const offers = branch => {
    const offered = JSON.parse(text('git', ['-C', repo, 'show', `origin/${branch}:${RELEASE_JSON}`]));
    const same = offered?.build === commit && offered?.sha256 === release.sha256;
    if (!same && offered && offered.release >= built.release) {
      throw new Error(`origin/${branch} ${RELEASE_JSON} already offers release ${offered.release}; ship only a newer commit`);
    }
    return same;
  };
  let alreadyOnRelease = false;
  if (!dryRun) {
    offers('main');
    alreadyOnRelease = offers('release');
  }

  // Stage 2: run the witness IN PARALLEL with the pre-promotion DB snapshot and
  // draft GitHub release upload.
  const receipt = join(state, 'receipt'), witnessFile = join(receipt, 'witness.json'), witnessed = join(receipt, 'archive.sha256');
  const runWitness = async () => {
    if (skipWitness) { say('skipping witness (--skip-witness)'); return; }
    if (existsSync(witnessFile) && existsSync(witnessed) && readFileSync(witnessed, 'utf8') === release.sha256 + '\n') {
      say('reusing existing witness receipt');
      return;
    }
    say('running self-hosted witness');
    rmSync(receipt, { recursive: true, force: true });
    await loggedRun(join(logs, 'witness.log'), process.execPath, [
      join(tree, 'packages/game/browser-checks/self-hosted-witness.ts'),
      '--server', join(unpacked, 'multiverse-server/multiverse-server'),
      '--out', receipt,
    ], { cwd: tree });
    writeFileSync(witnessed, release.sha256 + '\n');
  };

  let createdDraft = false, publishDraft = false, snapshotStored = null;

  const runSnapshot = async (force = false) => {
    if (!force && alreadyOnRelease) return;
    say('pre-promotion snapshot (parallel)');
    const script = readFileSync(join(tree, 'packages/deck-builder/scripts/pre-promotion-snapshot.mjs'), 'utf8');
    const taken = await containerAsync(`setpriv --reuid=node --regid=node --init-groups node --input-type=module <<'JS'\n${script}\nJS`);
    const stored = taken.split('\n').map(line => { try { return JSON.parse(line); } catch { return undefined; } }).find(value => value?.key);
    if (!stored?.verified_bytes) throw new Error(`The pre-promotion snapshot did not report a stored copy:\n${taken}`);
    snapshotStored = stored;
    writeFileSync(join(state, 'snapshot.json'), JSON.stringify(stored, null, 2) + '\n');
  };

  const runDraftUpload = async () => {
    say(`uploading draft GitHub release ${tag} (parallel)`);
    let existingSums = null;
    try {
      existingSums = await textAsync('gh', ['release', 'download', tag, '--repo', REPOSITORY, '--pattern', 'SHA256SUMS', '--output', '-']);
    } catch { /* release does not exist yet */ }
    if (existingSums !== null) {
      if (existingSums + '\n' !== sums && existingSums !== sums) {
        throw new Error(`GitHub release ${tag} exists with other bytes; delete it or ship another commit`);
      }
      await releaseAssets(tag);
      const view = JSON.parse(await textAsync('gh', ['release', 'view', tag, '--repo', REPOSITORY, '--json', 'isDraft']));
      publishDraft = !!view.isDraft;
      return;
    }
    const { identity, payload_sha256 } = built;
    await loggedRun(join(logs, 'gh-release.log'), 'gh', [
      'release', 'create', tag, '--draft', '--repo', REPOSITORY, '--target', commit,
      '--title', `Multiverse Server ${short}`,
      '--notes', `Linux x64. Engine ${identity.engine_build_id}, server ${identity.server_build_id}, catalog ${identity.catalog_sha256}, payload ${payload_sha256}.`,
      archive, join(out, PLAYABLE), join(out, 'SHA256SUMS'),
    ]);
    createdDraft = true;
    publishDraft = true;
  };

  try {
    await timed('stage2_witness_and_prep', async () => {
      const jobs = [timed('witness', runWitness)];
      if (!dryRun) {
        jobs.push(timed('snapshot', runSnapshot), timed('gh_release_upload', runDraftUpload));
      }
      const settled = await Promise.allSettled(jobs);
      const failure = settled.find(item => item.status === 'rejected');
      if (failure) throw failure.reason;
    });
  } catch (error) {
    if (createdDraft) {
      try { await runAsync('gh', ['release', 'delete', tag, '--repo', REPOSITORY, '--yes'], { stdio: 'ignore' }); } catch { /* best effort */ }
    }
    throw error;
  } finally {
    rmSync(unpacked, { recursive: true, force: true });
  }

  if (!skipWitness) {
    const witness = JSON.parse(readFileSync(witnessFile, 'utf8'));
    if (witness.download?.build !== commit || witness.download.payload_sha256 !== built.payload_sha256 || witness.hello_payload_sha256 !== built.payload_sha256) {
      throw new Error(`${witnessFile} witnessed another build`);
    }
    if (witness.protocol_schema_sha256 !== protocol) {
      throw new Error(`${witnessFile} witnessed protocol ${witness.protocol_schema_sha256}, the commit has ${protocol}`);
    }
  }

  if (dryRun) {
    timings.total = Math.round(performance.now() - totalStart);
    await runAsync('git', ['-C', repo, 'worktree', 'remove', '--force', tree]);
    rmSync(state, { recursive: true, force: true });
    console.log(JSON.stringify({ dry_run: true, build: commit, engine_cache_hit: engineCacheHit, protocol_schema_sha256: protocol, release, timings_ms: timings }, null, 2));
    return;
  }

  // Stage 3: publish the draft GitHub release, commit the 2-file approval on
  // top of the shipped commit, merge it into release (so the site and the
  // server come from one commit) and into main, and push both atomically
  // (never force-push). Fixed dates keep the approval commit identical on reruns.
  let approval, releaseCommit, mainCommit;
  await timed('stage3_publish_and_push', async () => {
    if (publishDraft) {
      await runAsync('gh', ['release', 'edit', tag, '--draft=false', '--repo', REPOSITORY], { stdio: 'ignore' });
      say(`published GitHub release ${tag}`);
    }
    const indexFile = join(state, 'approval.index');
    const releaseJsonText = JSON.stringify(release, null, 2) + '\n';
    const commitDate = text('git', ['-C', repo, 'show', '-s', '--format=%cI', commit]);
    const gitEnv = { ...process.env, GIT_INDEX_FILE: indexFile, GIT_AUTHOR_DATE: commitDate, GIT_COMMITTER_DATE: commitDate };
    /** `base`'s tree with the approval's two files (qualification rendered from base's own copy). */
    const approvedTree = base => {
      const qual = renderQualification(text('git', ['-C', repo, 'show', `${base}:${QUALIFICATION_TS}`]), short, built, release.sha256, protocol);
      rmSync(indexFile, { force: true });
      try {
        run('git', ['-C', repo, 'read-tree', base], { env: gitEnv });
        run('git', ['-C', repo, 'update-index', '--cacheinfo', `100644,${gitBlob(qual)},${QUALIFICATION_TS}`], { env: gitEnv });
        run('git', ['-C', repo, 'update-index', '--cacheinfo', `100644,${gitBlob(releaseJsonText)},${RELEASE_JSON}`], { env: gitEnv });
        return text('git', ['-C', repo, 'write-tree'], { env: gitEnv });
      } finally { rmSync(indexFile, { force: true }); }
    };
    const approvalTree = approvedTree(commit);
    approval = text('git', ['-C', repo, 'commit-tree', approvalTree, '-p', commit, '-m', `Self-hosted: release ${tag}`, '-m', `Approve and offer build ${short}.`], { env: gitEnv });
    const isAncestor = (rev, of) => spawnSync('git', ['-C', repo, 'merge-base', '--is-ancestor', rev, of]).status === 0;
    for (let attempt = 0; ; attempt++) {
      await fetchOrigin(repo);
      const mainHead = text('git', ['-C', repo, 'rev-parse', 'origin/main']);
      const mainRelease = JSON.parse(text('git', ['-C', repo, 'show', `${mainHead}:${RELEASE_JSON}`]));
      const mainQual = text('git', ['-C', repo, 'show', `${mainHead}:${QUALIFICATION_TS}`]);

      let needMain = false;
      if (isAncestor(approval, mainHead) || (mainRelease?.build === commit && mainRelease?.sha256 === release.sha256 && mainQual.includes(built.payload_sha256) && mainQual.includes(protocol))) {
        mainCommit = mainHead; // the approval is already on main
      } else {
        if (mainRelease && mainRelease.release >= built.release) {
          throw new Error(`origin/main ${RELEASE_JSON} already offers release ${mainRelease.release}; ship only a newer commit`);
        }
        mainCommit = mainHead === commit ? approval
          : text('git', ['-C', repo, 'commit-tree', approvedTree(mainHead), '-p', mainHead, '-p', approval, '-m', `Merge release approval ${tag} into main`]);
        needMain = true;
      }

      let needRelease = false;
      const relHead = text('git', ['-C', repo, 'rev-parse', 'origin/release']);
      const relRelease = JSON.parse(text('git', ['-C', repo, 'show', `${relHead}:${RELEASE_JSON}`]));
      if (relRelease?.build === commit && relRelease?.sha256 === release.sha256) {
        // origin/release already deploys this exact build.
        releaseCommit = relHead;
      } else if (isAncestor(approval, relHead)) {
        throw new Error(`origin/release already holds ${approval.slice(0, 12)} but has since moved on`);
      } else {
        if (relRelease && relRelease.release >= built.release) {
          throw new Error(`origin/release ${RELEASE_JSON} already offers release ${relRelease.release}; ship only a newer commit`);
        }
        if (!snapshotStored) await timed('snapshot', () => runSnapshot(true));
        releaseCommit = text('git', ['-C', repo, 'commit-tree', approvalTree, '-p', relHead, '-p', approval, '-m', `Release ${short}: self-hosted server ${tag}`]);
        needRelease = true;
      }

      const refspecs = [];
      if (needMain) refspecs.push(`${mainCommit}:refs/heads/main`);
      if (needRelease) refspecs.push(`${releaseCommit}:refs/heads/release`);
      if (!refspecs.length) break;
      try {
        await runAsync('git', ['-C', repo, 'push', '--quiet', '--atomic', 'origin', ...refspecs]);
        break;
      } catch (error) {
        if (attempt >= 2) throw error;
        say('main/release moved during push; retrying fast-forward');
        await delay(1_000);
      }
    }
    say(`approval ${approval.slice(0, 12)} on ${short}, main ${mainCommit.slice(0, 12)}, release ${releaseCommit.slice(0, 12)}`);
  });

  // Stage 4: follow the Railway deployment (3s poll; 90s fallback to trimmed railway up).
  let deployment, uploaded = false;
  await timed('stage4_railway_deploy', async () => {
    const upload = async reason => {
      if (uploaded) throw new Error(`Railway deployed neither the push nor the upload of ${releaseCommit}`);
      uploaded = true;
      say(`${reason}; uploading ${releaseCommit.slice(0, 12)} with railway up`);
      const stage = join(state, 'release-files');
      rmSync(stage, { recursive: true, force: true }); mkdirSync(stage);
      try {
        await runAsync('sh', ['-c', 'r=$1; c=$2; d=$3; shift 3; git -C "$r" archive --format=tar "$c" -- "$@" | tar -x -C "$d"', 'archive', repo, releaseCommit, stage, ...DOCKER_PATHS]);
        await loggedRun(join(logs, 'railway-up.log'), 'railway', ['up', '--detach', '--no-gitignore', ...RAILWAY, '--message', `Release ${releaseCommit} (railway up: ${reason})`], { cwd: stage });
      } finally { rmSync(stage, { recursive: true, force: true }); }
    };
    const terminal = new Set(['FAILED', 'CRASHED', 'REMOVED']);
    for (let started = Date.now(); ;) {
      const list = JSON.parse(await textAsync('railway', ['deployment', 'list', ...RAILWAY, '--json']));
      const matches = list.filter(value => value.meta?.commitHash === releaseCommit || value.meta?.cliMessage?.includes(releaseCommit));
      const succeeded = matches.find(value => value.status === 'SUCCESS');
      if (succeeded) { deployment = succeeded; break; }
      const active = matches.find(value => !terminal.has(value.status) && value.status !== 'SKIPPED');
      const skipped = matches.find(value => value.status === 'SKIPPED');
      if (!active && !uploaded && (skipped || (!matches.length && Date.now() - started > 90_000))) {
        await upload(skipped ? `Railway skipped deployment ${skipped.id}` : 'Railway started no deployment within 90s');
        started = Date.now();
      } else if (!active && matches.length > 0 && matches.every(value => terminal.has(value.status))) {
        const latest = matches[0];
        throw new Error(`Railway deployment ${latest.id} of ${releaseCommit} is ${latest.status}`);
      } else if (Date.now() - started > 20 * 60_000) {
        const latest = active ?? matches[0];
        throw new Error(`Railway deployment ${latest?.id ?? 'unknown'} is still ${latest?.status ?? 'pending'} after 20 minutes`);
      }
      await delay(3_000);
    }
    say(`deployment ${deployment.id} SUCCESS`);
  });

  // Stage 5: production verification — /api/health + protocol hash over HTTPS
  // (falling back to a single SSH grep only for pre-meta commits).
  let healthBody, protocolVerifiedVia;
  await timed('stage5_prod_check', async () => {
    for (let attempt = 0; attempt < 30; attempt++) {
      if (attempt) await delay(2_000);
      let healthRes, pageRes;
      try {
        [healthRes, pageRes] = await Promise.all([
          fetch(`${SITE}/api/health`).then(async r => ({ status: r.status, body: await r.text() })),
          fetch(`${SITE}/`).then(async r => ({ status: r.status, body: await r.text() })),
        ]);
      } catch { continue; }
      if (healthRes.status !== 200) continue;
      let parsed;
      try { parsed = JSON.parse(healthRes.body); } catch { continue; }
      if (parsed?.ok !== true) continue;
      healthBody = parsed;
      if (pageRes.status === 200 && pageRes.body.includes(`<meta name="multiverse-protocol" content="${protocol}"`)) {
        protocolVerifiedVia = 'http-meta';
        return;
      }
      if (pageRes.status === 200 && !pageRes.body.includes('name="multiverse-protocol"')) {
        let count = 0;
        try { count = Number(await containerAsync(`grep -rlF ${protocol} /app/packages/multiverse/web/dist/assets | wc -l`)); } catch { continue; }
        if (count > 0) { protocolVerifiedVia = 'ssh-fallback'; return; }
      }
    }
    throw new Error(`Production check failed at ${SITE}: /api/health or protocol ${protocol} did not match after deployment ${deployment.id}`);
  });

  timings.total = Math.round(performance.now() - totalStart);
  const summary = {
    build: commit, release: release.release, github_release: `https://github.com/${REPOSITORY}/releases/tag/${tag}`,
    archive_sha256: release.sha256, payload_sha256: built.payload_sha256, protocol_schema_sha256: protocol,
    approval, main_commit: mainCommit, release_commit: releaseCommit, deployment: deployment.id,
    railway_up: deployment.meta?.commitHash !== releaseCommit,
    health: healthBody, protocol_verified_via: protocolVerifiedVia,
    snapshot: snapshotStored ?? (existsSync(join(state, 'snapshot.json')) ? JSON.parse(readFileSync(join(state, 'snapshot.json'), 'utf8')) : null),
    timings_ms: timings,
  };
  writeFileSync(join(state, 'ship.json'), JSON.stringify(summary, null, 2) + '\n');
  await runAsync('git', ['-C', repo, 'worktree', 'remove', '--force', tree]);
  rmSync(archive, { force: true });
  console.log(JSON.stringify(summary, null, 2));
  say(`shipped in ${(timings.total / 1000).toFixed(1)}s; running servers update automatically (${tag})`);
}

if (isMain) await ({ build, publish, ship, fill, frames })[command]();
