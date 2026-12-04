// Check that the tracked SDK bytes are the ones sdk-qualification.json pins.
// Node builtins only: no install, generation, native invocation or writes, so
// check:engine runs it on every engine change (scripts/check-engine-driver.ts),
// before and without any SDK export. The schema exports (`*.schema.json`) are
// untracked and written only by an explicit SDK verify: each is checked when
// present and skipped when absent. Every other input is tracked and required.
// A change that regenerates the SDK must refresh the qualification in the same
// commit (docs/game-client.md#qualification).
//
// Usage: node packages/game/scripts/check-sdk-qualification.mjs
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { relative } from 'node:path';
import { fileURLToPath } from 'node:url';

// `identity: false` skips generated/sdk-identity.ts, which prepare-fixtures
// rewrites from the checked build.
export function checkSdkQualification({ identity = true } = {}) {
  const client = new URL('../', import.meta.url);
  const sdk = new URL('../../game-server/sdk/', import.meta.url);
  const repo = new URL('../../../', import.meta.url);
  const hash = bytes => createHash('sha256').update(bytes).digest('hex');
  const fail = message => {
    throw new Error(`SDK qualification: ${message}; re-qualify (packages/game/README.md)`);
  };
  const exported = path => path.endsWith('.schema.json');
  // A tracked input: its absence names the file and the step that writes it.
  const bytes = (path, root = sdk, producer = 'the SDK verify') => {
    const url = new URL(path, root);
    if (!existsSync(url)) {
      fail(`tracked input ${relative(fileURLToPath(repo), fileURLToPath(url))} is missing (written by ${producer}; restore it from Git)`);
    }
    return readFileSync(url);
  };
  const json = (path, root = sdk, producer) => JSON.parse(bytes(path, root, producer));
  // An untracked schema export: checked only when an SDK verify wrote it.
  const present = path => {
    const url = new URL(path, sdk);
    return existsSync(url) ? readFileSync(url) : null;
  };
  const qualification = json('sdk-qualification.json', client, 'the SDK re-qualification');
  const buildBytes = bytes('dist/build.json');
  if (hash(buildBytes) !== qualification.sdk_build_manifest_sha256) fail('dist/build.json differs from the qualified SDK build');
  const build = JSON.parse(buildBytes);
  if (build.schema_sha256 !== qualification.protocol_schema_sha256) fail('the SDK build uses a different protocol schema');
  const generationBytes = bytes('generated/generation.json');
  if (hash(generationBytes) !== build.generation_sha256) fail('the SDK build has stale generation inputs');
  const generation = JSON.parse(generationBytes);
  if (generation.schema_sha256 !== qualification.protocol_schema_sha256) fail('generation.json names a different protocol schema');
  if (generation.bootstrap_schema_sha256 !== qualification.bootstrap_schema_sha256) fail('generation.json names a different bootstrap schema');
  const verification = json('generated/verification.json');
  if (verification.generation_manifest_sha256 !== build.generation_sha256) fail('verification.json verified a different generation');
  if (verification.generation?.schema_sha256 !== qualification.protocol_schema_sha256) fail('verification.json verified a different protocol schema');
  for (const file of generation.files) {
    const path = `generated/${file.path}`;
    const content = exported(path) ? present(path) : bytes(path);
    if (content !== null && hash(content) !== file.sha256) fail(`${path} digest mismatch`);
  }
  for (const file of build.files) {
    if (hash(bytes(`dist/${file.path}`)) !== file.sha256) fail(`dist/${file.path} digest mismatch`);
  }
  for (const source of build.sources) {
    if (hash(bytes(source.path)) !== source.sha256) fail(`${source.path} changed after the browser build`);
  }
  const schema = present('generated/protocol.schema.json');
  if (schema !== null && hash(schema) !== qualification.protocol_schema_sha256) {
    fail('generated/protocol.schema.json is not the qualified schema');
  }
  const expected = `export const protocolSchemaHash = '${qualification.protocol_schema_sha256}' as const;\n`;
  if (identity && bytes('generated/sdk-identity.ts', client, 'packages/game prepare:fixtures').toString('utf8') !== expected) fail('generated/sdk-identity.ts names a different schema');
  return { qualification, build, generation };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let qualification;
  try {
    ({ qualification } = checkSdkQualification());
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
  console.log(JSON.stringify({ sdk_qualification: 'verified', native_source: qualification.native_source, protocol_schema_sha256: qualification.protocol_schema_sha256, sdk_build_manifest_sha256: qualification.sdk_build_manifest_sha256 }));
}
