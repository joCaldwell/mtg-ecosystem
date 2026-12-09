import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision, Observation } from '@multiverse/game-server-sdk';
import { adviceAt, autoPayMove, costText, loadAdvice, paymentSources, paymentStack, poolText, samePool, startAutoPay, type AdviceRead, type AutoPayMove, type AutoPayNow, type AutoPayRun, type PaymentAdviceResponse } from '../web/src/decisions/payment.ts';
import { DEFAULT_STOPS, STOP_PRESETS, addYield, autoPass, autoPassStep, declareNothing, dropRule, expireYields, migrateStops, parseRules, parseStops, presetName, priorityMoment, putRule, stopPreset, toggleStop, yieldHolds, type PassRule, type PriorityMoment, type PriorityYield, type StackItem, type StackTop } from '../web/src/decisions/priority-stops.ts';
import { markTitle, moveTitle, passLabel, unmarkTitle } from '../web/src/presentation/your-move.ts';
import { admitsTablePick, cardOffers, chooseTablePick, draftedTablePicks, emptyTableDraft, offeredPass, onTableHandles, optionText, playOffers, promptTableOptions, removeTablePick, seatHandle, tableAnswer, tableDraftError, tablePick, targetPrompt, type TableDraft } from '../web/src/decisions/table-choice.ts';
import { draftedPairs, dropTablePairs, pairTablePick, subjectSlots, tablePairing } from '../web/src/decisions/table-pairing.ts';
import { seatHandle as tableSeat } from '../web/src/presentation/live-play.ts';
import { loadRules, loadStops, rulesKey, saveRules, saveStops, stopsKey } from '../web/src/session/effects/priority-stops.ts';

const labels = [{ handle: 'h-a', name: 'Card A' }, { handle: 'h-b', name: 'Card B' }, { handle: 'b-c', name: 'Card C' }];
const click = (request: Decision, pick: NonNullable<ReturnType<typeof tablePick>>, draft: TableDraft, handle: string) =>
  chooseTablePick(request, draft, pick.options.filter(o => o.handle === handle));

// ---- Table picks, targeting, ordering, pairing ----

