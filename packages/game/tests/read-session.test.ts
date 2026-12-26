import assert from 'node:assert/strict';
import test from 'node:test';
import { parsePreparedCommand, prepareCommand } from '@multiverse/game-server-sdk/browser';
import type { SeatResume, StreamPage, SubmissionResult } from '@multiverse/game-server-sdk';
import opening from './current-opening.ts';
import { ReadSession, type ReadTransport, type SessionEffects } from '../web/src/session/controller.ts';
import { browserCommandSession, resolved } from '../web/src/session/effects/browser.ts';
import { viewDigest } from '../../game-server/sdk/src/views.ts';
import { resumeRead, streamRead, SessionFailure, type ReadBinding } from '../web/src/session/read-state.ts';

const original = opening.resume as SeatResume;
const binding: ReadBinding = { protocol_version: 2, server_origin: 'http://127.0.0.1:18741', match_id: original.match_id, viewer: 0, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id };
const identity = { protocol_version: 2, match_id: original.match_id, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id };

function deferred<T>() { let resolve!: (value: T) => void; let reject!: (error: unknown) => void; const promise = new Promise<T>((a, b) => { resolve = a; reject = b; }); return { promise, resolve, reject }; }
async function flush() { for (let i = 0; i < 30; i++) await Promise.resolve(); }
function rig(overrides: Partial<ReadTransport> = {}) {
  let acquired = false, releases = 0, aborts = 0, polls = 0;
  const sleeps: { milliseconds: number; done: ReturnType<typeof deferred<void>>; signal: AbortSignal }[] = [];
  const pollResults: ReturnType<typeof deferred<StreamPage>>[] = [];
  const calls: string[] = [];
  const transport: ReadTransport = {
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
  assert.deepEqual(r.calls, ['resume']);
  assert.equal(r.controller.getSnapshot().connection, 'ready');
  assert.equal(r.controller.getSnapshot(), r.controller.getSnapshot());
  assert.ok(Object.isFrozen(r.controller.getSnapshot().read?.state));
  // The poll opens at once; only an empty page waits before the next one.
  assert.equal(r.stats().polls, 1); assert.equal(r.sleeps.length, 0);
  r.pollResults[0]!.resolve({ protocol_version: 2, entries: [], next: '1', has_more: false }); await flush();
  r.controller.stop(); r.controller.stop(); r.sleeps[0]!.done.resolve(); await running;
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
test('a view change applies to the current view; a digest mismatch reads a full view', async () => {
  if (original.state.status !== 'available') throw new Error('opening fixture has a view');
  const base = original.state.observation, [one, two] = [1n, 2n].map(n => String(BigInt(original.next) + n)) as [string, string];
  const changed = { ...base, view: { ...base.view, priority: base.view.priority === 0 ? 1 : 0 } };
  const change = (cursor: string, digest: string): StreamPage => ({ protocol_version: 2, next: cursor, has_more: false,
    entries: [{ cursor, publication: { kind: 'view_changed', events: [{ kind: 'drawn', player: 1, count: '2' }], changes: { view_set: { priority: changed.view.priority } }, digest } }] });
  const pages = [change(one, await viewDigest(changed)), change(two, '0'.repeat(64))];
  let resumes = 0;
  const r = rig({ async resume() { return { ...structuredClone(original), next: resumes++ ? two : original.next }; },
    poll: async (_after, _signal, base) => { const page = pages.shift(); return page ? resolved(base, page) : new Promise<never>(() => {}); } });
  void r.controller.join('seat0');
  // The digests are async: wait for the full view, not for a time.
  for (const end = Date.now() + 5000; r.controller.getSnapshot().read?.next !== two && Date.now() < end;) await new Promise(setImmediate);
  const first = r.controller.getSnapshot();
  assert.ok(resumes === 2 && first.read?.next === two && first.read.state.status === 'available');
  assert.deepEqual(first.read.state.observation, base);
  assert.deepEqual(first.trail.map(step => step.cursor), [original.next, one, two]);
  assert.deepEqual(first.trail[1]!.observation, changed);
  assert.deepEqual(first.trail.map(step => step.events), [undefined, [{ kind: 'drawn', player: 1, count: '2' }], undefined]);
  r.controller.stop();
});

test('identity fields, profile, viewer, observation version and atomic stream pages fail closed', () => {
  for (const key of ['match_id', 'engine_build_id', 'server_build_id'] as const) {
    assert.throws(() => resumeRead(binding, null, { ...original, [key]: 'different' }), SessionFailure);
  }
  assert.throws(() => resumeRead(binding, null, { ...original, protocol_version: 1 }), SessionFailure);
  assert.throws(() => resumeRead(binding, null, { ...original, profile: 'unreviewed' }), SessionFailure);
  assert.throws(() => resumeRead(binding, null, { ...original, viewer: 1 }), SessionFailure);
  {
    const value = structuredClone(original); if (value.state.status !== 'available') assert.fail();
    value.state.observation.view = { ...value.state.observation.view, viewer: 1 };
    assert.throws(() => resumeRead(binding, null, value), SessionFailure);
  }
  const current = resumeRead(binding, null, structuredClone(original));
  const paused = resumeRead(binding, current, { ...current, next: '2', state: { status: 'pending' }, lifecycle: { status: 'resource_paused' } });
  assert.equal(paused.state, current.state);
  const ended = streamRead(binding, paused, { protocol_version: 2, entries: [{ cursor: '3', publication: { kind: 'lifecycle', status: { status: 'running' } } }, { cursor: '4', publication: { kind: 'outcome', result: { outcome: 'win', player: 2 } } }], next: '4', has_more: false });
  assert.equal(ended.outcome?.outcome, 'win'); assert.equal(paused.outcome, null);
  assert.throws(() => streamRead(binding, paused, { protocol_version: 2, entries: [{ cursor: '3', publication: { kind: 'lifecycle', status: { status: 'running' } } }], next: '4', has_more: false }), SessionFailure);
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
test('a limit holds the table; Go on skips the journal and tells why it was refused', async () => {
  const stop = { limit: 'tokens', number: 512, go_on: { to: 1024, next: 1024, player: 0 } } as const, sent: unknown[] = [];
  const poll = deferred<StreamPage>(), reasons = ['stale_revision', null]; let polls = 0;
  const { controller, effects, transport } = rig({ poll: () => polls++ ? new Promise<never>(() => {}) : poll.promise });
  const never = async (): Promise<never> => { throw new Error('Go on is never journalled'); };
  effects.authorize = async () => ({ binding, transport, commands: { codec: { prepare: prepareCommand, parse: parsePreparedCommand }, protocol: '4'.repeat(64), protocolVersion: 2, newId: () => 'a'.repeat(32),
    journal: { unresolved: async () => [], persist: never, resolve: never }, transport: { execution: never, cancelQueued: never,
      async submitExact(body) {
        const { command_id, expected_revision, command } = parsePreparedCommand(body).envelope, reason = reasons.shift();
        sent.push([expected_revision, command]); return (reason ? { status: 'rejected', command_id, reason } : { status: 'accepted', command_id }) as SubmissionResult;
      } } } });
  void controller.join('seat0'); await flush();
  const cursor = String(BigInt(original.next) + 1n);
  poll.resolve({ protocol_version: 2, next: cursor, has_more: false, entries: [{ cursor, publication: { kind: 'lifecycle', status: { status: 'resource_paused' }, stop } }] }); await flush();
  assert.deepEqual(controller.getSnapshot().read?.stop, stop);
  assert.deepEqual([await controller.goOn(1024), await controller.goOn(1024)], [{ refused: 'stale_revision' }, null]);
  assert.deepEqual(sent, Array(2).fill([cursor, { kind: 'go_on', to: 1024 }]));
  // The host reports `running` with no stop well before its next view: the stop lasts until that view, also over a re-read.
  const paused = controller.getSnapshot().read!, two = String(BigInt(cursor) + 1n), three = String(BigInt(cursor) + 2n);
  const page = (at: string, publication: StreamPage['entries'][number]['publication']): StreamPage => ({ protocol_version: 2, next: at, has_more: false, entries: [{ cursor: at, publication }] });
  const going = streamRead(binding, paused, page(two, { kind: 'lifecycle', status: { status: 'running' } }));
  assert.deepEqual([going.stop, resumeRead(binding, going, { ...going, stop: null }).stop], [stop, stop]);
  if (original.state.status !== 'available') assert.fail();
  assert.equal(streamRead(binding, going, page(three, { kind: 'view_replaced', observation: original.state.observation })).stop, null);
  controller.stop();
});
test('an open table waits an outage out; one still opening stops for the player', async () => {
  let down = true, waits = 0, polls = 0;
  const host = <T>(value: T | Promise<T>) => { if (down) throw new SessionFailure('unavailable'); return value; };
  const r = rig({ resume: async () => host(structuredClone(original)),
    poll: async () => { if (polls++ === 0) down = true; return host(new Promise<never>(() => {})); } });
  r.effects.wait = async () => { if (++waits === 12) down = false; };
  await r.controller.join('seat0');
  assert.equal(r.controller.getSnapshot().connection, 'unavailable');
  down = false; waits = 0;
  void r.controller.join('seat0'); await flush(); await flush(); await flush();
  assert.equal(waits, 12);
  assert.equal(r.controller.getSnapshot().connection, 'ready');
  r.controller.stop();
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
      if (url.pathname.endsWith('/resume')) return json(original);
      if (url.pathname.endsWith('/events')) { queueMicrotask(() => session.stop()); return json({ protocol_version: 2, next: original.next, entries: [], has_more: false }); }
      throw new Error('Unexpected SDK route');
    };
    const restore = install(injected ? async () => assert.fail('Hosted request bypassed transport') : requestFetch);
    session = browserCommandSession('4'.repeat(64), scoped ? { endpoint: prefix, viewer: 0, ...(injected ? { requestFetch } : {}) } : undefined);
    try {
      await session.join(file());
      assert.deepEqual(seen.map(p => p.slice(prefix.length)), ['/client-config.json', `/v1/matches/${identity.match_id}/resume`, `/v1/matches/${identity.match_id}/events`]);
    } finally { session.stop(); restore(); }
  }

  // Bundled opening satisfies client-config and resume without network I/O, then polls live.
  {
    const prefix = `/api/games/${identity.match_id}/native`, bundledSeen: string[] = [];
    let session: ReturnType<typeof browserCommandSession>;
    const restore = install(async (input) => {
      const url = new URL(String(input)); bundledSeen.push(url.pathname.slice(prefix.length));
      if (url.pathname.endsWith('/events')) { queueMicrotask(() => session.stop()); return new Response(JSON.stringify({ protocol_version: 2, next: original.next, entries: [], has_more: false }), { status: 200, headers: { 'content-type': 'application/json' } }); }
      throw new Error(`Unexpected network read: ${url.pathname}`);
    });
    session = browserCommandSession('4'.repeat(64), {
      endpoint: prefix, viewer: 0,
      opening: { client_config: JSON.stringify({ client_config_version: 1, server_origin: origin }), resume: JSON.stringify(original) },
    });
    try { await session.join(file()); assert.deepEqual(bundledSeen, [`/v1/matches/${identity.match_id}/events`]); }
    finally { session.stop(); restore(); }
  }

  // Scoped bootstrap rejects mismatched match/seat before I/O
  let requests = 0;
  const restoreMismatch = install(async () => { requests++; throw new Error('Unexpected'); });
  try {
    for (const imported of [file('f'.repeat(32)), file(identity.match_id, 1)]) {
      const s = browserCommandSession('4'.repeat(64), { endpoint: `/api/games/${identity.match_id}/native`, viewer: 0 });
      await s.join(imported); assert.equal(s.getSnapshot().connection, 'invalid-file'); s.stop();
    }
    assert.equal(requests, 0);
  } finally { restoreMismatch(); }

  const restoreDenied = install(async input => String(input).endsWith('/client-config.json')
    ? Response.json({ client_config_version: 1, server_origin: origin })
    : new Response(null, { status: 403 }));
  const denied = browserCommandSession('4'.repeat(64), { endpoint: `/api/games/${identity.match_id}/native`, viewer: 0 });
  try {
    await denied.join(file());
    assert.equal(denied.getSnapshot().connection, 'unauthorized');
    assert.equal(denied.getSnapshot().httpStatus, 403);
  } finally { denied.stop(); restoreDenied(); }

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
    if (url.pathname.endsWith('/resume')) return json(original);
    if (url.pathname.endsWith('/events')) {
      if (++polls === 1) return json({}, 429, { 'Retry-After': '35' });
      queueMicrotask(() => session.stop());
      return json({ protocol_version: 2, next: original.next, entries: [], has_more: false });
    }
    throw new Error('Unexpected SDK route');
  });
  session = browserCommandSession('4'.repeat(64), { endpoint: `/api/games/${identity.match_id}/native`, viewer: 0 });
  try {
    await session.join(file());
    assert.equal(delays.length, 1); assert.ok(delays[0]! > 34_000 && delays[0]! <= 35_000);
    assert.equal(seen.filter(p => p.endsWith('/resume')).length, 2);
  } finally { session.stop(); restore429(); globalThis.setTimeout = origTimeout; }
});

