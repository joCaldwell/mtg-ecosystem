// The tracked Rust export (`mtg-server schema` and `bootstrap-schema` stdout,
// byte for byte) and the envelope both its writer and the generator accept.
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const sdk = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const trackedSchema = {
  protocol: path.join(sdk, 'schema/protocol.schema.json'),
  bootstrap: path.join(sdk, 'schema/bootstrap.schema.json'),
};
export const protocolRootNames = [
  'autopilot', 'autopilot_request', 'card_names', 'card_names_request', 'client_config', 'command',
  'draft_check', 'draft_check_request', 'execution', 'manifest',
  'payment_advice', 'payment_advice_request', 'presentation_descriptor',
  'resume', 'stream', 'submission',
];
// The one schema identity: SHA-256 of snapshot bytes (a file read or a `git show`
// blob). The SDK build, the qualification checks, the site build and the release
// script all call it; no hash of the schema is stored anywhere.
export const schemaSha256 = bytes => createHash('sha256').update(bytes).digest('hex');
// Build a standalone Draft-07 schema for one root of the unified protocol schema.
export function protocolRootSchema(protocol, name) {
  const root = protocol?.roots?.[name];
  if (!root || typeof root.$ref !== 'string') throw new Error(`Unknown protocol schema root: ${name}`);
  return { $schema: protocol.$schema, $defs: protocol.$defs, ...root };
}
// Operation identities describe supported SDK semantics. Paths and methods
// themselves are exported by Rust; no parallel endpoint strings live in client.
const operations = {
  get_client_config: { method: 'GET', response_schema: 'client_config', public: true },
  get_presentation: { method: 'GET', response_schema: 'presentation_descriptor' },
  get_resume: { method: 'GET', response_schema: 'resume' },
  check_draft: { method: 'POST', response_schema: 'draft_check' },
  get_payment_advice: { method: 'POST', response_schema: 'payment_advice' },
  find_card_names: { method: 'POST', response_schema: 'card_names' },
  set_autopilot: { method: 'POST', response_schema: 'autopilot' },
  submit_command: { method: 'POST', response_schema: 'submission' },
  get_manifest: { method: 'GET', response_schema: 'manifest' },
  poll_events: { method: 'GET', response_schema: 'stream' },
  command_execution: { method: 'GET', response_schema: 'execution', command_id: true },
  cancel_command: { method: 'POST', response_schema: 'submission', command_id: true },
};

export function parseProtocolSchema(bytes, bootstrapBytes) {
  if (bytes.length > 8 * 1024 * 1024 || bootstrapBytes.length > 8 * 1024 * 1024) throw new Error('Protocol schema exceeds generator bound');
  const protocol = JSON.parse(bytes.toString('utf8'));
  if (
    !protocol || typeof protocol !== 'object' || Array.isArray(protocol)
    || protocol.protocol_version !== 2
    || protocol.$schema !== 'http://json-schema.org/draft-07/schema#'
    || Object.keys(protocol).sort().join(',') !== '$defs,$schema,protocol_version,roots,routes'
    || !protocol.$defs || typeof protocol.$defs !== 'object' || Array.isArray(protocol.$defs)
    || !protocol.roots || typeof protocol.roots !== 'object' || Array.isArray(protocol.roots)
    || Object.keys(protocol.roots).sort().join(',') !== protocolRootNames.join(',')
  ) {
    throw new Error('Unsupported Rust protocol schema envelope');
  }
  for (const name of protocolRootNames) {
    const entry = protocol.roots[name];
    if (!entry || typeof entry !== 'object' || Array.isArray(entry) || Object.keys(entry).join(',') !== '$ref'
      || typeof entry.$ref !== 'string' || !entry.$ref.startsWith('#/$defs/')) {
      throw new Error(`Invalid protocol root reference: ${name}`);
    }
    const target = entry.$ref.slice('#/$defs/'.length);
    if (!Object.hasOwn(protocol.$defs, target)) throw new Error(`Missing $defs entry for protocol root: ${name}`);
  }
  const bootstrap = JSON.parse(bootstrapBytes.toString('utf8'));
  if (!Array.isArray(protocol.routes) || protocol.routes.length !== Object.keys(operations).length) throw new Error('Unsupported Rust route manifest');
  const routes = {};
  for (const route of protocol.routes) {
    if (!route || typeof route !== 'object' || Array.isArray(route) || Object.keys(route).sort().join(',') !== 'method,operation,path,response_schema') throw new Error('Invalid Rust route descriptor');
    if (['operation', 'method', 'path', 'response_schema'].some(key => typeof route[key] !== 'string')) throw new Error('Invalid Rust route field type');
    const expected = Object.hasOwn(operations, route.operation) ? operations[route.operation] : undefined;
    if (!expected || Object.hasOwn(routes, route.operation) || route.method !== expected.method || route.response_schema !== expected.response_schema) throw new Error('Unsupported Rust route operation');
    if (typeof route.path !== 'string' || route.path.length > 512 || !route.path.startsWith('/')) throw new Error('Invalid Rust route path');
    const parts = route.path.slice(1).split('/');
    const parameters = expected.public ? [] : expected.command_id ? ['{match_id}', '{command_id}'] : ['{match_id}'];
    if (parameters.some(parameter => parts.filter(part => part === parameter).length !== 1) || parts.some(part => !parameters.includes(part) && !/^[A-Za-z0-9_.-]+$/.test(part) || part === '..' || part === '.')) throw new Error('Unsafe or unsupported Rust route path');
    routes[route.operation] = { method: route.method, path: route.path, response_schema: route.response_schema };
  }
  return { protocol, bootstrap, routes };
}
