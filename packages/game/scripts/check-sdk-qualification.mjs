// Check that the SDK build is current for the tracked Rust export: its schema
// identities are derived from the snapshot (schemaSha256), never stored. The gate runs it when the diff
// touches the SDK, protocol schema, wire types or consuming packages, or when the diff cannot be determined
// (scripts/check-engine-fast-gate.ts). As a command it first builds the SDK when its
// outputs do not match the tracked inputs by digest (always under the uncached
// gate), then requires a `verify` receipt for this generation and source tree,
// running `verify` when the receipt is stale. Both need the SDK's own lock
// installed; the build names the install command when it is not.
// A change that moves the export refreshes the schema in the same commit
// (packages/game-server/sdk/AGENTS.md).
//
// Usage: node packages/game/scripts/check-sdk-qualification.mjs
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { relative } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { schemaSha256 } from '../../game-server/sdk/scripts/protocol-schema.mjs';

const client = new URL('../', import.meta.url);
const sdk = new URL('../../game-server/sdk/', import.meta.url);
const repo = new URL('../../../', import.meta.url);
const hash = schemaSha256;
const fail = message => {
  throw new Error(`SDK qualification: ${message}; rebuild the SDK (packages/game-server/sdk/AGENTS.md)`);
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

// Digests only; no build, install or native invocation.
export function checkSdkQualification() {
  const qualification = json('sdk-qualification.json', client, 'the SDK qualification');
  const protocol = hash(bytes('schema/protocol.schema.json', sdk, 'scripts/refresh-schema.mjs'));
  const bootstrap = hash(bytes('schema/bootstrap.schema.json', sdk, 'scripts/refresh-schema.mjs'));
  const buildBytes = bytes('dist/build.json');
  const build = JSON.parse(buildBytes);
  if (build.schema_sha256 !== protocol) fail('the SDK build uses a different protocol schema');
  const generationBytes = bytes('generated/generation.json');
  if (hash(generationBytes) !== build.generation_sha256) fail('the SDK build has stale generation inputs');
  const generation = JSON.parse(generationBytes);
  if (generation.schema_sha256 !== protocol) fail('generation.json names a different protocol schema');
  if (generation.bootstrap_schema_sha256 !== bootstrap) fail('generation.json names a different bootstrap schema');
  for (const file of [...generation.files, { path: 'protocol.schema.json', sha256: generation.schema_sha256 }]) {
    if (hash(bytes(`generated/${file.path}`)) !== file.sha256) fail(`generated/${file.path} digest mismatch`);
  }
  for (const file of build.files) {
    if (hash(bytes(`dist/${file.path}`)) !== file.sha256) fail(`dist/${file.path} digest mismatch`);
  }
  for (const source of [...build.sources, ...build.package_sources, ...generation.standalone.sources]) {
    if (hash(bytes(source.path)) !== source.sha256) fail(`${source.path} changed after the SDK build`);
  }
  return { qualification, build, generation, protocol, build_manifest_sha256: hash(buildBytes) };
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
const node = (script, label, env = process.env) => {
  const result = spawnSync(process.execPath, [fileURLToPath(new URL(script, sdk))], { cwd: fileURLToPath(sdk), env, stdio: ['ignore', 'ignore', 'inherit'] });
  if (result.error || result.status !== 0) fail(`${label} failed`);
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let checked, verified = 'current';
  try {
    node('scripts/build.mjs', 'the SDK build');
    checked = checkSdkQualification();
    if (!receiptCurrent(checked.build)) {
      // build.mjs just built (or verified by digest) every generated/dist artifact;
      // clear MTG_ENGINE_GATE_NO_CACHE so verify.mjs validates those digests instead of rebuilding twice.
      const verifyEnv = { ...process.env };
      delete verifyEnv.MTG_ENGINE_GATE_NO_CACHE;
      node('scripts/verify.mjs', 'SDK verify (see packages/game-server/sdk/generated/verification.log)', verifyEnv);
      checked = checkSdkQualification();
      if (!receiptCurrent(checked.build)) fail('verification.json does not name this SDK build');
      verified = 'ran';
    }
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
  console.log(JSON.stringify({ sdk_qualification: 'verified', sdk_verify: verified, native_source: checked.qualification.native_source, protocol_schema_sha256: checked.protocol, sdk_build_manifest_sha256: checked.build_manifest_sha256 }));
}
