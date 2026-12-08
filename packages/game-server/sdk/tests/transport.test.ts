import assert from 'node:assert/strict';
import test from 'node:test';
import { requestJSON, TransportError } from '../src/transport.ts';

const headers = { 'content-type': 'application/json' };
test('interrupted response bodies are sanitized transport failures with no SDK retry', async () => {
  let calls = 0;
  const secret = 'private transport detail';
  const fetcher = async () => {
    calls++;
    let reads = 0;
    return new Response(new ReadableStream({ pull(controller) {
      if (reads++ === 0) controller.enqueue(new TextEncoder().encode('{"value":'));
      else controller.error(new Error(secret));
    } }), { headers });
  };
  await assert.rejects(requestJSON(fetcher, 'http://127.0.0.1:1', {}, 1024), error =>
    error instanceof TransportError && !String(error).includes(secret) && error.cause === undefined);
  assert.equal(calls, 1);
});