test('priority lights castable cards, keeps pass in bar, routes unreachable/ambiguous options to prompt', () => {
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
  assert.ok(pick.options.every(o => !o.label.includes('h-a') && !o.label.includes('b-c')));
  assert.deepEqual(promptTableOptions(pick, handle => handle === 'h-a').map(o => o.index), [0, 2, 3, 4]);
  for (const player of [0, 1, 3]) assert.equal(seatHandle(player), tableSeat(player));

  // Two abilities on one card: distinguished by source text, otherwise compact form (pass still read)
  const ability = (index: number) => ({ candidate: 'action', action: { action: 'activate_ability', object: 'b-c', ability: { ability: 'printed', index } } }) as const;
  const twoAb: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't8',
    candidates: [ability(0), ability(1), { candidate: 'action', action: { action: 'pass' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const same = { text: 'Activate ability' };
  const ctx = { candidates: [{ ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source one' } }, { ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source two' } }, { text: 'Pass' }] } as never;
  const labelled = tablePick(twoAb, labels, ctx)!;
  assert.ok(labelled.options[0]!.label.endsWith('source one') && labelled.options[1]!.label.endsWith('source two'));
  assert.equal(tablePick(twoAb, labels, { candidates: [same, same, { text: 'Pass' }] }), null);
  assert.equal(offeredPass(twoAb), 2);
  assert.equal(offeredPass({ ...twoAb, reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'] }), null);
});

test('a card glows unless every action it offers activates a mana ability; its hover lists each action, mana last', () => {
  const mana = (object: string) => ({ candidate: 'action', action: { action: 'activate_mana', object } }) as const;
  const ability = (object: string, index: number) => ({ candidate: 'action', action: { action: 'activate_ability', object, ability: { ability: 'printed', index } } }) as const;
  const request: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 'glow',
    candidates: [
      { candidate: 'action', action: { action: 'pass' } },
      mana('h-a'),
      mana('b-c'), ability('b-c', 0),
      ability('h-b', 0),
      { candidate: 'action', action: { action: 'cast', card: 'h-b' } },
    ],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2, 3, 4, 5], min: 1, max: 1, repeat: false }], rules: [] },
  };
  // h-a is painland-like: core's one candidate per mana source describes only
  // its first ability, so that line would hide "{T}: Add {W} or {U}. …".
  const painland = { text: 'Activate mana ability', source: { kind: 'mana_ability', oracle_id: 'p', text: '{T}: Add {C}.' } };
  const ctx = { candidates: [{ text: 'Pass' }, painland, { text: 'Activate mana ability', source: { kind: 'mana_ability', oracle_id: 'o', text: '{T}: Add {C}.' } },
    { text: 'Activate ability', source: { kind: 'activated', oracle_id: 'o', text: '{T}, Sacrifice a creature: Scry 1.' } },
    { text: 'Activate ability' }, { text: 'Cast' }] } as never;
  const pick = tablePick(request, labels, ctx)!;
  const on = (handle: string) => cardOffers(request, pick.options.filter(o => o.handle === handle));
  // Mana only: offered, unlit, listed quietly.
  assert.deepEqual(on('h-a'), { quiet: true, offers: [{ label: 'Activate mana ability · Card A', mana: true }] });
  // An ability says what it does, in the row and the hover alike.
  assert.equal(optionText(pick.options.find(o => o.index === 3)!), 'Activate ability · Card C: {T}, Sacrifice a creature: Scry 1.');
  // A mana source names no single ability unless two choices would read the same.
  assert.equal(optionText(pick.options.find(o => o.index === 1)!), 'Activate mana ability · Card A');
  assert.equal(optionText(pick.options.find(o => o.index === 2)!), 'Activate mana ability · Card C');
  // A mana ability beside another ability: lit, the other listed first, each with the row's text.
  const mixed = on('b-c');
  assert.equal(mixed.quiet, false);
  assert.deepEqual(mixed.offers.map(o => o.mana), [false, true]);
  const row = (index: number) => optionText(pick.options.find(o => o.index === index)!);
  assert.deepEqual(mixed.offers.map(o => o.label), [row(3), row(2)]);
  // No mana ability: lit, every action listed in offered order.
  assert.deepEqual(on('h-b'), { quiet: false, offers: [{ label: row(4), mana: false }, { label: row(5), mana: false }] });
  assert.deepEqual(on('nothing'), { quiet: false, offers: [] });
  // A hand card dropped on the board takes its one play or cast; an ability is not one.
  assert.deepEqual(playOffers(request, pick.options.filter(o => o.handle === 'h-b')).map(o => o.index), [5]);
  // Outside priority a mana ability is the choice itself and stays lit.
  assert.equal(cardOffers({ ...request, reason: { reason: 'mana', source: null } as unknown as Decision['reason'] }, pick.options.filter(o => o.handle === 'h-a')).quiet, false);
  // A target or other choice lists no actions.
  const target: Decision = { reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't',
    candidates: [{ candidate: 'object', object: 'h-a' }], shape: { shape: 'pick', slots: [{ role: { role: 'target', spec: 0 }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } };
  assert.deepEqual(cardOffers(target, tablePick(target, labels, null)!.options), { quiet: false, offers: [] });
});

test('targets draft into slots, honor distinct/repeat/picked_at_most, and prompt names the next filled slot', () => {
  type Slot = Extract<Decision['shape'], { shape: 'pick' }>['slots'][number];
  const slot = (spec: number, min = 1): Slot => ({ role: { role: 'target', spec }, subject: null, allowed: [0, 1, 2], min, max: 1, repeat: false });
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't2',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 2 }],
    shape: { shape: 'pick', slots: [slot(0), slot(1)], rules: [{ rule: 'distinct', slots: [0, 1] }] },
  };
  const pick = tablePick(request, labels, null)!;
  let draft = emptyTableDraft(request);
  assert.ok(tableDraftError(request, draft));
  draft = click(request, pick, draft, 'h-a')!;
  assert.equal(pick.options.filter(o => o.handle === 'h-a').some(o => admitsTablePick(request, draft, o)), false);
  draft = click(request, pick, draft, 'seat:2')!;
  assert.deepEqual(draft, [[0], [2]]);
  assert.equal(tableDraftError(request, draft), null);
  assert.equal(click(request, pick, draft, 'h-b'), null);
  assert.deepEqual(click(request, pick, draft, 'h-a'), [[], [2]]);
  assert.ok(tableDraftError(request, [[2], [2]]));

  // Required second slot fills before optional first slot
  const optFirst: Decision = { ...request, token: 't-order', shape: { shape: 'pick', slots: [slot(0, 0), slot(1, 1)], rules: [] } };
  const optPick = tablePick(optFirst, labels, null)!;
  assert.equal(targetPrompt(optFirst, optPick, emptyTableDraft(optFirst))!.next, 'Choose target 2 of 2: 1.');
  const after = click(optFirst, optPick, emptyTableDraft(optFirst), 'h-a')!;
  assert.deepEqual(after, [[], [0]]);
  assert.equal(targetPrompt(optFirst, optPick, after)!.next, 'Choose target 1 of 2: up to 1.');
  // The row's progress and chip names.
  assert.equal(targetPrompt(optFirst, optPick, after)!.progress, '1 of 2');
  assert.deepEqual(targetPrompt(optFirst, optPick, after)!.names, { 0: 'Target 1', 1: 'Target 2' });
  const both = click(optFirst, optPick, after, 'h-a')!;
  assert.deepEqual(both, [[0], [0]]);
  assert.deepEqual(draftedTablePicks(optPick, both).map(d => [d.slot, d.position, d.option.label]), [[0, 0, 'Card A'], [1, 0, 'Card A']]);
  assert.deepEqual(removeTablePick(both, 1, 0), [[0], []]);

  // Repeat capped by picked_at_most
  const repeat: Decision = { ...request, token: 't5', shape: { shape: 'pick',
    slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 3, repeat: true }],
    rules: [{ rule: 'picked_at_most', candidates: [0], count: 2 }] } };
  const many = tablePick(repeat, labels, null)!;
  let picks = click(repeat, many, emptyTableDraft(repeat), 'h-a')!;
  picks = click(repeat, many, picks, 'h-a')!;
  assert.deepEqual(picks, [[0, 0]]);
  assert.deepEqual(click(repeat, many, picks, 'h-a'), [[0]]);
});