test('backfill pages ring entries inside the single poll loop without overlapping or starving live updates, and stops cleanly on eviction', async () => {
  if (original.state.status !== 'available') throw new Error('opening fixture has a view');
  const obs = original.state.observation;
  const viewEntry = (c: string, withEvents = true) => ({ cursor: c, publication: { kind: 'view_replaced' as const, observation: obs }, ...(withEvents ? { events: [] } : {}) });
  let inFlight = 0, maxInFlight = 0, livePollCalls = 0;
  const pollLog: { after: string; waitMs?: number }[] = [];
  const r = rig({
    async resume() { return { ...structuredClone(original), next: '5' }; },
    async poll(after, signal, _base, waitMs) {
      inFlight++; maxInFlight = Math.max(maxInFlight, inFlight);
      pollLog.push({ after, ...(waitMs !== undefined ? { waitMs } : {}) });
      try {
        // First live long-poll hangs until preempted by backfill.
        if (after === '5' && waitMs === undefined) {
          return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
        }
        // Simulate 400 ms ring/live delay only on backfill pages if needed; keep unit test instant while verifying interleaving.
        if (after === '1') return { protocol_version: 2, next: '3', has_more: true, entries: [viewEntry('2'), viewEntry('3')] };
        if (after === '3') return { protocol_version: 2, next: '5', has_more: false, entries: [viewEntry('4'), viewEntry('5')] };
        if (after === '5' && waitMs === 0) {
          livePollCalls++;
          return { protocol_version: 2, next: '6', has_more: false, entries: [viewEntry('6')] };
        }
        // Second backfill tests ring eviction (`latest()` at >= until without events).
        if (after === '6' && waitMs === 0) return { protocol_version: 2, next: '8', has_more: false, entries: [viewEntry('8', false)] };
        return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
      } finally { inFlight--; }
    },
  });
  const running = r.controller.join('seat0'); await flush();
  assert.equal(r.controller.getSnapshot().connection, 'ready');
  assert.equal(r.controller.getSnapshot().read?.next, '5');
  const got: string[] = []; let doneResult: string | null = null;
  r.controller.backfill({ after: '1', base: obs, until: '5', onPage(steps) { got.push(...steps.map(s => s.cursor)); }, onDone(ok) { doneResult = ok; } });
  await flush();
  assert.equal(maxInFlight, 1, 'never opens a second concurrent poll on the host');
  assert.deepEqual(got, ['2', '3', '4', '5']);
  assert.equal(doneResult, 'complete');
  assert.equal(livePollCalls, 1, 'interleaved live poll picked up cursor 6 between backfill pages');
  assert.equal(r.controller.getSnapshot().read?.next, '6');
  // Evicted ring fallback stops honestly with onDone('gap').
  let evictedResult: string | null = null;
  const evictedGot: string[] = [];
  r.controller.backfill({ after: '6', base: obs, until: '8', onPage(steps) { evictedGot.push(...steps.map(s => s.cursor)); }, onDone(ok) { evictedResult = ok; } });
  await flush();
  assert.deepEqual(evictedGot, []);
  assert.equal(evictedResult, 'gap');
  r.controller.stop(); await running;

  // Failed backfill page retries up to 3 times with 1 s between and live reads in between, then gives up.
  let clock = 10_000;
  const origNow = Date.now;
  Date.now = () => clock;
  try {
    let bfAttempts = 0, liveDuringRetry = 0;
    const retryWaitMs: (number | undefined)[] = [];
    const r2 = rig({
      async resume() { return { ...structuredClone(original), next: '10' }; },
      async poll(after, signal, _base, waitMs) {
        if (after === '10' && waitMs === undefined) {
          return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
        }
        if (after === '4') {
          bfAttempts++;
          throw new SessionFailure('rate-limited');
        }
        if (after === '10') {
          liveDuringRetry++;
          retryWaitMs.push(waitMs);
          clock += 1_000;
          return { protocol_version: 2, next: '10', has_more: false, entries: [] };
        }
        return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
      },
    });
    const run2 = r2.controller.join('seat0'); await flush();
    let outcome2: string | null = null;
    r2.controller.backfill({ after: '4', base: obs, until: '10', onPage() {}, onDone(o) { outcome2 = o; } });
    for (let i = 0; i < 6; i++) {
      await flush();
      while (r2.sleeps.length) r2.sleeps.shift()!.done.resolve();
    }
    await flush();
    assert.equal(bfAttempts, 4, '1 initial attempt + 3 retries before giving up');
    assert.equal(liveDuringRetry, 3, 'live read ran between each failed backfill retry');
    assert.ok(retryWaitMs.every(ms => ms !== undefined && ms >= 100 && ms <= 1_000), 'live reads during backoff use bounded long poll, never 0-ms spin');
    assert.equal(outcome2, 'aborted');
    r2.controller.stop(); await run2;
  } finally { Date.now = origNow; }

  // C: Game ends while an async restore holds the loop, and the answer to the concession is lost -> backfill still runs before closing.
  {
    const endPoll = deferred<StreamPage>();
    const asked3: string[] = [], r3 = rig({
      async resume() { return { ...structuredClone(original), next: '100' }; },
      async poll(after, signal) {
        asked3.push(after);
        if (after === '100') return await endPoll.promise;
        if (after === '50') return { protocol_version: 2, next: '100', has_more: false, entries: [viewEntry('51'), viewEntry('100')] };
        return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
      },
    });
    const lost = async (): Promise<never> => { throw new SessionFailure('disconnected'); };
    r3.effects.authorize = async () => ({ binding, transport: r3.transport, commands: { codec: { prepare: prepareCommand, parse: parsePreparedCommand }, protocol: '4'.repeat(64), protocolVersion: 2, newId: () => 'a'.repeat(32),
      journal: { unresolved: async () => [], persist: async () => {}, resolve: async () => {} }, transport: { execution: lost, cancelQueued: lost, submitExact: lost } } });
    const run3 = r3.controller.join('seat0'); await flush();
    await r3.controller.concede('100'); await flush();
    assert.equal(r3.controller.getSnapshot().command.phase, 'unresolved');
    const release = r3.controller.holdForBackfill();
    endPoll.resolve({ protocol_version: 2, next: '101', has_more: false, entries: [{ cursor: '101', publication: { kind: 'outcome', result: { outcome: 'win', player: 0 } } }] });
    await flush();
    assert.equal(r3.controller.getSnapshot().connection, 'ended');
    // Stored checkpoint arrives after outcome: backfill still runs and completes!
    const got3: string[] = []; let out3: string | null = null;
    r3.controller.backfill({ after: '50', base: obs, until: '100', onPage(s) { got3.push(...s.map(x => x.cursor)); }, onDone(o) { out3 = o; release(); } });
    await run3;
    assert.deepEqual(got3, ['51', '100']);
    assert.equal(out3, 'complete');
    assert.equal(asked3.at(-1), '101', 'the site hears that this page has the end');
  }

  // D: A stalled backfill page breaks off immediately when the player submits a command, letting live poll proceed.
  {
    let bfAborted = false;
    const r4 = rig({
      async resume() { return { ...structuredClone(original), next: '10' }; },
      async poll(after, signal, _base, waitMs) {
        if (after === '10' && waitMs === undefined) {
          return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
        }
        if (after === '1') {
          return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => { bfAborted = true; reject(new SessionFailure('disconnected')); }, { once: true }); });
        }
        return await new Promise<StreamPage>((_, reject) => { signal.addEventListener('abort', () => reject(new SessionFailure('disconnected')), { once: true }); });
      },
    });
    const run4 = r4.controller.join('seat0'); await flush();
    r4.controller.backfill({ after: '1', base: obs, until: '10', onPage() {}, onDone() {} });
    await flush();
    assert.equal(bfAborted, false);
    await r4.controller.submitIntent({} as never);
    await flush();
    assert.equal(bfAborted, true, 'submitting a command immediately aborts a stalled backfill page');
    r4.controller.stop(); await run4;
  }

  // 2 & 3: After the game ends, a failed backfill page retries without any live poll (never leaving 'ended'),
  // for as long as the host may still answer; then the session closes and releases its lock even if a hold still waits.
  {
    const origNow = Date.now;
    let clock = 2_000_000;
    Date.now = () => clock;
    try {
      let livePollsAfterEnd = 0, bfTries = 0;
      const endPoll = deferred<StreamPage>();
      const r5 = rig({
        async resume() { return { ...structuredClone(original), next: '100' }; },
        async poll(after) {
          if (after === '100') return await endPoll.promise;
          if (after === '50') { bfTries++; throw new SessionFailure('disconnected'); }
          livePollsAfterEnd++;
          throw new SessionFailure('disconnected');
        },
      });
      const run5 = r5.controller.join('seat0'); await flush();
      r5.controller.holdForBackfill(); // Intentionally never released: the session must still close & unlock.
      endPoll.resolve({ protocol_version: 2, next: '101', has_more: false, entries: [{ cursor: '101', publication: { kind: 'outcome', result: { outcome: 'win', player: 0 } } }] });
      await flush();
      assert.equal(r5.controller.getSnapshot().connection, 'ended');
      let out5: string | null = null;
      r5.controller.backfill({ after: '50', base: obs, until: '100', onPage() {}, onDone(o) { out5 = o; } });
      await flush();
      // Backfill failed once -> waits 1 s and retries without any live poll; connection stays 'ended'.
      assert.equal(bfTries, 1);
      assert.equal(livePollsAfterEnd, 0);
      assert.equal(r5.controller.getSnapshot().connection, 'ended');
      clock += 1_000;
      while (r5.sleeps.length) r5.sleeps.shift()!.done.resolve();
      await flush();
      assert.equal(bfTries, 2);
      assert.equal(livePollsAfterEnd, 0, 'never runs a live poll after the game has ended');
      assert.equal(r5.controller.getSnapshot().connection, 'ended');
      const next = async () => { clock += 10_000; while (r5.sleeps.length) r5.sleeps.shift()!.done.resolve(); await flush(); };
      for (let i = 0; i < 4; i++) await next();
      assert.deepEqual([bfTries, out5], [6, null]);
      r5.controller.gameOver(); await next();
      await run5;
      assert.equal(out5, 'aborted');
      assert.equal(r5.controller.getSnapshot().connection, 'ended');
      assert.equal(r5.stats().releases, 1, 'session releases its lock once the host is gone');
    } finally { Date.now = origNow; }
  }
});
