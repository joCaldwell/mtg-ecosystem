import assert from 'node:assert/strict';
import test from 'node:test';
import { GameClient, HttpError, ProtocolError, TransportError, parsePreparedCommand, prepareCommand } from '@multiverse/game-server-sdk/browser';
import type { CommandEnvelope, PublicManifest, SeatResume } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import metadata from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };
import opening from './current-opening.ts';
import { CommandLifecycle, type CommandContext, type CommandEffects, type CommandSnapshot, type DecisionIntent } from '../web/src/session/command.ts';
import type { CommandJournal, JournalRecord } from '../web/src/session/contracts.ts';
import { ReadSession, type ReadTransport, type SessionEffects } from '../web/src/session/controller.ts';
import { IndexedDBCommandJournal } from '../web/src/session/effects/command-journal.ts';
import { JournalFailure, decodeRecord, storedRecord } from '../web/src/session/journal.ts';
import { SessionFailure, type ReadBinding } from '../web/src/session/read-state.ts';

const original = opening.resume as SeatResume;
const codec = { prepare: prepareCommand, parse: parsePreparedCommand };
const binding = { origin: 'http://127.0.0.1:18741', match: 'a1', seat: '0', engineBuild: '1'.repeat(64), serverBuild: '2'.repeat(64), catalog: '3'.repeat(64), protocol: '4'.repeat(64) };
const readBinding: ReadBinding = { protocol_version: 2, server_origin: 'http://127.0.0.1:18741', match_id: original.match_id, viewer: 0, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id, catalog_sha256: original.catalog_sha256 };
const context: CommandContext = { binding, incarnation: 1, revision: '1', token: 'v0-d0' };
const intent: DecisionIntent = { kind: 'decision', source: 'human', context, response: { answer: 'pick', picks: [[0]] } };
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return { resolve, promise }; }
async function flush() { for (let i = 0; i < 40; i++) await Promise.resolve(); }

// ---- Journal codec and IndexedDB boundary ----

test('strict bounded journal decoder and IndexedDB failures fail closed without leaking secrets', async () => {
  const b80 = { ...binding, origin: 'http://127.0.0.1:80' };
  const prepared = prepareCommand({ protocol_version: 2, command_id: 'a'.repeat(32), expected_revision: '1', command: { kind: 'decision', token: 'v0-d0', answer: { answer: 'pick', picks: [[0]] } } });
  const stored = { version: 1, binding: b80, exactBody: prepared.exactBody };
  const record = decodeRecord(stored, codec);
  assert.equal(record.binding.origin, b80.origin);
  assert.ok(Object.isFrozen(record.binding) && Object.isFrozen(record.envelope));
  assert.deepEqual(Object.keys(storedRecord(record) as object).sort(), ['binding', 'exactBody', 'version']);
  const corrupt = (v: unknown) => assert.throws(() => decodeRecord(v, codec), (e: unknown) => e instanceof JournalFailure && e.kind === 'corrupt' && !/secret|private/i.test(e.message));
  for (const v of [null, [], {}, { ...stored, version: 2 }, { ...stored, envelope: prepared.envelope }, { ...stored, capability: 'extra' },
    { ...stored, observation: {} }, { ...stored, diagnostics: 'private' }, { ...stored, exactBody: 1 },
    { ...stored, exactBody: ' '.repeat(65537) }, { ...stored, exactBody: '{"command_id":"a","command_id":"b"}' }, { ...stored, exactBody: '[]' }]) corrupt(v);
  for (const patch of [{ origin: 'http://user:password@localhost:80' }, { origin: 'http://localhost:80/path' }, { origin: 'http://localhost/?secret=a' },
    { seat: '4' }, { match: 'wrong-match' }, { catalog: 'not-a-digest' }, { engineBuild: '' }, { protocol: '1' }, { secret: 'extra' }]) {
    corrupt({ ...stored, binding: { ...b80, ...patch } });
  }
  const origIdb = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
  Object.defineProperty(globalThis, 'indexedDB', { configurable: true, get() { throw new DOMException('denied', 'SecurityError'); } });
  try {
    await assert.rejects(new IndexedDBCommandJournal(codec).unresolved(b80), (e: unknown) => e instanceof JournalFailure && e.kind === 'unavailable');
  } finally { if (origIdb) Object.defineProperty(globalThis, 'indexedDB', origIdb); else Reflect.deleteProperty(globalThis, 'indexedDB'); }
  for (const event of ['onblocked', 'onerror'] as const) {
    const req = { error: new DOMException('open failed', 'UnknownError') } as unknown as IDBOpenDBRequest;
    const factory = { open() { queueMicrotask(() => req[event]?.(new Event(event) as IDBVersionChangeEvent)); return req; } } as unknown as IDBFactory;
    await assert.rejects(new IndexedDBCommandJournal(codec, { factory }).unresolved(b80), (e: unknown) => e instanceof JournalFailure && e.kind === (event === 'onblocked' ? 'blocked' : 'failed'));
  }
});

