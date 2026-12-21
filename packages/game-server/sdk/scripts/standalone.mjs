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
export const protocolValidatorTypes = {
  command: 'CommandEnvelope', stream: 'StreamPage', submission: 'SubmissionResult',
  execution: 'CommandExecution', manifest: 'PublicManifest', resume: 'SeatResume',
  draft_check_request: 'DraftCheckRequest', draft_check: 'DraftCheckResponse',
  payment_advice_request: 'PaymentAdviceRequest', payment_advice: 'PaymentAdviceResponse',
  autopilot_request: 'AutopilotRequest', autopilot: 'AutopilotResult',
  presentation_descriptor: 'PresentationDescriptor', client_config: 'ClientConfig',
};
export const validatorTypes = {
  ...protocolValidatorTypes,
  bootstrap: 'SeatBootstrap',
  presentation: 'PresentationArtifact',
};

const PROTOCOL_ID = 'protocol';

// Ajv 8.20.0's documented custom-format/standalone API:
// https://github.com/ajv-validator/ajv/blob/v8.20.0/docs/standalone.md
// Bundle its static helper requires too: the published file is real ESM and
// needs neither Node globals nor Ajv's runtime code compiler under browser CSP.
export async function standalone({ protocol, bootstrap, presentation }) {
  const ajv = new Ajv({ ...validationOptions, formats: numericFormats,
    code: { source: true, esm: true, formats: _`require("./numeric-formats.mjs").numericFormats` },
  });
  ajv.addSchema({ $schema: protocol.$schema, $defs: protocol.$defs }, PROTOCOL_ID);
  const names = {};
  for (const name of Object.keys(protocolValidatorTypes)) {
    ajv.addSchema({ $ref: `${PROTOCOL_ID}${protocol.roots[name].$ref}` }, name);
    names[`${name}Validator`] = name;
  }
  ajv.addSchema(bootstrap, 'bootstrap');
  names.bootstrapValidator = 'bootstrap';
  ajv.addSchema(presentation, 'presentation');
  names.presentationValidator = 'presentation';
  const commandDef = protocol.roots.command.$ref.slice('#/$defs/'.length);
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
  const declaration = [
    `import type { ${Object.values(protocolValidatorTypes).join(', ')} } from './protocol-types.js';`,
    `import type { SeatBootstrap } from './bootstrap.js';`,
    `import type { PresentationArtifact } from './presentation.js';`,
    ...Object.entries(validatorTypes).map(([name, type]) => `export declare function ${name}Validator(value: unknown): value is ${type};`),
    'export declare function commandIdValidator(value: unknown): value is string;',
    'export declare function counterValidator(value: unknown): value is string;',
  ].join('\n') + '\n';
  return { source: result.outputFiles[0].text, declaration };
}