test('trigger order, additional costs on stack aliases, and attack/block combat pairing', () => {
  const source = (object: string) => ({ kind: 'triggered' as const, oracle_id: 'synthetic', object, text: 'Synthetic trigger text' });
  const orderReq: Decision = {
    reason: { reason: 'order_triggers' }, player: 0, token: 't-order',
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }],
    shape: { shape: 'order', items: [0, 1], min: 2, max: 2 },
  };
  const orderCtx = { candidates: [{ text: 'Synthetic trigger text', source: source('h-a') }, { text: 'Synthetic trigger text', source: source('h-b') }] };
  const orderPick = tablePick(orderReq, labels, orderCtx)!;
  assert.equal(orderPick.ordered, true); assert.equal(orderPick.single, false);
  let draft = click(orderReq, orderPick, emptyTableDraft(orderReq), 'h-b')!;
  assert.ok(tableDraftError(orderReq, draft));
  draft = click(orderReq, orderPick, draft, 'h-a')!;
  assert.deepEqual(tableAnswer(orderReq, draft), { answer: 'order', order: [1, 0] });
  assert.equal(tablePick(orderReq, labels, { candidates: orderCtx.candidates.map(({ text }) => ({ text })) }), null);

  // Additional costs routed through stack alias map
  const spellSrc = { kind: 'spell' as const, oracle_id: 'synthetic', object: 'spell-1', text: 'Synthetic spell text' };
  const costReq: Decision = {
    reason: { reason: 'additional_costs' }, player: 0, token: 't-costs',
    candidates: [{ candidate: 'additional_cost', id: 'cost-1', mana: { generic: '1', colored: [] } }, { candidate: 'additional_cost', id: 'cost-2', mana: { generic: '2', colored: [] } }] as unknown as Decision['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 0, max: 2, repeat: false }], rules: [] },
  };
  const costPick = onTableHandles(tablePick(costReq, [...labels, { handle: 'spell-1', name: 'Card A' }], { candidates: [{ text: 'Cost 1', source: spellSrc }, { text: 'Cost 2', source: spellSrc }] })!, new Map([['spell-1', 'entry-1']]));
  assert.deepEqual(costPick.options.map(o => [o.handle, o.object]), [['entry-1', 'spell-1'], ['entry-1', 'spell-1']]);
  let cDraft = chooseTablePick(costReq, emptyTableDraft(costReq), [costPick.options[1]!])!;
  cDraft = chooseTablePick(costReq, cDraft, [costPick.options[0]!])!;
  assert.deepEqual(tableAnswer(costReq, cDraft), { answer: 'pick', picks: [[1, 0]] });

  // Attack & block pairings
  const combat = (role: 'attack_with' | 'block_with', slots: { subject: number; allowed: number[]; max: number }[], rules: Extract<Decision['shape'], { shape: 'pick' }>['rules'] = []): Decision => ({
    reason: { reason: role === 'attack_with' ? 'attackers' : 'blockers' } as Decision['reason'], player: 0, token: `t-${role}`,
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 1 }, { candidate: 'object', object: 'b-c' }],
    shape: { shape: 'pick', slots: slots.map((s) => ({ role: { role }, subject: s.subject, allowed: s.allowed, min: 0, max: s.max, repeat: false })), rules },
  });
  const atk = combat('attack_with', [{ subject: 0, allowed: [2, 3], max: 1 }, { subject: 1, allowed: [2], max: 1 }]);
  assert.equal(tablePick(atk, labels, null), null);
  const atkPair = tablePairing(atk, labels, null)!;
  assert.deepEqual(subjectSlots(atkPair, 'h-b').map(s => s.slot), [1]);
  let pDraft = pairTablePick(atk, emptyTableDraft(atk), 0, 2)!;
  assert.equal(pairTablePick(atk, pDraft, 0, 3), null);
  pDraft = pairTablePick(atk, pDraft, 1, 2)!;
  assert.deepEqual(draftedPairs(atkPair, pDraft).map(p => [p.slot.subject.label, p.partner.label]), [['Card A', 'Seat 2'], ['Card B', 'Seat 2']]);
  assert.deepEqual(pairTablePick(atk, pDraft, 0, 2), [[], [2]]);
  // A drag moves attackers to the dropped defender (skipping one that cannot go there) and back onto the board unpairs.
  assert.deepEqual(dropTablePairs(atk, atkPair, pDraft, ['h-a', 'h-b'], 'b-c'), [[3], [2]]);
  assert.equal(dropTablePairs(atk, atkPair, pDraft, ['h-b'], 'seat:1'), null);
  assert.deepEqual(dropTablePairs(atk, atkPair, pDraft, ['h-a'], null), [[], [2]]);

  const blk = combat('block_with', [{ subject: 3, allowed: [0, 1], max: 2 }], [{ rule: 'total', min: 0, max: 1 }]);
  const blkPair = tablePairing(blk, labels, null)!;
  assert.equal(blkPair.role, 'block');
  assert.equal(pairTablePick(blk, pairTablePick(blk, emptyTableDraft(blk), 0, 0)!, 0, 1), null);
  // CR 509.1b: a block limit counts blockers, so a second blocker is refused but a blocker's second attacker is not.
  const lim = combat('block_with', [{ subject: 3, allowed: [0, 1], max: 2 }, { subject: 2, allowed: [0], max: 1 }], [{ rule: 'filled', slots: [0, 1], min: 0, max: 1 }]);
  const limDraft = pairTablePick(lim, emptyTableDraft(lim), 0, 0)!;
  assert.equal(pairTablePick(lim, limDraft, 1, 0), null);
  assert.deepEqual(pairTablePick(lim, limDraft, 0, 1), [[0, 1], []]);
  // A blocker dropped on another attacker adds it while it has room, else moves there.
  assert.deepEqual(dropTablePairs(lim, tablePairing(lim, labels, null)!, limDraft, ['b-c'], 'h-b'), [[0, 1], []]);
  assert.deepEqual(dropTablePairs(blk, blkPair, [[0]], ['b-c'], 'h-b'), [[1]]);

  // The client declares nothing when nothing can, with no own combat stop or under a turn yield; Full control and a forced attack ask.
  const stops = STOP_PRESETS, none = { own: [] };
  for (const [request, own, yields, full, why] of [
    [combat('attack_with', []), stops.full, [], true, 'none'],
    [combat('block_with', []), stops.full, [], false, 'none'],
    [atk, stops.standard, [], false, null],
    [atk, stops.minimal, [], false, null],
    [atk, none, [], false, 'stops'],
    [atk, none, [], true, null],
    [atk, stops.standard, [{ kind: 'next', turn: 3 }], false, 'yield'],
    [blk, none, [{ kind: 'next', turn: 3 }], false, null],
    [{ ...atk, shape: { ...atk.shape, slots: [{ role: { role: 'attack_with' }, subject: 0, allowed: [2], min: 1, max: 1, repeat: false }] } } as Decision, none, [], false, null],
    [{ ...atk, shape: { ...atk.shape, rules: [{ rule: 'filled', slots: [0, 1], min: 1, max: 1 }] } } as Decision, none, [], false, null],
  ] as const) assert.equal(declareNothing(request, own, yields, full), why);
});

