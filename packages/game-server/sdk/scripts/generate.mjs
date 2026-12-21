// Rust schema is the sole DTO authority. Pinned generator API:
// https://github.com/bcherny/json-schema-to-typescript#api
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';
import { standalone, validationOptions } from './standalone.mjs';

if (!isMainThread) {
  parentPort.postMessage(await standalone(workerData));
} else {
const [{ compile }, { default: ts }, { parseProtocolSchema, schemaSha256, trackedSchema }] = await Promise.all([
  import('json-schema-to-typescript'),
  import('typescript'),
  import('./protocol-schema.mjs'),
]);
const sdk = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const output = path.resolve(process.env.MTG_SERVER_OUTPUT ?? path.join(sdk, 'generated'));
// One input: the tracked Rust export (scripts/refresh-schema.mjs writes it).
// Generator tests may substitute a schema only for an output outside generated/.
const override = process.env.MTG_SERVER_SCHEMA || process.env.MTG_SERVER_BOOTSTRAP_SCHEMA;
const insideGenerated = !path.relative(path.join(sdk, 'generated'), output).startsWith('..');
if (override && (!process.env.MTG_SERVER_OUTPUT || insideGenerated)) throw new Error('A schema override needs MTG_SERVER_OUTPUT outside sdk/generated (generator tests only)');
const bytes = fs.readFileSync(process.env.MTG_SERVER_SCHEMA || trackedSchema.protocol);
const bootstrapBytes = fs.readFileSync(process.env.MTG_SERVER_BOOTSTRAP_SCHEMA || trackedSchema.bootstrap);
const { protocol, bootstrap, routes } = parseProtocolSchema(bytes, bootstrapBytes);
fs.mkdirSync(output, { recursive: true });
const pending = fs.mkdtempSync(path.join(output, '.pending-'));
try {
const schemaPath = path.join(pending, 'protocol.schema.json');
fs.writeFileSync(schemaPath, bytes);
// The offline producer, not Rust, owns this descriptive artifact schema.
const presentationPath = path.resolve(sdk, '../tools/presentation.schema.json');
const presentationBytes = fs.readFileSync(presentationPath);
const presentation = JSON.parse(presentationBytes);
function localOnly(value) {
  if (!value || typeof value !== 'object') return;
  if (typeof value.$ref === 'string' && !value.$ref.startsWith('#/')) throw new Error('External schema references are forbidden');
  if ('prefixItems' in value) throw new Error('Expected Draft7 tuple schema');
  for (const child of Object.values(value)) localOnly(child);
}
// Inline tagged union members cannot carry their own declaration comment.
function declarationSchema(schema) {
  const output = structuredClone(schema);
  function annotate(value) {
    if (!value || typeof value !== 'object') return;
    if (value.deprecated === true) {
      const tags = Object.values(value.properties ?? {}).filter(property => typeof property?.const === 'string');
      if (tags.length === 1) {
        const [tag] = tags;
        tag.deprecated = true;
        tag.description ??= value.description;
      }
    }
    for (const child of Object.values(value)) annotate(child);
  }
  annotate(output);
  return output;
}
const generatorOptions = {
  bannerComment: '/* Generated from Rust mtg-server schema; do not edit. */',
  unknownAny: true, unreachableDefinitions: true,
};
const protocolDocument = {
  $schema: protocol.$schema,
  title: 'ProtocolRoots',
  type: 'object',
  properties: protocol.roots,
  required: Object.keys(protocol.roots),
  additionalProperties: false,
  $defs: protocol.$defs,
};
// Run Ajv standalone codegen + esbuild in a worker thread while compiling TS declarations on the main thread.
const validatorsPromise = new Promise((resolve, reject) => {
  const worker = new Worker(new URL(import.meta.url), { workerData: { protocol, bootstrap, presentation } });
  worker.once('message', value => { worker.terminate().catch(() => {}); resolve(value); });
  worker.once('error', reject);
  worker.once('exit', code => { if (code !== 0) reject(new Error(`standalone worker exited with code ${code}`)); });
});
const files = [];
for (const [filename, title, schema, options] of [
  ['protocol-types.d.ts', 'ProtocolRoots', protocolDocument, generatorOptions],
  ['bootstrap.d.ts', 'SeatBootstrap', bootstrap, generatorOptions],
  ['presentation.d.ts', 'PresentationArtifact', presentation, {
    ...generatorOptions,
    bannerComment: '/* Generated from offline producer presentation.schema.json; do not edit. */',
  }],
]) {
  if (schema.$schema !== 'http://json-schema.org/draft-07/schema#') throw new Error(`Unexpected ${filename} schema dialect`);
  localOnly(schema);
  const declaration = await compile(declarationSchema(schema), title, options);
  // An unsupported shape must fail generation, never silently become any/unknown.
  const ast = ts.createSourceFile(filename, declaration, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  function inspect(node) {
    if (node.kind === ts.SyntaxKind.AnyKeyword || node.kind === ts.SyntaxKind.UnknownKeyword) {
      throw new Error(`${filename} schema produced an unconstrained TypeScript type`);
    }
    ts.forEachChild(node, inspect);
  }
  inspect(ast);
  fs.writeFileSync(path.join(pending, filename), declaration);
  files.push({ path: filename, sha256: createHash('sha256').update(declaration).digest('hex') });
}
const routeSource = `/* Generated from Rust protocol::ROUTES; do not edit. */\nexport const ROUTES = ${JSON.stringify(routes, null, 2)} as const;\n`;
fs.writeFileSync(path.join(pending, 'routes.ts'), routeSource);
files.push({ path: 'routes.ts', sha256: createHash('sha256').update(routeSource).digest('hex') });
const validators = await validatorsPromise;
for (const [filename, content] of [
  ['validators.js', validators.source], ['validators.d.ts', validators.declaration],
  ['protocol.ts', `/* Generated from Rust; do not edit. */\nexport const PROTOCOL_VERSION = ${protocol.protocol_version} as const;\nexport const PROTOCOL_SCHEMA_SHA256 = '${schemaSha256(bytes)}' as const;\n`],
  ['bootstrap.schema.json', bootstrapBytes],
  ['presentation.schema.json', presentationBytes],
  ['presentation-identity.ts', `/* Producer identity; generated, do not edit. */\nexport const PRESENTATION_SCHEMA_SHA256 = '${createHash('sha256').update(presentationBytes).digest('hex')}';\nexport const PRESENTATION_PRODUCER_SHA256 = '${createHash('sha256').update(fs.readFileSync(path.resolve(sdk, '../tools/client-artifacts.ts'))).digest('hex')}';\n`],
]) {
  fs.writeFileSync(path.join(pending, filename), content);
  files.push({ path: filename, sha256: createHash('sha256').update(content).digest('hex') });
}
fs.writeFileSync(path.join(pending, 'generation.json'), JSON.stringify({
  protocol_version: protocol.protocol_version, routes: protocol.routes, routes_sha256: createHash('sha256').update(JSON.stringify(protocol.routes)).digest('hex'), generator: 'json-schema-to-typescript@16.0.0',
  generator_options: generatorOptions, schema_dialect: 'Draft7',
  schema_sha256: schemaSha256(bytes), files,
  bootstrap_schema_sha256: schemaSha256(bootstrapBytes),
  standalone: { generator: 'ajv@8.20.0', bundler: 'esbuild@0.28.2', options: validationOptions,
    sources: ['scripts/generate.mjs', 'scripts/protocol-schema.mjs', 'scripts/standalone.mjs', 'scripts/numeric-formats.mjs', 'package-lock.json', '../tools/presentation.schema.json', '../tools/client-artifacts.ts'].map(file => ({
      path: file, sha256: createHash('sha256').update(fs.readFileSync(path.join(sdk, file))).digest('hex'),
    })),
  },
}, null, 2) + '\n');

// Publish only after every schema/declaration passed. Manifest is committed last.
for (const filename of ['protocol.schema.json', ...files.map(file => file.path), 'generation.json']) {
  fs.renameSync(path.join(pending, filename), path.join(output, filename));
}
console.log(JSON.stringify({ status: 'generated', declarations: files.length, schema_bytes: bytes.length }));
} finally { fs.rmSync(pending, { recursive: true, force: true }); }
}
