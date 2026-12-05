import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision } from '@multiverse/game-server-sdk';
import { admitsTablePick, chooseTablePick, draftedTablePicks, emptyTableDraft, offeredPass, onTableHandles, promptTableOptions, removeTablePick, seatHandle, tableAnswer, tableDraftError, tablePick, targetPrompt, type TableDraft } from '../web/src/decisions/table-choice.ts';
import { draftedPairs, pairTablePick, subjectSlots, tablePairing } from '../web/src/decisions/table-pairing.ts';
import { seatHandle as tableSeat } from '../web/src/presentation/live-play.ts';

// Hand-built requests with opaque handles: shape tests, not card facts.
const labels = [{ handle: 'h-a', name: 'Card A' }, { handle: 'h-b', name: 'Card B' }, { handle: 'b-c', name: 'Card C' }];

test('priority lights castable cards and playable lands, keeps pass in the bar and makes it the Space action', () => {
  const request: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't1',
    candidates: [
      { candidate: 'action', action: { action: 'pass' } },
      { candidate: 'action', action: { action: 'cast', card: 'h-a' } },
      { candidate: 'action', action: { action: 'play_land', object: 'h-b' } },
      { candidate: 'action', action: { action: 'activate_mana', object: 'b-c' } },
      { candidate: 'action', action: { action: 'activate_ability', object: 'b-c', ability: { ability: 'printed', index: 0 } } },
    ],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2, 3, 4], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const pick = tablePick(request, labels, null)!;
  assert.equal(pick.single, true);
  assert.equal(pick.pass, 0);
  assert.deepEqual(pick.options.map(o => [o.index, o.handle, o.verb]), [
    [0, null, 'Pass'], [1, 'h-a', 'Cast'], [2, 'h-b', 'Play'], [3, 'b-c', 'Activate mana ability'], [4, 'b-c', 'Activate'],
  ]);
  // Names come from the observation, never a handle.
  assert.ok(pick.options.every(o => !o.label.includes('h-a') && !o.label.includes('b-c')));
});

const click = (request: Decision, pick: NonNullable<ReturnType<typeof tablePick>>, draft: TableDraft, handle: string) =>
  chooseTablePick(request, draft, pick.options.filter(o => o.handle === handle));

test('targets draft into the first slot with room, give back a held pick and confirm only within slot counts and joint rules', () => {
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't2',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 2 }],
    shape: { shape: 'pick', slots: [
      { role: { role: 'target', spec: 0 }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false },
      { role: { role: 'target', spec: 1 }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false },
    ], rules: [{ rule: 'distinct', slots: [0, 1] }] },
  };
  const pick = tablePick(request, labels, null)!;
  assert.equal(pick.single, false);
  assert.equal(pick.pass, null);
  assert.deepEqual([...new Set(pick.options.map(o => o.handle))], ['h-a', 'h-b', 'seat:2']);
  assert.deepEqual([...new Set(pick.options.map(o => o.verb))], ['Target 1', 'Target 2']);
  let draft = emptyTableDraft(request);
  assert.ok(tableDraftError(request, draft));
  draft = click(request, pick, draft, 'h-a')!;
  // Distinct: the same card cannot take the second slot.
  assert.equal(pick.options.filter(o => o.handle === 'h-a').some(o => admitsTablePick(request, draft, o)), false);
  draft = click(request, pick, draft, 'seat:2')!;
  assert.deepEqual(draft, [[0], [2]]);
  assert.equal(tableDraftError(request, draft), null);
  // Every slot is full: a third object has nowhere to go.
  assert.equal(click(request, pick, draft, 'h-b'), null);
  // Clicking a held candidate core will not take again gives it back.
  draft = click(request, pick, draft, 'h-a')!;
  assert.deepEqual(draft, [[], [2]]);
  // A draft missing its slot lists still lands in the right slot.
  assert.deepEqual(chooseTablePick(request, [], [pick.options.find(o => o.slot === 1 && o.index === 2)!]), [[], [2]]);
  // The same candidate in both slots breaks the distinct rule.
  assert.ok(tableDraftError(request, [[2], [2]]));
});

