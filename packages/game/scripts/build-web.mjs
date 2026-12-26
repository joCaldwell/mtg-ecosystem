// Content-addressed Vite build for packages/game.
// Prepares fixtures (unless --skip-fixtures), then skips `vite build` when
// every source tree (web/, ../game-ui/src/, public/, fixtures/foundations-opening/),
// config/tsconfig/lockfile in game, game-ui and sdk, dotenv file (.env*),
// Vite-relevant env var, and dist/ output matches generated/vite-build-cache.json
// by SHA-256 (never mtime). Any extra CLI argument is passed straight through to
// `vite build` and bypasses the cache; MTG_ENGINE_GATE_NO_CACHE=1 also bypasses.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ensureFixturesPrepared } from './prepare-fixtures.mjs';

const defaultPkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');

export function parseBuildArgs(argv, env = process.env) {
  let skipFixtures = false;
  let quiet = false;
  const viteArgs = [];
  for (const arg of argv) {
    if (arg === '--skip-fixtures') skipFixtures = true;
    else if (arg === '--quiet') quiet = true;
    else viteArgs.push(arg);
  }
  const bypassCache = viteArgs.length > 0 || env.MTG_ENGINE_GATE_NO_CACHE === '1';
  return { skipFixtures, quiet, viteArgs, bypassCache };
}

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

