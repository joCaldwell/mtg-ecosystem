import assert from 'node:assert/strict';
import test from 'node:test';
import { ALL_STOPS, addYield, autoPass, parseStops, priorityMoment, toggleStop, yieldHolds, type PriorityMoment, type PriorityStops } from '../web/src/decisions/priority-stops.ts';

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
  assert.deepEqual(parseStops({ own: ['upkeep', 'untap', 'bogus'], others: [] }), { own: ['upkeep'], others: [] });
  assert.equal(parseStops('nope'), ALL_STOPS);
  assert.equal(parseStops({ own: ['upkeep'] }), ALL_STOPS);
});
