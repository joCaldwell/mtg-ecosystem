import test from 'node:test';
import assert from 'node:assert/strict';
import { byOther, commanderNote, effectDuration, liveEffect, liveEffects, playerRules, protectionText, type EffectNames, type VisibleEffect } from '../web/src/presentation/live-effects.ts';

const objects: Record<string, { name: string; zone: string }> = {
  a: { name: 'Grizzly Bears', zone: 'battlefield' },
  b: { name: 'Llanowar Elves', zone: 'battlefield' },
  s: { name: 'Giant Growth', zone: 'graveyard' },
};

const names: EffectNames = {
  viewer: 0, turn: 3, active: 0, players: [0, 1, 2],
  player: (p) => p === 0 ? 'You' : `Seat ${p + 1}`,
  object: (h) => objects[h]?.name ?? null,
  zone: (h) => objects[h]?.zone ?? null,
  oracle: () => null,
  source: (o) => ({ name: o.source?.current ? objects[o.source.current]?.name ?? 'Source' : 'Giant Growth', ...(o.source?.current ? { id: o.source.current } : {}) }),
  card: (h) => h === 's' ? 'stack:s' : h,
};

const base = (fields: Partial<VisibleEffect> = {}): VisibleEffect => ({
  handle: 'e1',
  kind: 'continuous',
  origin: { source: { announced: 's', current: null }, oracle_id: 'o1', controller: 0 },
  duration: { duration: 'end_of_turn', turn: 3 },
  text: '+3/+3',
  affects: 'Grizzly Bears',
  cards: ['a'],
  mark: { icon: 'up', tone: 'good' },
  ...fields,
});

test('liveEffect projects flat engine effects, durations, itself, unmet keywords and delayed triggers', () => {
  const pump = liveEffect(base(), names);
  assert.deepEqual([pump.text, pump.affects, pump.ends, pump.endsLabel, pump.duration, pump.cards, pump.seats],
    ['+3/+3', 'Grizzly Bears', 'turn', 'This turn', 'this turn', ['a'], []]);

  const self = liveEffect(base({ origin: { source: { announced: 'a', current: 'a' }, oracle_id: 'o1', controller: 1 }, unmet: 'No hexproof now', unmet_on: [{ object: 'a', text: 'No hexproof now' }] }), names);
  assert.deepEqual([self.affects, self.by, self.unmet, self.unmetOn], ['itself', 'Seat 2', 'No hexproof now', { a: 'No hexproof now' }]);

  // A turned token reads by the side that is up, though core's words keep its first name (CR 111.10i).
  objects.t = { name: 'Phyrexian', zone: 'battlefield' };
  assert.equal(liveEffect(base({ affects: 'Incubator Token', cards: ['t'] }), { ...names, twoFaced: () => 'Incubator Token' }).affects, 'Phyrexian');

  const delayed = liveEffect(base({ kind: 'delayed_trigger', text: 'Sacrifice it at the beginning of the next end step', duration: { duration: 'indefinite' }, mark: { icon: 'more', tone: 'neutral' } }), names);
  assert.deepEqual([delayed.pending, delayed.ends, delayed.endsLabel, delayed.duration, 'seats' in delayed], [true, 'until', 'When it triggers', 'when it triggers', false]);
  const waits = effectDuration(base({ kind: 'delayed_trigger', duration: { duration: 'end_of_turn', turn: names.turn } }), names);
  assert.equal(waits.label, 'This turn');

  assert.equal(liveEffect(base({ duration: { duration: 'until_step_of', player: 1, step: 'upkeep' } }), names).endsLabel, 'Until Seat 2’s next upkeep');
  const nextTurn = liveEffect(base({ duration: { duration: 'during_next_turn_of', player: 1, pending: true } }), names);
  assert.deepEqual([nextTurn.pending, nextTurn.endsLabel], [true, 'During Seat 2’s next turn']);
  assert.equal(liveEffect(base({ duration: { duration: 'as_long_as', condition: 'you control Grizzly Bears', pending: true } }), names).endsLabel, 'While you control Grizzly Bears');
  assert.equal(liveEffect(base({ kind: 'untap_skip_next', duration: { duration: 'indefinite' } }), names).endsLabel, 'Through its controller’s next untap step');
  assert.equal(byOther(0, names), null);
  assert.equal(byOther(2, names), 'Seat 3');
  assert.equal(protectionText(['Demons', 'Dragons']), 'protection from Demons and from Dragons');
});

test('liveEffects and playerRules group matching player rules from one source into one row', () => {
  const origin = { source: { announced: 's', current: null }, oracle_id: 'o1', controller: 0 };
  const duration = { duration: 'until_turn_of' as const, player: 0 };
  const rules: VisibleEffect[] = [
    base({ handle: 'r1', kind: 'player_rule', origin, duration, players: [0], text: 'Can’t lose life', affects: 'You', cards: [], mark: { icon: 'shield', tone: 'good' }, player_rule: { does: 'can’t lose life', solo_capital: true } }),
    base({ handle: 'r2', kind: 'player_rule', origin, duration, players: [0], text: 'You have hexproof', cards: [], mark: { icon: 'shield', tone: 'good' }, player_rule: { does: 'have hexproof' } }),
  ];
  const rows = liveEffects(rules, names);
  assert.equal(rows.length, 1);
  assert.deepEqual([rows[0]!.text, rows[0]!.affects, rows[0]!.seats], ['You can’t lose life and have hexproof', null, ['seat:0']]);
  assert.deepEqual(playerRules(rules, names), [{ players: [0], every: false, does: 'can’t lose life and have hexproof', lasts: 'until your next turn' }]);
});

test('the commander question says what brings the card back, only for the card core names', () => {
  const waits = base({ handle: 'w', kind: 'delayed_trigger', cards: ['s'], text: 'At the beginning of the next end step, return that card to the battlefield under its owner’s control with a +1/+1 counter on it.' });
  const note = (object: string, zone: string) => commanderNote({ object, destination: { zone } }, [waits], () => 'Long Road Home');
  assert.deepEqual([note('s', 'exile'), note('a', 'exile'), note('a', 'hand')], ['Long Road Home · returns at the next end step', null, 'On its way to your hand']);
});
