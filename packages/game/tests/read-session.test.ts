import assert from 'node:assert/strict';
import test from 'node:test';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { readFileSync } from 'node:fs';
import type { PublicManifest, SeatResume, StreamPage } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import opening from './current-opening.ts';
import metadata from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };
import { ReadSession, type Authorization, type ReadSnapshot, type ReadTransport, type SessionEffects } from '../web/src/session/controller.ts';
import { browserCommandSession, browserReadSession } from '../web/src/session/effects/browser.ts';
import { checkManifest, resumeRead, streamRead, SessionFailure, type ReadBinding } from '../web/src/session/read-state.ts';

const original = opening.resume as SeatResume;
const binding: ReadBinding = { protocol_version: 2, server_origin: 'http://127.0.0.1:18741', match_id: original.match_id, viewer: 0, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id, catalog_sha256: original.catalog_sha256 };
const manifest = { ...binding, profile: opening.profile } as unknown as PublicManifest;
const catalog = JSON.parse(readFileSync(new URL('../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commander: catalog.definitions[0].oracle_id, cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const identity = { protocol_version: 2, match_id: original.match_id, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id, catalog_sha256: original.catalog_sha256 };

function deferred<T>() { let resolve!: (value: T) => void; let reject!: (error: unknown) => void; const promise = new Promise<T>((a, b) => { resolve = a; reject = b; }); return { promise, resolve, reject }; }
async function flush() { for (let i = 0; i < 30; i++) await Promise.resolve(); }
function rig(overrides: Partial<ReadTransport> = {}) {
  let acquired = false, releases = 0, aborts = 0, polls = 0;
  const sleeps: { milliseconds: number; done: ReturnType<typeof deferred<void>>; signal: AbortSignal }[] = [];
  const pollResults: ReturnType<typeof deferred<StreamPage>>[] = [];
  const calls: string[] = [];
  const transport: ReadTransport = {
    async manifest() { assert.ok(acquired); calls.push('manifest'); return structuredClone(manifest); },
    async presentation() { assert.ok(acquired); calls.push('presentation'); return structuredClone(metadata) as PresentationArtifact; },
    async resume() { assert.ok(acquired); calls.push('resume'); return structuredClone(original); },
    async poll(after) { assert.ok(acquired); assert.equal(after, original.next); polls++; const result = deferred<StreamPage>(); pollResults.push(result); return result.promise; },
    ...overrides,
  };
  const effects: SessionEffects<string> = {
    async authorize() { return { binding, transport }; },
    cancellation() { const controller = new AbortController(); return { signal: controller.signal, abort() { if (!controller.signal.aborted) aborts++; controller.abort(); } }; },
    async acquire() { acquired = true; return () => { acquired = false; releases++; }; },
    wait(milliseconds, signal) { const done = deferred<void>(); sleeps.push({ milliseconds, done, signal }); return done.promise; },
    classify(error) { return error instanceof SessionFailure ? error.kind : 'disconnected'; },
  };
  return { controller: new ReadSession(effects), effects, calls, sleeps, pollResults, transport, stats: () => ({ releases, aborts, polls }) };
}

// ---- Read-state & controller invariants ----

test('lock precedes reads, snapshots are frozen, duplicate/unavailable/late locks never read host', async () => {
  const r = rig();
  const running = r.controller.join('seat0'); await flush();
  assert.deepEqual(r.calls, ['manifest', 'presentation', 'resume']);
  assert.equal(r.controller.getSnapshot().connection, 'ready');
  assert.equal(r.controller.getSnapshot(), r.controller.getSnapshot());
  assert.ok(Object.isFrozen(r.controller.getSnapshot().read?.state));
  r.sleeps[0]!.done.resolve(); await flush();
  assert.equal(r.stats().polls, 1);
  r.pollResults[0]!.resolve({ protocol_version: 2, entries: [], next: '1', has_more: false }); await flush();
  r.controller.stop(); r.controller.stop(); r.sleeps[1]!.done.resolve(); await running;
  assert.equal(r.stats().releases, 1); assert.equal(r.controller.getSnapshot().read, null);

  for (const [acquire, expected] of [
    [async () => null, 'blocked'],
    [async () => { throw new SessionFailure('locks-unavailable'); }, 'locks-unavailable'],
  ] as const) {
    const b = rig(); b.effects.acquire = acquire;
    await b.controller.join('seat0');
    assert.equal(b.controller.getSnapshot().connection, expected); assert.deepEqual(b.calls, []);
  }
  const late = rig(), lock = deferred<(() => void) | null>(); let released = 0;
  late.effects.acquire = () => lock.promise;
  const old = late.controller.join('old'); await flush(); late.controller.stop();
  lock.resolve(() => { released++; }); await old;
  assert.equal(released, 1); assert.deepEqual(late.calls, []);
});

test('seat switch, StrictMode restart, reimport and late poll rejection fence stale generations', async () => {
  for (const stage of ['authorize', 'resume', 'poll'] as const) {
    const r = rig(), late = deferred<Authorization | SeatResume | StreamPage>();
    if (stage === 'authorize') r.effects.authorize = () => late.promise as Promise<Authorization>;
    if (stage === 'resume') r.transport.resume = () => late.promise as Promise<SeatResume>;
    if (stage === 'poll') r.transport.poll = () => late.promise as Promise<StreamPage>;
    const old = r.controller.join('old'); await flush();
    if (stage === 'poll') { r.sleeps[0]!.done.resolve(); await flush(); }
    r.effects.authorize = async () => { throw new SessionFailure('invalid-file'); };
    await r.controller.join('new-seat');
    late.resolve(stage === 'authorize' ? { binding, transport: r.transport } : stage === 'resume' ? original : { protocol_version: 2, entries: [], next: '1', has_more: false });
    await old;
    assert.equal(r.controller.getSnapshot().connection, 'invalid-file', stage);
    assert.equal(r.controller.getSnapshot().read, null, stage);
  }
  const sm = rig(), first = sm.controller.join('seat0'); await flush();
  sm.controller.stop(); const second = sm.controller.join('seat0'); await flush();
  sm.sleeps[0]!.done.resolve(); await first;
  assert.equal(sm.controller.getSnapshot().connection, 'ready'); assert.equal(sm.stats().releases, 1);
  sm.sleeps[1]!.done.resolve(); await flush();
  const third = sm.controller.join('replacement'); await flush();
  sm.pollResults[0]!.reject(new SessionFailure('unauthorized')); await second;
  assert.equal(sm.controller.getSnapshot().connection, 'ready');
  sm.controller.stop(); sm.sleeps[2]!.done.resolve(); await third;
});

test('identity fields, profile, viewer, observation version and atomic stream pages fail closed', () => {
  for (const key of ['match_id', 'engine_build_id', 'server_build_id', 'catalog_sha256'] as const) {
    assert.throws(() => checkManifest(binding, { ...manifest, [key]: 'different' }), SessionFailure);
    assert.throws(() => resumeRead(binding, null, { ...original, [key]: 'different' }), SessionFailure);
  }
  assert.throws(() => checkManifest(binding, { ...manifest, protocol_version: 1 }), SessionFailure);
  assert.throws(() => checkManifest(binding, { ...manifest, profile: 'unreviewed' }), SessionFailure);
  assert.throws(() => resumeRead(binding, null, { ...original, viewer: 1 }), SessionFailure);
  for (const patch of [{ observation_version: 99 }, { view: { ...(original.state.status === 'available' ? original.state.observation.view : {}), viewer: 1 } }]) {
    const value = structuredClone(original); if (value.state.status !== 'available') assert.fail();
    Object.assign(value.state.observation, patch);
    assert.throws(() => resumeRead(binding, null, value), SessionFailure);
  }
  const current = resumeRead(binding, null, structuredClone(original));
  const paused = resumeRead(binding, current, { ...current, next: '2', state: { status: 'pending' }, lifecycle: { status: 'resource_paused' } });
  assert.equal(paused.state, current.state);
  const ended = streamRead(binding, paused, { protocol_version: 2, entries: [{ cursor: '3', publication: { kind: 'lifecycle', status: { status: 'faulted' } } }, { cursor: '4', publication: { kind: 'outcome', result: { outcome: 'win', player: 2 } } }], next: '4', has_more: false });
  assert.equal(ended.outcome?.outcome, 'win'); assert.equal(paused.outcome, null);
  assert.throws(() => streamRead(binding, paused, { protocol_version: 2, entries: [{ cursor: '3', publication: { kind: 'lifecycle', status: { status: 'faulted' } } }], next: '4', has_more: false }), SessionFailure);
  assert.throws(() => resumeRead(binding, paused, original), SessionFailure);

  const foreign = structuredClone(original);
  if (foreign.state.status !== 'available') assert.fail();
  foreign.state.observation.view.viewer = 1;
  const foreignObs = foreign.state.observation;
  assert.throws(() => streamRead(binding, current, {
    protocol_version: 2, entries: [{ cursor: '2', publication: { kind: 'lifecycle', status: { status: 'resource_paused' } } }, { cursor: '3', publication: { kind: 'view_replaced', observation: foreignObs } }],
    next: '3', has_more: false,
  }), SessionFailure);
  assert.equal(current.next, '1'); assert.equal(current.lifecycle, null);
});

test('retries, cooldowns, partial revalidation and reconnect identity/auth failures enforce bounded budgets', async () => {
  // Pending + missing metadata + outcome end
  const pend = rig({ async presentation() { return null; }, async resume() { return { ...original, state: { status: 'pending' }, lifecycle: { status: 'faulted' } }; } });
  const pRun = pend.controller.join('seat0'); await flush();
  assert.equal(pend.controller.getSnapshot().connection, 'pending'); assert.equal(pend.controller.getSnapshot().metadataMissing, true);
  pend.sleeps[0]!.done.resolve(); await flush();
  pend.pollResults[0]!.resolve({ protocol_version: 2, entries: [{ cursor: '2', publication: { kind: 'outcome', result: { outcome: 'draw' } } }], next: '2', has_more: false }); await pRun;
  assert.equal(pend.controller.getSnapshot().connection, 'ended');

  // Metadata catalog mismatch rejects before resume
  const badMeta = rig({ async presentation() { return { ...metadata, catalog_sha256: 'mismatched' } as PresentationArtifact; } });
  await badMeta.controller.join('seat0');
  assert.equal(badMeta.controller.getSnapshot().connection, 'incompatible'); assert.ok(!badMeta.calls.includes('resume'));

  // Auth/protocol clear retained views without retry
  for (const kind of ['unauthorized', 'incompatible'] as const) {
    const r = rig(), running = r.controller.join('seat0'); await flush();
    r.sleeps[0]!.done.resolve(); await flush(); r.pollResults[0]!.reject(new SessionFailure(kind)); await running;
    assert.equal(r.controller.getSnapshot().connection, kind); assert.equal(r.controller.getSnapshot().read, null); assert.equal(r.sleeps.length, 1);
  }

  // Bounded 4 retries on 429/503/disconnected
  for (const kind of ['rate-limited', 'unavailable', 'disconnected'] as const) {
    let attempts = 0;
    const r = rig({ async resume() { attempts++; throw new SessionFailure(kind); } });
    const running = r.controller.join('seat0'); await flush();
    for (let i = 0; i < 4; i++) {
      assert.equal(r.sleeps[i]!.milliseconds, 500 * 2 ** i);
      r.sleeps[i]!.done.resolve(); await flush();
    }
    await running;
    assert.equal(attempts, 5); assert.equal(r.controller.getSnapshot().connection, kind);
  }

  // Hinted 429 preserves verified stages without renewing retry budget until stream read succeeds
  const cooldown = 35_000, r = rig({ retryAfter: () => cooldown });
  const running = r.controller.join('seat0'); await flush();
  const initial = r.controller.getSnapshot();
  const emptyPage: StreamPage = { protocol_version: 2, entries: [], next: original.next, has_more: false };
  let sleep = 0;
  const wake = async (ms: number) => { const w = r.sleeps[sleep++]!; assert.equal(w.milliseconds, ms); w.done.resolve(); await flush(); };
  await wake(100); r.pollResults[0]!.resolve(emptyPage); await flush();
  await wake(100); r.pollResults[1]!.reject(new SessionFailure('rate-limited')); await flush();
  const readPres = r.transport.presentation, readRes = r.transport.resume;
  r.transport.presentation = async () => { r.transport.presentation = readPres; r.calls.push('presentation'); throw new SessionFailure('rate-limited'); };
  r.transport.resume = async () => { r.transport.resume = readRes; r.calls.push('resume'); throw new SessionFailure('rate-limited'); };
  await wake(cooldown); assert.equal(r.controller.getSnapshot().retry, 2);
  await wake(cooldown); assert.equal(r.controller.getSnapshot().retry, 3); assert.equal(r.controller.getSnapshot().metadata, initial.metadata);
  await wake(cooldown); assert.equal(r.controller.getSnapshot().connection, 'ready');
  await wake(100); r.pollResults[2]!.reject(new SessionFailure('rate-limited')); await flush();
  assert.equal(r.controller.getSnapshot().retry, 4);
  await wake(cooldown); await wake(100); r.pollResults[3]!.resolve(emptyPage); await flush();
  await wake(100); r.pollResults[4]!.reject(new SessionFailure('rate-limited')); await flush();
  assert.equal(r.controller.getSnapshot().retry, 1, 'successful stream read renews retry budget');
  r.controller.stop(); assert.equal(r.sleeps[sleep]!.signal.aborted, true); await wake(cooldown); await running;

  // Reconnect revalidates identity and clears prior data on drift or auth failure
  for (const stage of ['manifest', 'presentation', 'resume'] as const) {
    const rec = rig(), runRec = rec.controller.join('seat0'); await flush();
    const read = rec.transport[stage] as (...args: any[]) => Promise<any>;
    (rec.transport as any)[stage] = async (sig: AbortSignal) => ({ ...await read(sig), catalog_sha256: 'changed-catalog' });
    rec.sleeps[0]!.done.resolve(); await flush(); rec.pollResults[0]!.reject(new SessionFailure('disconnected')); await flush();
    rec.sleeps[1]!.done.resolve(); await runRec;
    assert.equal(rec.controller.getSnapshot().connection, 'incompatible', stage); assert.equal(rec.controller.getSnapshot().read, null); assert.equal(rec.controller.getSnapshot().metadata, null);

    const auth = rig(), runAuth = auth.controller.join('seat0'); await flush();
    (auth.transport as any)[stage] = async () => { throw new SessionFailure('unauthorized'); };
    auth.sleeps[0]!.done.resolve(); await flush(); auth.pollResults[0]!.reject(new SessionFailure('unavailable')); await flush();
    auth.sleeps[1]!.done.resolve(); await runAuth;
    assert.equal(auth.controller.getSnapshot().connection, 'unauthorized', stage);
    assert.equal(auth.controller.getSnapshot().read, null); assert.equal(auth.controller.getSnapshot().metadata, null);
    assert.equal(auth.sleeps.length, 2); assert.equal(auth.stats().releases, 1);
  }

  // Hintless 429/503 discards partial revalidation from a hinted cooldown
  for (const kind of ['rate-limited', 'unavailable'] as const) {
    let hint = 35_000;
    const hr = rig({ retryAfter: () => hint }), hRun = hr.controller.join('seat0'); await flush();
    const readPres2 = hr.transport.presentation;
    hr.transport.presentation = async () => { hr.transport.presentation = readPres2; hr.calls.push('presentation'); if (kind === 'rate-limited') hint = 0; throw new SessionFailure(kind); };
    hr.sleeps[0]!.done.resolve(); await flush(); hr.pollResults[0]!.reject(new SessionFailure('rate-limited')); await flush();
    assert.equal(hr.sleeps[1]!.milliseconds, 35_000); hr.sleeps[1]!.done.resolve(); await flush();
    assert.equal(hr.sleeps[2]!.milliseconds, 1_000); assert.deepEqual(hr.calls.slice(3), ['manifest', 'presentation'], kind);
    hr.sleeps[2]!.done.resolve(); await flush();
    assert.deepEqual(hr.calls.slice(5), ['manifest', 'presentation', 'resume'], kind);
    assert.equal(hr.controller.getSnapshot().connection, 'ready', kind);
    hr.controller.stop(); hr.sleeps[3]!.done.resolve(); await hRun;
  }

  // Unhinted 429 exhausts budget even after intervening empty polls
  {
    const ur = rig(), uRun = ur.controller.join('seat0'); await flush();
    let s = 0, p = 0;
    for (let cycle = 0; cycle < 5; cycle++) {
      ur.sleeps[s++]!.done.resolve(); await flush();
      ur.pollResults[p++]!.reject(new SessionFailure('rate-limited')); await flush();
      if (cycle === 4) break;
      assert.equal(ur.sleeps[s]!.milliseconds, 500 * 2 ** cycle);
      ur.sleeps[s++]!.done.resolve(); await flush();
      ur.sleeps[s++]!.done.resolve(); await flush();
      ur.pollResults[p++]!.resolve(emptyPage); await flush();
    }
    await uRun;
    assert.equal(ur.controller.getSnapshot().connection, 'rate-limited');
    assert.equal(ur.stats().releases, 1);
  }

  // Failed replacement reimport hides previous assets
  {
    const imp = rig(), first = imp.controller.join('seat0'); await flush();
    assert.ok(imp.controller.getSnapshot().metadata);
    imp.transport.manifest = async () => { throw new SessionFailure('unauthorized'); };
    await imp.controller.join('replacement');
    assert.equal(imp.controller.getSnapshot().connection, 'unauthorized');
    assert.equal(imp.controller.getSnapshot().read, null);
    assert.equal(imp.controller.getSnapshot().metadata, null);
    imp.sleeps[0]!.done.resolve(); await first;
    assert.equal(imp.stats().releases, 2);
  }
});

// ---- Real browser adapter & SDK transport ----

test('real adapter body recovery handles recover, exhaust, malformed and schema modes', async () => {
  let mode: 'recover' | 'exhaust' | 'malformed' | 'schema' = 'recover';
  let origin = '', polls = 0, resumes = 0;
  const methods: string[] = [];
  const server = createServer((request, response) => {
    methods.push(request.method!);
    response.setHeader('content-type', 'application/json');
    const json = (value: unknown) => response.end(JSON.stringify(value));
    if (request.url === '/client-config.json') { json({ client_config_version: 1, server_origin: origin }); return; }
    if (request.url?.endsWith('/manifest')) { json({ ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0, catalog }); return; }
    if (request.url?.endsWith('/presentation')) { response.statusCode = 404; json({}); return; }
    if (request.url?.endsWith('/resume')) { resumes++; json(original); return; }
    if (request.url?.includes('/events?')) {
      polls++;
      if (mode === 'malformed') { response.end('{"protocol_version":'); return; }
      if (mode === 'schema') { json({ protocol_version: 2, unexpected: true }); return; }
      response.setHeader('content-length', '1000');
      response.flushHeaders(); response.write('{"protocol_version":2,');
      prevTimeout(() => response.destroy(), 15);
      return;
    }
    response.statusCode = 404; json({});
  });
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
  origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  const prevWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
  const prevLocks = Object.getOwnPropertyDescriptor(navigator, 'locks');
  const prevTimeout = globalThis.setTimeout;
  const delays: number[] = [];
  Object.defineProperty(globalThis, 'window', { configurable: true, value: { location: { origin } } });
  // Accelerate poll/backoff delays while preserving SDK's 3000ms request timeouts and recording backoff durations.
  globalThis.setTimeout = ((cb: (...args: any[]) => void, ms?: number, ...args: any[]) => {
    if (ms && [500, 1000, 2000, 4000].includes(ms)) delays.push(ms);
    return prevTimeout(cb, ms && [100, 500, 1000, 2000, 4000].includes(ms) ? 0 : ms, ...args);
  }) as typeof setTimeout;
  try {
    for (const currentMode of ['recover', 'exhaust', 'malformed', 'schema'] as const) {
      mode = currentMode; polls = 0; resumes = 0; delays.length = 0;
      let ready = 0, released = 0, onRelease!: () => void;
      const lockReleased = new Promise<void>(resolve => { onRelease = resolve; });
      const snapshots: ReadSnapshot[] = [];
      Object.defineProperty(navigator, 'locks', { configurable: true, value: {
        async request(name: string, _opts: unknown, cb: (lock: { name: string }) => Promise<void>) {
          try { await cb({ name }); } finally { released++; onRelease(); }
        },
      } });
      const session = browserReadSession();
      session.subscribe(() => {
        const snapshot = session.getSnapshot(); snapshots.push(snapshot);
        if (snapshot.connection === 'ready' && ++ready === 2 && mode === 'recover') queueMicrotask(session.stop);
      });
      try {
        await session.join(new File([JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: origin, viewer: 0, capability: 'a'.repeat(64) })], 'synthetic-seat.json'));
        const retries = snapshots.filter(s => s.connection === 'retrying');
        if (mode === 'recover' || mode === 'exhaust') {
          assert.deepEqual(retries.map(s => s.retry), mode === 'recover' ? [1] : [1, 2, 3, 4]);
          for (const snapshot of retries) {
            assert.equal(snapshot.failure, 'disconnected');
            assert.deepEqual(snapshot.read, original, 'interrupted body must preserve the permitted view');
          }
          assert.deepEqual(delays, mode === 'recover' ? [500] : [500, 1000, 2000, 4000]);
          assert.equal(polls, mode === 'recover' ? 1 : 5);
          assert.equal(resumes, mode === 'recover' ? 2 : 5);
          if (mode === 'exhaust') { assert.equal(session.getSnapshot().connection, 'disconnected'); assert.deepEqual(session.getSnapshot().read, original); }
        } else {
          assert.equal(session.getSnapshot().connection, 'incompatible');
          assert.equal(session.getSnapshot().read, null); assert.equal(retries.length, 0);
        }
        await lockReleased; assert.equal(released, 1);
      } finally { session.stop(); }
    }
    assert.ok(methods.every(m => m === 'GET'));
  } finally {
    globalThis.setTimeout = prevTimeout;
    if (prevWindow) Object.defineProperty(globalThis, 'window', prevWindow); else Reflect.deleteProperty(globalThis, 'window');
    if (prevLocks) Object.defineProperty(navigator, 'locks', prevLocks); else Reflect.deleteProperty(navigator, 'locks');
    server.closeAllConnections();
    await new Promise<void>(resolve => server.close(() => resolve()));
  }
});

test('account-scoped transport, bootstrap binding and SDK 429 Retry-After cooldown', async () => {
  const origin = 'http://127.0.0.1:18741';
  const file = (match_id = identity.match_id, viewer = 0) =>
    new File([JSON.stringify({ ...identity, match_id, viewer, bootstrap_version: 1, server_origin: origin, capability: 'a'.repeat(64) })], 'synthetic-seat.json');
  const install = (fetcher: typeof fetch) => {
    const oldWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
    const oldLocks = Object.getOwnPropertyDescriptor(navigator, 'locks');
    const oldFetch = globalThis.fetch;
    Object.defineProperty(globalThis, 'window', { configurable: true, value: { location: { origin } } });
    Object.defineProperty(navigator, 'locks', { configurable: true, value: { async request(name: string, _o: unknown, cb: (l: { name: string }) => Promise<void>) { await cb({ name }); } } });
    globalThis.fetch = fetcher;
    return () => {
      globalThis.fetch = oldFetch;
      if (oldWindow) Object.defineProperty(globalThis, 'window', oldWindow); else Reflect.deleteProperty(globalThis, 'window');
      if (oldLocks) Object.defineProperty(navigator, 'locks', oldLocks); else Reflect.deleteProperty(navigator, 'locks');
    };
  };

  // Hosted / injected / standalone credentials
  for (const mode of ['hosted', 'hosted-injected', 'standalone'] as const) {
    const scoped = mode !== 'standalone', injected = mode === 'hosted-injected', prefix = scoped ? `/api/games/${identity.match_id}/native` : '';
    const seen: string[] = []; let session: ReturnType<typeof browserCommandSession>;
    const requestFetch: typeof fetch = async (input, init) => {
      const url = new URL(String(input)); seen.push(url.pathname);
      assert.equal(init?.credentials, scoped ? 'same-origin' : 'omit');
      const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status, headers: { 'content-type': 'application/json' } });
      if (url.pathname.endsWith('/client-config.json')) {
        assert.equal(new Headers(init?.headers).get('Authorization'), null);
        return json({ client_config_version: 1, server_origin: origin });
      }
      assert.equal(new Headers(init?.headers).get('Authorization'), `Bearer ${'a'.repeat(64)}`);
      if (url.pathname.endsWith('/manifest')) return json({ ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0, catalog });
      if (url.pathname.endsWith('/presentation')) return json({}, 404);
      if (url.pathname.endsWith('/resume')) return json(original);
      if (url.pathname.endsWith('/events')) { queueMicrotask(() => session.stop()); return json({ protocol_version: 2, next: original.next, entries: [], has_more: false }); }
      throw new Error('Unexpected SDK route');
    };
    const restore = install(injected ? async () => assert.fail('Hosted request bypassed transport') : requestFetch);
    session = browserCommandSession('4'.repeat(64), scoped ? { endpoint: prefix, ...(injected ? { requestFetch } : {}) } : undefined);
    try {
      await session.join(file());
      assert.deepEqual(seen.map(p => p.slice(prefix.length)), ['/client-config.json', `/v1/matches/${identity.match_id}/manifest`, `/v1/matches/${identity.match_id}/presentation`, `/v1/matches/${identity.match_id}/resume`, `/v1/matches/${identity.match_id}/events`]);
    } finally { session.stop(); restore(); }
  }

  // Scoped bootstrap rejects mismatched match/seat before I/O
  let requests = 0;
  const restoreMismatch = install(async () => { requests++; throw new Error('Unexpected'); });
  try {
    for (const imported of [file('f'.repeat(32)), file(identity.match_id, 1)]) {
      const s = browserCommandSession('4'.repeat(64), { endpoint: `/api/games/${identity.match_id}/native` });
      await s.join(imported); assert.equal(s.getSnapshot().connection, 'invalid-file'); s.stop();
    }
    assert.equal(requests, 0);
  } finally { restoreMismatch(); }

  // 429 Retry-After cooldown via real SDK
  const delays: number[] = [], seen: string[] = [];
  const origTimeout = globalThis.setTimeout;
  let polls = 0, session: ReturnType<typeof browserCommandSession>;
  globalThis.setTimeout = ((cb: (...args: any[]) => void, ms?: number, ...args: any[]) => {
    if (ms && ms > 30_000) delays.push(ms);
    return origTimeout(cb, ms && (ms === 100 || ms > 30_000) ? 0 : ms, ...args);
  }) as typeof setTimeout;
  const restore429 = install(async (input) => {
    const url = new URL(String(input)); seen.push(url.pathname);
    const json = (v: unknown, status = 200, headers = {}) => new Response(JSON.stringify(v), { status, headers: { 'content-type': 'application/json', ...headers } });
    if (url.pathname.endsWith('/client-config.json')) return json({ client_config_version: 1, server_origin: origin });
    if (url.pathname.endsWith('/manifest')) return json({ ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0, catalog });
    if (url.pathname.endsWith('/presentation')) return json({}, 404);
    if (url.pathname.endsWith('/resume')) return json(original);
    if (url.pathname.endsWith('/events')) {
      if (++polls === 1) return json({}, 429, { 'Retry-After': '35' });
      queueMicrotask(() => session.stop());
      return json({ protocol_version: 2, next: original.next, entries: [], has_more: false });
    }
    throw new Error('Unexpected SDK route');
  });
  session = browserCommandSession('4'.repeat(64), { endpoint: `/api/games/${identity.match_id}/native` });
  try {
    await session.join(file());
    assert.equal(delays.length, 1); assert.ok(delays[0]! > 34_000 && delays[0]! <= 35_000);
    assert.equal(seen.filter(p => p.endsWith('/resume')).length, 2);
  } finally { session.stop(); restore429(); globalThis.setTimeout = origTimeout; }
});
