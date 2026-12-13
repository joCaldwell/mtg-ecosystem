import { Ajv, _ } from 'ajv';
import standaloneCode from 'ajv/dist/standalone/index.js';
import { build } from 'esbuild';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { numericFormats } from './numeric-formats.mjs';

export const validationOptions = {
  strict: true, allErrors: false, coerceTypes: false,
  useDefaults: false, removeAdditional: false, inlineRefs: false,
};
export const validatorTypes = {
  command: 'CommandEnvelope', stream: 'StreamPage', submission: 'SubmissionResult',
  execution: 'CommandExecution', manifest: 'PublicManifest',
  resume: 'SeatResume', bootstrap: 'SeatBootstrap',
  draft_check_request: 'DraftCheckRequest', draft_check: 'DraftCheckResponse',
  payment_advice_request: 'PaymentAdviceRequest', payment_advice: 'PaymentAdviceResponse',
  autopilot_request: 'AutopilotRequest', autopilot: 'AutopilotResult',
  presentation_descriptor: 'PresentationDescriptor', presentation: 'PresentationArtifact', client_config: 'ClientConfig',
};

const SHARED_ID = 'shared';
const DEFS_PREFIX = '#/definitions/';
const decodePtr = segment => segment.replace(/~1/g, '/').replace(/~0/g, '~');
const encodePtr = segment => segment.replace(/~/g, '~0').replace(/\//g, '~1');

function stableStringify(value) {
  if (Array.isArray(value)) return '[' + value.map(stableStringify).join(',') + ']';
  if (value && typeof value === 'object') {
    return '{' + Object.keys(value).sort().map(k => JSON.stringify(k) + ':' + stableStringify(value[k])).join(',') + '}';
  }
  return JSON.stringify(value);
}

// numericFormats already enforces n <= Number.MAX_SAFE_INTEGER (or tighter) for
// every uint* format, so an explicit maximum: MAX_SAFE_INTEGER on those nodes is
// semantically identical and only prevents sharing definitions across schemas.
function normalizeSchema(node, inMap = false) {
  if (Array.isArray(node)) return node.map(item => normalizeSchema(item, false));
  if (!node || typeof node !== 'object') return node;
  const out = {};
  const hasUintFormat = !inMap && typeof node.format === 'string' && Object.hasOwn(numericFormats, node.format);
  for (const [k, v] of Object.entries(node)) {
    if (hasUintFormat && k === 'maximum' && v === Number.MAX_SAFE_INTEGER) continue;
    out[k] = normalizeSchema(v, !inMap && (k === 'properties' || k === 'definitions' || k === 'patternProperties'));
  }
  return out;
}

function rewriteDefRefs(node, mapRef) {
  if (Array.isArray(node)) return node.map(item => rewriteDefRefs(item, mapRef));
  if (!node || typeof node !== 'object') return node;
  const out = {};
  for (const [k, v] of Object.entries(node)) {
    if (k === '$ref' && typeof v === 'string' && v.startsWith(DEFS_PREFIX)) {
      const tail = v.slice(DEFS_PREFIX.length);
      const slash = tail.indexOf('/');
      const name = decodePtr(slash === -1 ? tail : tail.slice(0, slash));
      const rest = slash === -1 ? '' : tail.slice(slash);
      out[k] = mapRef(name, rest);
    } else {
      out[k] = rewriteDefRefs(v, mapRef);
    }
  }
  return out;
}

// Hoist bisimilar #/definitions/* entries across schemas into one shared schema
// so Ajv with inlineRefs: false compiles each definition tree once instead of
// duplicating it per validator. Name collisions with different bodies (direct or
// transitive) stay distinct.
export function hoistDefinitions(schemas, schemaNames) {
  const normalized = Object.fromEntries(schemaNames.map(name => [name, normalizeSchema(schemas[name])]));
  const entries = [];
  const classes = new Map();
  for (const schemaName of schemaNames) {
    const defs = normalized[schemaName]?.definitions;
    if (!defs) continue;
    for (const [defName, defBody] of Object.entries(defs)) {
      const key = `${schemaName}\0${defName}`;
      entries.push({ schemaName, defName, defBody, key });
      classes.set(key, 0);
    }
  }

  let prevCount = 0;
  for (;;) {
    const sigToClass = new Map();
    const nextClasses = new Map();
    for (const { schemaName, defBody, key } of entries) {
      const sig = stableStringify(rewriteDefRefs(defBody, (refName, rest) => {
        const cls = classes.get(`${schemaName}\0${refName}`);
        if (cls === undefined) throw new Error(`Unknown definition #/definitions/${refName} in ${schemaName}`);
        return `cls:${cls}${rest}`;
      }));
      let cls = sigToClass.get(sig);
      if (cls === undefined) {
        cls = sigToClass.size;
        sigToClass.set(sig, cls);
      }
      nextClasses.set(key, cls);
    }
    for (const [k, v] of nextClasses) classes.set(k, v);
    if (sigToClass.size === prevCount) break;
    prevCount = sigToClass.size;
  }

  const classToName = new Map();
  const usedNames = new Set();
  for (const { defName, key } of entries) {
    const cls = classes.get(key);
    if (classToName.has(cls)) continue;
    let candidate = defName;
    for (let suffix = 1; usedNames.has(candidate); suffix++) candidate = `${defName}_${suffix}`;
    usedNames.add(candidate);
    classToName.set(cls, candidate);
  }

  const refTarget = (schemaName, refName, rest) => {
    const cls = classes.get(`${schemaName}\0${refName}`);
    if (cls === undefined) throw new Error(`Unknown definition #/definitions/${refName} in ${schemaName}`);
    return `${SHARED_ID}${DEFS_PREFIX}${encodePtr(classToName.get(cls))}${rest}`;
  };

  const sharedDefinitions = {};
  const built = new Set();
  for (const { schemaName, defBody, key } of entries) {
    const cls = classes.get(key);
    if (built.has(cls)) continue;
    built.add(cls);
    sharedDefinitions[classToName.get(cls)] = rewriteDefRefs(defBody, (refName, rest) => refTarget(schemaName, refName, rest));
  }

  const hoistedSchemas = {};
  for (const schemaName of schemaNames) {
    const { definitions: _defs, ...rest } = normalized[schemaName];
    hoistedSchemas[schemaName] = rewriteDefRefs(rest, (refName, tail) => refTarget(schemaName, refName, tail));
  }

  return {
    shared: { $schema: 'http://json-schema.org/draft-07/schema#', definitions: sharedDefinitions },
    schemas: hoistedSchemas,
    refFor: (schemaName, defName) => refTarget(schemaName, defName, ''),
  };
}

// Ajv 8.20.0's documented custom-format/standalone API:
// https://github.com/ajv-validator/ajv/blob/v8.20.0/docs/standalone.md
// Bundle its static helper requires too: the published file is real ESM and
// needs neither Node globals nor Ajv's runtime code compiler under browser CSP.
export async function standalone(schemas) {
  const ajv = new Ajv({ ...validationOptions, formats: numericFormats,
    code: { source: true, esm: true, formats: _`require("./numeric-formats.mjs").numericFormats` },
  });
  const schemaNames = Object.keys(validatorTypes);
  const hoisted = hoistDefinitions(schemas, schemaNames);
  ajv.addSchema(hoisted.shared, SHARED_ID);
  const names = {};
  for (const name of schemaNames) {
    ajv.addSchema(hoisted.schemas[name], name);
    names[`${name}Validator`] = name;
  }
  ajv.addSchema(hoisted.schemas.command.properties.command_id, 'commandId');
  ajv.addSchema({ $ref: hoisted.refFor('stream', 'DecimalU64Counter') }, 'counter');
  names.commandIdValidator = 'commandId'; names.counterValidator = 'counter';
  const result = await build({
    absWorkingDir: path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'),
    stdin: { contents: standaloneCode(ajv, names), sourcefile: 'validators.js',
      resolveDir: path.dirname(fileURLToPath(import.meta.url)) },
    bundle: true, platform: 'browser', format: 'esm', target: 'es2023',
    write: false, metafile: true, legalComments: 'inline',
  });
  const declaration = [
    ...Object.entries(validatorTypes).map(([name, type]) => `import type { ${type} } from './${name}.js';`),
    ...Object.entries(validatorTypes).map(([name, type]) => `export declare function ${name}Validator(value: unknown): value is ${type};`),
    'export declare function commandIdValidator(value: unknown): value is string;',
    'export declare function counterValidator(value: unknown): value is string;',
  ].join('\n') + '\n';
  return { source: result.outputFiles[0].text, declaration };
}
