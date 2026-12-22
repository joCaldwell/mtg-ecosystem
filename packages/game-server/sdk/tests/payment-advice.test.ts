import test from 'node:test';
import assert from 'node:assert/strict';
import { GameClient } from '../src/client.ts';

const token = 'current-decision';
const request = { protocol_version: 2, expected_revision: '18446744073709551615', token };
const common = { protocol_version: 2, revision: request.expected_revision, token };
const client = fetch => new GameClient({
  baseURL: 'http://127.0.0.1:18741', matchId: 'abc', capability: 'a'.repeat(64), fetch,
});
const json = value => new Response(JSON.stringify(value), { headers: { 'content-type': 'application/json' } });

test('payment advice is one authenticated read with revision and token in the body', async () => {
  const results = [
    { ...common, advice: { kind: 'none' } },
    { ...common, advice: { kind: 'answer', anchor: { anchor: 'stack', stack: 'spell' }, answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } } },
    { ...common, advice: { kind: 'plan', anchor: { anchor: 'stack', stack: 'spell' }, taps: [], activations: [{
      source: 'lotus', option: 0, output: 1, color: 'G',
    }] }, staged: {
      paid: { covered: false, colored: [null], generic: [], remaining: { generic: '0', colored: ['G'] }, funded: [], left: [], idle: [] },
      taps: [], fill: [{ source: 'lotus', option: 0, output: 1 }], fill_reserve: [], recommended: [], uses: [],
    } },
  ];
  for (const result of results) {
    let calls = 0;
    const sdk = client(async (url, init) => {
      calls++;
      assert.equal(url, 'http://127.0.0.1:18741/v1/matches/abc/payment-advice');
      assert.equal(init.method, 'POST');
      assert.equal(init.headers.Authorization, `Bearer ${'a'.repeat(64)}`);
      assert.deepEqual(JSON.parse(init.body), request);
      return json(result);
    });
    assert.deepEqual(await sdk.paymentAdvice(request), result);
    assert.equal(calls, 1);
  }
});
