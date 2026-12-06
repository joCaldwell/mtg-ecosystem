// Check the public SDK bytes against the qualification pins in both the image's
// build and final layouts. The SDK is built from the tracked Rust export
// (packages/game-server/sdk/scripts/build.mjs); this check never generates,
// starts native code, installs or reads producer source. Every input is
// required: a missing pin fails, never skips.
//   sha256(dist/build.json) == sdk_build_manifest_sha256, and build.json pins
//   generation.json, every dist file and every shipped source file;
//   generation.json pins every generated file and the schema exports.
// `--tracked-schema` (build stage) also requires the tracked export to be the pin.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, lstatSync } from 'node:fs';
import { dirname, resolve, relative, join } from 'node:path';
import { fileURLToPath } from 'node:url';
const sdk = resolve(dirname(fileURLToPath(import.meta.resolve('@multiverse/game-server-sdk'))), '..');
const read = path => readFileSync(join(sdk, path));
const json = path => JSON.parse(read(path));
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const qualification = JSON.parse(readFileSync(new URL('../sdk-qualification.json', import.meta.url)));
const build = json('dist/build.json'), generation = json('generated/generation.json');
assert.equal(sha(read('dist/build.json')), qualification.sdk_build_manifest_sha256, 'SDK build manifest is not the qualified build');
assert.equal(build.generation_sha256, sha(read('generated/generation.json')));
assert.equal(build.schema_sha256, qualification.protocol_schema_sha256);
assert.equal(generation.schema_sha256, qualification.protocol_schema_sha256);
assert.equal(generation.bootstrap_schema_sha256, qualification.bootstrap_schema_sha256);
const schemas = process.argv.includes('--tracked-schema') ? 'schema' : 'generated';
assert.equal(sha(read(`${schemas}/protocol.schema.json`)), qualification.protocol_schema_sha256, `SDK ${schemas}/protocol.schema.json is not the qualified schema`);
assert.equal(sha(read(`${schemas}/bootstrap.schema.json`)), qualification.bootstrap_schema_sha256, `SDK ${schemas}/bootstrap.schema.json is not the qualified schema`);
const files = directory => readdirSync(join(sdk, directory)).sort().flatMap(name => {
  const path = `${directory}/${name}`, stat = lstatSync(join(sdk, path));
  assert.ok(!stat.isSymbolicLink(), `SDK symlink: ${path}`);
  if (stat.isDirectory()) return files(path);
  assert.ok(stat.isFile(), `SDK special file: ${path}`);
  return [path];
});
const check = (path, rows) => {
  assert.ok(!relative(sdk, resolve(sdk, path)).startsWith('..'), 'SDK manifest path escapes package');
  const row = rows.find(row => row.path === path);
  assert.ok(row, `Unverified SDK runtime file: ${path}`);
  assert.equal(sha(read(path)), row.sha256, `SDK runtime digest: ${path}`);
};
assert.deepEqual(['package.json', ...files('src')].sort(), build.package_sources.map(row => row.path).sort(), 'SDK source tree differs from the built inventory');
for (const row of build.package_sources) check(row.path, build.package_sources);
const generatedRows = generation.files.map(row => ({ ...row, path: `generated/${row.path}` }));
assert.deepEqual(files('generated').filter(path => /\.(ts|js)$/.test(path)).sort(), generatedRows.filter(row => /\.(ts|js)$/.test(row.path)).map(row => row.path).sort());
for (const row of generatedRows) check(row.path, generatedRows);
assert.deepEqual(files('dist').sort(), [...build.files.map(row => `dist/${row.path}`), 'dist/build.json'].sort());
for (const row of build.files) check(`dist/${row.path}`, build.files.map(row => ({ ...row, path: `dist/${row.path}` })));
const root = await import('@multiverse/game-server-sdk');
const browser = await import('@multiverse/game-server-sdk/browser');
const policies = await import('@multiverse/game-server-sdk/policies');
const producer = await import('@multiverse/game-server-sdk/presentation-producer');
assert.equal(root.GameClient, browser.GameClient);
assert.equal(typeof policies.foundationsPolicy, 'function');
assert.equal(typeof producer.producePresentation, 'function');
console.log(JSON.stringify({ sdk_public_runtime: 'verified', schema_sha256: build.schema_sha256,
  generation_sha256: build.generation_sha256, build_sha256: sha(read('dist/build.json')),
  exports: ['.', './browser', './policies', './presentation-producer'] }));
