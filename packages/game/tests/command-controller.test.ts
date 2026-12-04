import assert from 'node:assert/strict';
import test from 'node:test';
import { prepareCommand, parsePreparedCommand, HttpError, ProtocolError, TransportError } from '@multiverse/game-server-sdk/browser';
import type { CommandEnvelope, CommandExecution, PublicManifest, SeatResume } from '@multiverse/game-server-sdk';
import type { PresentationArtifact } from '../generated/presentation.d.ts';
import metadata from '../fixtures/foundations-opening/presentation.json' with { type: 'json' };
import opening from './current-opening.ts';
import { ReadSession, type ReadTransport, type SessionEffects } from '../web/src/session/controller.ts';
import { type CommandEffects, type DecisionIntent } from '../web/src/session/command.ts';
import type { JournalRecord } from '../web/src/session/contracts.ts';
import { SessionFailure, type ReadBinding } from '../web/src/session/read-state.ts';
import { JournalFailure } from '../web/src/session/journal.ts';
const original = opening.resume as SeatResume;
const binding: ReadBinding = { protocol_version: 2, server_origin: 'http://127.0.0.1:18741', match_id: original.match_id, viewer: 0, engine_build_id: original.engine_build_id, server_build_id: original.server_build_id, catalog_sha256: original.catalog_sha256 };
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return { resolve, promise }; }
async function flush() { for (let i = 0; i < 50; i++) await Promise.resolve(); }
function rig(presentation: PresentationArtifact | null = null) {
  let record: JournalRecord<CommandEnvelope> | null = null, owns = false, manifests = 0, presentations = 0, resumes = 0, polls = 0, sends = 0, ids = 0;
  const events: string[] = [], waits: ReturnType<typeof deferred<void>>[] = [];
  const commands: CommandEffects = {
    protocol: '4'.repeat(64), protocolVersion: 2, codec: { prepare: prepareCommand, parse: parsePreparedCommand }, newId: () => (++ids).toString(16).padStart(32, '0'),
    journal: {
      async unresolved() { assert.ok(owns); assert.ok(resumes > 0, 'actual authorized viewer is checked before journal access'); events.push('scan'); return record ? [record] : []; },
      async persist(value) { assert.ok(owns); assert.equal(record, null); record = value; events.push('persist'); },
      async resolve(value) { assert.ok(owns); assert.equal(value, record); record = null; events.push('resolve'); },
    },
    transport: {
      async submitExact(body) { assert.ok(owns); sends++; assert.equal(body, record!.exactBody); return { status: 'accepted', command_id: record!.envelope.command_id }; },
      async execution(id) { assert.ok(owns); return { command_id: id, status: { status: 'pending' } }; },
      async cancelQueued(id) { return { status: 'accepted', command_id: id }; },
    },
  };
  const transport: ReadTransport = {
    async manifest() { manifests++; events.push('manifest'); return { ...binding, profile: opening.profile } as unknown as PublicManifest; },
    async presentation() { presentations++; return presentation; },
    async resume() { resumes++; events.push('resume'); return structuredClone(original); },
    async poll(after) { polls++; return { protocol_version: 2, entries: [], next: after, has_more: false }; },
  };
  const effects: SessionEffects<string> = {
    cancellation() { const c = new AbortController(); return { signal: c.signal, abort: () => c.abort() }; },
    async acquire() { events.push('lock'); owns = true; return () => { owns = false; events.push('release'); }; },
    async authorize() { return { binding, commands, transport }; },
    wait() { const wait = deferred<void>(); waits.push(wait); return wait.promise; },
    classify(error) { return error instanceof SessionFailure ? error.kind : 'disconnected'; },
  };
  const session = new ReadSession(effects);
  const intent = (): DecisionIntent => ({ kind: 'decision', source: 'human', context: session.commandContext()!, response: { answer: 'pick', picks: [[0]] } });
  return { session, commands, transport, effects, events, waits, intent, record: () => record, stats: () => ({ sends, resumes, polls, manifests, presentations }) };
}

