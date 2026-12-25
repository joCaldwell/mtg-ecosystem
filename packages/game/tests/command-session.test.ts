import assert from 'node:assert/strict';
import test from 'node:test';
import { parsePreparedCommand, prepareCommand } from '@multiverse/game-server-sdk/browser';
import type { CommandEnvelope } from '@multiverse/game-server-sdk';
import { CommandLifecycle, type CommandContext, type CommandEffects, type CommandSnapshot, type DecisionIntent, type ReadPosition } from '../web/src/session/command.ts';
import type { CommandJournal, JournalRecord } from '../web/src/session/contracts.ts';
import { JournalFailure } from '../web/src/session/journal.ts';

const codec = { prepare: prepareCommand, parse: parsePreparedCommand };
const binding = { origin: 'http://127.0.0.1:18741', match: 'a1', seat: '5', engineBuild: '1'.repeat(64), serverBuild: '2'.repeat(64), catalog: '3'.repeat(64), protocol: '4'.repeat(64) };
const context: CommandContext = { binding, incarnation: 1, revision: '1', token: 'v0-d0' };
const intent: DecisionIntent = { kind: 'decision', source: 'human', context, response: { answer: 'pick', picks: [[0]] } };
// Ends the later status checks of accepted commands.
const rigs = new AbortController(); test.after(() => rigs.abort());
async function flushJournal() { for (let i = 0; i < 20; i++) await Promise.resolve(); }
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return { resolve, promise }; }
// ---- CommandLifecycle ----

function lifecycleRig(initial: JournalRecord<CommandEnvelope> | null = null) {
  let record = initial, active = true, newIds = 0;
  let position: ReadPosition | null = { revision: context.revision, token: context.token };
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
      async submitExact(body) { events.push('send'); bodies.push(body); return { status: 'accepted', command_id: parsePreparedCommand(body).envelope.command_id }; },
      async execution(id) { events.push('execution'); return { command_id: id, status: { status: 'pending' } }; },
      async cancelQueued(id) { events.push('cancel'); return { command_id: id, status: 'accepted' }; },
    } };
  const lifecycle = new CommandLifecycle({ effects, binding, signal: rigs.signal, active: () => active,
    context: () => current, publish: value => { state = value; onPublish(value); }, position: () => position });
  return { lifecycle, effects, events, bodies, state: () => state!, record: () => record, position: (value: ReadPosition | null) => { position = value; },
    publish: (handler: (value: CommandSnapshot) => void) => { onPublish = handler; },
    stop: () => { active = false; }, context: (value: CommandContext | null) => { current = value; } };
}
async function pending() { const r = lifecycleRig(); await r.lifecycle.recover(); await r.lifecycle.submitIntent(intent); await flushJournal(); return r; }

