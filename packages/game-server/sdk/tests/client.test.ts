import test from 'node:test';
import assert from 'node:assert/strict';
import { GameClient, ProtocolError, HttpError, TransportError, counter } from '../src/client.ts';
import { command, stream } from '../src/validation.ts';

const commandId = '0123456789abcdef0123456789abcdef';
const capability = 'test-seat-capability-never-in-a-url';
const envelope = (answer = { answer: 'pick', picks: [[0]] }) => ({ protocol_version: 2, command_id: commandId, expected_revision: '0', command: { kind: 'decision', token: 'private-current-token', answer } });
const page = (cursors = ['1'], after = '0') => ({ protocol_version: 2, entries: cursors.map(cursor => ({ cursor, publication: { kind: 'lifecycle', status: { status: 'running' } } })), next: cursors.at(-1) ?? after, has_more: false });
const json = value => new Response(JSON.stringify(value), { headers: { 'content-type': 'application/json' } });
const client = fetch => new GameClient({ baseURL: 'https://engine.example', matchId: 'a'.repeat(32), capability, fetch });

const answers=[
  {answer:'pick',picks:[[7],[]]}, {answer:'order',order:[2,0]}, {answer:'number',value:'9007199254740993'},
  {answer:'distribute',amounts:['9007199254740993','1']}, {answer:'pay',pay:{step:'activate',source:1}},
  {answer:'pay',pay:{step:'finish',undo_on_failure:true}}, {answer:'pay',pay:{step:'spend',unrestricted:{W:'1'}}},
];

test('Rust schemas validate representative responses and reject whole nested source shapes', () => {
  for (const response of answers) {
    const input = envelope(response); const before = JSON.stringify(input);
    assert.deepEqual(command(input), input);
    assert.equal(JSON.stringify(input), before, 'validation must not coerce or remove fields');
    assert.throws(() => command(envelope({ ...response, raw_receipt: {} })), ProtocolError);
  }
  for (const response of [
    { answer:'pick', picks:[[4294967296]] }, { answer:'pick', picks:[[{}]] },
    { answer:'order', order:[-1] }, { answer:'distribute', amounts:[3] },
    { answer:'pay', pay:{step:'spend',unrestricted:{Z:'1'}} },
    { answer:'pay', pay:{step:'activate',source:{card:0,incarnation:0}} },
    { answer:'number', value:'01' }, { answer:'raw_receipt',receipt:{} },
  ]) assert.throws(() => command(envelope(response)), ProtocolError);
  for (const quantity of ['01', '-0', '1\n', '\n1', '1\r', '1.0', '+1']) {
    assert.throws(() => command(envelope({ answer: 'distribute', amounts: [quantity] })), ProtocolError);
  }
  for (const revision of ['01', '-0', '1\n', '\n1', '1\r', '+1', '1.0', '18446744073709551616']) {
    assert.throws(() => counter(revision), ProtocolError);
    assert.throws(() => command({ ...envelope(), expected_revision: revision }), ProtocolError);
  }
  for (const revision of ['0', '9007199254740992', '18446744073709551615']) assert.equal(counter(revision), revision);
  assert.throws(() => command({ ...envelope(), protocol_version: 1 }), ProtocolError);
});

test('private capability is header-only, commands are never retried, and errors are redacted', async () => {
  const calls = [];
  const sdk = client(async (url, init) => { calls.push({ url, init }); return json({ status: 'accepted', command_id: commandId }); });
  const result = await sdk.submit(envelope());
  assert.equal(result.status, 'accepted'); assert.equal(calls.length, 1);
  const { url, init } = calls[0];
  assert.equal(url, `https://engine.example/v1/matches/${'a'.repeat(32)}/commands`);
  assert(!url.includes(capability)); assert.equal(init.headers.Authorization, `Bearer ${capability}`);
  assert.equal(init.credentials, 'omit'); assert.equal(init.redirect, 'error'); assert.equal(init.cache, 'no-store');
  assert.equal(init.referrerPolicy, 'no-referrer'); assert.equal(JSON.stringify(sdk), '{}');
  let failures = 0;
  const broken = client(async () => { failures++; throw new Error(capability); });
  await assert.rejects(broken.submit(envelope()), error => error instanceof TransportError && !String(error).includes(capability));
  assert.equal(failures, 1);
  await assert.rejects(client(async () => new Response(capability, { status: 503 })).submit(envelope()), error => error instanceof HttpError && error.status === 503 && !String(error).includes(capability));
  await assert.rejects(client(async () => json({ status: 'accepted', command_id: 'f'.repeat(32) })).submit(envelope()), ProtocolError);
});

test('a seat stream yields pages in cursor order and rejects reordered, duplicate, missing or future pages', async () => {
  let seen;
  const events = [page(['1'], '0'), page(['2', '3'], '1')].map(value => `id: ${value.next}\ndata: ${JSON.stringify(value)}\n\n`).join(':\n\n');
  const sdk = client(async (url, init) => { seen = { url, init }; return new Response(events, { headers: { 'content-type': 'text/event-stream' } }); });
  const pages = []; for await (const read of sdk.pages({ after: '0' })) pages.push(read.next);
  assert.deepEqual(pages, ['1', '3']);
  const url = new URL(seen.url); assert.equal(url.searchParams.get('after'), '0');
  assert(!url.href.includes(capability)); assert.equal(seen.init.method, 'GET'); assert.equal(seen.init.body, undefined);
  await assert.rejects(sdk.pages({ after: '1' }).next(), ProtocolError, 'a page that does not follow the cursor');
  for (const invalid of [page(['1', '1']), page(['2', '1']), { ...page(['1']), next: '2' }, { ...page([], '0'), next: '1' }, { ...page(['1']), protocol_version: 1 }, { ...page(['1']), raw_state: {} }]) {
    assert.throws(() => stream(invalid, '0'), ProtocolError);
  }
});

function observation() {
  return { observation_version: 15, decision: null, view: {
    active: 0, priority: 0, viewer: 0, turn_owner: 0, live_turn_order: [0, 1, 2, 3],
    turn: { number: 1, lands_played: 0, step: 'precombat_main', schedule: { begun: [{ phase: 'beginning', added: false }, { phase: 'precombat_main', added: false }], to_come: [] } },
    players: [{ player: 0, life: '90071992547409931234567890', hand_count: 7, library_count: 92, mana: {}, status: 'live', graveyard: [] }],
    combat: [], commanders: [], objects: [], stack: [],
  } };
}
test('outbound serialize schema requires explicit nullable handles and safe numbers, preserving exact life', () => {
  const value = page(['1']); value.entries[0].publication = { kind: 'view_replaced', observation: observation() };
  assert.equal(stream(value, '0').entries[0].publication.observation.view.players[0].life, '90071992547409931234567890');
  const reason = {reason:'commander_return',designation:'commander',destination:{zone:'hand',owner:0},object:null,previous:[]};
  value.entries[0].publication.observation.decision={reason,player:0,token:'token',candidates:[],shape:{shape:'pick',slots:[],rules:[]}};
  stream(value,'0');
  delete reason.object;
  assert.throws(()=>stream(value,'0'),ProtocolError);
  reason.object=null;
  value.entries[0].publication.observation.view.turn.number = Number.MAX_SAFE_INTEGER + 1;
  assert.throws(() => stream(value, '0'), ProtocolError);
});
