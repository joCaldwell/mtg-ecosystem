import assert from 'node:assert/strict';
import test from 'node:test';
import { effectsPanel, effectsPanelAfter } from '../web/src/features/live/effects-panel.ts';
import { loadEffectMarks, loadEffectsPanel, loadCardMarks, loadRows, saveCardMarks, saveEffectMarks, saveEffectsPanel, saveRows } from '../web/src/session/effects/table-display.ts';
import { changeText, condition, effectMark, fallback, gainedProtection, liveEffect, liveEffects, nounPhrase, requirement, type EffectNames, type VisibleEffect } from '../web/src/presentation/live-effects.ts';

// Synthetic structural samples: handles and names are placeholders, not card
// facts. Each test pins the phrase the renderer says for one shape.
type Resolved = Exclude<VisibleEffect, { effect: 'delayed_trigger' }>;
type Arm<K extends Resolved['effect']> = Extract<Resolved, { effect: K }>;
type Without<K extends Resolved['effect']> = Omit<Arm<K>, 'effect' | 'handle' | 'origin' | 'duration'>;
type Duration = Resolved['duration'];
type Cond = Extract<Duration, { duration: 'as_long_as' }>['cond'];
type Change = Arm<'continuous'>['changes'][number];

const OBJECTS: Record<string, string> = { a: 'Alpha', b: 'Bravo', c: 'Charlie', src: 'Source Card' };
const names: EffectNames = {
  viewer: 0,
  turn: 5,
  active: 0,
  players: [0, 1, 2],
  player: (n) => n === 0 ? 'You' : `Seat ${n + 1}`,
  object: (handle) => OBJECTS[handle] ?? null,
  zone: (handle) => handle === 'c' ? 'exile' : 'battlefield',
  faceDown: (handle) => handle === 'c',
  oracle: (oracleId) => oracleId === 'copied' ? 'Copied Card' : null,
  source: () => ({ name: 'Source Card', image: null, id: 'src' }),
  card: (handle) => `card-${handle}`,
};
const origin = { source: { announced: 'src', current: 'src' }, oracle_id: 'oracle', controller: 0 };
const thisTurn: Duration = { duration: 'end_of_turn', turn: 5 };
const target = (current: string | null) => ({ announced: current ?? 'gone', current });

function effect<K extends Resolved['effect']>(kind: K, fields: Without<K>, duration: Duration = thisTurn, controller = 0): VisibleEffect {
  return { effect: kind, handle: `e-${kind}`, origin: { ...origin, controller }, duration, ...fields } as unknown as VisibleEffect;
}
const say = (e: VisibleEffect) => liveEffect(e, names);