// ---- Priority stops and yields ----

const FULL = STOP_PRESETS.full, STANDARD = STOP_PRESETS.standard, MINIMAL = STOP_PRESETS.minimal;
const at = (step: PriorityMoment['step'], more: Partial<PriorityMoment> = {}): PriorityMoment => ({
  step, turn: 3, own: true, viewer: 0, token: null, stack: [], top: null, attacks: false, attackedMe: false, idle: false, ...more,
});
const item = (id: string, controller = 1, key: StackItem['key'] = null): StackItem & { id: string } => ({ id, controller, key });
const onTop = (top: Partial<StackTop> & { id: string }, below: readonly StackItem[] = []): Partial<PriorityMoment> => {
  const full = { controller: 1, key: null, targetsMe: { player: false, objects: [] }, ...top };
  return { stack: [...below, item(full.id, full.controller, full.key)], top: full };
};

test('stop presets, conditional combat cells, stop rules and nothing-to-play', () => {
  assert.equal(DEFAULT_STOPS, STANDARD);
  assert.equal(presetName(STANDARD), 'Standard');
  assert.equal(stopPreset(toggleStop(STANDARD, 'own', 'upkeep')), null);
  assert.equal(presetName(toggleStop(STANDARD, 'own', 'upkeep')), 'Custom');
  // Standard: own Main 1 stops, own upkeep passes; others' turn only Attack (if attacks) and End step.
  assert.equal(autoPass(at('precombat_main'), STANDARD, []).pass, false);
  assert.deepEqual(autoPass(at('upkeep'), STANDARD, []).why, { kind: 'step' });
  assert.deepEqual(autoPass(at('declare_attackers', { own: false }), STANDARD, []).why, { kind: 'condition' });
  assert.equal(autoPass(at('declare_attackers', { own: false, attacks: true }), STANDARD, []).pass, false);
  assert.equal(autoPass(at('end', { own: false }), STANDARD, []).pass, false);
  // Own Block stops only if I attacked.
  assert.deepEqual(autoPass(at('declare_blockers'), STANDARD, []).why, { kind: 'condition' });
  assert.equal(autoPass(at('declare_blockers', { attacks: true }), STANDARD, []).pass, false);
  // Others' blocks and damage: when I'm attacked, or always with the rule off.
  const blocks = STANDARD;
  assert.equal(autoPass(at('combat_damage', { own: false, attacks: true, attackedMe: true }), STANDARD, []).why.kind, 'step');
  assert.equal(autoPass(at('declare_blockers', { own: false, attacks: true }), blocks, []).pass, true);
  assert.equal(autoPass(at('declare_blockers', { own: false, attacks: true, attackedMe: true }), blocks, []).pass, false);
  assert.equal(autoPass(at('declare_blockers', { own: false, attacks: true }), { ...blocks, attacked: false }, []).pass, false);
  // Minimal stops nowhere on others' turns; Full control everywhere, own Block still only if I attacked.
  assert.equal(autoPass(at('end', { own: false }), MINIMAL, []).pass, true);
  assert.equal(autoPass(at('declare_blockers'), FULL, []).pass, true);
  assert.equal(autoPass(at('declare_blockers', { own: false }), FULL, []).pass, true, 'others\' combat stops only when creatures attack');
  assert.equal(autoPass(at('declare_blockers', { own: false, attacks: true }), FULL, []).pass, false);
  assert.equal(autoPass(at('beginning_combat', { own: false }), FULL, []).pass, false);
  // Stack rule: Others' passes my own object; Always stops for it; another player's always stops.
  assert.deepEqual(autoPass(at('end', onTop({ id: 's1', controller: 0 })), STANDARD, []).why, { kind: 'own' });
  assert.deepEqual(autoPass(at('end', onTop({ id: 's1', controller: 0 })), FULL, []).why, { kind: 'stack' });
  assert.equal(autoPass(at('upkeep', onTop({ id: 's1' })), STANDARD, []).pass, false);
  // Skip stops with nothing to play: off by default; on, an idle stop passes.
  assert.equal(autoPass(at('precombat_main', { idle: true }), STANDARD, []).pass, false);
  assert.deepEqual(autoPass(at('precombat_main', { idle: true }), { ...STANDARD, idle: true }, []).why, { kind: 'idle' });
  assert.equal(autoPass(at('precombat_main'), { ...STANDARD, idle: true }, []).pass, false);
  // Cleanup and full control always stop, whatever yields hold.
  assert.deepEqual(autoPass(at('cleanup'), MINIMAL, [{ kind: 'turn', turn: 3 }]).why, { kind: 'always' });
  assert.deepEqual(autoPass(at('upkeep'), MINIMAL, [{ kind: 'turn', turn: 3 }], [], true).why, { kind: 'full' });
});

