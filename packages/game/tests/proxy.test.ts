import assert from 'node:assert/strict';
import test from 'node:test';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { spawn } from 'node:child_process';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { once } from 'node:events';
import { GameClient } from '@multiverse/game-server-sdk/browser';
import { upstreamOrigin, localRequestAllowed, readRouteAllowed, apiRouteAllowed } from '../scripts/proxy-policy.ts';

test('proxy destination, local Host/Origin/Fetch Metadata and reviewed read/api route allowlists', () => {
  for (const value of ['http://127.0.0.1:80', 'http://127.0.0.1:18741', 'http://[::1]:65535']) assert.equal(upstreamOrigin(value), value);
  for (const value of ['http://localhost:18741', 'http://127.0.0.2:10', 'http://127.0.0.1:0', 'http://127.0.0.1:65536', 'http://127.0.0.1:080', 'http://127.0.0.1:1/', 'http://127.0.0.1:1\n', 'http://evil.test', 'http://u@127.0.0.1:2']) assert.throws(() => upstreamOrigin(value));

  const command = `/v1/matches/a1/commands/${'a'.repeat(32)}`;
  for (const [m, p] of [['POST', '/v1/matches/a1/commands'], ['POST', '/v1/matches/a1/payment-advice'], ['GET', command], ['POST', `${command}/cancel`]] as const) assert.ok(apiRouteAllowed(m, p));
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

test('production proxy forwards exact cancellation and rejects removed discovery route after local boundary checks', { timeout: 15_000 }, async () => {
  const seen: string[] = [];
  const upstream = createServer(async (request, response) => {
    seen.push(`${request.method} ${request.url}`);
    assert.equal(request.headers.cookie, undefined); assert.equal(request.headers.referer, undefined);
    assert.equal(request.headers.authorization, `Bearer ${'a'.repeat(64)}`);
    assert.equal(request.headers.origin, `http://127.0.0.1:${(upstream.address() as AddressInfo).port}`);
    response.setHeader('content-type', 'application/json');
    response.end(JSON.stringify({ status: 'accepted', command_id: 'b'.repeat(32) }));
  });
  await new Promise<void>(resolve => upstream.listen(0, '127.0.0.1', resolve));
  const probe = createServer(); await new Promise<void>(resolve => probe.listen(0, '127.0.0.1', resolve));
  const port = (probe.address() as AddressInfo).port; await new Promise<void>(resolve => probe.close(() => resolve()));
  const output = await mkdtemp(join(tmpdir(), 'mtg-client-proxy-actions-'));
  await writeFile(join(output, 'index.html'), '<!doctype html><title>Proxy fixture</title>');
  const proc = spawn(globalThis.process.execPath, ['node_modules/vite/bin/vite.js', 'preview', '--port', String(port), '--outDir', output], {
    cwd: fileURLToPath(new URL('../', import.meta.url)), stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...globalThis.process.env, MTG_CLIENT_UPSTREAM: `http://127.0.0.1:${(upstream.address() as AddressInfo).port}` },
  });
  const logs: Buffer[] = [];
  proc.stdout.on('data', chunk => logs.push(Buffer.from(chunk))); proc.stderr.on('data', chunk => logs.push(Buffer.from(chunk)));
  try {
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('proxy startup deadline')), 5_000);
      proc.stdout.on('data', () => { if (Buffer.concat(logs).toString().includes('Local:')) { clearTimeout(timer); resolve(); } });
      proc.once('exit', () => { clearTimeout(timer); reject(new Error('proxy exited before ready')); });
    });
    const origin = `http://127.0.0.1:${port}`;
    const sdk = new GameClient({ baseURL: origin, matchId: 'a1', capability: 'a'.repeat(64) });
    assert.equal((await sdk.cancel('b'.repeat(32))).status, 'accepted');
    for (const [method, path] of [['POST', '/v1/matches/a1/actions/query'], ['GET', '/v1/matches/a1/actions/query'], ['POST', `/v1/matches/a1/commands/${'b'.repeat(32)}/cancel/`], ['POST', '/v1/operator']] as const) {
      assert.equal((await fetch(origin + path, { method })).status, 404);
    }
    assert.equal((await fetch(`${origin}/v1/matches/a1/commands`, { method: 'POST', headers: { origin: 'https://untrusted.example' } })).status, 403);
    assert.deepEqual(seen, [`POST /v1/matches/a1/commands/${'b'.repeat(32)}/cancel`]);
  } finally {
    if (proc.exitCode === null && proc.signalCode === null) { proc.kill('SIGTERM'); await once(proc, 'exit'); }
    upstream.closeAllConnections(); await new Promise<void>(resolve => upstream.close(() => resolve()));
  }
});