test('every effect arm is said from its structure', () => {
  const shield = say(effect('regeneration_shield', { target: target('a') }));
  assert.equal(shield.text, 'Regeneration shield');
  assert.equal(shield.affects, 'Alpha');
  assert.deepEqual(shield.cards, ['card-a']);
  assert.deepEqual(shield.source, { name: 'Source Card', image: null, id: 'src' });

  // CR 603.7: a waiting delayed trigger says its creating line, else its event as core states it.
  const waiting = { effect: 'delayed_trigger', handle: 'd', controller: 0, source: null, turn: 5, targets: [], event: { pattern: { event: 'step_begins', step: 'end', active: { player: 'each_player' } } } } as unknown as VisibleEffect;
  assert.deepEqual([say({ ...waiting, text: 'Return it at the beginning of the next end step.' } as VisibleEffect).text, say(waiting).text, say(waiting).pending, say(waiting).endsLabel],
    ['Return it at the beginning of the next end step.', 'At the beginning of the next end step', true, 'When it triggers']);
  // CR 603.7c, 110.1: it lights what it will act on; an exiled one makes them cards.
  const acting = (...held: string[]) => say({ ...waiting, targets: held.map(target) } as VisibleEffect);
  assert.deepEqual([acting('a', 'c').affects, acting('a', 'c').cards, acting('a', 'b').affects, acting('c').affects], ['2 cards', ['a', 'c'], '2 permanents', 'Charlie']);

  assert.equal(say(effect('activation_prohibition', { target: target('a'), abilities: 'all' })).text, 'Activated abilities can’t be activated');
  assert.equal(say(effect('activation_prohibition', { target: target('a'), abilities: 'non_mana' })).text, 'Non-mana activated abilities can’t be activated');
  const skip = say(effect('untap_skip', { target: target('a'), next: true }, { duration: 'indefinite' }));
  assert.deepEqual([skip.text, skip.endsLabel, skip.affects], ['Doesn’t untap during its controller’s next untap step', 'Through its controller’s next untap step', 'Alpha']);
  const copy = say(effect('copy', { target: target('a'), copied_oracle_id: 'copied' }));
  assert.deepEqual([copy.text, copy.affects], ['Copy of Copied Card', 'Alpha']);

  const exiled = say(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'battlefield' }, to: { zone: 'graveyards' }, instead: { to: 'exile' } }));
  assert.equal(exiled.text, 'If it would die, exile it instead');
  const dies = { from: { zone: 'battlefield' }, to: { zone: 'graveyards' }, instead: { to: 'exile' } } as const;
  const filter = [{ atom: 'type', kind: 'creature' }] as const;
  assert.equal(say(effect('move_replacement', { ...dies, affects: { scope: 'matching', filter: [...filter] } })).affects, 'creatures');
  const hit = say(effect('move_replacement', { ...dies, affects: { scope: 'captured', objects: [target(null), target('a')], filter: [...filter] } }));
  assert.equal(hit.affects, 'creatures dealt damage this way');
  assert.equal(say(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'battlefield' }, to: { zone: 'anywhere' }, instead: { to: 'owner_hand' } })).text,
    'If it would leave the battlefield, return it to its owner’s hand instead');
  assert.equal(say(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'anywhere' }, to: { zone: 'graveyard', of: { player: 'owner_of', object: { ref: 'source' } } }, instead: { to: 'exile_until_source_leaves' } })).text,
    'If it would be put into a graveyard, exile it until Source Card leaves the battlefield instead');

  // Bident of Thassa's row says "This turn"; Juggernaut's ongoing static keeps "each combat".
  const one = say(effect('combat_prohibition', { affects: { scope: 'target', target: target('b') }, restriction: 'attack_each_combat' }));
  assert.equal(one.text, 'Attacks if able');
  assert.equal(say(effect('combat_prohibition', { affects: { scope: 'target', target: target('b') }, restriction: 'attack_each_combat' }, { duration: 'indefinite' })).text, 'Attacks each combat if able');
  assert.deepEqual(one.cards, ['card-b']);
  // CR 611.2c: a class names no cards; "you" is the effect's controller.
  const opponents = { atom: 'controlled_by' as const, player: { player: 'opponents_of' as const, of: { player: 'is' as const, who: { ref: 'controller' as const, role: 'static_controller' as const } } } };
  const yours = say(effect('combat_prohibition', { affects: { scope: 'matching', filter: [{ atom: 'type', kind: 'creature' }, opponents] }, restriction: 'cant_block' }, thisTurn, 1));
  assert.equal(yours.text, 'Creatures Seat 2’s opponents control can’t block');
  assert.deepEqual(yours.cards, []);
  assert.equal(yours.table, true);
  const ground = say(effect('combat_prohibition', { affects: { scope: 'matching', filter: [{ atom: 'type', kind: 'creature' }, { atom: 'not_keyword', keyword: 'flying' }] }, restriction: 'cant_attack' }));
  assert.equal(ground.text, 'Creatures without flying can’t attack');
  assert.equal(say(effect('combat_prohibition', { affects: { scope: 'matching', filter: [{ atom: 'subtype', subtype: 'Coward' }] }, restriction: 'cant_block' })).text,
    'Coward creatures can’t block');

  const pump = say(effect('continuous', { targets: [target('a')], changes: [{ change: 'power_toughness', deltas: [{ power: '2', toughness: '-1' }] }, { change: 'add_keywords', keywords: ['flying', 'trample'] }] }));
  assert.equal(pump.text, '+2/−1, gains flying and trample');
  assert.equal(pump.affects, 'Alpha');
  assert.equal(say(effect('continuous', { targets: [target('src')], changes: [{ change: 'power_toughness', deltas: [{ power: '3', toughness: '3' }] }] })).affects, 'itself');
  const anthem = say(effect('continuous', { targets: [target('a'), target('b'), target(null)], changes: [{ change: 'power_toughness', deltas: [{ power: '1', toughness: '1' }, { power: '1', toughness: '1' }, { power: '1', toughness: '1' }] }] }));
  assert.equal(anthem.affects, '2 permanents');
  assert.deepEqual(anthem.cards, ['card-a', 'card-b']);
  // CR 701.10b: each member's own delta, in target order.
  const doubled = say(effect('continuous', { targets: [target('a'), target('b')], changes: [{ change: 'power_toughness', deltas: [{ power: '3', toughness: '3' }, { power: '2', toughness: '3' }] }] }));
  assert.equal(doubled.text, 'Alpha +3/+3, Bravo +2/+3');

  const fog = say(effect('prevent_damage', { kind: 'combat' }));
  assert.equal(fog.text, 'Prevent all combat damage');
  assert.equal(fog.table, true);
  assert.equal(fog.affects, 'everyone');
  const amount = { amount: 'var', of: { ref: 'event_amount' } } as const;
  const gain = { do: { verb: 'gain_life', player: { player: 'is', who: { ref: 'controller', role: 'spell_controller' } }, amount } } as const;
  assert.equal(say(effect('prevent_damage', { kind: 'combat', after: gain }, thisTurn, 1)).text, 'Prevent all combat damage. Seat 2 gains that much life');
  const counters = { do: { verb: 'put_counters', parts: [
    { on: { set: 'one', object: { ref: 'event_object', role: 'damaged' } }, counter: { counter: 'plus_one_plus_one' }, amount },
  ] } } satisfies NonNullable<Arm<'prevent_damage'>['after']>;
  const protection = { kind: 'all', to_object: target('a'), remaining: '3' } as const;
  const shieldN = say(effect('prevent_damage', { ...protection, after: counters }));
  assert.equal(shieldN.text, 'Prevent the next 3 damage. Put that many +1/+1 counters on it');
  assert.deepEqual(shieldN.cards, ['card-a']);
  assert.equal(say(effect('prevent_damage', { ...protection, after: { seq: [counters, gain] } })).text, `${shieldN.text}. You gain that much life`);
  assert.equal(say(effect('prevent_damage', { ...protection, after: { seq: [gain, { seq: [] }] } })).text, 'Prevention from Source Card');
  const byObject = say(effect('prevent_damage', { kind: 'noncombat', to_player: 1, by_object: target('b') }));
  assert.equal(byObject.text, 'Prevent all noncombat damage dealt by Bravo');
  assert.deepEqual(byObject.seats, ['seat:1']);
  assert.equal(byObject.affects, 'Seat 2');
  const byFilter = say(effect('prevent_damage', { kind: 'all', to_players: [0, 2], by_filter: [{ atom: 'color', color: 'R' }] }));
  assert.equal(byFilter.text, 'Prevent all damage dealt by red sources');
  assert.deepEqual(byFilter.seats, ['seat:0', 'seat:2']);

  assert.equal(say(effect('additional_land_plays', { count: '1' })).text, 'You may play an additional land');
  const lands = say(effect('additional_land_plays', { count: '2' }, thisTurn, 1));
  assert.equal(lands.text, 'Seat 2 may play 2 additional lands');
  assert.deepEqual(lands.seats, ['seat:1']);

  const everyone = say(effect('player_restriction', { players: [0, 1, 2], action: 'gain_life' }));
  assert.equal(everyone.text, 'Players can’t gain life');
  assert.equal(everyone.affects, 'everyone');
  assert.equal(everyone.table, true);
  const some = say(effect('player_restriction', { players: [1], action: 'lose_game' }));
  assert.equal(some.text, 'Can’t lose the game');
  assert.equal(some.affects, 'Seat 2');
  assert.equal(say(effect('player_restriction', { players: [1], action: 'win_game' })).text, 'Can’t win the game');
  // What one source gives the same players for the same time is one row; all players read as "Players".
  const given = (players: number[]) => liveEffects([effect('player_restriction', { players, action: 'gain_life' }),
    effect('player_keywords', { players, keywords: ['hexproof'] }), effect('maximum_hand_size', { players, change: 'unlimited' }, { duration: 'indefinite' })], names)
    .map((row) => [row.text, row.affects, !!row.table]);
  assert.deepEqual(given([0, 1, 2]), [['Players can’t gain life and have hexproof', 'everyone', true], ['Players have no maximum hand size', 'everyone', true]]);
  assert.deepEqual(given([1]), [['Seat 2 can’t gain life and has hexproof', null, false], ['Seat 2 has no maximum hand size', null, false]]);
  assert.equal(say(effect('player_restriction', { players: [1], action: 'lose_life' })).text, 'Can’t lose life');
  assert.equal(say(effect('player_restriction', { players: [1, 2], action: { cast: { spells: [] } } })).text, 'Can’t cast spells');
  assert.equal(say(effect('player_restriction', { players: [1], action: { cast: { spells: [{ atom: 'type', kind: 'creature' }] } } })).text,
    'Can’t cast creature spells');
  const kinds = (...names: ('artifact' | 'creature' | 'enchantment')[]) => [{ atom: 'any_of' as const, alternatives: names.map((kind) => [{ atom: 'type' as const, kind }]) }];
  assert.equal(say(effect('player_restriction', { players: [1], action: { activate: { abilities: 'all', sources: kinds('artifact', 'creature', 'enchantment') } } })).text,
    'Can’t activate abilities of artifacts, creatures, or enchantments');
  assert.equal(say(effect('player_restriction', { players: [1], action: { activate: { abilities: 'non_mana', sources: null } } })).text,
    'Can’t activate abilities that aren’t mana abilities');

  const unpreventable = say(effect('damage_cant_be_prevented', { kind: 'all' }));
  assert.equal(unpreventable.text, 'Damage can’t be prevented');
  assert.equal(unpreventable.table, true);
  assert.equal(say(effect('damage_cant_be_prevented', { kind: 'combat' })).text, 'Combat damage can’t be prevented');

  const exile = say(effect('play_permission', { targets: [target('c')], action: 'play' }));
  assert.equal(exile.text, 'You may play an exiled card');
  assert.deepEqual(exile.cards, ['card-c']);
  assert.equal(say(effect('play_permission', { targets: [target('a'), target('b')], action: 'cast', zone: 'own_graveyard' }, thisTurn, 1)).text,
    'Seat 2 may cast Alpha and Bravo from their graveyard');
  assert.equal(say(effect('play_permission', { targets: [], action: 'cast', zone: 'own_graveyard', filter: [{ atom: 'any_type', kinds: ['instant', 'sorcery'] }] })).text,
    'You may cast instant or sorcery spells from your graveyard');
  assert.equal(say(effect('play_permission', { targets: [], action: 'play', filter: [{ atom: 'type', kind: 'land' }] })).text,
    'You may play land cards from exile');
  const gift = { gift: 'trigger', ability: {} } as unknown as Arm<'spell_rule'>['gives'];
  const cascade = say(effect('spell_rule', { caster: 0, from: 'own_hand', next: false, gives: gift }));
  assert.equal(cascade.text, `Spells you cast from your hand gain an ability from Source Card`);
  assert.deepEqual(cascade.seats, ['seat:0']);
  const theirs = say(effect('spell_rule', { caster: 1, next: false, gives: gift }, thisTurn, 1));
  assert.equal(theirs.text, `Spells Seat 2 casts gain an ability from Source Card`);
  const next = say(effect('spell_rule', { caster: 0, spells: [{ atom: 'not_type', kind: 'creature' }], next: true, gives: gift }));
  assert.equal(next.text, `The next noncreature spell you cast gains an ability from Source Card`);
  const kept = say(effect('spell_rule', { caster: 0, spells: [{ atom: 'type', kind: 'creature' }], next: true, gives: { gift: 'cant_be_countered' } }));
  assert.equal(kept.text, `The next creature spell you cast can't be countered`);
});