// ---- CommandLifecycle ----

function lifecycleRig(initial: JournalRecord<CommandEnvelope> | null = null) {
  let record = initial, active = true, refreshed = 0, newIds = 0;
  let current: CommandContext | null = context;
  let state: CommandSnapshot | null = null;
  let onPublish: (value: CommandSnapshot) => void = () => {};
  const events: string[] = [], bodies: string[] = [];
  const journal: CommandJournal<CommandEnvelope> = {
    async unresolved(seat) { events.push('scan'); assert.equal(seat.seat, binding.seat); return record ? [record] : []; },
    async persist(value) { events.push('persist'); assert.equal(record, null); record = value; },
    async resolve(value, disposition) { events.push(`resolve:${disposition}`); assert.equal(record, value); record = null; },
  };
  const effects: CommandEffects = { journal, codec, protocol: binding.protocol, protocolVersion: 2,
    newId: () => (++newIds).toString(16).padStart(32, '0'), transport: {
      async submitExact(body) { events.push('send'); bodies.push(body); assert.equal(record?.exactBody, body); return { status: 'accepted', command_id: record.envelope.command_id }; },
      async execution(id) { events.push('execution'); return { command_id: id, status: { status: 'pending' } }; },
      async cancelQueued(id) { events.push('cancel'); return { command_id: id, status: 'accepted' }; },
    } };
  const lifecycle = new CommandLifecycle({ effects, binding, signal: new AbortController().signal, active: () => active,
    context: () => current, publish: value => { state = value; onPublish(value); }, refresh: () => { refreshed++; } });
  return { lifecycle, effects, events, bodies, state: () => state!, record: () => record, refreshes: () => refreshed,
    publish: (handler: (value: CommandSnapshot) => void) => { onPublish = handler; },
    stop: () => { active = false; }, context: (value: CommandContext | null) => { current = value; } };
}
async function pending() { const r = lifecycleRig(); await r.lifecycle.recover(); await r.lifecycle.submitIntent(intent); return r; }

test('journal failures fail closed; atomic persist precedes SDK send; crash recovers exact bytes', async () => {
  for (const kind of ['unavailable', 'blocked', 'full', 'corrupt', 'conflict', 'failed'] as const) {
    const r = lifecycleRig(); await r.lifecycle.recover();
    r.effects.journal.persist = async () => { throw new JournalFailure(kind); };
    await r.lifecycle.submitIntent(intent);
    assert.equal(r.state().failure, kind); assert.equal(r.bodies.length, 0);
  }
  const gated = lifecycleRig(); await gated.lifecycle.recover();
  for (const patch of [{ incarnation: 2 }, { revision: '2' }, { token: 'other' }, { binding: { ...binding, seat: '1' } }]) {
    await gated.lifecycle.submitIntent({ ...intent, context: { ...context, ...patch } });
  }
  await gated.lifecycle.submitIntent({ ...intent, source: 'policy' } as unknown as DecisionIntent);
  assert.deepEqual(gated.events, ['scan']);

  // Atomic persistence precedes actual SDK bytes; duplicate clicks blocked
  const r = lifecycleRig(), commit = deferred<void>(); await r.lifecycle.recover();
  const origPersist = r.effects.journal.persist;
  r.effects.journal.persist = async rec => { await commit.promise; await origPersist(rec); };
  const bodies: string[] = [];
  const sdk = new GameClient({ baseURL: binding.origin, matchId: binding.match, capability: 'test-only', fetch: async (_url, options) => {
    assert.ok(r.record()); bodies.push(options!.body as string);
    return new Response(JSON.stringify({ command_id: r.record()!.envelope.command_id, status: 'accepted' }), { headers: { 'content-type': 'application/json' } });
  } });
  r.effects.transport.submitExact = (body, signal) => sdk.submitExact(body, { signal });
  const first = r.lifecycle.submitIntent(intent);
  await r.lifecycle.submitIntent(intent); assert.equal(bodies.length, 0);
  commit.resolve(); await first;
  assert.equal(bodies[0], r.record()!.exactBody);
  await r.lifecycle.submitIntent(intent); assert.equal(bodies.length, 1);

  // Crash between persist and send recovers exact body including whitespace
  const c = lifecycleRig(); await c.lifecycle.recover();
  const cPersist = c.effects.journal.persist;
  c.effects.journal.persist = async rec => { await cPersist(rec); c.stop(); };
  await c.lifecycle.submitIntent(intent); assert.equal(c.bodies.length, 0);
  const exactBody = ` \n${c.record()!.exactBody}  `;
  const rec = lifecycleRig({ ...c.record()!, ...parsePreparedCommand(exactBody) });
  await rec.lifecycle.recover(); rec.effects.transport.execution = async () => null;
  await rec.lifecycle.reconcile();
  assert.equal(rec.bodies[0], exactBody); assert.equal(rec.record()!.envelope.expected_revision, '1');
});

