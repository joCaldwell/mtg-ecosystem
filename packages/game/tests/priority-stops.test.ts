import assert from 'node:assert/strict';
import test from 'node:test';
import { loadStops, saveStops, stopsKey } from '../web/src/session/effects/priority-stops.ts';
import { ALL_STOPS, addYield, autoPass, autoPassStep, expireYields, parseStops, priorityMoment, toggleStop, yieldHolds, type PriorityMoment, type PriorityStops, type PriorityYield } from '../web/src/decisions/priority-stops.ts';

// Synthetic moments with opaque stack ids: preference tests, not game facts.
const at = (step: PriorityMoment['step'], stack: (string | null)[] = [], own = true, turn = 3): PriorityMoment => ({ step, turn, own, stack });

test('every stop is on by default, so nothing passes until the player turns one off', () => {
  for (const step of ['upkeep', 'draw', 'precombat_main', 'end'] as const) {
    assert.equal(autoPass(at(step), ALL_STOPS, []).pass, false);
    assert.equal(autoPass(at(step, [], false), ALL_STOPS, []).pass, false);
  }
});

test('a step without a stop passes only with an empty stack, per side of the turn', () => {
  const stops: PriorityStops = toggleStop(ALL_STOPS, 'others', 'upkeep');
  assert.equal(autoPass(at('upkeep', [], false), stops, []).pass, true);
  assert.equal(autoPass(at('upkeep', [], true), stops, []).pass, false, 'own upkeep keeps its stop');
  assert.equal(autoPass(at('upkeep', ['s1'], false), stops, []).pass, false, 'something on the stack always stops');
  // Cleanup is not a stop step: it always stops (CR 514.3a).
  assert.equal(autoPass(at('cleanup'), { own: [], others: [] }, []).pass, false);
  assert.deepEqual(toggleStop(stops, 'others', 'upkeep'), ALL_STOPS);
});

test('yields hold until their condition ends, then drop away', () => {
  const turn = { kind: 'turn', turn: 3 } as const;
  const stack = { kind: 'stack' } as const;
  const object = { kind: 'object', id: 's1', name: 'Card A' } as const;
  assert.equal(yieldHolds(turn, at('end', [], false, 3)), true);
  assert.equal(yieldHolds(turn, at('upkeep', [], true, 4)), false);
  assert.equal(yieldHolds(stack, at('end', ['s1'])), true);
  assert.equal(yieldHolds(stack, at('end')), false);
  assert.equal(yieldHolds(object, at('end', ['s2', 's1'])), true);
  assert.equal(yieldHolds(object, at('end', ['s2'])), false);

  const held = autoPass(at('precombat_main', ['s1']), ALL_STOPS, [turn, object]);
  assert.equal(held.pass, true);
  assert.equal(held.why, 'Yielding until end of turn');
  const expired = autoPass(at('upkeep', [], true, 4), ALL_STOPS, [turn, object]);
  assert.equal(expired.pass, false);
  assert.deepEqual(expired.yields, []);
  const kept = [stack];
  assert.equal(autoPass(at('end', ['s1']), ALL_STOPS, kept).yields, kept, 'unchanged yields keep their identity');
});

test('adding a yield replaces the same kind and keeps other objects', () => {
  let yields = addYield([], { kind: 'turn', turn: 1 });
  yields = addYield(yields, { kind: 'turn', turn: 2 });
  yields = addYield(yields, { kind: 'object', id: 'a', name: 'A' });
  yields = addYield(yields, { kind: 'object', id: 'b', name: 'B' });
  assert.deepEqual(yields.map((y) => y.kind === 'object' ? y.id : y.kind === 'turn' ? `turn${y.turn}` : y.kind), ['turn2', 'a', 'b']);
});

test('the moment reads the view, and saved stops keep only known steps', () => {
  const moment = priorityMoment({ turn: { number: 7, step: 'end', lands_played: 0 }, turn_owner: 1, viewer: 0,
    stack: [{ handle: 'h1' }, { spell: 'sp' }, {}] } as unknown as Parameters<typeof priorityMoment>[0]);
  assert.deepEqual(moment, { step: 'end', turn: 7, own: false, stack: ['h1', 'sp', null] });
  assert.deepEqual(parseStops({ own: ['upkeep'], others: [] }), { own: ['upkeep'], others: [] });
  assert.equal(parseStops('nope'), ALL_STOPS);
  assert.equal(parseStops({ own: ['upkeep'] }), ALL_STOPS);
});

test('review #615 item 10: any malformed saved entry falls back to every stop', () => {
  for (const saved of [
    { own: ['upkeep', 'untap', 'bogus'], others: [] },
    { own: ['upkeep', 'upkeep'], others: [] },
    { own: ['upkeep'], others: [], extra: true },
    { own: 'upkeep', others: [] },
    { own: [7], others: [] },
    [['upkeep'], []],
    null,
  ]) assert.equal(parseStops(saved), ALL_STOPS, JSON.stringify(saved));
});

test('review #615 item 4: a turn yield never passes the cleanup step', () => {
  const turn = { kind: 'turn', turn: 3 } as const;
  assert.equal(autoPass(at('cleanup', [], true, 3), { own: [], others: [] }, [turn]).pass, false);
  assert.equal(autoPass(at('end', [], true, 3), ALL_STOPS, [turn]).pass, true);
});

test('review #615 item 2: every observation expires yields, so a stack yield never revives', () => {
  const stack = { kind: 'stack' } as const;
  let yields: readonly PriorityYield[] = [stack];
  // A view the client sees with the stack empty, not a priority decision.
  yields = expireYields(yields, at('precombat_main', []));
  assert.deepEqual(yields, []);
  // The stack fills again: the yield stays gone.
  assert.equal(autoPass(at('precombat_main', ['s9']), ALL_STOPS, yields).pass, false);
  const kept = [stack];
  assert.equal(expireYields(kept, at('end', ['s1'])), kept);
});

test('review #615 item 1: one automatic pass per decision token, and a refused one hands back control', () => {
  const sent = new Set<string>();
  assert.equal(autoPassStep('0:t1', sent, { ready: true, settled: null }), 'send');
  assert.equal(autoPassStep('0:t1', sent, { ready: false, settled: null }), 'wait');
  sent.add('0:t1');
  // In flight, or accepted and waiting for the next observation: no second pass.
  assert.equal(autoPassStep('0:t1', sent, { ready: false, settled: null }), 'wait');
  assert.equal(autoPassStep('0:t1', sent, { ready: true, settled: 'consumed' }), 'wait');
  // A new controller incarnation after a pause or rejection: same token, still no resend.
  for (const settled of ['rejected', 'cancelled', 'departure-discarded']) {
    assert.equal(autoPassStep('0:t1', sent, { ready: true, settled }), 'player', settled);
  }
  assert.equal(autoPassStep('0:t2', sent, { ready: true, settled: 'rejected' }), 'send', 'a new decision token may pass');
});

test('review #615 item 3: stops are kept per account, and none is stored without one', () => {
  const store = new Map<string, string>();
  const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, v); } };
  const off = toggleStop(ALL_STOPS, 'own', 'upkeep');
  saveStops('1', off, storage);
  assert.deepEqual(loadStops('1', storage), off);
  assert.equal(loadStops('2', storage), ALL_STOPS, 'another account starts from every stop');
  saveStops(undefined, off, storage);
  assert.deepEqual([...store.keys()], [stopsKey('1')]);
  assert.equal(loadStops(undefined, storage), ALL_STOPS);
  store.set(stopsKey('3'), '{"own":["bogus"],"others":[]}');
  assert.equal(loadStops('3', storage), ALL_STOPS);
});