test('every duration is said, with the current turn as "this"', () => {
  const ends = (duration: Duration) => {
    const said = say(effect('regeneration_shield', { target: target('a') }, duration));
    return [said.ends, said.endsLabel, said.duration, said.pending ?? false];
  };
  assert.deepEqual(ends({ duration: 'end_of_turn', turn: 5 }), ['turn', 'This turn', 'this turn', false]);
  assert.deepEqual(ends({ duration: 'end_of_turn', turn: 6 }), ['turn', 'Until end of turn 6', 'until end of turn 6', false]);
  assert.deepEqual(ends({ duration: 'end_of_combat', turn: 5 }), ['combat', 'This combat', 'this combat', false]);
  assert.deepEqual(ends({ duration: 'end_of_combat', turn: 4 }), ['combat', 'Until end of combat, turn 4', 'until end of combat, turn 4', false]);
  assert.deepEqual(ends({ duration: 'until_turn_of', player: 0 }), ['until', 'Until your next turn', 'until your next turn', false]);
  assert.deepEqual(ends({ duration: 'until_turn_of', player: 2 }), ['until', 'Until Seat 3’s next turn', 'until Seat 3’s next turn', false]);
  assert.deepEqual(ends({ duration: 'through_turn_of', player: 1, turn: 4 }), ['until', 'Through Seat 2’s next turn', 'through Seat 2’s next turn', false]);
  assert.deepEqual(ends({ duration: 'until_step_of', player: 0, step: 'end' }), ['until', 'Until your next end step', 'until your next end step', false]);
  assert.deepEqual(ends({ duration: 'until_step_of', player: 3, step: 'upkeep' }), ['until', 'Until Seat 4’s next upkeep', 'until Seat 4’s next upkeep', false]);
  assert.deepEqual(ends({ duration: 'until_step_of', player: 1, step: 'beginning_of_combat' }),
    ['until', 'Until Seat 2’s next beginning of combat', 'until Seat 2’s next beginning of combat', false]);
  assert.deepEqual(ends({ duration: 'as_long_as', pending: false, cond: { cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'tapped' }] } }),
    ['while', 'While Source Card is tapped', 'while Source Card is tapped', false]);
  assert.deepEqual(ends({ duration: 'as_long_as', pending: true, cond: { cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'untapped' }] } }),
    ['while', 'While Source Card is untapped', 'while Source Card is untapped', true]);
  assert.deepEqual(ends({ duration: 'indefinite' }), ['ongoing', 'Ongoing', 'ongoing', false]);
});