test('a move sends without waiting on storage, resolves from the next read and recovers exact bytes', async () => {
  const gated = lifecycleRig(); await gated.lifecycle.recover();
  for (const patch of [{ incarnation: 2 }, { revision: '2' }, { token: 'other' }, { binding: { ...binding, seat: '1' } }]) {
    await gated.lifecycle.submitIntent({ ...intent, context: { ...context, ...patch } });
  }
  await gated.lifecycle.submitIntent({ ...intent, source: 'policy' } as unknown as DecisionIntent);
  assert.deepEqual(gated.events, ['scan']);

  // Storage that never finishes (or fails) does not hold the send; duplicate clicks are blocked.
  const r = lifecycleRig(), commit = deferred<void>(); await r.lifecycle.recover();
  const origPersist = r.effects.journal.persist;
  r.effects.journal.persist = async rec => { await commit.promise; await origPersist(rec); };
  r.effects.transport.submitExact = async body => { r.bodies.push(body); return { status: 'accepted', command_id: parsePreparedCommand(body).envelope.command_id }; };
  const first = r.lifecycle.submitIntent(intent);
  await r.lifecycle.submitIntent(intent); await first;
  assert.equal(r.bodies.length, 1); assert.equal(r.state().phase, 'unresolved');
  // A read past the expected revision that still offers the decision is not consumption.
  r.position({ revision: '2', token: context.token }); await r.lifecycle.read(); assert.equal(r.state().phase, 'unresolved');
  r.position({ revision: '3', token: 'v0-d1' }); await r.lifecycle.read();
  assert.equal(r.state().phase, 'ready'); assert.equal(r.state().disposition, 'consumed');
  assert.ok(!r.events.includes('execution'));
  commit.resolve(); await flushJournal();
  assert.deepEqual(r.events.filter(e => e !== 'send'), ['scan', 'persist', 'resolve:consumed']); assert.equal(r.record(), null);

  const failing = lifecycleRig(); await failing.lifecycle.recover();
  failing.effects.journal.persist = async () => { throw new JournalFailure('full'); };
  await failing.lifecycle.submitIntent(intent); assert.equal(failing.bodies.length, 1); assert.equal(failing.state().failure, null);

  // A record saved before a crash is sent again with its exact bytes, whitespace included.
  const c = lifecycleRig(); await c.lifecycle.recover();
  c.effects.transport.submitExact = async () => { c.stop(); return new Promise(() => {}); };
  void c.lifecycle.submitIntent(intent); await flushJournal();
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
    await r.lifecycle.reconcile(); await flushJournal(); assert.equal(r.state().disposition, disposition); assert.equal(r.record(), null);
  }

  // A stale rejection never replays the old intent; a new view takes a new choice.
  const stale = lifecycleRig(); await stale.lifecycle.recover();
  stale.effects.transport.submitExact = async body => { stale.bodies.push(body); return { command_id: parsePreparedCommand(body).envelope.command_id, status: 'rejected', reason: 'stale_revision' }; };
  await stale.lifecycle.submitIntent(intent);
  assert.equal(stale.state().rejection, 'stale_revision'); assert.equal(stale.state().phase, 'ready');
  stale.context({ ...context, revision: '2' });
  await stale.lifecycle.submitIntent(intent); assert.equal(stale.bodies.length, 1);
  await stale.lifecycle.submitIntent({ ...intent, context: { ...context, revision: '2' } }); assert.equal(stale.bodies.length, 2);

  // Queued cancellation retains slot until definitive execution status
  const q = await pending(), qRec = q.record();
  await q.lifecycle.cancelQueued(); assert.equal(q.record(), qRec);
  q.effects.transport.cancelQueued = async () => { throw new Error('missing'); };
  await q.lifecycle.cancelQueued(); assert.equal(q.record(), qRec);
  q.effects.transport.execution = async id => ({ command_id: id, status: { status: 'cancelled' } });
  await q.lifecycle.reconcile(true); await flushJournal(); assert.equal(q.record(), null);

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
  df.effects.transport.execution = async () => ({ command_id: 'f'.repeat(32), status: { status: 'consumed_by_rules' } });
  await df.lifecycle.reconcile(true); assert.ok(df.record()); assert.equal(df.state().failure, 'transport');
  // The failure stays while the read still offers the decision, and goes with a later one.
  df.position({ revision: '2', token: context.token }); await df.lifecycle.read(); assert.equal(df.state().failure, 'transport');
  df.position({ revision: '3', token: 'v0-d1' }); await df.lifecycle.read(); assert.deepEqual([df.state().phase, df.state().failure], ['ready', null]);

  const cr = lifecycleRig(); cr.effects.journal.unresolved = async () => { throw new JournalFailure('corrupt'); };
  await cr.lifecycle.recover(); await cr.lifecycle.submitIntent(intent); assert.equal(cr.bodies.length, 0);

  const s = lifecycleRig(); await s.lifecycle.recover();
  s.effects.transport.submitExact = async body => ({ status: 'rejected', reason: 'stale_revision', command_id: parsePreparedCommand(body).envelope.command_id });
  s.publish(snap => { if (snap.rejection) s.stop(); });
  await s.lifecycle.submitIntent(intent); await flushJournal();
  assert.ok(!s.events.some(e => e.startsWith('resolve:')));
});

test('a concede sends the read revision only when no command is in flight', async () => {
  const busy = await pending(), concede = (revision: string) => ({ kind: 'concede', source: 'human', revision }) as const;
  await busy.lifecycle.submitIntent(concede('1')); assert.equal(busy.bodies.length, 1);
  const r = lifecycleRig(); await r.lifecycle.recover();
  await r.lifecycle.submitIntent(concede('0')); assert.equal(r.bodies.length, 0);
  await r.lifecycle.submitIntent(concede('1')); await flushJournal(); const { envelope } = parsePreparedCommand(r.bodies[0]!);
  assert.deepEqual([envelope.expected_revision, envelope.command], ['1', { kind: 'concede' }]); assert.equal(r.record()!.envelope.command_id, envelope.command_id);
});

// ---- ReadSession + CommandLifecycle integration ----

test('awaitInFlight lets a final-decision confirmation settle when /events wins the submit race, and stays bounded', async () => {
  const r = lifecycleRig(), reply = deferred<{ status: 'accepted'; command_id: string }>();
  await r.lifecycle.recover();
  r.effects.transport.submitExact = async body => { r.bodies.push(body); return reply.promise; };
  const sending = r.lifecycle.submitIntent(intent);
  // /events brings the final view ahead of POST /commands returning.
  r.position({ revision: '2', token: null });
  const waiting = r.lifecycle.awaitInFlight(500);
  reply.resolve({ status: 'accepted', command_id: parsePreparedCommand(r.bodies[0]!).envelope.command_id });
  await Promise.all([sending, waiting]); await flushJournal();
  assert.deepEqual([r.state().phase, r.state().disposition, r.record()], ['ready', 'consumed', null]);
  // A hung submit never blocks past the bound.
  const hung = lifecycleRig(); await hung.lifecycle.recover();
  hung.effects.transport.submitExact = () => new Promise(() => {});
  void hung.lifecycle.submitIntent(intent);
  await hung.lifecycle.awaitInFlight(15);
  assert.equal(hung.state().phase, 'sending');
});