test('multiple consumed commands reuse verified presentation only within the run and require each fresh resume', async () => {
  for (const presentation of [metadata as PresentationArtifact, null]) {
    const r = rig(presentation), resume = r.transport.resume;
    let fresh: ReturnType<typeof deferred<SeatResume>>;
    r.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
    const running = r.session.join('seat'); await flush();
    r.transport.resume = async signal => { await resume(signal); return fresh.promise; };
    for (let command = 0; command < 3; command++) {
      const intent = r.intent(), persists = r.events.filter(event => event === 'persist').length;
      const previous = r.session.getSnapshot().read;
      await r.session.submitIntent(intent); await r.session.retryCommand();
      assert.equal(r.record(), null); assert.equal(r.session.getSnapshot().command.phase, 'awaiting-refresh');
      fresh = deferred<SeatResume>(); r.waits[command]!.resolve(); await flush();
      assert.equal(r.session.getSnapshot().connection, 'authenticating');
      assert.equal(r.session.commandContext(), null, 'cached assets cannot unlock intent before a fresh resume');
      assert.equal(r.session.getSnapshot().read, previous);
      assert.equal(r.stats().manifests, 1); assert.equal(r.stats().presentations, 1);
      assert.equal(r.stats().resumes, command + 2);
      const next = structuredClone(original); next.next = String(command + 2);
      if (next.state.status !== 'available' || !next.state.observation.decision) assert.fail();
      next.state.observation.decision.token = `fresh-${command}`;
      fresh.resolve(next); await flush();
      const context = r.session.commandContext()!;
      assert.equal(r.session.getSnapshot().command.phase, 'ready');
      assert.notEqual(context.incarnation, intent.context.incarnation);
      assert.equal(context.revision, next.next); assert.equal(context.token, `fresh-${command}`);
      assert.equal(r.session.getSnapshot().metadata, presentation);
      assert.equal(r.session.getSnapshot().metadataMissing, presentation === null);
      await r.session.submitIntent(intent);
      assert.equal(r.events.filter(event => event === 'persist').length, persists + 1, 'original context remains retired');
    }
    assert.equal(r.stats().sends, 3); assert.equal(r.stats().polls, 0);
    r.session.stop(); r.waits[3]!.resolve(); await running;
  }
});

test('authorization, Web Lock, manifest and actual viewer precede scan; one cursor/read owner', async () => {
  const r = rig(), running = r.session.join('seat'); await flush();
  assert.deepEqual(r.events.slice(0, 4), ['lock', 'manifest', 'resume', 'scan']);
  const context = r.session.commandContext()!; assert.equal(context.revision, original.next); assert.equal(context.token, 'v0-d0');
  await r.session.submitIntent(r.intent()); assert.ok(r.record()); assert.equal(r.session.commandContext(), null);
  r.waits[0]!.resolve(); await flush(); assert.equal(r.stats().polls, 1); assert.equal(r.stats().resumes, 1);
  r.session.stop(); r.waits[1]!.resolve(); await running; assert.ok(r.record(), 'local stop retains unresolved slot');
});

test('a lifecycle-only poll keeps the decision and fences its old cursor before any command effect', async () => {
  const r = rig();
  const next = '9007199254740993', terminal = '9007199254740994';
  const cursors: string[] = [];
  r.transport.poll = async after => {
    cursors.push(after);
    return after === original.next
      ? { protocol_version: 2, entries: [{ cursor: next, publication: { kind: 'lifecycle', status: { status: 'running' } } }], next, has_more: false }
      : { protocol_version: 2, entries: [{ cursor: terminal, publication: { kind: 'outcome', result: { outcome: 'draw' } } }], next: terminal, has_more: false };
  };
  const running = r.session.join('seat'); await flush();
  const originalIntent = r.intent();
  const before = r.session.getSnapshot().read!;
  r.waits[0]!.resolve(); await flush();
  const context = r.session.commandContext()!;
  assert.equal(context.incarnation, originalIntent.context.incarnation);
  assert.equal(context.token, originalIntent.context.token);
  assert.equal(context.revision, next);
  assert.equal(r.session.getSnapshot().read?.state, before.state);
  await r.session.submitIntent(originalIntent);
  assert.ok(!r.events.includes('persist'));
  assert.equal(r.stats().sends, 0);
  r.waits[1]!.resolve(); await running;
  assert.deepEqual(cursors, [original.next, next]);
  assert.equal(r.session.getSnapshot().read?.next, terminal);
  assert.equal(r.session.getSnapshot().read?.state, before.state);
  assert.equal(r.session.getSnapshot().read?.outcome?.outcome, 'draw');
});