test('conditions say only exact shapes and otherwise fall back', () => {
  const cx = { names, source: 'Source Card', controller: 0, recipient: target('a') };
  const said = (cond: Cond) => condition(cond, cx);
  assert.equal(said({ cond: 'exists', set: { set: 'matching', zone: { zone: 'battlefield' }, filter: [{ atom: 'is', object: { ref: 'source' } }] } }),
    'Source Card is on the battlefield');
  assert.equal(said({ cond: 'satisfies', object: { ref: 'target', slot: 0 }, filter: [{ atom: 'tapped' }, { atom: 'attacking' }] }), 'Alpha is tapped and attacking');
  const youControl: Cond = { cond: 'satisfies', object: { ref: 'target', slot: 0 },
    filter: [{ atom: 'controlled_by', player: { player: 'is', who: { ref: 'controller', role: 'ability_controller' } } }] };
  assert.equal(said(youControl), 'you control Alpha');
  assert.equal(condition(youControl, { ...cx, controller: 1 }), 'Seat 2 controls Alpha');
  assert.equal(said({ cond: 'all', conditions: [youControl, { cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'tapped' }] }] }),
    'you control Alpha and Source Card is tapped');
  // Unsupported shapes: a second target slot, a recipient that is gone, a
  // filter atom outside the exact set, and an `all` with one unsaid part.
  assert.equal(said({ cond: 'satisfies', object: { ref: 'target', slot: 1 }, filter: [{ atom: 'tapped' }] }), null);
  assert.equal(condition({ cond: 'satisfies', object: { ref: 'target', slot: 0 }, filter: [{ atom: 'tapped' }] }, { ...cx, recipient: target(null) }), null);
  assert.equal(said({ cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'token' }] }), null);
  assert.equal(said({ cond: 'all', conditions: [youControl, { cond: 'satisfies', object: { ref: 'source' }, filter: [] }] }), null);
  const unsaid = say(effect('regeneration_shield', { target: target('a') },
    { duration: 'as_long_as', pending: false, cond: { cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'token' }] } }));
  assert.equal(unsaid.endsLabel, 'While a condition holds');
});

