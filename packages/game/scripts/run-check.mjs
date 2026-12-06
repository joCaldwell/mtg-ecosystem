import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const pkgDir = fileURLToPath(new URL('../', import.meta.url));
const tsc = join(pkgDir, 'node_modules', 'typescript', 'bin', 'tsc');
const vite = join(pkgDir, 'node_modules', 'vite', 'bin', 'vite.js');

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

// Prepare qualified fixtures once; all downstream checks read generated/ without writing it.
const prep = await run('prepare:fixtures', process.execPath, ['scripts/prepare-fixtures.mjs']);
if (prep.out) process.stdout.write(prep.out);
if (prep.err) process.stderr.write(prep.err);
if (prep.code !== 0) process.exit(prep.code);

const results = await Promise.all([
  run('tsc:web', process.execPath, [tsc, '--noEmit']),
  run('tsc:server', process.execPath, [tsc, '-p', 'tsconfig.server.json', '--noEmit']),
  run('boundaries:web', process.execPath, ['scripts/check-boundaries.ts']),
  run('boundaries:preview', process.execPath, ['scripts/check-preview-boundaries.ts']),
  run('boundaries:ui', process.execPath, ['../game-ui/scripts/check-boundaries.mjs']),
  run('test', process.execPath, ['--test', 'tests/*.test.ts', 'test/*.test.ts']),
  run('vite:build', process.execPath, [vite, 'build']),
]);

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