test('yields, Always pass rules, the safety valve and its opt-out', () => {
  const turn = { kind: 'turn', turn: 3 } as const, stack = { kind: 'stack', covers: ['s1'] } as const, obj = { kind: 'object', id: 's1', name: 'Card A', covers: ['s1'] } as const;
  const next = { kind: 'next', turn: 3 } as const;
  assert.equal(yieldHolds(turn, at('end', { own: false })), true);
  assert.equal(yieldHolds(turn, at('upkeep', { turn: 4 })), false);
  assert.equal(yieldHolds(stack, at('end', { stack: [item('s1')] })), true);
  assert.equal(yieldHolds(obj, at('end', { stack: [item('s2')] })), false);
  assert.equal(yieldHolds(next, at('end', { turn: 5, own: false })), true, 'next holds through others\' turns');
  assert.equal(yieldHolds(next, at('upkeep', { turn: 6, own: true })), false, 'next ends on my next turn');
  assert.deepEqual(autoPass(at('precombat_main', onTop({ id: 's1' })), FULL, [turn, obj]).why, { kind: 'yield', yield: turn });
  let yields: readonly PriorityYield[] = [stack];
  yields = expireYields(yields, at('precombat_main'));
  assert.deepEqual(yields, []);
  assert.equal(autoPass(at('precombat_main', onTop({ id: 's9' })), FULL, yields).pass, false);
  assert.deepEqual(addYield(addYield([], { kind: 'turn', turn: 1 }), { kind: 'turn', turn: 2 }), [{ kind: 'turn', turn: 2 }]);

  const key = { origin: 'intrinsic', oracle: 'o-tremors', index: 0 } as const;
  const rule = (whose: PassRule['whose'], stopIfTargeted = true): PassRule => ({ key, name: 'Impact Tremors', whose, stopIfTargeted });
  const theirs = at('end', onTop({ id: 's1', controller: 1, key }));
  const mine = at('end', onTop({ id: 's1', controller: 0, key }));
  assert.equal(autoPass(theirs, FULL, [], [rule('anyone')]).why.kind, 'rule');
  assert.equal(autoPass(theirs, FULL, [], [rule('opponents')]).why.kind, 'rule');
  assert.equal(autoPass(theirs, FULL, [], [rule('mine')]).pass, false);
  assert.equal(autoPass(mine, FULL, [], [rule('mine')]).why.kind, 'rule');
  assert.equal(autoPass(mine, FULL, [], [rule('opponents')]).pass, false);
  assert.equal(autoPass(theirs, FULL, [], [{ ...rule('anyone'), key: { ...key, index: 1 } }]).pass, false);

  // The valve: another player's object targeting me (or mine) ends every yield and stops.
  const aimed = at('end', onTop({ id: 's1', controller: 1, key, targetsMe: { player: false, objects: ['p1'] } }));
  const valve = autoPass(aimed, MINIMAL, [turn, next]);
  assert.deepEqual([valve.pass, valve.why, valve.yields], [false, { kind: 'valve', broke: true }, []]);
  assert.deepEqual(autoPass(aimed, MINIMAL, []).why, { kind: 'valve', broke: false });
  assert.deepEqual(autoPass(aimed, MINIMAL, [], [rule('anyone')]).why, { kind: 'valve', broke: true });
  assert.equal(autoPass(aimed, MINIMAL, [], [rule('anyone', false)]).why.kind, 'rule', 'Stop if targeted off opts out');
  // My own object targeting me is not the valve.
  assert.equal(autoPass(at('end', onTop({ id: 's1', controller: 0, targetsMe: { player: true, objects: [] } })), MINIMAL, []).pass, true);

  assert.deepEqual(putRule(putRule([], rule('anyone')), rule('mine')), [rule('mine')]);
  assert.deepEqual(dropRule([rule('anyone')], key), []);
});

test('a yield taken at a forced stop survives that stop; later forced stops end it', () => {
  // An opponent's Murder targets my creature; I choose End of turn at its decision.
  const murder = (token: string) => at('end', { own: false, token, ...onTop({ id: 'murder', targetsMe: { player: false, objects: ['p1'] } }) });
  const chosen = { kind: 'turn', turn: 3, at: 'd1' } as const;
  const here = autoPass(murder('d1'), MINIMAL, [chosen]);
  assert.deepEqual([here.pass, here.why, here.yields], [false, { kind: 'valve', broke: false }, [chosen]]);
  const later = autoPass(murder('d2'), MINIMAL, [chosen]);
  assert.deepEqual([later.why, later.yields], [{ kind: 'valve', broke: true }, []]);
  // Ctrl and cleanup still stop at later decisions, keeping the yield.
  assert.deepEqual(autoPass(at('end', { token: 'd2' }), MINIMAL, [chosen], [], true).yields, [chosen]);
  assert.deepEqual(autoPass(at('cleanup', { token: 'd2' }), MINIMAL, [chosen]).why, { kind: 'always' });
});