test('changes say each layer, or null when one cannot be said exactly', () => {
  const c = (change: Change, all?: Change[]) => changeText(change, names, all);
  assert.equal(c({ change: 'power_toughness', deltas: [{ power: '0', toughness: '-3' }] }), '+0/−3');
  assert.equal(c({ change: 'set_power_toughness', power: '0', toughness: '1' }), 'base power and toughness 0/1');
  assert.equal(c({ change: 'set_power_toughness', power: '4' }), 'base power 4');
  assert.equal(c({ change: 'set_power_toughness', toughness: '4' }), 'base toughness 4');
  assert.equal(c({ change: 'set_power_toughness' }), null);
  assert.equal(c({ change: 'switch_power_toughness' }), 'power and toughness switched');
  assert.equal(c({ change: 'add_keywords', keywords: ['protection_from_everything'] }), 'gains protection from everything');
  assert.equal(c({ change: 'add_keywords', keywords: ['flying', 'first strike', 'protection_from_red'] }), 'gains flying, first strike and protection from red');
  assert.equal(c({ change: 'add_keywords', keywords: ['flying', 'protection_from_white', 'protection_from_blue'] }), 'gains flying and protection from white and from blue');
  assert.equal(c({ change: 'add_keywords', keywords: [] }), null);
  assert.equal(c({ change: 'remove_all_abilities', except_own_grants: false }), 'loses all abilities');
  const grant: Change = { change: 'add_keywords', keywords: ['flying'] }, strip: Change = { change: 'remove_all_abilities', except_own_grants: true };
  assert.equal(c(strip, [strip, grant]), 'loses all other abilities');
  assert.equal(c({ change: 'colors', op: 'set', colors: ['U'] }), 'becomes blue');
  assert.equal(c({ change: 'colors', op: 'set', colors: ['W', 'B'] }), 'becomes white and black');
  assert.equal(c({ change: 'colors', op: 'set', colors: [] }), 'becomes colorless');
  assert.equal(c({ change: 'colors', op: 'set', colors: ['C'] }), 'becomes colorless');
  assert.equal(c({ change: 'colors', op: 'set', colors: ['C', 'G'] }), null);
  assert.equal(c({ change: 'colors', op: 'add', colors: ['U'] }), 'is also blue');
  assert.equal(c({ change: 'add_types', kinds: ['artifact', 'creature'] }), 'is also an artifact and a creature');
  assert.equal(c({ change: 'add_types', kinds: [] }), null);
  assert.equal(c({ change: 'subtypes', op: 'add', family: 'creature', subtypes: ['Elf', 'Warrior'] }), 'is also an Elf Warrior');
  assert.equal(c({ change: 'subtypes', op: 'set', family: 'land', subtypes: ['Island'] }), 'land type is Island');
  assert.equal(c({ change: 'subtypes', op: 'set', family: 'creature', subtypes: ['Elf', 'Warrior'] }), 'creature types are Elf Warrior');
  assert.equal(c({ change: 'subtypes', op: 'add', family: 'creature', subtypes: [] }), null);
  assert.equal(c({ change: 'subtypes', op: 'set', family: 'creature', subtypes: [] }), 'loses all creature types');
  assert.equal(c({ change: 'all_creature_types' }), 'has all creature types');
  assert.equal(c({ change: 'controller', player: 2 }), 'controlled by Seat 3');
  assert.equal(c({ change: 'controller', player: 0 }), 'under your control');
  // Several objects: the verbs agree, and subtypes stay singular with "each".
  const many = (change: Change) => changeText(change, names, [change], true);
  assert.equal(many({ change: 'add_keywords', keywords: ['flying'] }), 'gain flying');
  assert.equal(many({ change: 'remove_all_abilities', except_own_grants: false }), 'lose all abilities');
  assert.equal(many({ change: 'colors', op: 'set', colors: ['U'] }), 'become blue');
  assert.equal(many({ change: 'colors', op: 'set', colors: [] }), 'become colorless');
  assert.equal(many({ change: 'colors', op: 'add', colors: ['U', 'R'] }), 'are also blue and red');
  assert.equal(many({ change: 'add_types', kinds: ['artifact', 'creature'] }), 'are also artifacts and creatures');
  assert.equal(many({ change: 'subtypes', op: 'add', family: 'creature', subtypes: ['Elf'] }), 'each is also an Elf');
  assert.equal(many({ change: 'all_creature_types' }), 'have all creature types');
  assert.equal(many({ change: 'power_toughness', deltas: [{ power: '1', toughness: '1' }] }), '+1/+1');
});

test('combat requirements read singular and plural', () => {
  assert.equal(requirement('cant_attack_or_block', false, names), 'can’t attack or block');
  assert.equal(requirement('cant_be_blocked', false, names), 'can’t be blocked');
  assert.equal(requirement('assign_combat_damage_with_toughness', false, names), 'assigns combat damage equal to its toughness rather than its power');
  assert.equal(requirement('assign_combat_damage_with_toughness', true, names), 'assign combat damage equal to their toughness rather than their power');
  assert.equal(requirement('unlimited_blocks', false, names), 'can block any number of creatures');
  assert.equal(requirement('attack_as_though_no_defender', true, names), 'can attack as though they didn’t have defender');
  assert.equal(requirement({ additional_blocks: 1 }, false, names), 'can block an additional creature each combat');
  assert.equal(requirement({ additional_blocks: 2 }, false, names), 'can block 2 additional creatures each combat');
  assert.equal(requirement({ attack_player: { player: 2 } }, false, names), 'attacks Seat 3 if able');
});

test('noun phrases cover simple predicates and reject the rest', () => {
  const noun = (pred: Parameters<typeof nounPhrase>[0], base: 'sources' | 'spells' | 'cards' = 'sources') => nounPhrase(pred, base, names, 0);
  assert.equal(noun([{ atom: 'type', kind: 'artifact' }, { atom: 'type', kind: 'creature' }]), 'artifact creatures');
  assert.equal(noun([{ atom: 'type', kind: 'creature' }], 'spells'), 'creature spells');
  assert.equal(noun([{ atom: 'not_type', kind: 'creature' }, { atom: 'not_color', color: 'B' }]), 'noncreature nonblack sources');
  assert.equal(noun([{ atom: 'token' }, { atom: 'subtype', subtype: 'Goblin' }]), 'Goblin tokens');
  assert.equal(noun([{ atom: 'type', kind: 'creature' }, { atom: 'keyword', keyword: 'flying' }]), 'creatures with flying');
  assert.equal(noun([{ atom: 'modified' }, { atom: 'type', kind: 'creature' }]), 'modified creatures');
  assert.equal(noun([{ atom: 'type', kind: 'creature' },
    { atom: 'controlled_by', player: { player: 'is', who: { ref: 'controller', role: 'static_controller' } } }]), 'creatures you control');
  assert.equal(noun([{ atom: 'any_type', kinds: ['instant', 'sorcery'] }, { atom: 'type', kind: 'creature' }]), null);
  assert.equal(noun([{ atom: 'not_color', color: 'C' }]), null);
  assert.equal(noun([{ atom: 'is', object: { ref: 'source' } }]), null);
  assert.equal(noun([{ atom: 'controlled_by', player: { player: 'is', who: { ref: 'active_player' } } }]), null);
});

