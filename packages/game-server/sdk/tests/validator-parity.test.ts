import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { Ajv } from 'ajv';
import * as emitted from '../generated/validators.js';
import { protocolRootNames, protocolRootSchema } from '../scripts/protocol-schema.mjs';

const protocol = JSON.parse(fs.readFileSync(new URL('../generated/protocol.schema.json', import.meta.url), 'utf8'));
const bootstrap = JSON.parse(fs.readFileSync(new URL('../generated/bootstrap.schema.json', import.meta.url), 'utf8'));
const presentation = JSON.parse(fs.readFileSync(new URL('../generated/presentation.schema.json', import.meta.url), 'utf8'));
const schemas = {
  ...Object.fromEntries(protocolRootNames.map(name => [name, protocolRootSchema(protocol, name)])),
  bootstrap,
  presentation,
};
// Independent copy of the pre-standalone SDK validator configuration is the
// oracle here; importing the generator's format implementation would mask drift.
const ajv = new Ajv({ strict: true, allErrors: false, coerceTypes: false, useDefaults: false, removeAdditional: false });
for (const [name, maximum] of [['uint8', 255], ['uint16', 65_535], ['uint32', 4_294_967_295], ['uint64', Number.MAX_SAFE_INTEGER], ['uint', Number.MAX_SAFE_INTEGER]]) {
  ajv.addFormat(name, { type: 'number', validate: n => Number.isSafeInteger(n) && n >= 0 && n <= maximum });
}
const reference = Object.fromEntries(Object.keys(schemas).map(name => [name, ajv.compile(schemas[name])]));
const commandDef = protocol.roots.command.$ref.slice('#/$defs/'.length);
reference.commandId = ajv.compile(protocol.$defs[commandDef].properties.command_id);
reference.counter = ajv.compile({ $schema: protocol.$schema, $defs: protocol.$defs, $ref: '#/$defs/DecimalU64Counter' });

// Schema-derived structural witnesses only. These do not assert game legality,
// provide card facts, or substitute for source-qualified live observations.
function witness(schema, root) {
  if (schema.$ref) return witness(schema.$ref.slice(2).split('/').reduce((v, k) => v[k], root), root);
  if ('const' in schema) return schema.const;
  if (schema.enum) return schema.enum[0];
  if (schema.allOf?.length === 1) return witness(schema.allOf[0], root);
  if (schema.oneOf || schema.anyOf) return witness((schema.oneOf ?? schema.anyOf)[0], root);
  const type = Array.isArray(schema.type) ? schema.type[0] : schema.type;
  switch (type) {
    case 'null': return null;
    case 'boolean': return false;
    case 'integer': case 'number': return schema.minimum ?? 0;
    case 'string': {
      const candidates = ['0', 'a'.repeat(32), 'a'.repeat(64), 'a', '', 'http://127.0.0.1:18741', '/presentation/' + 'a'.repeat(64) + '.json'];
      const result = candidates.find(s => s.length >= (schema.minLength ?? 0) && s.length <= (schema.maxLength ?? Infinity) && (!schema.pattern || new RegExp(schema.pattern).test(s)));
      assert.notEqual(result, undefined, `unhandled witness pattern ${schema.pattern}`);
      return result;
    }
    case 'array': return Array.isArray(schema.items) ? schema.items.map(item => witness(item, root)) : Array.from({ length: schema.minItems ?? 0 }, () => witness(schema.items, root));
    case 'object': return Object.fromEntries((schema.required ?? []).map(key => [key, witness(schema.properties[key], root)]));
    default: throw new Error('Unreviewed witness schema');
  }
}
function* mutations(value) {
  yield null; yield false; yield 0; yield '0'; yield []; yield {};
  if (value === null || typeof value !== 'object') {
    for (const candidate of [-1, 0.5, 256, 4_294_967_296, Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER + 1,
      NaN, Infinity, '', '00', '1\n', '-0', '18446744073709551616', '90071992547409931234567890']) yield candidate;
    return;
  }
  if (!Array.isArray(value)) {
    yield { ...value, private_state: {} };
    for (const key of Object.keys(value)) { const copy = structuredClone(value); delete copy[key]; yield copy; }
  }
  for (const [key, child] of Object.entries(value)) {
    for (const replacement of mutations(child)) { const copy = structuredClone(value); copy[key] = replacement; yield copy; }
  }
}
function parity(name, samples) {
  let comparisons = 0;
  for (const sample of samples) {
    const before = structuredClone(sample);
    assert.equal(Boolean(emitted[`${name}Validator`](sample)), Boolean(reference[name](sample)), `${name} parity`);
    assert.deepEqual(sample, before, 'validation must not mutate input');
    comparisons++;
  }
  return comparisons;
}