test('stack and object yields end on another player\'s new object the stack rule would stop for', () => {
  const key = { origin: 'intrinsic', oracle: 'o-tremors', index: 0 } as const;
  const tremors: PassRule = { key, name: 'Impact Tremors', whose: 'anyone', stopIfTargeted: true };
  const spell = item('s1');
  const stack = { kind: 'stack', covers: ['s1'] } as const;
  const object = { kind: 'object', id: 's1', name: 'Card A', covers: ['s1'] } as const;
  const above = (...items: ReturnType<typeof item>[]) => at('end', { own: false, ...onTop(items.at(-1)!, [spell, ...items.slice(0, -1)]) });
  for (const y of [stack, object]) {
    // Another player's new object: the yield ends and the stack rule stops.
    const theirs = autoPass(above(item('s2', 2)), STANDARD, [y]);
    assert.deepEqual([theirs.pass, theirs.why, theirs.yields], [false, { kind: 'stack' }, []], y.kind);
    // My own new object, or one an Always pass rule passes, keeps it.
    assert.deepEqual(autoPass(above(item('s2', 0)), STANDARD, [y]).why, { kind: 'yield', yield: y }, y.kind);
    assert.deepEqual(autoPass(above(item('s2', 1, key)), STANDARD, [y], [tremors]).why, { kind: 'yield', yield: y }, y.kind);
  }
  // What it covers leaving, from the top or the middle, makes nothing new.
  assert.equal(yieldHolds({ kind: 'stack', covers: ['s0', 's1', 's2'] }, at('end', { stack: [item('s0'), item('s2')] })), true);
  assert.equal(yieldHolds({ kind: 'stack', covers: ['s0', 's1'] }, at('end', { stack: [item('s0'), item('s3')] })), false);
  // A board wipe cast in response during an O yield ends it: I stop for the wipe.
  const wipe = autoPass(above(item('wipe', 1)), MINIMAL, [object]);
  assert.deepEqual([wipe.pass, wipe.why, wipe.yields], [false, { kind: 'stack' }, []]);
  // T and N keep passing through new objects (except ones targeting me).
  const turn = { kind: 'turn', turn: 3 } as const, next = { kind: 'next', turn: 3 } as const;
  for (const y of [turn, next]) assert.deepEqual(autoPass(above(item('wipe', 1)), STANDARD, [y]).why, { kind: 'yield', yield: y });
});

test('priority moments read the top object, its key, targets and attacks from the view', () => {
  const view = {
    turn: { number: 7, step: 'end', lands_played: 0 }, turn_owner: 1, viewer: 0,
    objects: [{ handle: 'p0', controller: 0, owner: 0, oracle_id: 'o-mine' }, { handle: 'g1', controller: 1, owner: 1, oracle_id: 'o-grantor' }],
    combat: [{ attacker: 'a1', defender: 2 }, { attacker: 'a2', defender: 3, planeswalker: 'p0' }],
    stack: [{ handle: 'h1', controller: 1 }, { spell: 'sp', controller: 0 },
      { handle: 'h3', controller: 1, targets: [{ announced: 'p0', current: 'p0' }], player_targets: [],
        triggered: { oracle_id: 'o-x', ability: { origin: 'granted', grant: { grant: 'static', grantor: 'g1', static_ability: 2, change: 0 } } } }],
  } as unknown as Parameters<typeof priorityMoment>[0];
  const moment = priorityMoment(view, { token: 'd7', candidates: [{ candidate: 'action', action: { action: 'pass' } }, { candidate: 'mana_ability' }] } as never);
  assert.deepEqual(moment, {
    step: 'end', turn: 7, own: false, viewer: 0, token: 'd7',
    stack: [item('h1'), item('sp', 0), item('h3', 1, { origin: 'granted', oracle: 'o-grantor', static: 2, change: 0 })],
    top: { id: 'h3', controller: 1, key: { origin: 'granted', oracle: 'o-grantor', static: 2, change: 0 }, targetsMe: { player: false, objects: ['p0'] } },
    attacks: true, attackedMe: true, idle: true,
  });
  const gone = { ...view, objects: view.objects.filter((o) => o.handle !== 'g1') };
  assert.equal(priorityMoment(gone).top?.key, null, 'a grantor that left gives no key');
  const ruleTrigger = { ...view, stack: [{ handle: 'r', controller: 1, triggered: { oracle_id: null, ability: { origin: 'rule', label: 'Monarch' } } }] } as never;
  assert.deepEqual(priorityMoment(ruleTrigger).top?.key, { origin: 'rule', label: 'Monarch' });
  const installed = { ...view, stack: [{ handle: 'e', controller: 0, triggered: { oracle_id: 'o-x', ability: { origin: 'granted', grant: { grant: 'effect', effect: 'e1', step: 1, change: 0 }, installer: 'g1' } } }] } as never;
  assert.deepEqual(priorityMoment(installed).top?.key, { origin: 'effect', oracle: 'o-grantor', step: 1, change: 0 });
  const departed = { ...(installed as object), objects: view.objects.filter((o) => o.handle !== 'g1') } as never;
  assert.equal(priorityMoment(departed).top?.key, null, 'an installer that left gives no key');
});