test('unrenderable shapes read as a generic phrase naming the source', () => {
  assert.equal(fallback('Effect', 'X'), 'Effect from X');
  const gone = say(effect('move_replacement', { affects: { scope: 'target', target: target(null) }, from: { zone: 'battlefield' }, to: { zone: 'graveyards' }, instead: { to: 'battlefield', controller: { player: 'is', who: { ref: 'source' } } } }));
  assert.equal(gone.text, 'Replacement from Source Card');
  assert.equal(gone.affects, null);
  assert.deepEqual(gone.cards, []);
  assert.equal(say(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'graveyards' }, to: { zone: 'anywhere' }, instead: { to: 'exile' } })).text,
    'Replacement from Source Card');
  assert.equal(say(effect('continuous', { targets: [target('a')], changes: [] })).text, 'Effect from Source Card');
  assert.equal(say(effect('continuous', { targets: [target('a')], changes: [{ change: 'power_toughness', deltas: [{ power: '1', toughness: '1' }] }, { change: 'colors', op: 'set', colors: ['C', 'R'] }] })).text,
    'Effect from Source Card');
  assert.equal(say(effect('prevent_damage', { kind: 'all', by_filter: [{ atom: 'is', object: { ref: 'source' } }] })).text, 'Prevention from Source Card');
  assert.equal(say(effect('prevent_damage', { kind: 'all', by_object: target(null) })).text, 'Prevention from Source Card');
  assert.equal(say(effect('play_permission', { targets: [], action: 'cast' })).text, 'Permission from Source Card');
  assert.equal(say(effect('play_permission', { targets: [target('a')], action: 'cast', filter: [{ atom: 'type', kind: 'creature' }] })).text, 'Permission from Source Card');
  assert.equal(say(effect('play_permission', { targets: [], action: 'cast', filter: [{ atom: 'is', object: { ref: 'source' } }] })).text, 'Permission from Source Card');
});

test('review cases: next-turn durations, spent permissions and object-only prevention read generically', () => {
  // CR 611.2a, 514.2: during the named player's own turn 5, one made in an
  // earlier turn ends this turn and one made in turn 5 ends next turn.
  const through = (active: number, turn: number) =>
    liveEffect(effect('regeneration_shield', { target: target('a') }, { duration: 'through_turn_of', player: 1, turn }), { ...names, active });
  assert.deepEqual([through(0, 4).endsLabel, through(0, 4).ends], ['Through Seat 2’s next turn', 'until']);
  assert.deepEqual([through(1, 4).endsLabel, through(1, 4).duration, through(1, 4).ends], ['This turn', 'this turn', 'turn']);
  assert.deepEqual([through(1, 5).endsLabel, through(1, 5).duration, through(1, 5).ends],
    ['Through Seat 2’s next turn', 'through Seat 2’s next turn', 'until']);

  // Only cards still where the permission finds them count.
  assert.equal(say(effect('play_permission', { targets: [target('a'), target(null)], action: 'play' })).text, 'You may play Alpha from exile');
  assert.equal(say(effect('play_permission', { targets: [target('a'), target('b'), target(null)], action: 'cast', zone: 'own_graveyard' })).text,
    'You may cast Alpha and Bravo from your graveyard');
  const spent = say(effect('play_permission', { targets: [target(null), target(null)], action: 'play' }));
  assert.equal(spent.text, 'Permission from Source Card');
  assert.deepEqual(spent.cards, []);

  // An empty player list protects objects the view does not name: no
  // "everyone" and no table-wide pill.
  const objects = say(effect('prevent_damage', { kind: 'all', to_players: [] }));
  assert.equal(objects.text, 'Prevention from Source Card');
  assert.equal(objects.table, undefined);
  assert.equal(objects.affects, null);
  assert.equal(say(effect('prevent_damage', { kind: 'combat', to_players: null })).table, true);

  // One remaining object is named; several are counted, with plural verbs.
  const one = say(effect('continuous', { targets: [target('a'), target(null)], changes: [{ change: 'add_keywords', keywords: ['flying'] }] }));
  assert.deepEqual([one.text, one.affects], ['Gains flying', 'Alpha']);
  const two = say(effect('continuous', { targets: [target('a'), target('b')], changes: [{ change: 'add_keywords', keywords: ['flying'] }] }));
  assert.deepEqual([two.text, two.affects], ['Gain flying', '2 permanents']);
  assert.equal(say(effect('continuous', { targets: [target('a')], changes: [{ change: 'controller', player: 0 }] })).text, 'Under your control');

  // A granted keyword core does not list on a target now is said plainly; a
  // cause only when another effect there forbids that keyword.
  const grant = effect('continuous', { targets: [target('a'), target('b'), target('c')], changes: [{ change: 'add_keywords', keywords: ['hexproof', 'flying'] }] });
  const forbid = effect('continuous', { targets: [target('a')], changes: [{ change: 'forbid_keywords', keywords: ['hexproof'] }] });
  const keywords = (handle: string) => ({ a: ['flying'], b: ['hexproof', 'flying'] })[handle] ?? null;
  assert.deepEqual([[grant], [grant, forbid]].map((all) => liveEffects(all, { ...names, keywords })[0]!).map((e) => [e.unmet, e.unmetOn]),
    [['Alpha: no hexproof now', { 'card-a': 'No hexproof now' }], ['Alpha: no hexproof now (Source Card)', { 'card-a': 'No hexproof now (Source Card)' }]]);

  // A protection the drawn face's keyword line prints is not said again; one
  // only a sentence of it grants is gained.
  const qualities: Parameters<typeof gainedProtection>[0] = [[{ atom: 'subtype', subtype: 'Demon' }], [{ atom: 'type', kind: 'artifact' }]];
  assert.deepEqual(['Flying, protection from Demons and from artifacts (It can’t be blocked.)', 'Protection from Demons', 'This creature has protection from Demons.', null]
    .map((text) => gainedProtection(qualities, text)), [null, 'protection from artifacts', 'protection from Demons and from artifacts', 'protection from Demons and from artifacts']);

  // A continuous effect's object is not an announced target, so a
  // condition on target slot 0 is not named from it.
  const slot = { duration: 'as_long_as', pending: false, cond: { cond: 'satisfies', object: { ref: 'target', slot: 0 }, filter: [{ atom: 'tapped' }] } } as Duration;
  assert.equal(say(effect('continuous', { targets: [target('a')], changes: [{ change: 'add_keywords', keywords: ['flying'] }] }, slot)).endsLabel, 'While a condition holds');
  assert.equal(say(effect('regeneration_shield', { target: target('a') }, slot)).endsLabel, 'While Alpha is tapped');

  // Prevention with a remaining amount, and extra blocks as an effect.
  assert.equal(say(effect('prevent_damage', { kind: 'combat', to_player: 1, remaining: '2' })).text, 'Prevent the next 2 combat damage');
  assert.equal(say(effect('combat_prohibition', { affects: { scope: 'target', target: target('a') }, restriction: { additional_blocks: 1 } })).text,
    'Can block an additional creature each combat');
  assert.equal(say(effect('combat_prohibition', { affects: { scope: 'matching', filter: [{ atom: 'power', cmp: 'at_most', value: { amount: 'fixed', value: '1' } }] }, restriction: 'cant_block' })).text,
    'Combat restriction from Source Card');
});