function rootFiles(dir, pattern = null, prefix = '') {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter(name => !pattern || pattern.test(name))
    .filter(name => {
      try {
        return statSync(path.join(dir, name)).isFile();
      } catch {
        return false;
      }
    })
    .map(name => (prefix ? `${prefix}/${name}` : name))
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

export function hasDotenvExpansion(pkgDir = defaultPkgDir) {
  for (const rel of rootFiles(pkgDir, /^\.env(?:\.|$)/)) {
    const content = readFileSync(path.resolve(pkgDir, rel), 'utf8');
    if (content.includes('$')) return true;
  }
  return false;
}

function envSnapshot(env) {
  const vite = Object.keys(env)
    .filter(key => key.startsWith('VITE_'))
    .sort()
    .map(key => [key, env[key] ?? '']);
  return {
    mode: 'production',
    node_env: env.NODE_ENV ?? '',
    base_url: env.BASE_URL ?? '',
    upstream: env.MTG_CLIENT_UPSTREAM ?? '',
    vite,
  };
}

export function computeBuildInputs(pkgDir = defaultPkgDir, env = process.env) {
  const gameUiDir = path.resolve(pkgDir, '../game-ui');
  const treeFiles = [
    ...walkFiles(path.join(pkgDir, 'web'), 'web'),
    ...walkFiles(path.join(gameUiDir, 'src'), '../game-ui/src'),
    ...walkFiles(path.join(pkgDir, 'public'), 'public'),
    ...walkFiles(path.join(pkgDir, 'fixtures/foundations-opening'), 'fixtures/foundations-opening'),
  ];
  // Hash every regular or symlinked file at the packages/game root (covers
  // vite/postcss/tailwind/browserslist/tsconfig/package/dotenv files without a list).
  const gameRootFiles = rootFiles(pkgDir).filter(name => !name.endsWith('.tsbuildinfo'));
  const requiredConfigs = [
    'scripts/proxy-policy.ts',
    'scripts/build-web.mjs',
    'node_modules/vite/package.json',
    '../game-ui/package.json',
    '../game-ui/package-lock.json',
    '../game-server/sdk/package.json',
    '../game-server/sdk/dist/build.json',
    '../game-server/sdk/dist/browser.js',
    '../game-server/sdk/generated/dungeons.ts',
    '../game-server/tools/pool-symbols.json',
  ];
  const optionalConfigs = [
    '../../tsconfig.base.json',
    'node_modules/.package-lock.json',
    '../game-ui/node_modules/.package-lock.json',
  ].filter(rel => existsSync(path.resolve(pkgDir, rel)));

  const uiTsconfigs = rootFiles(gameUiDir, /^tsconfig(?:\.[^.]+)?\.json$/, '../game-ui');

  const allPaths = [...new Set([...gameRootFiles, ...requiredConfigs, ...optionalConfigs, ...uiTsconfigs, ...treeFiles])]
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

  const files = allPaths.map(rel => ({
    path: rel,
    sha256: sha(readFileSync(path.resolve(pkgDir, rel))),
  }));
  return {
    version: 2,
    env: envSnapshot(env),
    files,
  };
}

function distOutputs(pkgDir) {
  const distDir = path.join(pkgDir, 'dist');
  const bundleInputsFile = path.join(pkgDir, 'generated', 'bundle-inputs.json');
  if (!existsSync(bundleInputsFile)) return null;
  const files = walkFiles(distDir);
  if (files.length === 0) return null;
  return [
    { path: 'generated/bundle-inputs.json', sha256: sha(readFileSync(bundleInputsFile)) },
    ...files.map(rel => ({ path: `dist/${rel}`, sha256: sha(readFileSync(path.join(distDir, rel))) })),
  ];
}

function isCurrent(pkgDir, inputs) {
  try {
    const cacheFile = path.join(pkgDir, 'generated', 'vite-build-cache.json');
    if (!existsSync(cacheFile)) return false;
    const cached = JSON.parse(readFileSync(cacheFile, 'utf8'));
    const outputs = distOutputs(pkgDir);
    if (!outputs) return false;
    return cached.version === inputs.version
      && JSON.stringify(cached.env) === JSON.stringify(inputs.env)
      && JSON.stringify(cached.files) === JSON.stringify(inputs.files)
      && JSON.stringify(cached.outputs) === JSON.stringify(outputs);
  } catch {
    return false;
  }
}

export async function ensureWebBuilt({
  pkgDir = defaultPkgDir,
  env = process.env,
  skipFixtures = false,
  quiet = false,
  viteArgs = [],
  bypassCache = viteArgs.length > 0 || env.MTG_ENGINE_GATE_NO_CACHE === '1',
} = {}) {
  const noCache = env.MTG_ENGINE_GATE_NO_CACHE === '1';
  if (!skipFixtures) {
    await ensureFixturesPrepared({ force: noCache, quiet: true });
  }
  const effectiveBypass = bypassCache || hasDotenvExpansion(pkgDir);

  const preInputs = effectiveBypass ? null : computeBuildInputs(pkgDir, env);
  if (!effectiveBypass && isCurrent(pkgDir, preInputs)) {
    if (!quiet) console.log('Vite build current (digest match); skipping rebuild.');
    return false;
  }

  const viteBin = path.join(pkgDir, 'node_modules', 'vite', 'bin', 'vite.js');
  const result = spawnSync(process.execPath, [viteBin, 'build', ...viteArgs], {
    cwd: pkgDir,
    env,
    stdio: quiet ? ['ignore', 'ignore', 'inherit'] : ['ignore', 'inherit', 'inherit'],
  });
  if (result.error || result.status !== 0) {
    process.exit(result.status ?? 1);
  }

  if (!effectiveBypass && !hasDotenvExpansion(pkgDir)) {
    const postInputs = computeBuildInputs(pkgDir, env);
    const outputs = distOutputs(pkgDir);
    if (outputs && JSON.stringify(preInputs) === JSON.stringify(postInputs)) {
      const cacheFile = path.join(pkgDir, 'generated', 'vite-build-cache.json');
      mkdirSync(path.dirname(cacheFile), { recursive: true });
      const tmp = `${cacheFile}.${process.pid}.tmp`;
      writeFileSync(tmp, JSON.stringify({ ...postInputs, outputs }, null, 2) + '\n');
      renameSync(tmp, cacheFile);
    }
  }
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const parsed = parseBuildArgs(process.argv.slice(2), process.env);
  await ensureWebBuilt(parsed);
}