test('one-shot auto-pass, strict stop parsing, v1 migration and per-account persistence', () => {
  const sent = new Set<string>();
  assert.equal(autoPassStep('0:t1', sent, { ready: true, settled: null }), 'send');
  sent.add('0:t1');
  assert.equal(autoPassStep('0:t1', sent, { ready: true, settled: 'consumed' }), 'wait');
  for (const settled of ['rejected', 'cancelled', 'departure-discarded']) assert.equal(autoPassStep('0:t1', sent, { ready: true, settled }), 'player');
  assert.equal(autoPassStep('0:t2', sent, { ready: true, settled: 'rejected' }), 'send');

  assert.equal(parseStops(null), STANDARD);
  for (const bad of ['nope', { own: ['upkeep'] }, { ...STANDARD, own: ['bogus'] }, { ...STANDARD, own: ['upkeep', 'upkeep'] }, { ...STANDARD, extra: true }, { ...STANDARD, stack: 'x' }]) {
    assert.equal(parseStops(bad), FULL, JSON.stringify(bad));
  }
  assert.deepEqual(parseStops(JSON.parse(JSON.stringify(MINIMAL))), MINIMAL);
  assert.equal(migrateStops({ own: [...FULL.own], others: [...FULL.others] }), STANDARD, 'the old default becomes Standard');
  assert.deepEqual(migrateStops({ own: ['upkeep'], others: [] }), { own: ['upkeep'], others: [], stack: 'always', attacked: false, idle: false });
  assert.equal(migrateStops({ own: ['bogus'], others: [] }), FULL);
  assert.deepEqual(parseRules([{ key: { origin: 'rule', label: 'Monarch' }, name: 'Monarch', whose: 'anyone', stopIfTargeted: true }, { key: { origin: 'x' } }, 7,
    { key: { origin: 'effect', oracle: 'o-yidris', step: 0, change: 0 }, name: 'Yidris', whose: 'mine', stopIfTargeted: false },
    { key: { origin: 'effect', oracle: 'o-yidris' }, name: 'old shape', whose: 'mine', stopIfTargeted: false }]),
    [{ key: { origin: 'rule', label: 'Monarch' }, name: 'Monarch', whose: 'anyone', stopIfTargeted: true },
      { key: { origin: 'effect', oracle: 'o-yidris', step: 0, change: 0 }, name: 'Yidris', whose: 'mine', stopIfTargeted: false }]);

  const store = new Map<string, string>();
  const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => { store.set(k, v); } };
  const stops = toggleStop(STANDARD, 'others', 'upkeep');
  assert.equal(loadStops('1', storage), STANDARD);
  store.set('multiverse.game.stops.v1:1', JSON.stringify({ own: ['draw'], others: [] }));
  assert.deepEqual(loadStops('1', storage).own, ['draw']);
  saveStops('1', stops, storage);
  saveStops(undefined, stops, storage);
  assert.deepEqual(loadStops('1', storage), stops);
  assert.equal(loadStops('2', storage), STANDARD);
  store.set(stopsKey('3'), '{broken');
  assert.equal(loadStops('3', storage), FULL);

  const r: PassRule = { key: { origin: 'rule', label: 'Monarch' }, name: 'Monarch', whose: 'anyone', stopIfTargeted: true };
  saveRules('1', 'g1', { every: [], game: [r] }, false, storage);
  assert.deepEqual(loadRules('1', 'g1', storage), { every: [], game: [r] });
  assert.deepEqual(loadRules('1', 'g2', storage), { every: [], game: [] });
  for (let i = 0; i < 10; i++) saveRules('1', `x${i}`, { every: [r], game: [r] }, false, storage);
  assert.equal(Object.keys(JSON.parse(store.get(rulesKey('1'))!).games).length, 8, 'old games\' rules are dropped');
  saveRules('1', 'x9', { every: [r], game: [r] }, true, storage);
  assert.deepEqual(loadRules('1', 'x9', storage), { every: [r], game: [] }, 'a game that ended drops its rules');
});

test('the main button names the top of the stack; the hidden tab title marks a move', () => {
  assert.equal(passLabel(null), 'Pass');
  assert.equal(passLabel('Lightning Bolt'), 'Resolve Lightning Bolt');
  assert.equal(passLabel('Impact Tremors: trigger'), 'Resolve Impact Tremors trigger');
  assert.equal(moveTitle('Game', true, true), '● Your move · Game');
  assert.equal(moveTitle('● Your move · Game', true, true), '● Your move · Game');
  assert.equal(moveTitle('● Your move · Game', true, false), 'Game');
  assert.equal(moveTitle('● Your move · Game', false, true), 'Game');
  assert.equal(unmarkTitle(markTitle('Game')), 'Game');
});

// ---- Payment advice and auto-pay ----