test('every replacement destination is said exactly or falls back', () => {
  const dies = (instead: Arm<'move_replacement'>['instead']) =>
    say(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'battlefield' }, to: { zone: 'graveyards' }, instead })).text;
  assert.deepEqual([
    dies({ to: 'exile' }), dies({ to: 'exile_linked_to_source' }), dies({ to: 'exile_until_source_leaves' }), dies({ to: 'owner_hand' }),
    dies({ to: 'owner_library_top' }), dies({ to: 'owner_library_bottom' }), dies({ to: 'owner_library_bottom_random' }),
    dies({ to: 'owner_library_shuffled' }), dies({ to: 'owner_graveyard' }),
  ], [
    'If it would die, exile it instead', 'If it would die, exile it instead',
    'If it would die, exile it until Source Card leaves the battlefield instead', 'If it would die, return it to its owner’s hand instead',
    'If it would die, put it on top of its owner’s library instead', 'If it would die, put it on the bottom of its owner’s library instead',
    'If it would die, put it on the bottom of its owner’s library instead', 'If it would die, shuffle it into its owner’s library instead',
    'If it would die, put it into its owner’s graveyard instead',
  ]);
  // Destinations whose wording depends on more than the view states.
  for (const instead of [{ to: 'one_tapped_rest_owner_hand' }, { to: 'battlefield', controller: { player: 'is', who: { ref: 'source' } } },
    { to: 'battlefield_with_effects', exile_on_leave: true, haste: true }] as Arm<'move_replacement'>['instead'][])
    assert.equal(dies(instead), 'Replacement from Source Card');
});

test('boolean display preferences persist per account and use defaults without storage', () => {
  const store = new Map<string, string>();
  const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, v); } };
  const broken = { getItem: () => { throw Error('blocked'); }, setItem: () => { throw Error('blocked'); } };
  const preferences = [
    ['Effects panel', loadEffectsPanel, saveEffectsPanel, true],
    ['effect marks', loadEffectMarks, saveEffectMarks, false],
    ['card marks', loadCardMarks, saveCardMarks, true],
  ] as const;
  for (const [name, load, save, initial] of preferences) {
    assert.equal(load('1', storage), initial, name);
    save('1', !initial, storage);
    save(undefined, !initial, storage);
  }
  assert.equal(store.size, preferences.length);
  for (const [name, load, save, initial] of preferences) {
    assert.equal(load('1', storage), !initial, name);
    assert.equal(load('2', storage), initial, name);
    assert.equal(load(undefined, storage), initial, name);
    save('1', initial, storage);
    assert.equal(load('1', storage), initial, name);
    assert.equal(load('1', broken), initial, name);
    assert.doesNotThrow(() => save('1', !initial, broken), name);
  }
});