test('without a distinct rule the same card fills the next slot; repeats follow the slot and rules; chips remove one pick', () => {
  type Slot = Extract<Decision['shape'], { shape: 'pick' }>['slots'][number];
  const slot = (spec: number): Slot => ({ role: { role: 'target', spec }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false });
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't4',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }],
    shape: { shape: 'pick', slots: [slot(0), slot(1)], rules: [] },
  };
  const pick = tablePick(request, labels, null)!;
  let draft = click(request, pick, emptyTableDraft(request), 'h-a')!;
  draft = click(request, pick, draft, 'h-a')!;
  assert.deepEqual(draft, [[0], [0]], 'a chosen card fills the next open slot');
  assert.equal(tableDraftError(request, draft), null);
  assert.deepEqual(draftedTablePicks(pick, draft).map(d => [d.slot, d.position, d.option.label]), [[0, 0, 'Card A'], [1, 0, 'Card A']]);
  assert.deepEqual(removeTablePick(draft, 1, 0), [[0], []]);

  // One slot that repeats, capped by core's picked_at_most rule.
  const repeat: Decision = { ...request, token: 't5', shape: { shape: 'pick',
    slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 3, repeat: true }],
    rules: [{ rule: 'picked_at_most', candidates: [0], count: 2 }] } };
  const many = tablePick(repeat, labels, null)!;
  let picks = click(repeat, many, emptyTableDraft(repeat), 'h-a')!;
  picks = click(repeat, many, picks, 'h-a')!;
  assert.deepEqual(picks, [[0, 0]]);
  // A third would break picked_at_most: the click gives the latest back instead.
  assert.deepEqual(click(repeat, many, picks, 'h-a'), [[0]]);
  // Without repeat the same candidate never doubles in one slot.
  const once: Decision = { ...repeat, token: 't6', shape: { shape: 'pick', rules: [],
    slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 3, repeat: false }] } };
  assert.deepEqual(click(once, tablePick(once, labels, null)!, [[0]], 'h-a'), [[]]);
});

test('candidates nothing on the visible table reaches, such as a graveyard card, are prompt buttons', () => {
  const request: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't7',
    candidates: [
      { candidate: 'action', action: { action: 'pass' } },
      { candidate: 'action', action: { action: 'cast', card: 'h-a' } },
      { candidate: 'action', action: { action: 'cast', card: 'h-b' } },
    ],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const pick = tablePick(request, labels, null)!;
  // h-b sits in a graveyard pile, which shows at most its top card.
  assert.deepEqual(promptTableOptions(pick, handle => handle === 'h-a').map(o => o.index), [0, 2]);
});

test('two abilities on one card read apart by core source text, or use the compact form', () => {
  const ability = (index: number) => ({ candidate: 'action', action: { action: 'activate_ability', object: 'b-c', ability: { ability: 'printed', index } } }) as const;
  const request: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't8',
    candidates: [ability(0), ability(1)],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const same = { text: 'Activate ability' };
  // Source texts here are opaque fixtures, not card text.
  const context = { candidates: [{ ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source one' } }, { ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source two' } }] } as never;
  const labelled = tablePick(request, labels, context)!;
  const texts = labelled.options.map(o => o.label);
  assert.equal(new Set(texts).size, 2);
  assert.ok(texts[0]!.endsWith('source one') && texts[1]!.endsWith('source two'));
  // Without source text the two would read the same: no one-click submit.
  assert.equal(tablePick(request, labels, { candidates: [same, same] }), null);
});

test('subject pairings use the compact form', () => {
  const base = { reason: { reason: 'priority' }, player: 0, token: 't3', candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'player', player: 1 }] } as const;
  const attack: Decision = { ...base, candidates: [...base.candidates], shape: { shape: 'pick', rules: [],
    slots: [{ role: { role: 'attack_with' }, subject: 0, allowed: [1], min: 0, max: 1, repeat: false }] } };
  assert.equal(tablePick(attack, labels, null), null);
});

test('decisions light the same seat handles the table renders', () => {
  for (const player of [0, 1, 3]) assert.equal(seatHandle(player), tableSeat(player));
});

test('target slots name each slot, and the prompt says which comes next', () => {
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't-tp',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }],
    shape: { shape: 'pick', slots: [
      { role: { role: 'target', spec: 0 }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false },
      { role: { role: 'target', spec: 1 }, subject: null, allowed: [0, 1], min: 0, max: 1, repeat: false },
    ], rules: [] },
  };
  const pick = tablePick(request, labels, null)!;
  assert.deepEqual([...new Set(pick.options.map(o => o.verb))], ['Target 1', 'Target 2']);
  let prompt = targetPrompt(request, pick, emptyTableDraft(request))!;
  assert.equal(prompt.next, 'Choose target 1 of 2: 1.');
  assert.deepEqual(prompt.slots, ['Target 1: none yet', 'Target 2: none yet']);
  prompt = targetPrompt(request, pick, [[0], []])!;
  assert.equal(prompt.next, 'Choose target 2 of 2: up to 1.');
  assert.deepEqual(prompt.slots, ['Target 1: Card A', 'Target 2: none yet']);
  assert.equal(targetPrompt(request, pick, [[0], [1]])!.next, null);
});

