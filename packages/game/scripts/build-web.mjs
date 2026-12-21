// Content-addressed Vite build for packages/game.
// Prepares fixtures (unless --skip-fixtures), then skips `vite build` when
// every config, lock, symbol, resolved bundle input, source-tree file listing,
// and dist/ output matches generated/vite-build-cache.json by SHA-256 (never
// mtime). Pass --force or set MTG_ENGINE_GATE_NO_CACHE=1 to force a rebuild.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ensureFixturesPrepared } from './prepare-fixtures.mjs';

const pkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const viteBin = path.join(pkgDir, 'node_modules', 'vite', 'bin', 'vite.js');
const cacheFile = path.join(pkgDir, 'generated', 'vite-build-cache.json');
const bundleInputsFile = path.join(pkgDir, 'generated', 'bundle-inputs.json');
const distDir = path.join(pkgDir, 'dist');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');

function walkFiles(dir, prefix = '') {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
    .flatMap(entry => {
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) return walkFiles(full, rel);
      if (!entry.isFile()) throw new Error(`Unexpected non-file entry in build tree: ${rel}`);
      return [rel];
    });
}

function staticConfigInputs() {
  const poolPath = '../game-server/tools/pool-symbols.json';
  const pool = JSON.parse(readFileSync(path.join(pkgDir, poolPath), 'utf8'));
  const symbolPaths = Object.keys(pool).sort().map(rel => `../game-ui/src/symbols/${rel}`);
  return [
    'vite.config.ts',
    'scripts/proxy-policy.ts',
    'scripts/build-web.mjs',
    'package.json',
    'package-lock.json',
    'tsconfig.json',
    'node_modules/vite/package.json',
    '../game-ui/package.json',
    '../game-server/sdk/package.json',
    '../game-server/sdk/dist/build.json',
    poolPath,
    ...symbolPaths,
  ];
}

function hashPaths(relPaths) {
  const seen = new Set();
  const rows = [];
  for (const raw of relPaths) {
    const rel = raw.split('?', 1)[0];
    if (seen.has(rel)) continue;
    seen.add(rel);
    rows.push({ path: rel, sha256: sha(readFileSync(path.join(pkgDir, rel))) });
  }
  rows.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  return rows;
}

function treeInventory() {
  return {
    web_src: walkFiles(path.join(pkgDir, 'web/src')),
    game_ui_src: walkFiles(path.join(pkgDir, '../game-ui/src')),
    public: walkFiles(path.join(pkgDir, 'public')),
  };
}

function distOutputs() {
  const files = walkFiles(distDir);
  if (files.length === 0) return null;
  return [
    { path: 'generated/bundle-inputs.json', sha256: sha(readFileSync(bundleInputsFile)) },
    ...files.map(rel => ({ path: `dist/${rel}`, sha256: sha(readFileSync(path.join(distDir, rel))) })),
  ];
}

function buildState() {
  if (!existsSync(bundleInputsFile)) return null;
  const bundle = JSON.parse(readFileSync(bundleInputsFile, 'utf8'));
  if (!Array.isArray(bundle.runtime_inputs) || bundle.runtime_inputs.length === 0) return null;
  const outputs = distOutputs();
  if (!outputs) return null;
  return {
    version: 1,
    node_env: process.env.NODE_ENV ?? '',
    trees: treeInventory(),
    inputs: hashPaths([...staticConfigInputs(), ...bundle.runtime_inputs]),
    outputs,
  };
}

function isCurrent() {
  try {
    if (!existsSync(cacheFile)) return false;
    const cached = JSON.parse(readFileSync(cacheFile, 'utf8'));
    const live = buildState();
    if (!live) return false;
    return cached.version === live.version
      && cached.node_env === live.node_env
      && JSON.stringify(cached.trees) === JSON.stringify(live.trees)
      && JSON.stringify(cached.inputs) === JSON.stringify(live.inputs)
      && JSON.stringify(cached.outputs) === JSON.stringify(live.outputs);
  } catch {
    return false;
  }
}

function preBuildSourceDigest() {
  const trees = treeInventory();
  const paths = [
    ...staticConfigInputs(),
    'index.html',
    ...trees.web_src.map(f => `web/src/${f}`),
    ...trees.game_ui_src.map(f => `../game-ui/src/${f}`),
    ...trees.public.map(f => `public/${f}`),
    ...walkFiles(path.join(pkgDir, 'fixtures/foundations-opening')).map(f => `fixtures/foundations-opening/${f}`),
  ];
  return sha(JSON.stringify({ node_env: process.env.NODE_ENV ?? '', files: hashPaths(paths) }));
}

export async function ensureWebBuilt({
  force = process.env.MTG_ENGINE_GATE_NO_CACHE === '1',
  skipFixtures = false,
  quiet = false,
} = {}) {
  if (!skipFixtures) {
    await ensureFixturesPrepared({ force, quiet: true });
  }
  if (!force && isCurrent()) {
    if (!quiet) console.log('Vite build current (digest match); skipping rebuild.');
    return false;
  }

  const preDigest = preBuildSourceDigest();
  const result = spawnSync(process.execPath, [viteBin, 'build'], {
    cwd: pkgDir,
    stdio: quiet ? ['ignore', 'ignore', 'inherit'] : ['ignore', 'inherit', 'inherit'],
  });
  if (result.error || result.status !== 0) {
    process.exit(result.status ?? 1);
  }

  const postDigest = preBuildSourceDigest();
  if (!force && preDigest === postDigest) {
    const state = buildState();
    if (state) {
      mkdirSync(path.dirname(cacheFile), { recursive: true });
      const tmp = `${cacheFile}.${process.pid}.tmp`;
      writeFileSync(tmp, JSON.stringify(state, null, 2) + '\n');
      renameSync(tmp, cacheFile);
    }
  }
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await ensureWebBuilt({
    force: process.argv.includes('--force') || process.env.MTG_ENGINE_GATE_NO_CACHE === '1',
    skipFixtures: process.argv.includes('--skip-fixtures'),
    quiet: process.argv.includes('--quiet'),
  });
}
