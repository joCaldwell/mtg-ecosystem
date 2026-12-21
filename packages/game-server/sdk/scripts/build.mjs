// Build generated/ and dist/ from the tracked Rust export unless every output
// already matches it by digest: the schema against generation.json, then every
// generation, build-source, dist and package-source row. Existence and mtimes
// never count, so output left by another branch is rebuilt. `--force` or the
// uncached gate (MTG_ENGINE_GATE_NO_CACHE=1) always deletes and rebuilds.
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { trackedSchema } from './protocol-schema.mjs';

const sdk = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const read = file => fs.readFileSync(path.join(sdk, file));
const sourceTree = directory => fs.readdirSync(path.join(sdk, directory), { withFileTypes: true })
  .sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0).flatMap(entry => {
    const file = `${directory}/${entry.name}`;
    if (entry.isDirectory()) return sourceTree(file);
    if (!entry.isFile()) throw new Error(`Unexpected SDK source symlink or special file: ${file}`);
    return [file];
  });
const install = 'sh scripts/engine-env.sh npm --prefix packages/game-server/sdk ci --workspaces=false --ignore-scripts';

const lock = JSON.parse(read('package-lock.json'));
function checkLock() {
  for (const name of ['ajv', 'esbuild', 'json-schema-to-typescript', 'typescript']) {
    const installed = path.join(sdk, 'node_modules', name, 'package.json');
    const version = fs.existsSync(installed) ? JSON.parse(fs.readFileSync(installed)).version : undefined;
    if (version !== lock.packages[`node_modules/${name}`]?.version) throw new Error(`SDK dependencies are not installed from its lock (${name}); run from the repository root: ${install}`);
  }
}

function current() {
  try {
    const generationBytes = read('generated/generation.json');
    const generation = JSON.parse(generationBytes);
    const build = JSON.parse(read('dist/build.json'));
    const rows = [
      { path: 'generated/protocol.schema.json', sha256: generation.schema_sha256 },
      ...generation.files.map(row => ({ ...row, path: `generated/${row.path}` })),
      ...generation.standalone.sources, ...build.sources, ...build.package_sources,
      ...build.files.map(row => ({ ...row, path: `dist/${row.path}` })),
    ];
    const expectedSources = ['package.json', ...sourceTree('src')];
    return sha(fs.readFileSync(trackedSchema.protocol)) === generation.schema_sha256
      && sha(fs.readFileSync(trackedSchema.bootstrap)) === generation.bootstrap_schema_sha256
      && build.generation_sha256 === sha(generationBytes)
      && JSON.stringify(build.package_sources.map(row => row.path)) === JSON.stringify(expectedSources)
      && rows.every(row => sha(read(row.path)) === row.sha256);
  } catch {
    return false;
  }
}

export function ensureSdkBuilt({ force = process.env.MTG_ENGINE_GATE_NO_CACHE === '1', quiet = false } = {}) {
  checkLock();
  if (!force && current()) {
    if (!quiet) console.log(JSON.stringify({ status: 'sdk-current' }));
    return false;
  }
  for (const directory of ['generated', 'dist']) fs.rmSync(path.join(sdk, directory), { recursive: true, force: true });
  for (const script of ['scripts/generate.mjs', 'scripts/build-browser.mjs']) {
    const result = spawnSync(process.execPath, [script], { cwd: sdk, stdio: ['ignore', quiet ? 'ignore' : 'inherit', 'inherit'] });
    if (result.error || result.status !== 0) throw new Error(`SDK build failed at ${script}`);
  }
  if (!current()) throw new Error('SDK build output does not match its own manifests');
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  ensureSdkBuilt({ force: process.argv.includes('--force') || process.env.MTG_ENGINE_GATE_NO_CACHE === '1' });
}