test('read-only API has no journal access and denied lock or wrong current viewer never scans', async () => {
  const r = rig(); r.effects.acquire = async () => null;
  await r.session.join('seat'); assert.equal(r.session.getSnapshot().connection, 'blocked'); assert.ok(!r.events.includes('scan'));
  const authorize = r.effects.authorize;
  r.effects.acquire = async () => () => {};
  r.effects.authorize = async (input, signal) => {
    const value = await authorize(input, signal);
    return { ...value, transport: { ...value.transport, async resume() { return { ...original, viewer: 1 }; } } };
  };
  await r.session.join('wrong-viewer'); assert.equal(r.session.getSnapshot().connection, 'incompatible'); assert.ok(!r.events.includes('scan'));
});

test('strict-mode stop during persist leaves journal but no send; fresh controller incarnation rejects old intent', async () => {
  const r = rig(), first = r.session.join('seat'); await flush(); const oldIntent = r.intent();
  const commit = deferred<void>(), persist = r.commands.journal.persist;
  r.commands.journal.persist = async record => { await persist(record); await commit.promise; };
  const sending = r.session.submitIntent(oldIntent);
  await flush();
  r.session.stop(); // Completion may arrive after lock release.
  commit.resolve();
  await sending; r.waits[0]!.resolve(); await first;
  assert.equal(r.stats().sends, 0); assert.ok(r.record());
  const fresh = rig(), second = fresh.session.join('seat'); await flush();
  assert.notEqual(fresh.session.commandContext()!.incarnation, oldIntent.context.incarnation);
  await fresh.session.submitIntent(oldIntent); assert.equal(fresh.stats().sends, 0);
  fresh.session.stop(); fresh.waits[0]!.resolve(); await second;
});

