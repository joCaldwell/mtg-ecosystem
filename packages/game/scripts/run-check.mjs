import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ensureFixturesPrepared } from './prepare-fixtures.mjs';

const pkgDir = fileURLToPath(new URL('../', import.meta.url));
const tsc = join(pkgDir, 'node_modules', 'typescript', 'bin', 'tsc');
const noCache = process.env.MTG_ENGINE_GATE_NO_CACHE === '1';
const typecheckOnly = process.argv.includes('--typecheck');

function run(label, cmd, args) {
  return new Promise((resolve) => {
    const child = spawn(cmd, args, { cwd: pkgDir, stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '', err = '';
    child.stdout.on('data', (d) => { out += d; });
    child.stderr.on('data', (d) => { err += d; });
    child.on('error', (e) => resolve({ label, code: 1, out, err: `${err}${e.message}\n` }));
    child.on('close', (code) => resolve({ label, code: code ?? 1, out, err }));
  });
}

if (!typecheckOnly) {
  // Prepare qualified fixtures once; all downstream checks read generated/ without writing it.
  await ensureFixturesPrepared({ force: noCache });
}

const noCacheFlags = noCache ? ['--incremental', 'false'] : [];
const steps = [
  run('tsc:web', process.execPath, [tsc, '--noEmit', ...noCacheFlags]),
  run('tsc:server', process.execPath, [tsc, '-p', 'tsconfig.server.json', '--noEmit', ...noCacheFlags]),
];
if (!typecheckOnly) {
  steps.push(
    run('boundaries:web', process.execPath, ['scripts/check-boundaries.ts']),
    run('boundaries:ui', process.execPath, ['../game-ui/scripts/check-boundaries.mjs']),
    run('test', process.execPath, ['--test', '--test-reporter=../../scripts/quiet-test-reporter.mjs', 'tests/*.test.ts', 'test/*.test.ts']),
    run('vite:build', process.execPath, ['scripts/build-web.mjs', '--skip-fixtures']),
  );
}

const results = await Promise.all(steps);

let failed = false;
for (const r of results) {
  if (r.label === 'test' || r.code !== 0) {
    if (r.out) process.stdout.write(r.out);
    if (r.err) process.stderr.write(r.err);
  }
  if (r.code !== 0) {
    console.error(`[${r.label}] failed with exit code ${r.code}`);
    failed = true;
  }
}
if (failed) process.exit(1);