test('review #615 item 5: the prompt names the slot a click fills', () => {
  // Target 1 optional, target 2 required: the required slot fills first.
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't-order',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }],
    shape: { shape: 'pick', slots: [
      { role: { role: 'target', spec: 0 }, subject: null, allowed: [0, 1], min: 0, max: 1, repeat: false },
      { role: { role: 'target', spec: 1 }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false },
    ], rules: [] },
  };
  const pick = tablePick(request, labels, null)!;
  const empty = emptyTableDraft(request);
  assert.equal(targetPrompt(request, pick, empty)!.next, 'Choose target 2 of 2: 1.');
  const after = click(request, pick, empty, 'h-a')!;
  assert.deepEqual(after, [[], [0]]);
  assert.equal(targetPrompt(request, pick, after)!.next, 'Choose target 1 of 2: up to 1.');
  assert.deepEqual(click(request, pick, after, 'h-b'), [[1], [0]]);
});

test('review #615 item 7: the offered pass is read from the decision even when the table cannot show it', () => {
  // Two different abilities that read the same, with no source text: the table falls back to the form.
  const request: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't-amb',
    candidates: [
      { candidate: 'action', action: { action: 'activate_ability', object: 'h-a', ability: { ability: 'printed', index: 0 } } },
      { candidate: 'action', action: { action: 'activate_ability', object: 'h-a', ability: { ability: 'printed', index: 1 } } },
      { candidate: 'action', action: { action: 'pass' } },
    ],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] },
  };
  assert.equal(tablePick(request, labels, null), null);
  assert.equal(offeredPass(request), 2);
  assert.equal(offeredPass({ ...request, reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'] }), null);
  const pick = request.shape as Extract<Decision['shape'], { shape: 'pick' }>;
  assert.equal(offeredPass({ ...request, shape: { ...pick, slots: [{ ...pick.slots[0]!, max: 2 }] } }), null);
});

test('trigger order: identical texts light their own source objects, clicks append in order, and confirm submits the order', () => {
  const source = (object: string) => ({ kind: 'triggered' as const, oracle_id: 'synthetic', object, text: 'Synthetic trigger text' });
  // Core's trigger placement: an `order` over every trigger (engine/triggers/placement.rs).
  const request: Decision = {
    reason: { reason: 'order_triggers' }, player: 0, token: 't-order',
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }],
    shape: { shape: 'order', items: [0, 1], min: 2, max: 2 },
  };
  const ctx = { candidates: [{ text: 'Synthetic trigger text', source: source('h-a') }, { text: 'Synthetic trigger text', source: source('h-b') }] };
  const pick = tablePick(request, labels, ctx)!;
  assert.equal(pick.ordered, true);
  assert.equal(pick.single, false, 'an order keeps its confirm step');
  assert.deepEqual(pick.options.map(o => [o.index, o.handle, o.verb, o.label, o.sourceName]), [
    [0, 'h-a', 'Order', 'Synthetic trigger text', 'Card A'], [1, 'h-b', 'Order', 'Synthetic trigger text', 'Card B'],
  ]);
  // The second copy first.
  let draft = click(request, pick, emptyTableDraft(request), 'h-b')!;
  assert.deepEqual(draft, [[1]]);
  assert.equal(tableDraftError(request, draft), 'Selection is outside the supplied slot.', 'every trigger must be placed');
  draft = click(request, pick, draft, 'h-a')!;
  assert.deepEqual(draft, [[1, 0]]);
  assert.equal(tableDraftError(request, draft), null);
  assert.deepEqual(tableAnswer(request, draft), { answer: 'order', order: [1, 0] });
  // Clicking a placed card again gives it back.
  assert.deepEqual(click(request, pick, draft, 'h-a'), [[1]]);
  // Identical texts and no source: the compact form.
  assert.equal(tablePick(request, labels, { candidates: ctx.candidates.map(({ text }) => ({ text })) }), null);
});

