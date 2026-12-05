import test from 'node:test';
import assert from 'node:assert/strict';
import { GameClient, ProtocolError } from '../src/client.ts';

const token = 'current-decision';
const request = { protocol_version: 2, expected_revision: '18446744073709551615', token };
const common = { protocol_version: 2, revision: request.expected_revision, token };
const client = fetch => new GameClient({
  baseURL: 'http://127.0.0.1:18741', matchId: 'abc', capability: 'a'.repeat(64), fetch,
});
const json = value => new Response(JSON.stringify(value), { headers: { 'content-type': 'application/json' } });

test('payment advice is one authenticated read with revision and token in the body', async () => {
  const results = [
    { ...common, kind: 'none' },
    { ...common, kind: 'answer', stack: 'spell', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } },
    { ...common, kind: 'plan', stack: 'spell', activations: [{
      source: 'lotus', ability: { ability: 'printed', index: 0 }, color: 'G',
      pool_after: { unrestricted: { G: '3' }, restricted: [] },
    }] },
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

test('payment advice rejects stale, malformed and nonpayment responses', async () => {
  for (const result of [
    { ...common, kind: 'none', token: 'other' },
    { ...common, kind: 'none', revision: '0' },
    { ...common, kind: 'none', protocol_version: 1 },
    { ...common, kind: 'none', concealed: true },
    { ...common, kind: 'plan', stack: 'spell', activations: [] },
    { ...common, kind: 'answer', stack: 'spell', answer: { answer: 'pick', picks: [[0]] } },
    { ...common, kind: 'answer', stack: 'spell', answer: { answer: 'pay', pay: { step: 'activate', source: 0 } } },
    { ...common, kind: 'answer', stack: 'spell', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: false } } },
  ]) {
    await assert.rejects(client(async () => json(result)).paymentAdvice(request), ProtocolError);
  }
  for (const invalid of [
    { ...request, extra: true }, { ...request, expected_revision: '01' },
    { ...request, token: 'x'.repeat(4096) },
  ]) {
    await assert.rejects(client(async () => assert.fail('request must not be sent')).paymentAdvice(invalid), ProtocolError);
  }
});

test('payment advice aborts the in-flight read when a fresh publication arrives', async () => {
  const control = new AbortController();
  let calls = 0;
  const sdk = client(async (_url, { signal }) => {
    calls++;
    return new Promise((_resolve, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason), { once: true });
    });
  });
  const pending = sdk.paymentAdvice(request, { signal: control.signal });
  control.abort();
  await assert.rejects(pending, { name: 'AbortError' });
  assert.equal(calls, 1);
});