test('command dispositions, stale rejection, cancellation, binding mismatch and stop cleanup', async () => {
  // Definitive dispositions resolve only exact durable record
  for (const [status, disposition] of [[{ status: 'consumed_by_rules' }, 'consumed'], [{ status: 'discarded_by_departure' }, 'departure-discarded'],
    [{ status: 'cancelled' }, 'cancelled'], [{ status: 'rejected', reason: 'invalid_response' }, 'rejected']] as const) {
    const r = await pending(); r.effects.transport.execution = async id => ({ command_id: id, status });
    await r.lifecycle.reconcile(); assert.equal(r.state().disposition, disposition); assert.equal(r.record(), null);
  }

  // Stale rejection waits for refresh and never replays old intent
  const stale = lifecycleRig(); await stale.lifecycle.recover();
  stale.effects.transport.submitExact = async body => { stale.bodies.push(body); return { command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' }; };
  await stale.lifecycle.submitIntent(intent);
  assert.equal(stale.record(), null); assert.equal(stale.state().rejection, 'stale_revision'); assert.equal(stale.refreshes(), 1);
  await stale.lifecycle.submitIntent(intent); assert.equal(stale.bodies.length, 1);
  stale.context({ ...context, revision: '2' }); stale.lifecycle.refreshed();
  await stale.lifecycle.submitIntent(intent); assert.equal(stale.bodies.length, 1);
  await stale.lifecycle.submitIntent({ ...intent, context: { ...context, revision: '2' } }); assert.equal(stale.bodies.length, 2);

  // Queued cancellation retains slot until definitive execution status
  const q = await pending(), qRec = q.record();
  await q.lifecycle.cancelQueued(); assert.equal(q.record(), qRec);
  q.effects.transport.cancelQueued = async () => { throw new Error('missing'); };
  await q.lifecycle.cancelQueued(); assert.equal(q.record(), qRec);
  q.effects.transport.execution = async id => ({ command_id: id, status: { status: 'cancelled' } });
  await q.lifecycle.reconcile(true); assert.equal(q.record(), null);

  // Binding mismatch blocks replay/replacement
  const origRec = (await pending()).record()!;
  for (const key of ['origin', 'match', 'seat', 'engineBuild', 'serverBuild', 'catalog', 'protocol'] as const) {
    const bad = { ...origRec, binding: { ...binding, [key]: 'f'.repeat(64) } };
    const r = lifecycleRig(bad); await r.lifecycle.recover();
    assert.equal(r.state().failure, 'binding');
    await r.lifecycle.reconcile(true); await r.lifecycle.submitIntent(intent);
    assert.equal(r.record(), bad); assert.deepEqual(r.events, ['scan']);
  }

  // Bounded auto-reconcile, late completion after stop, durable resolve failure, corrupt recovery, foreign status, synchronous stop cleanup
  const u = await pending(); for (let i = 0; i < 6; i++) await u.lifecycle.reconcile();
  assert.equal(u.events.filter(e => e === 'execution').length, 4);
  const late = deferred<{ command_id: string; status: { status: 'consumed_by_rules' } }>();
  u.effects.transport.execution = () => late.promise;
  const lateOp = u.lifecycle.reconcile(true), snapBeforeStop = u.state(); u.stop();
  late.resolve({ command_id: u.record()!.envelope.command_id, status: { status: 'consumed_by_rules' } }); await lateOp;
  assert.equal(u.state(), snapBeforeStop); assert.ok(u.record(), 'late completion after stop cannot publish or resolve');

  const df = await pending();
  df.effects.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
  df.effects.journal.resolve = async () => { throw new JournalFailure('failed'); };
  await df.lifecycle.reconcile(); assert.ok(df.record()); assert.equal(df.state().failure, 'failed');
  df.effects.transport.execution = async () => ({ command_id: 'f'.repeat(32), status: { status: 'consumed_by_rules' } });
  await df.lifecycle.reconcile(true); assert.ok(df.record()); assert.equal(df.state().failure, 'transport');

  const cr = lifecycleRig(); cr.effects.journal.unresolved = async () => { throw new JournalFailure('corrupt'); };
  await cr.lifecycle.recover(); await cr.lifecycle.submitIntent(intent); assert.equal(cr.bodies.length, 0);

  for (const phase of ['persisting', 'sending', 'rejection'] as const) {
    const s = lifecycleRig(); await s.lifecycle.recover();
    if (phase === 'rejection') s.effects.transport.submitExact = async body => ({ status: 'rejected', reason: 'stale_revision', command_id: parsePreparedCommand(body).envelope.command_id });
    s.publish(snap => { if (snap.phase === phase || (phase === 'rejection' && snap.rejection)) s.stop(); });
    await s.lifecycle.submitIntent(intent);
    assert.ok(!s.events.some(e => e.startsWith('resolve:'))); assert.equal(s.bodies.length, 0);
  }
});

// ---- ReadSession + CommandLifecycle integration ----

function sessionRig(presentation: PresentationArtifact | null = null) {
  let record: JournalRecord<CommandEnvelope> | null = null, owns = false, manifests = 0, presentations = 0, resumes = 0, polls = 0, sends = 0, ids = 0;
  const events: string[] = [], waits: ReturnType<typeof deferred<void>>[] = [];
  const commands: CommandEffects = {
    protocol: '4'.repeat(64), protocolVersion: 2, codec, newId: () => (++ids).toString(16).padStart(32, '0'),
    journal: {
      async unresolved() { assert.ok(owns && resumes > 0); events.push('scan'); return record ? [record] : []; },
      async persist(v) { assert.ok(owns && record === null); record = v; events.push('persist'); },
      async resolve(v) { assert.ok(owns && v === record); record = null; events.push('resolve'); },
    },
    transport: {
      async submitExact(body) { assert.ok(owns); sends++; assert.equal(body, record!.exactBody); return { status: 'accepted', command_id: record!.envelope.command_id }; },
      async execution(id) { assert.ok(owns); return { command_id: id, status: { status: 'pending' } }; },
      async cancelQueued(id) { return { status: 'accepted', command_id: id }; },
    },
  };
  const transport: ReadTransport = {
    async manifest() { manifests++; events.push('manifest'); return { ...readBinding, profile: opening.profile } as unknown as PublicManifest; },
    async presentation() { presentations++; return presentation; },
    async resume() { resumes++; events.push('resume'); return structuredClone(original); },
    async poll(after) { polls++; return { protocol_version: 2, entries: [], next: after, has_more: false }; },
  };
  const effects: SessionEffects<string> = {
    cancellation() { const c = new AbortController(); return { signal: c.signal, abort: () => c.abort() }; },
    async acquire() { events.push('lock'); owns = true; return () => { owns = false; events.push('release'); }; },
    async authorize() { return { binding: readBinding, commands, transport }; },
    wait() { const w = deferred<void>(); waits.push(w); return w.promise; },
    classify(error) { return error instanceof SessionFailure ? error.kind : 'disconnected'; },
  };
  const session = new ReadSession(effects);
  const nextIntent = (): DecisionIntent => ({ kind: 'decision', source: 'human', context: session.commandContext()!, response: { answer: 'pick', picks: [[0]] } });
  return { session, commands, transport, effects, events, waits, intent: nextIntent, record: () => record, stats: () => ({ sends, resumes, polls, manifests, presentations }) };
}

test('session orders lock->manifest->resume->scan, fences lifecycle cursors, and refreshes consumed commands', async () => {
  // Ordered startup + lifecycle poll fencing old cursor
  const r = sessionRig();
  const next = '9007199254740993';
  r.transport.poll = async after => after === original.next
    ? { protocol_version: 2, entries: [{ cursor: next, publication: { kind: 'lifecycle', status: { status: 'running' } } }], next, has_more: false }
    : { protocol_version: 2, entries: [{ cursor: '9007199254740994', publication: { kind: 'outcome', result: { outcome: 'draw' } } }], next: '9007199254740994', has_more: false };
  const running = r.session.join('seat'); await flush();
  assert.deepEqual(r.events.slice(0, 4), ['lock', 'manifest', 'resume', 'scan']);
  const origIntent = r.intent();
  r.waits[0]!.resolve(); await flush();
  assert.equal(r.session.commandContext()!.revision, next);
  await r.session.submitIntent(origIntent);
  assert.ok(!r.events.includes('persist'), 'old revision cursor rejected before persist');
  assert.equal(r.stats().sends, 0);
  r.waits[1]!.resolve(); await running;
  assert.equal(r.session.getSnapshot().read?.outcome?.outcome, 'draw');

  // Denied lock or wrong current viewer never scans journal
  const denied = sessionRig(); denied.effects.acquire = async () => null;
  await denied.session.join('seat');
  assert.equal(denied.session.getSnapshot().connection, 'blocked');
  assert.ok(!denied.events.includes('scan'));
  const wrongViewer = sessionRig(), origAuth = wrongViewer.effects.authorize;
  wrongViewer.effects.authorize = async (input, sig) => {
    const value = await origAuth(input, sig);
    return { ...value, transport: { ...value.transport, async resume() { return { ...original, viewer: 1 }; } } };
  };
  await wrongViewer.session.join('wrong-viewer');
  assert.equal(wrongViewer.session.getSnapshot().connection, 'incompatible');
  assert.ok(!wrongViewer.events.includes('scan'));

  // Consumed commands reuse verified presentation within run and require fresh resume
  const c = sessionRig(metadata as PresentationArtifact), origResume = c.transport.resume;
  c.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
  const cRun = c.session.join('seat'); await flush();
  let fresh = deferred<SeatResume>();
  c.transport.resume = async sig => { await origResume(sig); return fresh.promise; };
  const firstIntent = c.intent();
  await c.session.submitIntent(firstIntent); await c.session.retryCommand();
  assert.equal(c.session.getSnapshot().command.phase, 'awaiting-refresh');
  c.waits[0]!.resolve(); await flush();
  assert.equal(c.session.commandContext(), null); assert.equal(c.stats().manifests, 1);
  const nextResume = structuredClone(original); nextResume.next = '2';
  if (nextResume.state.status !== 'available' || !nextResume.state.observation.decision) assert.fail();
  nextResume.state.observation.decision.token = 'fresh-0';
  fresh.resolve(nextResume); await flush();
  assert.equal(c.session.getSnapshot().command.phase, 'ready');
  assert.equal(c.session.commandContext()!.token, 'fresh-0');
  c.session.stop(); c.waits[1]!.resolve(); await cRun;
});

test('terminal rejection interrupts idle poll; racing real failures cannot reuse cached verification', async () => {
  // Terminal rejection aborts idle poll and resumes immediately
  const r = sessionRig(); let aborted = false;
  r.transport.poll = (_after, sig) => new Promise((_res, rej) => {
    sig.addEventListener('abort', () => { aborted = true; rej(Object.assign(new Error('interrupted'), { name: 'AbortError' })); }, { once: true });
  });
  const running = r.session.join('seat'); await flush();
  const stale = r.intent();
  r.waits[0]!.resolve(); await flush();
  r.commands.transport.submitExact = async body => ({ command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' });
  await r.session.submitIntent(stale); await flush();
  assert.equal(aborted, true); assert.equal(r.stats().resumes, 2); assert.equal(r.waits.length, 2);
  r.session.stop(); r.waits[1]!.resolve(); await running;

  // Genuine HTTP/Protocol/Transport errors racing consumed-command refresh never reuse verification
  for (const error of [new HttpError(401), new HttpError(503), new ProtocolError('Bad response'), new TransportError()]) {
    const s = sessionRig(metadata as PresentationArtifact), bodyCancel = deferred<void>();
    const kind = error instanceof HttpError ? error.status === 503 ? 'unavailable' : 'unauthorized' : error instanceof ProtocolError ? 'incompatible' : 'disconnected';
    s.effects.classify = () => kind;
    s.transport.poll = async () => { await bodyCancel.promise; throw error; };
    s.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
    const run = s.session.join('seat'); await flush();
    try {
      const st = s.intent(); s.waits[0]!.resolve(); await flush();
      await s.session.submitIntent(st); await s.session.retryCommand();
      bodyCancel.resolve(); await flush();
      assert.equal(s.session.commandContext(), null);
      if (kind === 'unavailable' || kind === 'disconnected') {
        assert.equal(s.session.getSnapshot().connection, 'retrying');
        assert.equal(s.stats().resumes, 1);
        const manifest = s.transport.manifest;
        s.transport.manifest = async sig => ({ ...await manifest(sig), server_build_id: 'f'.repeat(64) });
        s.waits[1]!.resolve(); await run;
        assert.equal(s.stats().manifests, 2);
        assert.equal(s.session.getSnapshot().connection, 'incompatible');
      } else {
        await run; assert.equal(s.session.getSnapshot().connection, kind);
      }
      assert.equal(s.session.getSnapshot().read, null);
    } finally {
      bodyCancel.resolve(); s.session.stop(); for (const w of s.waits) w.resolve(); await run;
    }
  }
});