test('the Effects panel is open only while there are effects, unless closed', () => {
  // Wanted (never closed): open with effects, shut with none.
  assert.deepEqual(effectsPanel(true, true), { open: true, any: true });
  assert.deepEqual(effectsPanel(true, false), { open: false, any: false });
  assert.deepEqual(effectsPanel(false, true), { open: false, any: true });
  // The last effect ending closes it; effects returning reopen it unless closed.
  const open = effectsPanel(true, true);
  const ended = effectsPanelAfter(open, true, false);
  assert.equal(ended.open, false);
  assert.equal(effectsPanelAfter(ended, true, true).open, true);
  assert.equal(effectsPanelAfter(ended, false, true).open, false);
  // No change between none and some leaves it as the player set it: opened with none, it stays open.
  const opened = { open: true, any: false };
  assert.equal(effectsPanelAfter(opened, true, false), opened);
  const closed = { open: false, any: true };
  assert.equal(effectsPanelAfter(closed, false, true), closed);
});

test('each arm takes a mark from its shape: raises, lowers, locks, bans, shields, moves or permits', () => {
  const mark = (e: VisibleEffect) => { const m = effectMark(e); return `${m.icon}/${m.tone}`; };
  const changes = (...list: Change[]) => mark(effect('continuous', { targets: [target('a')], changes: list }));
  assert.equal(changes({ change: 'power_toughness', deltas: [{ power: '2', toughness: '2' }] }, { change: 'add_keywords', keywords: ['flying'] }), 'up/good');
  assert.equal(changes({ change: 'power_toughness', deltas: [{ power: '-1', toughness: '0' }] }), 'down/bad');
  assert.equal(changes({ change: 'remove_all_abilities', except_own_grants: false }), 'down/bad');
  assert.equal(changes({ change: 'controller', player: 1 }), 'link/accent');
  // Mixed or directionless changes are a neutral change mark.
  assert.equal(changes({ change: 'power_toughness', deltas: [{ power: '2', toughness: '-1' }] }), 'shift/neutral');
  assert.equal(changes({ change: 'power_toughness', deltas: [{ power: 'X', toughness: '1' }] }), 'shift/neutral');
  assert.equal(changes({ change: 'power_toughness', deltas: [{ power: '1', toughness: '1' }] }, { change: 'remove_all_abilities', except_own_grants: false }), 'shift/neutral');
  assert.equal(changes({ change: 'colors', op: 'set', colors: ['C'] }), 'shift/neutral');
  assert.equal(changes(), 'shift/neutral');

  assert.equal(mark(effect('regeneration_shield', { target: target('a') })), 'shield/accent');
  assert.equal(mark(effect('prevent_damage', { kind: 'combat' })), 'shield/good');
  assert.equal(mark(effect('activation_prohibition', { target: target('a'), abilities: 'all' })), 'lock/bad');
  assert.equal(mark(effect('move_replacement', { affects: { scope: 'target', target: target('a') }, from: { zone: 'battlefield' }, to: { zone: 'graveyards' }, instead: { to: 'exile' } })), 'shift/accent');
  assert.equal(mark(effect('additional_land_plays', { count: '1' })), 'plus/good');
  assert.equal(mark(effect('damage_cant_be_prevented', { kind: 'all' })), 'bolt/bad');
  assert.equal(mark(effect('play_permission', { targets: [target('c')], action: 'play' })), 'play/accent');
  assert.equal(mark(effect('spell_rule', { caster: 0, next: true, gives: { gift: 'trigger', ability: {} } as unknown as Arm<'spell_rule'>['gives'] })), 'plus/good');
  const restricted = (action: Arm<'player_restriction'>['action']) => mark(effect('player_restriction', { players: [1], action }));
  assert.deepEqual(['gain_life', 'win_game', 'lose_life', 'lose_game'].map((a) => restricted(a as Arm<'player_restriction'>['action'])),
    ['nolife/bad', 'close/bad', 'shield/good', 'shield/good']);
  assert.equal(restricted({ cast: { spells: [] } }), 'ban/bad');
  assert.equal(restricted({ activate: { abilities: 'non_mana', sources: null } }), 'ban/bad');
  const combat = (restriction: Arm<'combat_prohibition'>['restriction']) => mark(effect('combat_prohibition', { affects: { scope: 'target', target: target('a') }, restriction }));
  assert.deepEqual((['cant_attack', 'cant_block', 'cant_attack_or_block'] as const).map(combat), ['ban/bad', 'ban/bad', 'ban/bad']);
  assert.deepEqual((['cant_be_blocked', 'unlimited_blocks', 'attack_as_though_no_defender'] as const).map(combat), ['attack/good', 'attack/good', 'attack/good']);
  assert.equal(combat({ additional_blocks: 1 }), 'attack/good');
  assert.equal(combat('attack_each_combat'), 'attack/bad');
  assert.equal(combat('assign_combat_damage_with_toughness'), 'shift/neutral');
  // The table model carries the mark.
  assert.deepEqual(say(effect('regeneration_shield', { target: target('a') })).mark, { icon: 'shield', tone: 'accent' });
});

test('battlefield rows are auto by default and kept per account', () => {
  const store = new Map<string, string>();
  const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, v); } };
  assert.equal(loadRows('1', storage), 'auto');
  saveRows('1', 2, storage);
  assert.equal(loadRows('1', storage), 2);
  assert.equal(loadRows('2', storage), 'auto');
  saveRows('1', 3, storage);
  assert.equal(loadRows('1', storage), 3);
  saveRows('1', 'auto', storage);
  assert.equal(loadRows('1', storage), 'auto');
});
