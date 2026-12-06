// Check that the SDK built from the tracked Rust export is the one
// sdk-qualification.json pins. The gate runs it on every engine change
// (scripts/check-engine-driver.ts). As a command it first builds the SDK when its
// outputs do not match the tracked inputs by digest (always under the uncached
// gate), then requires a `verify` receipt for this generation and source tree,
// running `verify` when the receipt is stale. Both need the SDK's own lock
// installed; the build names the install command when it is not.
// A change that moves the export refreshes the schema and the pins in the same
// commit (packages/game-server/sdk/AGENTS.md).
//
// Usage: node packages/game/scripts/check-sdk-qualification.mjs
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { relative } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const client = new URL('../', import.meta.url);
const sdk = new URL('../../game-server/sdk/', import.meta.url);
const repo = new URL('../../../', import.meta.url);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const fail = message => {
  throw new Error(`SDK qualification: ${message}; re-pin (packages/game-server/sdk/AGENTS.md)`);
};
// Every input is required; absence names the file and the step that writes it.
const bytes = (path, root = sdk, producer = 'the SDK build') => {
  const url = new URL(path, root);
  if (!existsSync(url)) {
    fail(`${relative(fileURLToPath(repo), fileURLToPath(url))} is missing (written by ${producer})`);
  }
  return readFileSync(url);
};
const json = (path, root = sdk, producer) => JSON.parse(bytes(path, root, producer));

// Pins only; no build, install or native invocation. `identity: false` skips
// generated/sdk-identity.ts, which prepare-fixtures rewrites from the checked build.
export function checkSdkQualification({ identity = true } = {}) {
  const qualification = json('sdk-qualification.json', client, 'the SDK re-pin');
  for (const [file, pin] of [['protocol', 'protocol_schema_sha256'], ['bootstrap', 'bootstrap_schema_sha256']]) {
    if (hash(bytes(`schema/${file}.schema.json`, sdk, 'scripts/refresh-schema.mjs')) !== qualification[pin]) fail(`schema/${file}.schema.json is not the qualified schema`);
  }
  const buildBytes = bytes('dist/build.json');
  if (hash(buildBytes) !== qualification.sdk_build_manifest_sha256) fail('dist/build.json differs from the qualified SDK build');
  const build = JSON.parse(buildBytes);
  if (build.schema_sha256 !== qualification.protocol_schema_sha256) fail('the SDK build uses a different protocol schema');
  const generationBytes = bytes('generated/generation.json');
  if (hash(generationBytes) !== build.generation_sha256) fail('the SDK build has stale generation inputs');
  const generation = JSON.parse(generationBytes);
  if (generation.schema_sha256 !== qualification.protocol_schema_sha256) fail('generation.json names a different protocol schema');
  if (generation.bootstrap_schema_sha256 !== qualification.bootstrap_schema_sha256) fail('generation.json names a different bootstrap schema');
  for (const file of [...generation.files, { path: 'protocol.schema.json', sha256: generation.schema_sha256 }]) {
    if (hash(bytes(`generated/${file.path}`)) !== file.sha256) fail(`generated/${file.path} digest mismatch`);
  }
  for (const file of build.files) {
    if (hash(bytes(`dist/${file.path}`)) !== file.sha256) fail(`dist/${file.path} digest mismatch`);
  }
  for (const source of [...build.sources, ...build.package_sources, ...generation.standalone.sources]) {
    if (hash(bytes(source.path)) !== source.sha256) fail(`${source.path} changed after the SDK build`);
  }
  const expected = `export const protocolSchemaHash = '${qualification.protocol_schema_sha256}' as const;\n`;
  if (identity && bytes('generated/sdk-identity.ts', client, 'packages/game prepare:fixtures').toString('utf8') !== expected) fail('generated/sdk-identity.ts names a different schema');
  return { qualification, build, generation };
}

// The SDK tree `verify` inventories (scripts/verify.mjs walk()).
function sourceFiles(directory = sdk, prefix = '') {
  return readdirSync(directory, { withFileTypes: true }).sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0).flatMap(entry => {
    if (['generated', 'node_modules', 'dist'].includes(entry.name)) return [];
    const path = `${prefix}${entry.name}`;
    if (entry.isDirectory()) return sourceFiles(new URL(`${entry.name}/`, directory), `${path}/`);
    const content = readFileSync(new URL(entry.name, directory));
    return [{ path, bytes: content.length, sha256: hash(content) }];
  });
}
// A passed `verify` (generation, strict types, SDK tests) for exactly this build.
function receiptCurrent(build) {
  const url = new URL('generated/verification.json', sdk);
  if (!existsSync(url)) return false;
  const verification = JSON.parse(readFileSync(url));
  return verification.status === 'preliminary-sdk-checks-passed'
    && verification.generation_manifest_sha256 === build.generation_sha256
    && JSON.stringify(verification.source_files) === JSON.stringify(sourceFiles().sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}
const node = (script, label) => {
  const result = spawnSync(process.execPath, [fileURLToPath(new URL(script, sdk))], { cwd: fileURLToPath(sdk), stdio: ['ignore', 'ignore', 'inherit'] });
  if (result.error || result.status !== 0) fail(`${label} failed`);
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let qualification, verified = 'current';
  try {
    node('scripts/build.mjs', 'the SDK build');
    let build;
    ({ qualification, build } = checkSdkQualification());
    if (!receiptCurrent(build)) {
      node('scripts/verify.mjs', 'SDK verify (see packages/game-server/sdk/generated/verification.log)');
      ({ build } = checkSdkQualification());
      if (!receiptCurrent(build)) fail('verification.json does not name this SDK build');
      verified = 'ran';
    }
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
  console.log(JSON.stringify({ sdk_qualification: 'verified', sdk_verify: verified, native_source: qualification.native_source, protocol_schema_sha256: qualification.protocol_schema_sha256, sdk_build_manifest_sha256: qualification.sdk_build_manifest_sha256 }));
}
