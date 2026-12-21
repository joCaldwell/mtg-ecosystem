// Local preparation. Builds the SDK from the tracked Rust export when its output
// is stale by digest (packages/game-server/sdk/scripts/build.mjs), then uses its
// locked generator/validator; never starts Cargo or invokes the producer.
// Results are cached under generated/fixture-cache.json keyed on the SHA-256 of
// every input and output file (never mtime). Pass --force or set
// MTG_ENGINE_GATE_NO_CACHE=1 to rebuild unconditionally.
import { createRequire } from 'node:module';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ensureSdkBuilt } from '../../game-server/sdk/scripts/build.mjs';
import { checkSdkQualification } from './check-sdk-qualification.mjs';
import { protocolRootSchema } from '../../game-server/sdk/scripts/protocol-schema.mjs';

const defaultPkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const fixtureRoot = new URL('../fixtures/foundations-opening/', import.meta.url);
const generated = new URL('../generated/', import.meta.url);
const cacheFile = path.join(defaultPkgDir, 'generated', 'fixture-cache.json');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');

export const REQUIRED_FIXTURE_FILES = [
  'opening-seat0.json',
  'presentation.json',
  'presentation.schema.json',
];

export function rejectExternalRefs(value) {
  if (!value || typeof value !== 'object') return;
  if (typeof value.$ref === 'string' && !value.$ref.startsWith('#')) {
    throw new Error(`External schema reference is forbidden: ${value.$ref}`);
  }
  for (const child of Object.values(value)) rejectExternalRefs(child);
}

export function collectFixtureInputs(pkgDir = defaultPkgDir) {
  const provenancePath = 'fixtures/foundations-opening/provenance.json';
  const pins = JSON.parse(readFileSync(path.resolve(pkgDir, provenancePath), 'utf8'));
  if (!Array.isArray(pins.files)) throw new Error('Fixture provenance missing files array');
  const pinnedByPath = new Map(pins.files.map(file => [file.path, file.sha256]));
  for (const required of REQUIRED_FIXTURE_FILES) {
    if (!pinnedByPath.has(required)) {
      throw new Error(`Fixture provenance missing required file: ${required}`);
    }
  }
  rejectExternalRefs(JSON.parse(readFileSync(path.resolve(pkgDir, 'fixtures/foundations-opening/presentation.schema.json'), 'utf8')));
  const fixtureRelPaths = [...new Set([...REQUIRED_FIXTURE_FILES, ...pins.files.map(file => file.path)])]
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))
    .map(file => `fixtures/foundations-opening/${file}`);

  const relPaths = [
    provenancePath,
    ...fixtureRelPaths,
    'sdk-qualification.json',
    '../game-server/sdk/schema/protocol.schema.json',
    '../game-server/sdk/schema/bootstrap.schema.json',
    '../game-server/sdk/generated/generation.json',
    '../game-server/sdk/dist/build.json',
    '../game-server/sdk/package-lock.json',
    'scripts/prepare-fixtures.mjs',
    'scripts/check-sdk-qualification.mjs',
    '../game-server/sdk/scripts/protocol-schema.mjs',
  ];
  const entries = relPaths.map(rel => ({
    path: rel,
    sha256: hash(readFileSync(path.resolve(pkgDir, rel))),
  }));
  const digestByPath = new Map(entries.map(row => [row.path, row.sha256]));
  // Always validate every pinned fixture digest, including every required input.
  for (const file of pins.files) {
    if (digestByPath.get(`fixtures/foundations-opening/${file.path}`) !== file.sha256) {
      throw new Error(`Fixture digest mismatch: ${file.path}`);
    }
  }
  return entries;
}

function outputDigests(pkgDir = defaultPkgDir) {
  return ['generated/presentation.d.ts', 'generated/fixture-verification.json'].map(rel => ({
    path: rel,
    sha256: hash(readFileSync(path.resolve(pkgDir, rel))),
  }));
}

function cacheCurrent(inputs) {
  try {
    if (!existsSync(cacheFile)) return false;
    const cached = JSON.parse(readFileSync(cacheFile, 'utf8'));
    if (cached.version !== 2 || cached.generator !== 'json-schema-to-typescript@16.0.0') return false;
    if (JSON.stringify(cached.inputs) !== JSON.stringify(inputs)) return false;
    return JSON.stringify(cached.outputs) === JSON.stringify(outputDigests());
  } catch {
    return false;
  }
}