test('auto-pay executes checked plan steps, halts on pool/token/refusal drift, and aborts stale advice reads', async () => {
  type View = Observation['view'];
  const cost = { generic: '3', colored: ['G'] } satisfies Extract<Decision['shape'], { shape: 'pay' }>['cost'];
  const pool = (unrestricted: Record<string, string>) => ({ unrestricted, restricted: [] });
  const view = (complete = false): View => ({ viewer: 0, stack: [{ handle: 'stack-1', spell: 'spell-1', controller: 0, cast_complete: complete, targets: [], player_targets: [] }] }) as unknown as View;
  const produce = (token: string, unrestricted: Record<string, string>, objects = ['land-a', 'lotus']): Decision => ({
    player: 0, token, reason: { reason: 'mana', source: null },
    candidates: objects.map((object) => ({ candidate: 'action', action: { action: 'activate_mana', object } })),
    shape: { shape: 'pay', cost, pool: pool(unrestricted), step: { step: 'produce', sources: objects.map((_, i) => i) } },
  });
  const one = (allowed: number[]): Decision['shape'] => ({ shape: 'pick', rules: [], slots: [{ role: { role: 'choice' }, subject: null, allowed, min: 1, max: 1, repeat: false }] });
  const ability = (token: string): Decision => ({ player: 0, token, reason: { reason: 'mana_ability', source: 'lotus' }, shape: one([0, 1]),
    candidates: [{ candidate: 'mana_ability', ability: { ability: 'printed', index: 1 } }, { candidate: 'mana_ability', ability: { ability: 'printed', index: 0 } }] });
  const color = (token: string): Decision => ({ player: 0, token, reason: { reason: 'mana_color', source: 'lotus' }, shape: one([0, 1]),
    candidates: [{ candidate: 'color', color: 'W' }, { candidate: 'color', color: 'G' }] });
  const spend = (token: string): Decision => ({ player: 0, token, reason: { reason: 'spend_mana', source: null }, candidates: [], shape: { shape: 'pay', cost, pool: pool({ G: '4' }), step: { step: 'spend' } } });
  const common = (token: string, revision = '7') => ({ protocol_version: 2, revision, token });
  const plan = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'plan', stack: 'stack-1', activations: [
    { source: 'land-a', ability: { ability: 'intrinsic', color: 'G' }, pool_after: pool({ G: '1' }) },
    { source: 'lotus', ability: { ability: 'printed', index: 0 }, color: 'G', pool_after: pool({ G: '4' }) },
  ] });
  const finish = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } });
  const spent = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '4' } } } });
  const ready = { ready: true, settled: 'consumed' };
  const at = (decision: Decision | null, advice: AutoPayNow['advice'] = null, revision = '7', complete = false): AutoPayNow => ({ decision, view: view(complete), revision, advice });
  const settle = (run: AutoPayRun, now: AutoPayNow, command = ready, sent: ReadonlySet<string> = new Set()): { run: AutoPayRun; move: AutoPayMove } => {
    for (;;) { const move = autoPayMove(run, now, command, sent); if (move.kind !== 'wait' || !move.run) return { run, move }; run = move.run; }
  };
  const drive = (run: AutoPayRun, steps: readonly AutoPayNow[]) => {
    const sent = new Set<string>(), answers: unknown[] = [];
    for (const now of steps) {
      const { run: kept, move } = settle(run, now, ready, sent);
      if (move.kind !== 'send') return { move, answers, run: kept };
      sent.add(move.token); answers.push(move.answer); run = move.run;
    }
    return { move: null, answers, run };
  };

  const first = produce('t1', {});
  assert.equal(startAutoPay(plan('t0'), first, view(), '7'), null);
  assert.equal(startAutoPay(plan('t1'), first, view(), '8'), null);
  assert.equal(startAutoPay({ ...common('t1'), kind: 'none' }, first, view(), '7'), null);
  assert.equal(startAutoPay('failed', first, view(), '7'), null);
  const run = startAutoPay(plan('t1'), first, view(), '7')!;
  const full = drive(run, [
    at(first), at(produce('t2', { G: '1' }), null, '8'), at(ability('t3'), null, '9'), at(color('t4'), null, '10'),
    at(produce('t5', { G: '4' }), finish('t5'), '11'), at(spend('t6'), spent('t6'), '12'),
    at({ ...spend('t7'), reason: { reason: 'priority' } }, null, '13', true),
  ]);
  assert.deepEqual(full.answers, [
    { answer: 'pay', pay: { step: 'activate', source: 0 } }, { answer: 'pay', pay: { step: 'activate', source: 1 } },
    { answer: 'pick', picks: [[1]] }, { answer: 'pick', picks: [[1]] },
    { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } }, { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '4' } } },
  ]);
  assert.deepEqual(full.move, { kind: 'done' });

  // Drift, mismatch, refusal, restricted mana
  assert.equal(autoPayMove(run, at(produce('t2', {})), ready, new Set()).kind, 'stop');
  assert.equal(autoPayMove(run, at(produce('t1', {}), null, '8'), ready, new Set()).kind, 'stop');
  const drifted = drive(run, [at(first), at(produce('t2', { G: '2' }), null, '8')]);
  assert.equal(drifted.move?.kind, 'stop');
  assert.equal(samePool(pool({ G: '1' }), { unrestricted: { G: '1' }, restricted: [{ amount: '1', color: 'G', restriction: { permit: [] } }] } as never), false);
  const step1 = autoPayMove(run, at(first), ready, new Set());
  assert.ok(step1.kind === 'send');
  assert.equal(autoPayMove(step1.run, at(produce('t2', { G: '1' }), null, '8'), { ready: true, settled: 'rejected' }, new Set(['t1'])).kind, 'stop');
  assert.equal(autoPayMove(step1.run, at(first), ready, new Set(['t1'])).kind, 'stop');
  assert.equal(adviceAt({ revision: '7', token: 't1', advice: plan('t1') }, '8', 't1'), null);

  // Advice read cancellation & mismatch
  const signals: AbortSignal[] = [], results: AdviceRead[] = [];
  let resolve: (advice: PaymentAdviceResponse) => void = () => {};
  const cancel = loadAdvice((_req, signal) => { signals.push(signal); return new Promise((done) => { resolve = done; }); }, { revision: '7', token: 't1' }, (r) => results.push(r));
  cancel(); assert.equal(signals[0]!.aborted, true); resolve(finish('t1'));
  loadAdvice(async () => finish('t2'), { revision: '7', token: 't1' }, (r) => results.push(r));
  loadAdvice(async () => { throw new Error('unavailable'); }, { revision: '7', token: 't1' }, (r) => results.push(r));
  loadAdvice(async () => finish('t1'), { revision: '7', token: 't1' }, (r) => results.push(r));
  await new Promise((done) => setTimeout(done, 0));
  assert.deepEqual(results.map((r) => r.advice), ['failed', 'failed', finish('t1')]);

  // Click-to-pay sources & formatting
  const sources = paymentSources(produce('t1', {}, ['land-a', 'lotus', 'lotus']), [{ handle: 'land-a', name: 'Card A' }], null)!;
  assert.deepEqual(sources.map((s) => [s.index, s.handle]), [[0, 'land-a'], [1, null], [2, null]]);
  assert.equal(paymentStack(first, view()), 'stack-1');
  assert.equal(paymentStack(first, view(true)), null);
  assert.equal(costText(cost), '{3}{G}');
  assert.equal(poolText({ unrestricted: { G: '9007199254740993', U: '0' } }), '9007199254740993 G');
});
