import assert from 'node:assert/strict';
import test from 'node:test';
import { GameClient, parsePreparedCommand, prepareCommand } from '@multiverse/game-server-sdk/browser';
import type { CommandEnvelope } from '@multiverse/game-server-sdk';
import { CommandLifecycle, type CommandContext, type CommandEffects, type CommandSnapshot, type DecisionIntent } from '../web/src/session/command.ts';
import type { CommandJournal, JournalRecord } from '../web/src/session/contracts.ts';
import { JournalFailure } from '../web/src/session/journal.ts';

const codec = { prepare: prepareCommand, parse: parsePreparedCommand };
const binding = { origin: 'http://127.0.0.1:18741', match: 'a1', seat: '0', engineBuild: '1'.repeat(64), serverBuild: '2'.repeat(64), catalog: '3'.repeat(64), protocol: '4'.repeat(64) };
const context: CommandContext = { binding, incarnation: 1, revision: '1', token: 'v0-d0' };
const intent: DecisionIntent = { kind: 'decision', source: 'human', context, response: { answer: 'pick', picks: [[0]] } };
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return { resolve, promise }; }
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

