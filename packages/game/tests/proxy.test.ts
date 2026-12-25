import assert from 'node:assert/strict';
import test from 'node:test';
import { upstreamOrigin, localRequestAllowed, readRouteAllowed, apiRouteAllowed } from '../scripts/proxy-policy.ts';

test('proxy destination, local Host/Origin/Fetch Metadata and reviewed read/api route allowlists', () => {
  for (const value of ['http://127.0.0.1:80', 'http://127.0.0.1:18741', 'http://[::1]:65535']) assert.equal(upstreamOrigin(value), value);
  for (const value of ['http://localhost:18741', 'http://127.0.0.2:10', 'http://127.0.0.1:0', 'http://127.0.0.1:65536', 'http://127.0.0.1:080', 'http://127.0.0.1:1/', 'http://127.0.0.1:1\n', 'http://evil.test', 'http://u@127.0.0.1:2']) assert.throws(() => upstreamOrigin(value));

  const command = `/v1/matches/a1/commands/${'a'.repeat(32)}`;
  for (const [m, p] of [['POST', '/v1/matches/a1/commands'], ['POST', '/v1/matches/a1/payment-advice'], ['POST', '/v1/matches/a1/draft-check'], ['POST', '/v1/matches/a1/card-names'], ['POST', '/v1/matches/a1/autopilot'], ['GET', command], ['POST', `${command}/cancel`]] as const) assert.ok(apiRouteAllowed(m, p));
  for (const [m, p] of [
    ['POST', '/v1/matches/a1/actions/query'], ['GET', '/v1/matches/a1/commands'], ['POST', command], ['GET', `${command}/cancel`],
    ['POST', `${command}/cancel/`], ['POST', '/v1/matches/a1/commands?viewer=0'], ['GET', `${command}?x=1`], ['GET', command.slice(0, -1)],
    ['POST', '/v1/matches/a1/%63ommands'], ['PUT', '/v1/matches/a1/commands'], ['GET', '/v1/matches/a1/payment-advice'], ['POST', '/v1/matches/a1/payment-advice/'],
  ] as const) assert.equal(apiRouteAllowed(m, p), false);

  assert.ok(localRequestAllowed('127.0.0.1:4179', undefined, 'same-origin', 4179));
  assert.ok(localRequestAllowed('127.0.0.1:4179', 'http://127.0.0.1:4179', 'none', 4179));
  for (const host of ['localhost:4179', 'evil.test:4179', '127.0.0.1:9999', undefined]) assert.equal(localRequestAllowed(host, undefined, undefined, 4179), false);
  for (const origin of ['null', 'http://evil.test', 'http://127.0.0.1:5173']) assert.equal(localRequestAllowed('127.0.0.1:4179', origin, undefined, 4179), false);
  assert.equal(localRequestAllowed('127.0.0.1:4179', undefined, 'cross-site', 4179), false);

  for (const path of ['/v1/matches/a1/manifest', '/v1/matches/a1/resume', '/v1/matches/a1/presentation', '/v1/matches/a1/events?after=1&limit=32&wait_ms=20000', `/presentation/${'a'.repeat(64)}.json`]) assert.ok(readRouteAllowed('GET', path), path);
  for (const path of ['/v1/matches/a1/commands', '/v1/matches/a1/resume?viewer=1', '/v1/matches/a1/%72esume', '/presentation/../secret', '/generated/seats.json', '/v1/matches/a1/manifest#x']) assert.equal(readRouteAllowed('GET', path), false, path);
  assert.equal(readRouteAllowed('POST', '/v1/matches/a1/resume'), false);
});