test('definitive rejection forces resume before new intent; old intent is never auto-replayed', async () => {
  const r = rig(), running = r.session.join('seat'); await flush(); const stale = r.intent();
  r.commands.transport.submitExact = async body => ({ command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' });
  await r.session.submitIntent(stale); assert.equal(r.session.getSnapshot().command.phase, 'awaiting-refresh');
  assert.equal(r.session.commandContext(), null);
  r.waits[0]!.resolve(); await flush();
  assert.equal(r.stats().resumes, 2); assert.equal(r.stats().polls, 0); assert.equal(r.session.getSnapshot().command.phase, 'ready');
  await r.session.submitIntent(stale); assert.equal(r.record(), null);
  assert.equal(r.events.filter(value => value === 'persist').length, 1);
  r.session.stop(); r.waits[1]!.resolve(); await running;
});

test('seat replacement fences late execution and never clears the previous durable command', async () => {
  const r = rig(), first = r.session.join('seat'); await flush(); await r.session.submitIntent(r.intent());
  const status = deferred<CommandExecution>(); r.commands.transport.execution = () => status.promise;
  r.waits[0]!.resolve(); await flush(); const oldRecord = r.record()!;
  r.effects.authorize = async () => { throw new SessionFailure('invalid-file'); };
  await r.session.join('replacement');
  status.resolve({ command_id: oldRecord.envelope.command_id, status: { status: 'consumed_by_rules' } }); await first;
  assert.equal(r.session.getSnapshot().connection, 'invalid-file'); assert.equal(r.record(), oldRecord);
});

test('journal corruption blocks commands while the existing read view remains available', async () => {
  const r = rig(); r.commands.journal.unresolved = async () => { throw new JournalFailure('corrupt'); };
  const running = r.session.join('seat'); await flush();
  assert.equal(r.session.getSnapshot().connection, 'ready'); assert.equal(r.session.getSnapshot().command.failure, 'corrupt');
  assert.equal(r.session.commandContext(), null); assert.ok(r.session.getSnapshot().read);
  r.session.stop(); r.waits[0]!.resolve(); await running;
});

test('failed refresh resume keeps the post-rejection gate until a later successful resume', async () => {
  const r = rig(), authorize = r.effects.authorize; let attempts = 0;
  r.effects.authorize = async (input, signal) => {
    const value = await authorize(input, signal);
    return { ...value, transport: { ...value.transport, async resume(readSignal) {
      attempts++; if (attempts === 2) throw new SessionFailure('unavailable'); return value.transport.resume(readSignal);
    } } };
  };
  const running = r.session.join('seat'); await flush(); const stale = r.intent();
  r.commands.transport.submitExact = async body => ({ command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' });
  await r.session.submitIntent(stale); r.waits[0]!.resolve(); await flush();
  assert.equal(r.session.getSnapshot().command.phase, 'awaiting-refresh'); assert.equal(r.session.commandContext(), null);
  assert.equal(r.stats().manifests, 1); assert.equal(r.stats().presentations, 1);
  r.waits[1]!.resolve(); await flush();
  assert.equal(attempts, 3); assert.equal(r.session.getSnapshot().command.phase, 'ready');
  assert.equal(r.stats().manifests, 2); assert.equal(r.stats().presentations, 2, 'failed command refresh requires full reconnect validation');
  await r.session.submitIntent(stale); assert.equal(r.events.filter(event => event === 'persist').length, 1);
  r.session.stop(); r.waits[2]!.resolve(); await running;
});

test('failed consumed-command refresh rejects auth or identity drift without reopening the intent gate', async () => {
  for (const kind of ['unauthorized', 'incompatible'] as const) {
    const r = rig(metadata as PresentationArtifact), running = r.session.join('seat'); await flush();
    const stale = r.intent();
    await r.session.submitIntent(stale);
    r.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
    await r.session.retryCommand();
    const resume = r.transport.resume;
    r.transport.resume = async signal => {
      const read = await resume(signal);
      if (kind === 'unauthorized') throw new SessionFailure(kind);
      return { ...read, viewer: 1 };
    };
    r.waits[0]!.resolve(); await running;
    assert.equal(r.session.getSnapshot().connection, kind);
    assert.equal(r.session.getSnapshot().read, null); assert.equal(r.session.getSnapshot().metadata, null);
    assert.equal(r.session.commandContext(), null); assert.equal(r.session.getSnapshot().command.phase, 'awaiting-refresh');
    assert.equal(r.stats().resumes, 2); assert.equal(r.stats().manifests, 1); assert.equal(r.stats().presentations, 1);
    await r.session.submitIntent(stale); assert.equal(r.stats().sends, 1);
    assert.equal(r.events.filter(event => event === 'release').length, 1);
  }
});

test('lost command ack recovers from authoritative status through the existing read loop', async () => {
  const r = rig(), running = r.session.join('seat'); await flush();
  r.commands.transport.submitExact = async () => { throw new Error('response lost'); };
  await r.session.submitIntent(r.intent()); assert.equal(r.session.getSnapshot().command.phase, 'unresolved');
  r.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
  r.waits[0]!.resolve(); await flush(); assert.equal(r.record(), null); assert.equal(r.stats().polls, 1);
  r.waits[1]!.resolve(); await flush(); assert.equal(r.stats().resumes, 2); assert.equal(r.session.getSnapshot().command.phase, 'ready');
  r.session.stop(); r.waits[2]!.resolve(); await running;
});

test('terminal rejection interrupts an idle poll and resumes without a reconnect delay or replay', async () => {
  const r = rig(), authorize = r.effects.authorize;
  let aborted = false;
  r.effects.authorize = async (input, signal) => {
    const value = await authorize(input, signal);
    return { ...value, transport: { ...value.transport, poll: (_after, pollSignal) => new Promise((_resolve, reject) => {
      pollSignal.addEventListener('abort', () => { aborted = true; reject(Object.assign(new Error('read interrupted'), { name: 'AbortError' })); }, { once: true });
    }) } };
  };
  const running = r.session.join('seat'); await flush(); const stale = r.intent();
  r.waits[0]!.resolve(); await flush();
  r.commands.transport.submitExact = async body => ({ command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' });
  await r.session.submitIntent(stale); await flush();
  assert.equal(aborted, true); assert.equal(r.stats().resumes, 2);
  assert.equal(r.stats().manifests, 1); assert.equal(r.stats().presentations, 1);
  assert.equal(r.session.getSnapshot().command.phase, 'ready'); assert.equal(r.session.getSnapshot().retry, 0);
  assert.equal(r.waits.length, 2, 'refresh adds no reconnect backoff wait');
  assert.notEqual(r.session.commandContext()!.incarnation, stale.context.incarnation);
  await r.session.submitIntent(stale); assert.equal(r.record(), null);
  assert.equal(r.events.filter(event => event === 'persist').length, 1);
  r.session.stop(); r.waits[1]!.resolve(); await running;
});

for (const error of [new HttpError(401), new HttpError(403), new HttpError(503), new ProtocolError('Bad response'), new TransportError()]) {
  test(`genuine ${error.name}${error instanceof HttpError ? error.status : ''} racing consumed-command refresh cannot reuse verification`, async () => {
    const r = rig(metadata as PresentationArtifact), bodyCancellation = deferred<void>();
    const kind = error instanceof HttpError ? error.status === 503 ? 'unavailable' : 'unauthorized' : error instanceof ProtocolError ? 'incompatible' : 'disconnected';
    r.effects.classify = () => kind;
    let pollAborted = false;
    r.transport.poll = async (_after, signal) => {
      signal.addEventListener('abort', () => { pollAborted = true; }, { once: true });
      // Mirrors SDK HTTP rejection waiting for response-body cancellation:
      // command consumption may abort the signal before this failure returns.
      await bodyCancellation.promise;
      throw error;
    };
    r.commands.transport.execution = async id => ({ command_id: id, status: { status: 'consumed_by_rules' } });
    const running = r.session.join('seat'); await flush();
    try {
      const stale = r.intent();
      r.waits[0]!.resolve(); await flush();
      await r.session.submitIntent(stale); await r.session.retryCommand();
      assert.equal(pollAborted, true);
      bodyCancellation.resolve(); await flush();
      assert.equal(r.session.commandContext(), null);
      if (kind === 'unavailable' || kind === 'disconnected') {
        assert.equal(r.session.getSnapshot().connection, 'retrying');
        assert.equal(r.stats().resumes, 1, 'a genuine failure cannot immediately resume with cached verification');
        const manifest = r.transport.manifest;
        r.transport.manifest = async signal => ({ ...await manifest(signal), server_build_id: 'f'.repeat(64) });
        r.waits[1]!.resolve(); await running;
        assert.equal(r.stats().manifests, 2);
        assert.equal(r.session.getSnapshot().connection, 'incompatible');
      } else {
        await running;
        assert.equal(r.session.getSnapshot().connection, kind);
      }
      assert.equal(r.session.getSnapshot().read, null);
      assert.equal(r.session.getSnapshot().metadata, null);
      assert.equal(r.session.commandContext(), null);
      assert.equal(r.stats().resumes, 1);
      assert.equal(r.record(), null, 'authoritative consumption already settled only the original command');
    } finally {
      bodyCancellation.resolve(); r.session.stop();
      for (const wait of r.waits) wait.resolve();
      await running;
    }
  });
}