test('additional costs on a spell light its stack card, carry its name, and stay selectable by index', () => {
  const source = { kind: 'spell' as const, oracle_id: 'synthetic', object: 'spell-1', text: 'Synthetic spell text' };
  const request: Decision = {
    reason: { reason: 'additional_costs' }, player: 0, token: 't-costs',
    candidates: [
      { candidate: 'additional_cost', id: 'cost-1', mana: { generic: '1', colored: [] } },
      { candidate: 'additional_cost', id: 'cost-2', mana: { generic: '2', colored: [] } },
    ] as unknown as Decision['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 0, max: 2, repeat: false }], rules: [] },
  };
  const ctx = { candidates: [{ text: 'Synthetic cost one', source }, { text: 'Synthetic cost two', source }] };
  // The table labels the spell's object through its stack entry's card.
  const named = [...labels, { handle: 'spell-1', name: 'Card A' }];
  const pick = onTableHandles(tablePick(request, named, ctx)!, new Map([['spell-1', 'entry-1']]));
  assert.deepEqual(pick.options.map(o => [o.index, o.handle, o.sourceName, o.object]), [[0, 'entry-1', 'Card A', 'spell-1'], [1, 'entry-1', 'Card A', 'spell-1']]);
  // Each cost by its own index, the second alone first.
  let draft = chooseTablePick(request, emptyTableDraft(request), [pick.options[1]!])!;
  assert.deepEqual(draft, [[1]]);
  draft = chooseTablePick(request, draft, [pick.options[0]!])!;
  assert.deepEqual(tableAnswer(request, draft), { answer: 'pick', picks: [[1, 0]] });
});

// A combat-shaped pick: one slot per creature, subject the creature, allowed what it may pair with.
const combat = (role: 'attack_with' | 'block_with', slots: { subject: number; allowed: number[]; max: number }[], rules: Extract<Decision['shape'], { shape: 'pick' }>['rules'] = []): Decision => ({
  reason: { reason: role === 'attack_with' ? 'attackers' : 'blockers' } as Decision['reason'], player: 0, token: `t-${role}`,
  candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 1 }, { candidate: 'object', object: 'b-c' }],
  shape: { shape: 'pick', slots: slots.map((s) => ({ role: { role }, subject: s.subject, allowed: s.allowed, min: 0, max: s.max, repeat: false })), rules },
});

test('attack pairing: a creature pairs with what it attacks, a second click undoes it, and slot counts bound it', () => {
  const request = combat('attack_with', [{ subject: 0, allowed: [2, 3], max: 1 }, { subject: 1, allowed: [2], max: 1 }]);
  assert.equal(tablePick(request, labels, null), null, 'subject slots never take the single-pick path');
  const pairing = tablePairing(request, labels, null)!;
  assert.equal(pairing.role, 'attack');
  assert.deepEqual(pairing.slots.map(s => [s.subject.handle, s.allowed.map(e => e.handle)]), [['h-a', ['seat:1', 'b-c']], ['h-b', ['seat:1']]]);
  assert.deepEqual(subjectSlots(pairing, 'h-b').map(s => s.slot), [1]);
  let draft = emptyTableDraft(request);
  assert.equal(tableDraftError(request, draft), null, 'no attacks is an answer');
  draft = pairTablePick(request, draft, 0, 2)!;
  assert.deepEqual(draft, [[2], []]);
  assert.equal(pairTablePick(request, draft, 0, 3), null, 'one attack per creature');
  draft = pairTablePick(request, draft, 1, 2)!;
  assert.deepEqual(draftedPairs(pairing, draft).map(p => [p.slot.subject.label, p.partner.label]), [['Card A', 'Seat 2'], ['Card B', 'Seat 2']]);
  assert.deepEqual(pairTablePick(request, draft, 0, 2), [[], [2]]);
});

test('block pairing: a blocker with max above one takes several attackers, and joint rules bound the draft', () => {
  const request = combat('block_with', [{ subject: 3, allowed: [0, 1], max: 2 }], [{ rule: 'total', min: 0, max: 1 }]);
  const pairing = tablePairing(request, labels, null)!;
  assert.equal(pairing.role, 'block');
  let draft = pairTablePick(request, emptyTableDraft(request), 0, 0)!;
  assert.deepEqual(draft, [[0]]);
  assert.equal(pairTablePick(request, draft, 0, 1), null, 'the total rule caps the draft');
  const free = combat('block_with', [{ subject: 3, allowed: [0, 1], max: 2 }]);
  draft = pairTablePick(free, pairTablePick(free, emptyTableDraft(free), 0, 0)!, 0, 1)!;
  assert.deepEqual(draft, [[0, 1]]);
  assert.deepEqual(draftedPairs(tablePairing(free, labels, null)!, draft).map(p => p.partner.label), ['Card A', 'Card B']);
});
