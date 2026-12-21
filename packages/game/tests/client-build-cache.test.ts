import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';

const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const write = (root: string, rel: string, text: string) => {
  const full = path.join(root, rel);
  mkdirSync(path.dirname(full), { recursive: true });
  writeFileSync(full, text);
};

function makeSandbox() {
  const root = mkdtempSync(path.join(tmpdir(), 'client-build-cache-'));
  const game = path.join(root, 'packages/game');
  for (const rel of [
    'packages/game/index.html',
    'packages/game/vite.config.ts',
    'packages/game/scripts/proxy-policy.ts',
    'packages/game/scripts/build-web.mjs',
    'packages/game/scripts/prepare-fixtures.mjs',
    'packages/game/scripts/check-sdk-qualification.mjs',
    'packages/game/package.json',
    'packages/game/package-lock.json',
    'packages/game/tsconfig.json',
    'packages/game/sdk-qualification.json',
    'packages/game/node_modules/vite/package.json',
    'packages/game/web/src/main.ts',
    'packages/game/public/robots.txt',
    'packages/game-ui/package.json',
    'packages/game-ui/package-lock.json',
    'packages/game-ui/tsconfig.json',
    'packages/game-ui/src/index.ts',
    'packages/game-server/sdk/package.json',
    'packages/game-server/sdk/package-lock.json',
    'packages/game-server/sdk/schema/protocol.schema.json',
    'packages/game-server/sdk/schema/bootstrap.schema.json',
    'packages/game-server/sdk/generated/generation.json',
    'packages/game-server/sdk/dist/build.json',
    'packages/game-server/sdk/dist/browser.js',
    'packages/game-server/sdk/scripts/protocol-schema.mjs',
    'packages/game-server/tools/pool-symbols.json',
  ]) write(root, rel, `{ "file": "${rel}" }\n`);
  const fixtures = { 'opening-seat0.json': '{"a":1}', 'presentation.json': '{"b":2}', 'presentation.schema.json': '{"c":3}' };
  for (const [name, body] of Object.entries(fixtures)) write(root, `packages/game/fixtures/foundations-opening/${name}`, body);
  write(root, 'packages/game/fixtures/foundations-opening/provenance.json', JSON.stringify({
    files: Object.entries(fixtures).map(([filePath, body]) => ({ path: filePath, sha256: sha(body) })),
  }));
  return { root, game, fixtures };
}

test('build-web cache keys dotenv, game-ui tsconfig and public contents, and passes through Vite CLI args', async () => {
  const { parseBuildArgs, computeBuildInputs, hasDotenvExpansion } = await import(new URL('../scripts/build-web.mjs', import.meta.url).href);
  const parsed = parseBuildArgs(['--mode', 'staging', '--base', '/stage/', '--outDir', 'dist-staging'], {});
  assert.deepEqual(parsed.viteArgs, ['--mode', 'staging', '--base', '/stage/', '--outDir', 'dist-staging']);
  assert.equal(parsed.bypassCache, true);
  assert.equal(parseBuildArgs(['--skip-fixtures'], {}).bypassCache, false);
  assert.equal(parseBuildArgs([], { MTG_ENGINE_GATE_NO_CACHE: '1' }).bypassCache, true);

  const { root, game } = makeSandbox();
  try {
    const key = (env = {}) => JSON.stringify(computeBuildInputs(game, env));
    const base = key();
    write(root, 'external.env', 'NODE_ENV=development\n');
    symlinkSync(path.join(root, 'external.env'), path.join(game, '.env.production.local'));
    const withDotenv = key();
    assert.notEqual(withDotenv, base, 'symlinked .env.production.local must invalidate Vite cache');
    assert.equal(hasDotenvExpansion(game), false);
    write(root, 'external.env', 'VITE_LABEL=${SITE_LABEL}\n');
    assert.equal(hasDotenvExpansion(game), true, 'dotenv $ expansion must bypass Vite cache');
    write(root, 'packages/game/postcss.config.cjs', 'module.exports = {};\n');
    const withPostcss = key();
    assert.notEqual(withPostcss, withDotenv, 'root postcss.config.cjs must invalidate Vite cache');
    write(root, 'packages/game-ui/tsconfig.json', '{ "compilerOptions": { "strict": false } }\n');
    const withUiTsconfig = key();
    assert.notEqual(withUiTsconfig, withPostcss, 'game-ui/tsconfig.json must invalidate Vite cache');
    write(root, 'packages/game/public/robots.txt', 'User-agent: *\nDisallow: /\n');
    assert.notEqual(key(), withUiTsconfig, 'public/ file bytes must invalidate Vite cache');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('prepare-fixtures rejects missing provenance entries and external schema $ref', async () => {
  const { collectFixtureInputs } = await import(new URL('../scripts/prepare-fixtures.mjs', import.meta.url).href);
  const { root, game, fixtures } = makeSandbox();
  try {
    assert.ok(collectFixtureInputs(game).some((row: { path: string }) => row.path.endsWith('presentation.schema.json')));
    const extSchema = '{"$ref":"./other.json"}';
    write(root, 'packages/game/fixtures/foundations-opening/presentation.schema.json', extSchema);
    write(root, 'packages/game/fixtures/foundations-opening/provenance.json', JSON.stringify({
      files: Object.entries({ ...fixtures, 'presentation.schema.json': extSchema }).map(([filePath, body]) => ({ path: filePath, sha256: sha(body) })),
    }));
    assert.throws(() => collectFixtureInputs(game), /External schema reference is forbidden/);
    write(root, 'packages/game/fixtures/foundations-opening/provenance.json', JSON.stringify({
      files: Object.entries(fixtures).filter(([name]) => name !== 'presentation.schema.json').map(([filePath, body]) => ({ path: filePath, sha256: sha(body) })),
    }));
    assert.throws(() => collectFixtureInputs(game), /missing required file: presentation\.schema\.json/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