test('standalone parity with previous runtime Ajv on every response/request variant and adversarial mutations', t => {
  let comparisons = 0;
  const command = witness(schemas.command, protocol);
  for (const variant of protocol.$defs.Answer.oneOf) {
    const sample = { ...command, command: { kind: 'decision', token: 'token', answer: witness(variant, protocol) } };
    assert(reference.command(sample), JSON.stringify(reference.command.errors));
    comparisons += parity('command', [sample, ...mutations(sample)]);
  }
  for (const [key, name] of [['shape', 'Shape'], ['reason', 'Reason'], ['candidates', 'Candidate']]) {
    for (const variant of protocol.$defs[name].oneOf) {
      const observation = witness(protocol.$defs.Observation, protocol);
      observation.decision = witness(protocol.$defs.Decision, protocol);
      const row = witness(variant, protocol);
      observation.decision[key] = key === 'candidates' ? [row] : row;
      const sample = { protocol_version: 2, next: '1', has_more: false, entries: [{ cursor: '1', publication: { kind: 'view_replaced', observation } }] };
      assert(reference.stream(sample), JSON.stringify(reference.stream.errors));
      comparisons += parity('stream', [sample, ...mutations(sample)]);
    }
  }
  for (const name of ['submission', 'execution', 'manifest', 'resume', 'draft_check_request', 'draft_check', 'payment_advice_request', 'payment_advice', 'autopilot_request', 'autopilot', 'bootstrap', 'client_config', 'presentation_descriptor', 'presentation']) {
    const root = name === 'bootstrap' || name === 'presentation' ? schemas[name] : protocol;
    const sample = witness(schemas[name], root);
    assert(reference[name](sample), JSON.stringify(reference[name].errors));
    comparisons += parity(name, [sample, ...mutations(sample)]);
  }
  for (const name of ['counter', 'commandId']) comparisons += parity(name, [
    '0', '18446744073709551615', '9007199254740992', 'a'.repeat(32), 'f'.repeat(32),
    ...mutations('0'), 'a'.repeat(31), 'a'.repeat(33), 'A'.repeat(32), 'a'.repeat(32) + '\n',
  ]);
  t.diagnostic(`${comparisons} schema parity cases`);
});
test('stream accepts shared replacement choices and rejects the retired tags', () => {
  const observation = witness(protocol.$defs.Observation, protocol);
  const decision = witness(protocol.$defs.Decision, protocol);
  const stream = (reason, candidates) => ({
    protocol_version: 2,
    next: '1',
    has_more: false,
    entries: [{
      cursor: '1',
      publication: { kind: 'view_replaced', observation: { ...observation, decision: { ...decision, reason, candidates } } },
    }],
  });
  const player = { entity: 'player', player: 0 };
  const object = { entity: 'object', object: 'affected' };
  const damage = { candidate: 'replacement', choice: { kind: 'damage', effect: 'effect', damage: 'hit' } };
  const source = { candidate: 'replacement', choice: { kind: 'effect', effect: 'effect', source: 'source' } };
  for (const sample of [
    stream({ reason: 'replacement', affected: player }, [damage]),
    stream({ reason: 'replacement', affected: object }, [source]),
    stream({ reason: 'replacement' }, [{ candidate: 'color', color: 'W' }]),
  ]) {
    assert.equal(emitted.streamValidator(sample), true, JSON.stringify(emitted.streamValidator.errors));
    parity('stream', [sample]);
  }
  for (const [reason, candidates] of [
    [{ reason: 'graveyard_replacement_order', object: 'affected', offered: 'regenerate' }, [source]],
    [{ reason: 'replacement_order', subject: 'affected' }, [source]],
    [{ reason: 'damage_effect', recipient: player }, [damage]],
    [{ reason: 'replacement', affected: player }, [{ candidate: 'damage_effect', effect: 'effect', damage: 'hit' }]],
  ]) {
    const sample = stream(reason, candidates);
    assert.equal(emitted.streamValidator(sample), false, JSON.stringify({ reason, candidates }));
    parity('stream', [sample]);
  }
});
