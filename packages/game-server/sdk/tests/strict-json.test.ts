import test from 'node:test';
import assert from 'node:assert/strict';
import { strictJSON } from '../src/strict-json.ts';
import { GameClient, ProtocolError } from '../src/client.ts';

const rawResponse = text => new Response(text, { headers: { 'content-type': 'application/json' } });
const client = text => new GameClient({ baseURL: 'http://127.0.0.1:3000', matchId: 'a', capability: 'private-seat-capability', fetch: async (_, init) => init.method === 'GET' ? new Response(`data: ${text}\n\n`, { headers: { 'content-type': 'text/event-stream' } }) : rawResponse(text) });
const read = text => client(text).pages({ after: '0' }).next();
const validPage = '{"protocol_version":2,"entries":[],"next":"0","has_more":false}';

test('raw JSON preserves Unicode/escapes, exact string quantities and canonical safe integers', () => {
  const source = String.raw`{"😀":"雪","escaped":"quote\" slash\\ tab\t","array":[0,-1,9007199254740991,-9007199254740991,true,false,null],"quantity":"90071992547409931234567890"}`;
  assert.deepEqual(strictJSON(source), JSON.parse(source));
  assert.deepEqual(strictJSON(String.raw`{"\uD83D\uDE00":1}`), { '😀': 1 });
  assert.deepEqual(strictJSON('[{"same":1},{"same":2}]'), [{ same: 1 }, { same: 2 }]);
  assert.deepEqual(strictJSON(String.raw`{"é":1,"e\u0301":2}`), { 'é': 1, 'é': 2 }, 'do not invent Unicode normalization aliases');
  assert.equal(strictJSON(String.raw`"literal \"a\":1e0 stays in a string"`), 'literal "a":1e0 stays in a string');
  for (const value of ['0', '-1', '9007199254740991', '-9007199254740991']) assert.equal(strictJSON(value), Number(value));
});
test('HTTP response decoding invokes the strict scanner before generated schema validation', async () => {
  await read(validPage);
  for (const source of [
    validPage.replace('"protocol_version":2', '"protocol_version":2,"protocol_version":2'),
    validPage.replace('"protocol_version":2', '"protocol_version":2,"\\u0070rotocol_version":1'),
    validPage.replace('"protocol_version":2', '"protocol_version":1e0'),
    validPage.replace('"protocol_version":2', '"protocol_version":2.00000000000000001'),
    '{"protocol_version":2,"entries":[{"cursor":"1","publication":{"kind":"lifecycle","status":{"status":"running","status":"running"}}}],"next":"1","has_more":false}',
  ]) await assert.rejects(read(source), ProtocolError);
  const commandId = 'a'.repeat(32);
  const sdk = client(`{"status":"accepted","command_id":"${commandId}","command_id":"${commandId}"}`);
  await assert.rejects(sdk.submit({ protocol_version: 2, command_id: commandId, expected_revision: '0', command: { kind: 'concede' } }), ProtocolError);
});