export async function ensureFixturesPrepared({ force = process.env.MTG_ENGINE_GATE_NO_CACHE === '1', quiet = false } = {}) {
  ensureSdkBuilt({ force, quiet: true });
  const preInputs = collectFixtureInputs();
  if (!force && cacheCurrent(preInputs)) {
    if (!quiet) console.log('Pinned fixtures current (digest match); skipping regeneration.');
    return false;
  }

  const sdkRequire = createRequire(new URL('../../game-server/sdk/package.json', import.meta.url));
  if (sdkRequire('json-schema-to-typescript/package.json').version !== '16.0.0') throw new Error('Install the pinned SDK generator before fixture preparation');
  const [{ default: ts }, { compile }, { Ajv }] = await Promise.all([
    import('typescript'),
    Promise.resolve(sdkRequire('json-schema-to-typescript')),
    Promise.resolve(sdkRequire('ajv')),
  ]);
  const read = async name => readFile(new URL(name, fixtureRoot));
  const pins = JSON.parse(await read('provenance.json'));
  const { qualification } = checkSdkQualification();
  for (const file of pins.files) {
    if (hash(await read(file.path)) !== file.sha256) throw new Error(`Fixture digest mismatch: ${file.path}`);
  }
  const protocolBytes = await readFile(new URL('../../game-server/sdk/schema/protocol.schema.json', import.meta.url));
  const protocol = JSON.parse(protocolBytes);
  const sdkRoot = new URL('../../game-server/sdk/', import.meta.url);
  const presentationSchema = JSON.parse(await read('presentation.schema.json'));
  rejectExternalRefs(presentationSchema);
  const presentation = JSON.parse(await read('presentation.json'));
  const opening = JSON.parse(await read('opening-seat0.json'));
  const ajv = new Ajv({ strict: true, allErrors: false, coerceTypes: false, useDefaults: false, removeAdditional: false });
  for (const [name, maximum] of [['uint8', 255], ['uint32', 4_294_967_295], ['uint64', Number.MAX_SAFE_INTEGER], ['uint', Number.MAX_SAFE_INTEGER]]) {
    ajv.addFormat(name, { type: 'number', validate: number => Number.isSafeInteger(number) && number >= 0 && number <= maximum });
  }
  if (!ajv.validate(presentationSchema, presentation)) throw new Error('Producer presentation schema rejected fixture');
  if (!ajv.validate(protocolRootSchema(protocol, 'resume'), opening.resume)) throw new Error('Native resume schema rejected fixture');
  if (opening.resume.catalog_sha256 !== presentation.catalog_sha256 || presentation.catalog_sha256 !== pins.catalog_sha256) throw new Error('Fixture catalog binding mismatch');
  if (opening.resume.viewer !== 0 || opening.resume.state.status !== 'available' || opening.resume.state.observation.view.viewer !== opening.resume.viewer) throw new Error('Expected source-qualified seat-zero observation');
  const declaration = await compile(presentationSchema, 'PresentationArtifact', {
    bannerComment: '/* Generated from the pinned native-lane presentation producer schema. Do not edit. */',
    unknownAny: true, unreachableDefinitions: true,
  });
  const ast = ts.createSourceFile('presentation.d.ts', declaration, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  function visit(node) {
    if (node.kind === ts.SyntaxKind.AnyKeyword || node.kind === ts.SyntaxKind.UnknownKeyword) throw new Error('Unconstrained generated presentation type');
    ts.forEachChild(node, visit);
  }
  visit(ast);
  await mkdir(generated, { recursive: true });
  await writeFile(new URL('presentation.d.ts', generated), declaration);
  await writeFile(new URL('fixture-verification.json', generated), JSON.stringify({
    native_source: pins.native_source, sdk_source: pins.sdk_source, fixture_protocol_schema_sha256: pins.protocol_schema_sha256,
    integration_native_source: qualification.native_source, protocol_schema_sha256: hash(protocolBytes),
    presentation_schema_sha256: hash(await read('presentation.schema.json')),
    presentation_declaration_sha256: hash(declaration), generator: 'json-schema-to-typescript@16.0.0',
    observation_version: opening.resume.state.observation.observation_version,
    shape: opening.resume.state.observation.decision?.shape.shape,
    sdk_browser_manifest_sha256: hash(await readFile(new URL('dist/build.json', sdkRoot))),
  }, null, 2) + '\n');

  const postInputs = collectFixtureInputs();
  if (!force && JSON.stringify(preInputs) === JSON.stringify(postInputs)) {
    mkdirSync(path.dirname(cacheFile), { recursive: true });
    const tmp = `${cacheFile}.${process.pid}.tmp`;
    writeFileSync(tmp, JSON.stringify({ version: 2, generator: 'json-schema-to-typescript@16.0.0', inputs: postInputs, outputs: outputDigests() }, null, 2) + '\n');
    renameSync(tmp, cacheFile);
  }
  if (!quiet) console.log('Pinned fixtures validated; producer-schema presentation declaration generated. No native build invoked.');
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await ensureFixturesPrepared({ force: process.argv.includes('--force') || process.env.MTG_ENGINE_GATE_NO_CACHE === '1' });
}
