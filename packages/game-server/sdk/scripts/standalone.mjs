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

const PROTOCOL_ID = 'protocol';
const DEFS_PREFIX = '#/$defs/';

// Ajv 8.20.0's documented custom-format/standalone API:
// https://github.com/ajv-validator/ajv/blob/v8.20.0/docs/standalone.md
// Bundle its static helper requires too: the published file is real ESM and
// needs neither Node globals nor Ajv's runtime code compiler under browser CSP.
export async function standalone({ protocol, bootstrap, presentation }) {
  const ajv = new Ajv({ ...validationOptions, formats: numericFormats,
    code: { source: true, esm: true, formats: _`require("./numeric-formats.mjs").numericFormats` },
  });
  ajv.addSchema({ $schema: protocol.$schema, $defs: protocol.$defs }, PROTOCOL_ID);
  const rootEntries = Object.entries(protocol.roots)
    .sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
    .map(([name, entry]) => {
      if (typeof entry?.$ref !== 'string' || !entry.$ref.startsWith(DEFS_PREFIX)) {
        throw new Error(`Invalid protocol root reference for ${name}`);
      }
      const type = entry.$ref.slice(DEFS_PREFIX.length);
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(type) || !Object.hasOwn(protocol.$defs, type)) {
        throw new Error(`Unknown protocol root type for ${name}: ${type}`);
      }
      return [name, type, entry.$ref];
    });
  const names = {};
  for (const [name, , ref] of rootEntries) {
    ajv.addSchema({ $ref: `${PROTOCOL_ID}${ref}` }, name);
    names[`${name}Validator`] = name;
  }
  ajv.addSchema(bootstrap, 'bootstrap');
  names.bootstrapValidator = 'bootstrap';
  ajv.addSchema(presentation, 'presentation');
  names.presentationValidator = 'presentation';
  const commandDef = protocol.roots.command.$ref.slice(DEFS_PREFIX.length);
  ajv.addSchema(protocol.$defs[commandDef].properties.command_id, 'commandId');
  ajv.addSchema({ $ref: `${PROTOCOL_ID}#/$defs/DecimalU64Counter` }, 'counter');
  names.commandIdValidator = 'commandId'; names.counterValidator = 'counter';
  const result = await build({
    absWorkingDir: path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'),
    stdin: { contents: standaloneCode(ajv, names), sourcefile: 'validators.js',
      resolveDir: path.dirname(fileURLToPath(import.meta.url)) },
    bundle: true, platform: 'browser', format: 'esm', target: 'es2023',
    write: false, metafile: true, legalComments: 'inline',
  });
  const protocolTypes = [...new Set(rootEntries.map(([, type]) => type))];
  const declaration = [
    `import type { ${protocolTypes.join(', ')} } from './protocol-types.js';`,
    `import type { SeatBootstrap } from './bootstrap.js';`,
    `import type { PresentationArtifact } from './presentation.js';`,
    ...rootEntries.map(([name, type]) => `export declare function ${name}Validator(value: unknown): value is ${type};`),
    'export declare function bootstrapValidator(value: unknown): value is SeatBootstrap;',
    'export declare function presentationValidator(value: unknown): value is PresentationArtifact;',
    'export declare function commandIdValidator(value: unknown): value is string;',
    'export declare function counterValidator(value: unknown): value is string;',
  ].join('\n') + '\n';
  return { source: result.outputFiles[0].text, declaration };
}
