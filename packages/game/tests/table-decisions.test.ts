import { openedAt, seatLines, usedOpeningHand, waitClock, waitedFor } from '../web/src/features/live/company.ts';
import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision, DecisionContext, Observation } from '@multiverse/game-server-sdk';
import { costText } from '../web/src/mana/cost.ts';
import { adviceAt, announce, autoPayState, loadAdvice, openHybrids, openSymbols, otherHalf, owedHybrids, paymentAnchor, paymentSources, poolText, startAutoPay, type AdviceRead, type PaymentAdviceResponse, type PaymentAnchor, productions, spentUses } from '../web/src/decisions/payment.ts';
import { DEFAULT_STOPS, STOP_PRESETS, addYield, autoPassStep, dropRule, hostPassStops, migrateStops, parseRules, parseStops, presetName, putRule, sawAim, stackAims, stopPreset, toggleStop, type AnswerRule, type PassRule } from '../web/src/decisions/priority-stops.ts';
import { admitsTablePick, cardOffers, chooseTablePick, countTablePick, emptyTableDraft, modeSlotNames, namedSlots, choiceNote, openingTableDraft, offeredPass, onTableHandles, playOffers, promptTableOptions, seatHandle, shortCasts, tableAnswer, tableDraftComplete, tiedTo, tablePick, tableProgress, type TableDraft } from '../web/src/decisions/table-choice.ts';
import { pairChoose, undeclared, withPairs, withUncrossed } from '../web/src/features/live/live-table-model.ts';
import { groupCards } from '../../game-ui/src/play-groups.ts';
import { castPool, emptySearch, libraryLayout, pickedPlaces, pickFromHand, stagedOrder, type LibraryPlacement } from '../web/src/decisions/library-view.ts';
import { fromTop } from '../web/src/presentation/library-words.ts';
import { draftedPairs, dropped, dropTablePairs, pairTablePick, subjectSlots, tablePairing } from '../web/src/decisions/table-pairing.ts';
import { seatHandle as tableSeat } from '../web/src/presentation/live-printings.ts';
import { loadRules, loadStops, rulesKey, saveRules, saveStops, stopsKey, type AbilityMute } from '../web/src/session/effects/priority-stops.ts';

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
  assert.deepEqual(pick.options.map(o => [o.index, o.handle]), [
    [0, null], [1, 'h-a'], [2, 'h-b'], [3, 'b-c'], [4, 'b-c'],
  ]);
  assert.deepEqual(promptTableOptions(pick, handle => handle === 'h-a').map(o => o.index), [0, 2, 3, 4]);
  for (const player of [0, 1, 3]) assert.equal(seatHandle(player), tableSeat(player));

  // Two abilities on one card: distinct indices with the same handle.
  const ability = (index: number) => ({ candidate: 'action', action: { action: 'activate_ability', object: 'b-c', ability: { ability: 'printed', index } } }) as const;
  const twoAb: Decision = {
    reason: { reason: 'priority' }, player: 0, token: 't8',
    candidates: [ability(0), ability(1), { candidate: 'action', action: { action: 'pass' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const same = { text: 'Activate ability' };
  const ctx = { name: 'Test', prompt: 'Choose', candidates: [{ ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source one' } }, { ...same, source: { kind: 'activated', oracle_id: 'o', text: 'source two' } }, { text: 'Pass' }] } as never;
  const labelled = tablePick(twoAb, labels, ctx)!;
  assert.deepEqual(labelled.options.map(o => o.index), [0, 1, 2]);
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
  const ctx = { name: 'Test', prompt: 'Choose', candidates: [{ text: 'Pass' }, painland, { text: 'Activate mana ability', source: { kind: 'mana_ability', oracle_id: 'o', text: '{T}: Add {C}.' } },
    { text: 'Activate ability', source: { kind: 'activated', oracle_id: 'o', text: '{T}, Sacrifice a creature: Scry 1.' } },
    { text: 'Activate ability' }, { text: 'Cast' }] } as never;
  const pick = tablePick(request, labels, ctx)!;
  const on = (handle: string) => cardOffers(request, pick.options.filter(o => o.handle === handle));
  // Mana only: offered, unlit, listed quietly.
  assert.deepEqual(on('h-a'), { quiet: true, offers: [{ label: painland.text, quiet: true }] });
  // A mana ability beside another ability: lit, the other listed first, each with the row's text.
  const row = (index: number) => pick.options.find(o => o.index === index)!.label;
  assert.deepEqual(on('b-c'), { quiet: false, offers: [{ label: row(3), quiet: false }, { label: row(2), quiet: true }] });
  assert.deepEqual(on('nothing'), { quiet: false, offers: [] });
  // A hand card dropped on the board takes its one play or cast; an ability is not one.
  assert.deepEqual(playOffers(request, pick.options.filter(o => o.handle === 'h-b')).map(o => o.index), [5]);
  const short: Decision = { ...request, mana_hint: { kind: 'short_casts', candidates: [5] } };
  // CR 608.2g: at priority or offered by a resolving instruction.
  for (const from of [short, { ...short, reason: { reason: 'optional_effect' } } as unknown as Decision]) assert.equal(cardOffers(from, pick.options.filter(o => o.index === 5)).quiet, true);
  // Listed in offered order; an action core says the player can't pay for says so on the card, as on the bar.
  assert.deepEqual(cardOffers(short, pick.options.filter(o => o.handle === 'h-b')), { quiet: false, offers: [{ label: row(4), quiet: false }, { label: `${row(5)}: not enough mana`, quiet: true }] });
  // An offer to pay mana that can't be paid marks Pay, not the refusal.
  const offer = { ...request, reason: { reason: 'optional_effect' }, mana_hint: { kind: 'insufficient' }, candidates: [{ candidate: 'flag', flag: 'accept' }, { candidate: 'flag', flag: 'decline' }] } as unknown as Decision;
  assert.deepEqual([shortCasts(offer), shortCasts({ ...offer, mana_hint: null } as unknown as Decision)], [[0], []]);
  // Outside priority a mana ability is the choice itself and stays lit.
  assert.equal(cardOffers({ ...request, reason: { reason: 'mana', source: null } as unknown as Decision['reason'] }, pick.options.filter(o => o.handle === 'h-a')).quiet, false);
  // A target or other choice lists no actions.
  const target: Decision = { reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't',
    candidates: [{ candidate: 'object', object: 'h-a' }], shape: { shape: 'pick', slots: [{ role: { role: 'target', spec: 0 }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } };
  assert.deepEqual(cardOffers(target, tablePick(target, labels, null)!.options), { quiet: false, offers: [] });
});

test('a tap draft can go over the required power and unmark a contributor', () => {
  const request: Decision = {
    token: 'tap', player: 0, reason: { reason: 'chosen_object_cost', action: 'tap' },
    candidates: labels.map(({handle}) => ({ candidate: 'object', object: handle })),
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 3, repeat: false }],
      rules: [{ rule: 'weight_at_least', weights: ['9007199254740993', '-9007199254740986', '5'], min: '10' }] },
  };
  const pick = tablePick(request, labels, null)!;
  const first = click(request, pick, emptyTableDraft(request), 'h-a')!;
  const short = click(request, pick, first, 'h-b')!;
  const over = click(request, pick, short, 'b-c')!;
  assert.deepEqual([short, over].map(d => [tableProgress(request, d), tableDraftComplete(request, d)]),
    [['Power 7 of 10', false], ['Power 12 of 10', true]]);
  assert.deepEqual(click(request, pick, over, 'b-c'), short);
});

test('targets draft into slots, honor distinct/repeat/picked_at_most, and prompt names the next filled slot', () => {
  type Slot = Extract<Decision['shape'], { shape: 'pick' }>['slots'][number];
  const slot = (spec: number, min = 1): Slot => ({ role: { role: 'target', spec }, subject: null, allowed: [0, 1, 2], min, max: 1, repeat: false });
  const request: Decision = {
    reason: { reason: 'targets', specs: [] } as unknown as Decision['reason'], player: 0, token: 't2',
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 2 }],
    shape: { shape: 'pick', slots: [slot(0), slot(1)], rules: [{ rule: 'distinct', slots: [0, 1] }] },
  };
  // CR 700.2c: a modal slot is named by its own mode, whatever the slot order.
  const modal = { ...request, reason: { reason: 'targets', specs: [{ slot: 0, mode: 1 }, { slot: 1, mode: 0 }] } as unknown as Decision['reason'] };
  const named = modeSlotNames({ slots: [{ name: 'a' }, { name: 'b' }] } as unknown as Parameters<typeof modeSlotNames>[0], modal, ['Drain.', 'Discard.']);
  assert.deepEqual(named!.slots!.map((s) => s.name), ['Discard', 'Drain']);
  // One mode says what the target is for; several slots already do in their names.
  const aimed = { ...modal, shape: { ...request.shape, slots: [slot(0)] } } as Decision, trigger = { prompt: 'Choose a target', source: { kind: 'triggered', oracle_id: 'o', text: 'Choose one —' }, slots: [{ name: 'a' }, { name: 'b' }] } as unknown as NonNullable<Parameters<typeof modeSlotNames>[0]>;
  for (const kind of ['triggered', 'spell'] as const) assert.deepEqual([aimed, modal].map((asked) => choiceNote(asked, modeSlotNames({ ...trigger, source: { ...trigger.source!, kind, text: 'Choose two —\n• Counter target spell.' }, slots: trigger.slots!.slice(0, asked.shape === modal.shape ? 2 : 1) }, asked, ['Drain.', 'Return target permanent.'])!)), ['Return target permanent.', null]);
  // A spell or an activated ability says what its target is for, unless that is only what it hits.
  const does = (kind: string, text: string) => choiceNote(request, { prompt: 'Choose a creature', source: { kind, oracle_id: 'o', text } } as Parameters<typeof choiceNote>[1]);
  const fell = "Destroy all creatures with power greater than target creature's power.";
  assert.deepEqual([does('spell', fell), does('spell', 'Destroy target creature.'), does('spell', 'Enchant creature\nEnchanted creature gets +2/+2.'),
    does('activated', "Scavenge {0} ({0}, Exile this card from your graveyard: Put a number of +1/+1 counters equal to this card's power on target creature. Scavenge only as a sorcery.)")],
    [fell, null, 'Enchanted creature gets +2/+2.', "Put a number of +1/+1 counters equal to this card's power on target creature."]);
  const pick = tablePick(request, labels, null)!;
  let draft = emptyTableDraft(request);
  assert.equal(tableDraftComplete(request, draft), false);
  draft = click(request, pick, draft, 'h-a')!;
  assert.equal(pick.options.filter(o => o.handle === 'h-a').some(o => admitsTablePick(request, draft, o)), false);
  draft = click(request, pick, draft, 'seat:2')!;
  assert.deepEqual(draft, [[0], [2]]);
  assert.ok(tableDraftComplete(request, draft));
  assert.equal(click(request, pick, draft, 'h-b'), null);
  assert.deepEqual(click(request, pick, draft, 'h-a'), [[], [2]]);
  assert.equal(tableDraftComplete(request, [[2], [2]]), false);
  // An armed slot takes the click first, and a second click there gives it back.
  const armed = chooseTablePick(request, emptyTableDraft(request), pick.options.filter(o => o.handle === 'h-b'), 1)!;
  assert.deepEqual(armed, [[], [1]]);
  assert.deepEqual(chooseTablePick(request, armed, pick.options.filter(o => o.handle === 'h-b'), 1), [[], []]);
  assert.deepEqual(chooseTablePick(request, [[0], [2]], pick.options.filter(o => o.handle === 'h-b'), 0), [[1], [2]]);

  // Required second slot fills before optional first slot
  const optFirst: Decision = { ...request, token: 't-order', shape: { shape: 'pick', slots: [slot(0, 0), slot(1, 1)], rules: [] } };
  const optPick = tablePick(optFirst, labels, null)!;
  const after = click(optFirst, optPick, emptyTableDraft(optFirst), 'h-a')!;
  assert.deepEqual(after, [[], [0]]);
  // The bar's progress counts filled one-pick slots; a plain count when fewer may do.
  assert.equal(tableProgress(optFirst, after), '1 chosen');
  assert.deepEqual(click(optFirst, optPick, after, 'h-a'), [[0], [0]]);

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

test('trigger order, additional costs as bar options, and attack/block combat pairing', () => {
  const source = (object: string) => ({ kind: 'triggered' as const, oracle_id: 'synthetic', object, text: 'Synthetic trigger text' });
  const orderReq: Decision = {
    reason: { reason: 'order_triggers' }, player: 0, token: 't-order',
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }],
    shape: { shape: 'order', items: [0, 1], min: 2, max: 2 },
  };
  const orderCtx = { name: 'Test', prompt: 'Choose', candidates: [{ text: 'Synthetic trigger text', source: source('h-a') }, { text: 'Synthetic trigger text', source: source('h-b') }] };
  const orderPick = tablePick(orderReq, labels, orderCtx)!;
  assert.equal(orderPick.ordered, true); assert.equal(orderPick.single, false);
  let draft = click(orderReq, orderPick, emptyTableDraft(orderReq), 'h-b')!;
  assert.equal(tableDraftComplete(orderReq, draft), false);
  draft = click(orderReq, orderPick, draft, 'h-a')!;
  assert.deepEqual(tableAnswer(orderReq, draft), { answer: 'order', order: [1, 0] });

  // Cost choices name their spell for its art but are bar buttons, never the stack card.
  const spellSrc = { kind: 'spell' as const, oracle_id: 'synthetic', object: 'spell-1', text: 'Synthetic spell text' };
  const costReq: Decision = {
    reason: { reason: 'additional_costs' }, player: 0, token: 't-costs',
    candidates: [{ candidate: 'cast_option', option: 0, label: 'Cost 1', mana: { generic: '1', colored: [] } }, { candidate: 'cast_option', option: 1, label: 'Cost 2', mana: { generic: '2', colored: [] } }] as unknown as Decision['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 0, max: 2, repeat: false }], rules: [] },
  };
  const costPick = onTableHandles(tablePick(costReq, [...labels, { handle: 'spell-1', name: 'Card A' }], { name: 'Test', prompt: 'Choose', candidates: [{ text: 'Cost 1', source: spellSrc }, { text: 'Cost 2', source: spellSrc }] })!, new Map([['spell-1', 'entry-1']]));
  assert.deepEqual(costPick.options.map(o => [o.handle, o.object]), [[null, 'spell-1'], [null, 'spell-1']]);
  let cDraft = chooseTablePick(costReq, emptyTableDraft(costReq), [costPick.options[1]!])!;
  cDraft = chooseTablePick(costReq, cDraft, [costPick.options[0]!])!;
  assert.deepEqual(tableAnswer(costReq, cDraft), { answer: 'pick', picks: [[1, 0]] });
  // One core takes only along with the other says which: alone it can't be sent.
  const tied: Decision = { ...costReq, shape: { ...costReq.shape, rules: [{ rule: 'weight_at_least', weights: ['1', '-1'], min: '0' }] } as Decision['shape'] };
  assert.deepEqual([[[1]], [[0]], [[1, 0]]].map((draft) => tableDraftComplete(tied, draft)), [false, true, true]);
  assert.deepEqual([tiedTo(tied, 1), tiedTo(tied, 0)], [[0], []]);

  // Attack & block pairings
  type Declare = Extract<Decision['shape'], { shape: 'declare' }>;
  const combat = (act: Declare['act'], rows: { subject: number; allowed: number[]; most: number }[], rules: Partial<Declare> = {}): Decision => ({
    reason: { reason: act === 'attack' ? 'attackers' : 'blockers' } as Decision['reason'], player: 0, token: `t-${act}`,
    candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'object', object: 'h-b' }, { candidate: 'player', player: 1 }, { candidate: 'object', object: 'b-c' }],
    shape: { shape: 'declare', act, rows: rows.map((row) => ({ ...row, wants: 0, others: 0 })), pairs: [], ends: [], limits: [], ...rules },
  });
  const atk = combat('attack', [{ subject: 0, allowed: [2, 3], most: 1 }, { subject: 1, allowed: [2], most: 1 }]);
  assert.equal(tablePick(atk, labels, null), null);
  // One choice about an entering card (CR 614.12) is a plain pick, never a pairing: decline or a hand card.
  const reveal: Decision = { ...atk, reason: { reason: 'optional_effect' }, candidates: [{ candidate: 'flag', flag: 'decline' }, ...atk.candidates],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: 1, allowed: [0, 2], min: 1, max: 1, repeat: false }], rules: [] } };
  const revealPick = tablePick(reveal, labels, null)!;
  assert.deepEqual([revealPick.subject, revealPick.single, revealPick.options.map(o => [o.index, o.handle])], [{ label: '', handle: 'h-a' }, true, [[0, null], [2, 'h-b']]]);
  const atkPair = tablePairing(atk, labels, null)!;
  assert.deepEqual(subjectSlots(atkPair, 'h-b').map(s => s.slot), [1]);
  // A creature that can block no attacker is not offered.
  assert.deepEqual(subjectSlots(tablePairing(combat('block', [{ subject: 0, allowed: [], most: 1 }]), labels, null)!, 'h-a'), []);
  let pDraft = pairTablePick(atk, emptyTableDraft(atk), 0, 2)!;
  assert.equal(pairTablePick(atk, pDraft, 0, 3), null);
  pDraft = pairTablePick(atk, pDraft, 1, 2)!;
  assert.deepEqual(draftedPairs(atkPair, pDraft).map(p => [p.slot.subject.index, p.partner.index]), [[0, 2], [1, 2]]);
  assert.deepEqual(pairTablePick(atk, pDraft, 0, 2), [[], [2]]);
  // Its pairs stay drawn only while core asks what the attack costs: not once the view shows the attack, a player has priority or the step ends.
  const at = (step: string, priority: number | null, ...attackers: string[]) => undeclared({ step: '3|declare_attackers', pairing: atkPair, asked: atk, picks: pDraft },
    { viewer: 0, priority, choosing: { chooser: 0, member: 0 }, turn: { number: 3, step }, combat: attackers.map((attacker) => ({ attacker, defender: 1, blocked: false, blockers: [] })) } as never);
  assert.deepEqual([at('declare_attackers', null), at('declare_attackers', null, 'h-b'), at('declare_attackers', 0), at('end_combat', null)], [true, false, false, false]);
  // A drag moves attackers to the dropped defender (skipping one that cannot go there) and back onto the board unpairs.
  assert.deepEqual(dropTablePairs(atk, atkPair, pDraft, ['h-a', 'h-b'], 'b-c'), [[3], [2]]);
  assert.equal(dropTablePairs(atk, atkPair, pDraft, ['h-b'], 'seat:1'), null);
  assert.deepEqual(dropTablePairs(atk, atkPair, pDraft, ['h-a'], null), [[], [2]]);

  // "Up to one target card for each opponent": a card only one slot takes is picked without its player, and another takes its place.
  const each: Decision = { ...atk, reason: { reason: 'targets' } as Decision['reason'], shape: { shape: 'pick', rules: [],
    slots: [[0, 1], [3]].map((allowed) => ({ role: { role: 'target' }, subject: 2, allowed, min: 0, max: 1, repeat: false })) } as unknown as Decision['shape'] };
  const direct = (picks: TableDraft, id: string) => pairChoose(tablePairing(each, labels, null)!, each, { picks, armed: null }, id)?.picks;
  assert.deepEqual([direct([[], []], 'h-a'), direct([[0], [3]], 'h-b'), direct([[0], [3]], 'b-c')], [[[0], []], [[1], [3]], [[0], []]]);

  const blk = combat('block', [{ subject: 3, allowed: [0, 1], most: 1 }]);
  const blkPair = tablePairing(blk, labels, null)!;
  assert.equal(blkPair.role, 'block');
  assert.equal(pairTablePick(blk, pairTablePick(blk, emptyTableDraft(blk), 0, 0)!, 0, 1), null);
  // CR 509.1b: a block limit counts blockers. Where one may block in all, a second takes its place, a blocker's second attacker adds.
  const lim = combat('block', [{ subject: 3, allowed: [0, 1], most: 2 }, { subject: 2, allowed: [0], most: 1 }], { limits: [{ most: 1, wants: 0 }] });
  const limDraft = pairTablePick(lim, emptyTableDraft(lim), 0, 0)!;
  assert.deepEqual(pairTablePick(lim, limDraft, 1, 0), [[], [0]]);
  assert.equal(pairTablePick({ ...lim, shape: { ...lim.shape, limits: [{ candidates: [0], most: 1, wants: 0 }] } as Declare }, limDraft, 1, 0), null);
  assert.deepEqual(pairTablePick(lim, limDraft, 0, 1), [[0, 1], []]);
  // A blocker dropped on another attacker adds it while it has room, else moves there.
  assert.deepEqual(dropTablePairs(lim, tablePairing(lim, labels, null)!, limDraft, ['b-c'], 'h-b'), [[0, 1], []]);
  // Several creatures moved at once push out none already declared.
  const limPair = tablePairing(lim, labels, null)!;
  assert.equal(dropTablePairs(lim, limPair, limDraft, limPair.slots.map((slot) => slot.subject.handle!), 'h-a'), null);
  // A stack dropped where one may attack in all sends that one; with no such limit it may all go.
  const oneAttacks = { ...atk, shape: { ...atk.shape, limits: [{ most: 1, wants: 0 }] } } as Decision;
  assert.deepEqual([oneAttacks, atk].map((asked) => dropped(asked, atkPair, [], ['h-a', 'h-b'], 'seat:1')), [['h-a'], ['h-a', 'h-b']]);
  // The number chosen on a stack goes to the player clicked, or as many as may; the same click again takes them back.
  const packed = (asked: Decision, picks: TableDraft) => pairChoose(atkPair, asked, { picks, armed: 0, pack: ['h-a', 'h-b'] }, 'seat:1')?.picks;
  assert.deepEqual([packed(atk, [[], []]), packed(oneAttacks, [[], []]), packed(atk, [[2], [2]])], [[[2], [2]], [[2], []], [[], []]]);
  // From one player to another in one click, where the pack may attack both.
  const both = combat('attack', [{ subject: 0, allowed: [2, 3], most: 1 }, { subject: 1, allowed: [2, 3], most: 1 }]);
  assert.deepEqual(pairChoose(tablePairing(both, labels, null)!, both, { picks: [[2], [2]], armed: 0, pack: ['h-a'] }, 'b-c')?.picks, [[3], [2]]);
  // Another already declared there gives way, as to a single creature.
  assert.deepEqual(dropped(lim, limPair, limDraft, limPair.slots.map((slot) => slot.subject.handle!), 'h-a'), [limPair.slots[1]!.subject.handle]);
  assert.deepEqual(dropTablePairs(blk, blkPair, [[0]], ['b-c'], 'h-b'), [[1]]);
});

test('the next blocker clicked onto a pile of attackers takes one no one blocks, and a second goes on the blocked one only when that is clicked', () => {
  const handles = ['b-1', 'b-2', 'a-1', 'a-2', 'a-3'], row = (subject: number) => ({ subject, allowed: [2, 3, 4], most: 1, wants: 0, others: 0 });
  const asked = { reason: { reason: 'blockers' }, player: 0, token: 't-pile', candidates: handles.map((object) => ({ candidate: 'object', object })),
    shape: { shape: 'declare', act: 'block', rows: [row(0), row(1)], pairs: [], ends: [], limits: [] } } as unknown as Decision;
  const pairing = tablePairing(asked, handles.map((handle) => ({ handle, name: handle })), null)!;
  const cards = handles.map((id) => ({ id, face: { name: id }, stackKey: id.startsWith('a') ? 'attacker' : null }));
  const model = { battlefield: [[{ id: 'attackers', label: '', cards }]], hand: { cards: [] } } as unknown as Parameters<typeof withPairs>[0];
  const piles = (picks: TableDraft) => groupCards(withPairs(model, pairing, asked, picks).battlefield[0]![0]!.cards).slice(2);
  const block = (picks: TableDraft, blocker: string, at: number) =>
    pairChoose(pairing, asked, pairChoose(pairing, asked, { picks, armed: null }, blocker)!, piles(picks)[at]!.card.id)!.picks;
  const one = block(emptyTableDraft(asked), 'b-1', 0), counts = (picks: TableDraft) => piles(picks).map((pile) => [pile.ids.length, pile.card.marks?.[0]?.short]);
  assert.deepEqual([counts(one), counts(block(one, 'b-2', 0)), counts(block(one, 'b-2', 1))],
    [[[2, undefined], [1, 'Blocked']], [[1, undefined], [1, 'Blocked'], [1, 'Blocked']], [[2, undefined], [1, 'Blocked ×2']]]);
  // The right blocker blocked first: its copy still stands to the right, so the lines don't cross.
  // Three alike blockers in one pile count once, and an attacker on its own board is ordered too.
  const lane = (id: string, ids: string[], part = (_: string): string | null => null) => [[{ id, label: '', cards: ids.map((c) => ({ id: c, face: { name: c }, stackKey: id, stackPart: part(c) })) }]];
  const own = lane('creatures', ['b-1', 'b-2', 'b-3', 'b-4'], (id) => id === 'b-2' ? 'a-1' : 'a-2');
  const lines = [['b-2', 'a-1'], ['b-1', 'a-2'], ['b-3', 'a-2'], ['b-4', 'a-2']].map(([blocker, attacker]) => ({ blocker, attacker }));
  const foes = lane('attackers', ['a-1', 'a-2', 'a-3']), ids = (rows: { cards: readonly { id: string }[] }[][]) => rows[0]![0]!.cards.map(({ id }) => id);
  const uncrossed = (fight: object) => withUncrossed({ hand: { cards: [] }, blocks: lines, ...fight } as unknown as Parameters<typeof withPairs>[0]) as unknown as { battlefield: typeof foes; opponents: { battlefield: typeof foes }[] };
  assert.deepEqual([ids(uncrossed({ battlefield: [...foes, ...own] }).battlefield), ids(uncrossed({ battlefield: own, opponents: [{ cards: [], battlefield: foes }] }).opponents[0]!.battlefield)],
    [['a-2', 'a-1', 'a-3'], ['a-2', 'a-1', 'a-3']]);
});

// ---- Priority stops and yields ----

const FULL = STOP_PRESETS.full, STANDARD = STOP_PRESETS.standard, MINIMAL = STOP_PRESETS.minimal;

test('modes count repeats and exclude entwine; a required cost starts locked in the draft', () => {
  const choice = (allowed: number[], min: number, max: number, repeat = false) => ({ role: { role: 'choice' as const }, subject: null, allowed, min, max, repeat });
  const modes = (n: number) => Array.from({ length: n }, (_, i) => ({ candidate: 'modes', chosen_modes: [i] })) as unknown as Decision['candidates'];
  // Righteous Confluence: three picks, repeats allowed; counts step within core's bounds.
  const confluence = { reason: { reason: 'choose_modes' }, player: 0, token: 'm', candidates: modes(3), shape: { shape: 'pick', slots: [choice([0, 1, 2], 3, 3, true)], rules: [] } } as unknown as Decision;
  let draft = countTablePick(confluence, emptyTableDraft(confluence), { index: 0, slot: 0 }, 5);
  assert.deepEqual(draft, [[0, 0, 0]]);
  draft = countTablePick(confluence, countTablePick(confluence, draft, { index: 0, slot: 0 }, 2), { index: 2, slot: 0 }, 1);
  assert.deepEqual(tableAnswer(confluence, draft), { answer: 'pick', picks: [[0, 0, 2]] });
  assert.equal(tableProgress(confluence, draft), '3 of 3');
  // One Dozen Eyes: one mode or entwine, never both.
  const eyes = { ...confluence, candidates: [...modes(2), { candidate: 'modes', chosen_modes: [0, 1] }],
    shape: { shape: 'pick', slots: [choice([0, 1], 0, 1), choice([2], 0, 1)], rules: [{ rule: 'filled', slots: [0, 1], min: 1, max: 1 }] } } as unknown as Decision;
  assert.equal(admitsTablePick(eyes, [[], [2]], { index: 0, slot: 0 }), false);
  assert.equal(tableProgress(eyes, [[], [2]]), '1 of 1');
  // Collective Effort: one to three, so progress is not a requirement.
  assert.equal(tableProgress({ ...confluence, shape: { shape: 'pick', slots: [choice([0, 1, 2], 1, 3)], rules: [] } } as unknown as Decision, [[0, 2]]), '2 chosen');
  // A required alternative cost beside optional ones opens taken.
  const costs = { reason: { reason: 'additional_costs' }, player: 0, token: 'c', candidates: [], shape: { shape: 'pick', slots: [choice([0], 1, 1), choice([1, 2], 0, 2)], rules: [] } } as unknown as Decision;
  assert.deepEqual(openingTableDraft(costs), [[0], []]);
  // Sanwell: the one card of a pool that may be cast opens chosen; one of two doesn't.
  const pool = (...cards: string[]) => ({ ...costs, reason: { reason: 'optional_effect' }, candidates: [{ candidate: 'flag', flag: 'decline' }, ...cards.map((card) => ({ candidate: 'action', action: { action: 'cast', card } }))], shape: { shape: 'pick', slots: [choice([0, 1, 2], 1, 1)], rules: [] } }) as unknown as Decision;
  assert.deepEqual([openingTableDraft(pool('a'), 6), openingTableDraft(pool('a', 'b'), 6)], [[[1]], [[]]]);
});

test('keeping one of each type opens with a forced type taken; a click never changes it, and one card can fill both', () => {
  const kept = (allowed: number[]) => ({ role: { role: 'choice' as const }, subject: null, allowed, min: 1, max: 1, repeat: false });
  const request: Decision = { token: 'k', player: 0, reason: { reason: 'choose_for_each', member: 1, types: ['Artifact', 'Creature'] },
    candidates: labels.slice(0, 2).map(({ handle }) => ({ candidate: 'object', object: handle })), shape: { shape: 'pick', slots: [kept([0]), kept([0, 1])], rules: [] } };
  const context = { slots: [{ name: 'Artifact' }, { name: 'Creature' }] } as DecisionContext;
  const pick = tablePick(request, labels, context)!, opening = openingTableDraft(request);
  assert.deepEqual([opening, namedSlots(request, context)?.map(({ name }) => name)], [[[0], []], ['Artifact', 'Creature']]);
  const both = click(request, pick, opening, 'h-a')!;
  assert.deepEqual(tableAnswer(request, both), { answer: 'pick', picks: [[0], [0]] });
  // Giving the card back empties only the open slot; the other card has none to move.
  assert.deepEqual(click(request, pick, both, 'h-a'), opening);
  assert.equal(click(request, pick, both, 'h-b'), null);
  assert.deepEqual(chooseTablePick(request, both, pick.options.filter((option) => option.index === 1), 1), [[0], [1]]);
});

test('scry 3 in the library panel: one bottom pick, then core\'s follow-up order answered from the arrangement only on an exact match', () => {
  const objects = (...hs: string[]) => hs.map((object) => ({ candidate: 'object' as const, object }));
  const scry: Decision = { reason: { reason: 'library_partition', destination: 'bottom' }, player: 0, token: 's', candidates: objects('l1', 'l2', 'l3'),
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 0, max: 3, repeat: false }], rules: [] } };
  const layout = libraryLayout(scry, () => true, () => false, () => true)!;
  assert.ok(layout.mode === 'arrange');
  // Core's empty answer: everything on top, in looked order.
  assert.deepEqual(layout.start, { top: ['l1', 'l2', 'l3'], bottom: [] });
  const placed = { top: ['l3', 'l1'], bottom: ['l2'] };
  assert.deepEqual(tableAnswer(scry, layout.draft(placed)), { answer: 'pick', picks: [[1]] });
  const orderTop = (hs: string[]): Decision => ({ reason: { reason: 'order_library_top' }, player: 0, token: 'o', candidates: objects(...hs),
    shape: { shape: 'order', items: hs.map((_, i) => i), min: hs.length, max: hs.length } });
  assert.deepEqual(stagedOrder(orderTop(['l1', 'l3']), layout.staged(placed)), { answer: 'order', order: [1, 0] });
  assert.equal(stagedOrder(orderTop(['l1', 'l2']), layout.staged(placed)), null);
  // CR 401.7: an order that starts below the top (a merged God-Eternal Oketra) is no next draw.
  const deep = libraryLayout(orderTop(['l1', 'l2']), () => true, () => false, () => true, { depth: 3 } as never, undefined, undefined, fromTop)!;
  assert.ok(deep.mode === 'arrange');
  assert.deepEqual([deep.rows[0]!.label, deep.rows[0]!.first], ['Third from the top', 'Third from the top']);
});

test('Brainstorm with a large hand picks in the Gallery: the first click is the next draw, and a card given back moves the next one up', () => {
  const hand = (n: number): Decision => ({ reason: { reason: 'order_library_top' }, player: 0, token: 'b', candidates: Array.from({ length: n }, (_, i) => ({ candidate: 'object' as const, object: `h${i}` })),
    shape: { shape: 'order', items: Array.from({ length: n }, (_, i) => i), min: 2, max: 2 } });
  const of = (n: number) => { const layout = libraryLayout(hand(n), () => true, () => true, () => false)!; assert.ok(layout.mode === 'arrange'); return layout; };
  assert.equal(of(8).picks?.large, undefined);
  const { rows, start, draft, picks } = of(24), click = (from: LibraryPlacement, ...ids: string[]) => ids.reduce((at, id) => pickFromHand(rows, at, id) ?? at, from);
  assert.ok(picks?.large);
  const two = click(start, 'h7', 'h3', 'h5');
  assert.deepEqual([...pickedPlaces(rows[0]!, two)], [['h7', 'Next draw'], ['h3', 'Top 2']]);
  assert.deepEqual(tableAnswer(hand(24), draft(two)), { answer: 'order', order: [7, 3] });
  assert.deepEqual(tableAnswer(hand(24), draft(click(two, 'h7', 'h5'))), { answer: 'order', order: [3, 5] });
});

test('an offer to cast shows the cards core says it is over, never a guess, and leaves the table\'s own where they are', () => {
  const offer = (...cards: string[]) => ({ reason: { reason: 'optional_effect' }, candidates: [{ candidate: 'flag', flag: 'decline' }, ...cards.map((card) => ({ candidate: 'action', action: { action: 'cast', card } }))] }) as unknown as Decision;
  const pool = (cards: string[], among?: string[]) => castPool(offer(...cards), { ...among && { among } }, (id) => id.startsWith('hand'), () => true);
  assert.deepEqual([pool(['l2'], ['l1', 'l2']), pool([], ['l1', 'l2'])], [['l1', 'l2'], ['l1', 'l2']]);
  // Rishkar's Expertise with nothing castable: the viewer's hand stays in place, and no other hand opens.
  assert.deepEqual([pool([], ['hand1', 'hand2']), choiceNote(offer(), { prompt: 'Cast a card?', detail: 'You may cast a spell from your hand.', among: ['hand1', 'hand2'] })], [[], 'None of the cards can be played now. You may cast a spell from your hand.']);
  // A lone card is the bar's button, or shown when that button is missing.
  assert.deepEqual([pool(['x1'], ['x1']), pool([], ['x1'])], [[], ['x1']]);
  // Wishclaw Talisman: only what the opponent is for, not the cost or the search before it.
  const seats = { reason: { reason: 'optional_effect' }, candidates: [{ candidate: 'player', player: 1 }] } as unknown as Decision;
  const wish = '{1}, {T}, Remove a wish counter from this artifact: Search your library for a card, put it into your hand, then shuffle. An opponent gains control of this artifact. Activate only during your turn.';
  assert.equal(choiceNote(seats, { prompt: 'Choose an opponent', instruction: { source_block: 1, text: wish } }), 'An opponent gains control of this artifact.');
  // Dihada, Binder of Wills: what the cards left behind do.
  assert.equal(choiceNote({ reason: { reason: 'resolve_entity_choice' }, candidates: [] } as unknown as Decision, { prompt: 'Put a card into hand', detail: 'The rest: Put into the graveyard',
    instruction: { source_block: 1, text: '-3: Reveal the top four cards of your library. Create a Treasure token for each card put into your graveyard this way.' } }), 'The rest: Put into the graveyard. Create a Treasure token for each card put into your graveyard this way.');
});

test('a hybrid symbol stays open to either color until mana pays it', () => {
  const cost = { generic: '1', colored: ['R', 'R'] } as never, open = openHybrids([{ symbol: { colors: ['R', 'W'] }, half: 'R' }] as never);
  assert.deepEqual([openSymbols(cost, open).map(({ symbol }) => symbol), otherHalf(open, ['W']), otherHalf(open, ['G'])], [['1', 'R', 'R/W'], { at: 0, half: 'W' }, null]);
  // The printed red symbol is paid before the open one.
  assert.equal(owedHybrids(open, { generic: '0', colored: ['R'] } as never).length, 1);
  assert.deepEqual(openHybrids([{ symbol: { colors: ['R', 'pay_two_life'] }, half: 'R' }] as never), []);
  // Mana that pays nothing as it stands pays {2/W} as generic mana.
  const two = openHybrids([{ symbol: { colors: ['pay_two_generic', 'W'] }, half: 'W' }] as never);
  assert.deepEqual([otherHalf(two, ['G']), otherHalf(two, ['G'], true)], [null, { at: 0, half: 'pay_two_generic' }]);
});

test('a search of another player\'s library that finds nothing still shows it', () => {
  const none = { reason: { reason: 'search_library' }, candidates: [] } as unknown as Decision;
  const of = (owner: number) => emptySearch(none, { viewer: 0, objects: [...['a', 'b'].map((handle) => ({ handle, owner, zone: { zone: 'library' } })), { handle: 'top', owner: 0, zone: { zone: 'library' } }] }, () => true);
  assert.deepEqual([of(1), of(0)], [['a', 'b'], []]);
});

test('separating five revealed cards into two piles: all start in pile 2, and pile 1 is the pick', () => {
  const objects = ['r1', 'r2', 'r3', 'r4', 'r5'].map((object) => ({ candidate: 'object' as const, object }));
  const split: Decision = { reason: { reason: 'separate_piles' }, player: 1, token: 'f', candidates: objects,
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2, 3, 4], min: 0, max: 5, repeat: false }], rules: [] } };
  const layout = libraryLayout(split, () => true, () => false, () => true)!;
  assert.ok(layout.mode === 'arrange' && layout.piles);
  assert.deepEqual(layout.start, { pile1: [], pile2: ['r1', 'r2', 'r3', 'r4', 'r5'] });
  assert.deepEqual(tableAnswer(split, layout.draft({ pile1: ['r5', 'r1'], pile2: ['r2', 'r3', 'r4'] })), { answer: 'pick', picks: [[0, 4]] });
});

test('choosing a separated pile shows each pile\'s cards, an empty one too, and answers its option', () => {
  const take = { reason: { reason: 'choose_value', kind: 'instruction' }, player: 0, token: 't', candidates: [0, 1].map((index) => ({ candidate: 'instruction', index })),
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } } as unknown as Decision;
  const layout = (...piles: (string[] | undefined)[]) => libraryLayout(take, () => true, () => false, () => true, { submit: 'Put in hand', candidates: piles.map((objects) => ({ text: 'Hand', objects })) } as never);
  const choice = layout([], ['r1', 'r2'])!;
  assert.ok(choice.mode === 'choose');
  assert.deepEqual(choice.piles?.placement, { pile1: [], pile2: ['r1', 'r2'] });
  assert.deepEqual([[], ['pile1'], ['pile2']].map((chosen) => tableAnswer(take, choice.draft(chosen))), [[], [0], [1]].map((pick) => ({ answer: 'pick', picks: [pick] })));
  assert.equal(layout(undefined, ['r1']), null);
});

test('a small pick among cards in piles (Seed of Hope\'s milled cards) shows on the stage, offering only what core allows', () => {
  const seed = { reason: { reason: 'resolve_entity_choice' }, player: 0, token: 'p', candidates: [{ candidate: 'object', object: 'g1' }, { candidate: 'object', object: 'g2' }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [1], min: 0, max: 1, repeat: false }], rules: [] } } as unknown as Decision;
  const layout = libraryLayout(seed, () => true, () => false, () => true)!;
  assert.ok(layout.mode === 'choose');
  assert.deepEqual(layout.ids, ['g2']);
  assert.equal(libraryLayout(seed, () => true, () => false, (h) => h !== 'g1'), null);
  // Out of another player's revealed hand, the cards it may not take show too.
  const hand = libraryLayout(seed, () => true, () => false, () => true, null, () => ['g1', 'g2', 'g3'])!;
  assert.ok(hand.mode === 'choose');
  assert.deepEqual([hand.ids, [...hand.off!], hand.draft(['g2'])], [['g1', 'g2', 'g3'], ['g1', 'g3'], [[1]]]);
  // A look shows all it took in; five leave the stage for the Gallery.
  const look = (seen: string[]) => libraryLayout(seed, () => true, () => false, () => true, null, () => [], () => seen);
  assert.deepEqual([...(look(['g1', 'g2']) as unknown as { off: Set<string> }).off, look(['g1', 'g2', 'g3', 'g4', 'g5'])], ['g1', null]);
});

test('stop presets, yields and rules the client keeps, and what the host gets', () => {
  assert.equal(DEFAULT_STOPS, STANDARD);
  assert.equal(presetName(STANDARD), 'Standard');
  assert.equal(stopPreset(toggleStop(STANDARD, 'own', 'upkeep')), null);
  assert.equal(presetName(toggleStop(STANDARD, 'own', 'upkeep')), 'Custom');
  const key = { origin: 'intrinsic', oracle: 'o-tremors', index: 0 } as const;
  const rule = (whose: PassRule['whose']): PassRule => ({ key, name: 'Impact Tremors', whose, stopIfTargeted: true });
  assert.deepEqual(putRule(putRule([], rule('anyone')), rule('mine')), [rule('mine')]);
  // A standing answer is apart from the same trigger's passes, and kept, sent and read back beside them.
  const said: AnswerRule = { key, name: 'Impact Tremors', prompt: 'Draw?', yes: 'Draw', no: 'Skip draw', accept: true };
  assert.deepEqual(putRule(putRule([rule('anyone')], said), { ...said, accept: false }), [rule('anyone'), { ...said, accept: false }]);
  assert.deepEqual(dropRule([rule('anyone'), said], said), [rule('anyone')]);
  assert.deepEqual(parseRules([said, { ...said, yes: 1 }]), [said]);
  assert.deepEqual(hostPassStops(MINIMAL, [], [said], false).answers, [{ question: { key, prompt: 'Draw?', yes: 'Draw', no: 'Skip draw' }, accept: true }]);
  const yields = addYield(addYield([], { kind: 'turn', turn: 1 }), { kind: 'object', id: 's1', name: 'Card A', covers: ['s1'], at: 'd1' });
  assert.deepEqual(hostPassStops(MINIMAL, yields, [rule('mine')], true), { ...MINIMAL, full: true,
    yields: [{ until: { kind: 'turn', turn: 1 } }, { until: { kind: 'object', id: 's1', covers: ['s1'] }, at: 'd1' }],
    rules: [{ key, whose: 'mine', stop_if_targeted: true }] });
});

test('a yield passes the triggers aimed at the viewer that were there when it was chosen, and stops at new ones', () => {
  const entry = (handle: string, players: number[], objects: string[] = []) => ({ handle, spell: null, targets: [
    ...players.map((player) => ({ entity: 'player', player })), ...objects.map((c) => ({ entity: 'object', object: { announced: c, current: c, legal: true } })),
  ] }) as never;
  const held = { kind: 'stack', covers: ['s1', 's2'], seen: stackAims([entry('s1', [0], ['mine']), entry('s2', [2])]) } as const;
  const stops = (top: string, player: boolean, objects: string[] = []) => !sawAim(held, top, { player, objects }, 0);
  assert.deepEqual([stops('s1', true), stops('s1', true, ['mine'])], [false, false]);
  // A new one; one since aimed at the viewer; one since aimed at another of their permanents.
  assert.deepEqual([stops('s3', true), stops('s2', true), stops('s1', true, ['other'])], [true, true, true]);
  // The host gets the yield alone.
  assert.deepEqual(hostPassStops(MINIMAL, [held], [], false).yields, [{ until: { kind: 'stack', covers: ['s1', 's2'] } }]);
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
  const m: AbilityMute = { key: { origin: 'printed', oracle: 'o-vitu', index: 0 }, name: 'Vitu-Ghazi', label: 'Create tokens' };
  saveRules('1', 'g1', { every: [], game: [r], mutes: [m] }, false, storage);
  assert.deepEqual(loadRules('1', 'g1', storage), { every: [], game: [r], mutes: [m] });
  assert.deepEqual(loadRules('1', 'g2', storage), { every: [], game: [], mutes: [] });
  for (let i = 0; i < 10; i++) saveRules('1', `x${i}`, { every: [r], game: [r], mutes: [m] }, false, storage);
  assert.equal(Object.keys(JSON.parse(store.get(rulesKey('1'))!).games).length, 8, 'old games\' rules are dropped');
  saveRules('1', 'x9', { every: [r], game: [r], mutes: [m] }, true, storage);
  assert.deepEqual(loadRules('1', 'x9', storage), { every: [r], game: [], mutes: [] }, 'a game that ended drops its rules and mutes');
});

// ---- Payment advice and auto-pay ----

test('auto-pay starts only from advice for the open decision and ends when the host casts or hands it back; advice reads abort', async () => {
  type View = Observation['view'];
  const cost = { generic: '3', colored: ['G'] } satisfies Extract<Decision['shape'], { shape: 'pay' }>['cost'];
  const pool = (mana: Record<string, string>) => Object.entries(mana).map(([key, amount]) => ({ key, color: key as 'G', amount }));
  const view = (complete = false): View => ({ viewer: 0, stack: [{ handle: 'stack-1', spell: 'spell-1', controller: 0, cast_complete: complete, targets: [] }] }) as unknown as View;
  const stack = { anchor: 'stack', stack: 'stack-1' } as const, door = { anchor: 'object', object: 'door-1' } as const;
  const produce = (token: string, mana: Record<string, string>, objects = ['land-a', 'lotus'], anchor: PaymentAnchor = stack): Decision => ({
    player: 0, token, reason: { reason: 'mana', source: null },
    candidates: objects.map((object) => ({ candidate: 'action', action: { action: 'activate_mana', object } })),
    shape: { shape: 'pay', anchor, cost, pool: pool(mana), step: { step: 'produce', tap_payers: [], tapped: [], sources: objects.map((_, i) => ({ candidate: i, options: [] })), equivalent: false } },
  });
  const common = (token: string, revision = '7') => ({ protocol_version: 2, revision, token });
  const plan = (token: string, anchor: PaymentAnchor = stack): PaymentAdviceResponse => ({ ...common(token), advice: { kind: 'plan', anchor, taps: [], activations: [
    { source: 'land-a', option: 0, color: 'G' },
  ] } });
  const finish = (token: string): PaymentAdviceResponse => ({ ...common(token), advice: { kind: 'answer', anchor: stack, answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } } });

  const first = produce('t1', {});
  assert.equal(startAutoPay(plan('t0'), first, view(), '7'), null);
  assert.equal(startAutoPay(plan('t1'), first, view(), '8'), null);
  assert.equal(startAutoPay({ ...common('t1'), advice: { kind: 'none' } }, first, view(), '7'), null);
  assert.equal(startAutoPay('failed', first, view(), '7'), null);
  const run = startAutoPay(plan('t1'), first, view(), '7')!;
  assert.deepEqual([run.token, run.plan.map((step) => step.source)], ['t1', ['land-a']]);
  assert.equal(autoPayState(run, first, view()), 'running');
  assert.equal(autoPayState(run, { ...first, token: 't9', reason: { reason: 'priority' } }, view(true)), 'done');
  assert.deepEqual([view(), view(true)].map((v) => autoPayState(run, produce('t9', { G: '1' }), v)), ['stopped', 'done']);
  const resolving = startAutoPay(plan('t1'), first, view(true), '7')!, priority = { ...first, token: 't9', reason: { reason: 'priority' } } as Decision;
  assert.deepEqual([produce('t9', {}), priority].map((d) => autoPayState(resolving, d, view(true))), ['stopped', 'done']);
  // A special action's run has no entry: handed back is stopped, moved on is done.
  assert.equal(startAutoPay(plan('t1', door), first, view(), '7'), null);
  const unlock = startAutoPay(plan('t1', door), produce('t1', {}, undefined, door), view(), '7')!;
  assert.deepEqual([produce('t9', {}, undefined, door), priority].map((d) => autoPayState(unlock, d, view())), ['stopped', 'done']);
  assert.equal(adviceAt({ revision: '7', token: 't1', staged: '[]', advice: plan('t1') }, '8', 't1'), null);

  // Advice read cancellation & mismatch
  const signals: AbortSignal[] = [], results: AdviceRead[] = [];
  let resolve: (advice: PaymentAdviceResponse) => void = () => {};
  const cancel = loadAdvice((_req, signal) => { signals.push(signal); return new Promise((done) => { resolve = done; }); }, { revision: '7', token: 't1', staged: [] }, produce('t1', {}), (r) => results.push(r));
  cancel(); assert.equal(signals[0]!.aborted, true); resolve(finish('t1'));
  loadAdvice(async () => finish('t2'), { revision: '7', token: 't1', staged: [] }, produce('t1', {}), (r) => results.push(r));
  loadAdvice(async () => { throw new Error('unavailable'); }, { revision: '7', token: 't1', staged: [] }, produce('t1', {}), (r) => results.push(r));
  loadAdvice(async () => finish('t1'), { revision: '7', token: 't1', staged: [] }, produce('t1', {}), (r) => results.push(r));
  await new Promise((done) => setTimeout(done, 0));
  assert.deepEqual(results.map((r) => r.advice), ['failed', 'failed', finish('t1')]);

  // Click-to-pay sources & formatting
  const sources = paymentSources(produce('t1', {}, ['land-a', 'lotus']))!;
  assert.deepEqual(sources.map((s) => [s.index, s.handle]), [[0, 'land-a'], [1, 'lotus']]);
  assert.deepEqual(paymentAnchor(first, view(true)), stack);
  assert.equal(costText({ ...cost, parts: [{ amount: '2', by: { from: 'snow' } }] }), '{3}{S}{S}{G}');
  assert.equal(costText({ ...cost, parts: [{ amount: '1000000000', by: { colors: ['B'] } }] }), '{3}{1000000000}{G}');
  assert.equal(poolText(pool({ G: '9007199254740993' })), '9007199254740993 G');
});

test('a source used several times keeps its later uses after core asks which creature the first takes', () => {
  const use = (handle: string) => productions({ handle, options: [{ outputs: [['B']], reversible: false }] } as never, handle)[0]!;
  const altar = use('altar'), swamp = use('swamp');
  const paid = (source: string, pays: object | 'generic') => ({ color: 'B', amount: '1', from: { from: 'step', source }, pays }) as never;
  const rows = [paid('altar', { color: 'B' }), paid('altar', 'generic'), paid('altar', 'generic'), paid('swamp', 'generic')];
  // One creature sacrificed: one black mana is new, and it pays the black symbol the Altar was picked for.
  assert.deepEqual(spentUses([altar, altar, altar, swamp], rows, [], [{ key: 'B', color: 'B', amount: '1' }] as never, () => true, 'altar'),
    [[{ key: 'B', amount: '1', pays: { use: 'part', part: { color: 'B' } } }], null, null, null]);
});

test('the log says once each time a person’s seat changes hands, also on a page opened after it', () => {
  const said = new Set<string>();
  const tell = (person: object, more: object = {}, known = new Map<number, number>()) => seatLines((key) => said.has(key), { at: 0, people: [{ seat: 1, online: false, ...person }], ...more }, 0, known)
    .map((line) => { said.add(line.key); return [line.player, line.parts.join('')]; });
  assert.deepEqual([tell({}), tell({ played_by: 'passive', changes: 1 }), tell({ played_by: 'passive', changes: 1 }), tell({ changes: 2 }), tell({ changes: 2 })],
    [[], [[1, 'Is away: the table passes for them']], [], [[1, 'Is back']], []]);
  assert.deepEqual([tell({ played_by: 'bot', changes: 3, gone: true }), tell({ changes: 8 })], [[[1, 'Left the game: a bot plays on']], []]);
  // Passed for and back between two reads of this page.
  assert.deepEqual(tell({ changes: 10 }, {}, new Map([[1, 8]])), [[1, 'Was away for a moment and is back']]);
  const back = { back: { from: 'passive', id: 'a' } };
  assert.deepEqual([tell({}, back), tell({}, back)], [[[0, 'Came back: the table had passed for you']], []]);
});

test('between people the table waits for people only, each on a clock that a late fact never sets back', () => {
  const company = { at: 100_000, people: [{ seat: 1, online: true, waited_ms: 42_000 }, { seat: 2, online: false }] };
  const base = { viewer: 0, priority: null, setup: null, choosing: null, turn: { step: 'upkeep' }, combat: [], objects: [], effects: [] };
  const seats = (more: object) => waitedFor({ ...base, ...more } as unknown as Observation['view'], company).map((person) => person.seat);
  const setup = (chooser: number) => ({ setup: { players: [] }, choosing: { chooser, member: chooser } });
  assert.deepEqual([seats({ priority: 1 }), seats({ priority: 3 }), seats({ priority: 0 }), seats({ choosing: { chooser: 2, member: 2 } })], [[1], [], [], [2]]);
  // Opening hands are asked one person at a time.
  assert.deepEqual([seats(setup(0)), seats(setup(1)), seats(setup(3))], [[], [1], []]);
  // Nor for someone the table passes for or a bot plays for.
  assert.deepEqual(waitedFor({ ...base, priority: 1 } as unknown as Observation['view'], { at: 0, people: [{ ...company.people[0]!, played_by: 'passive' }] }), []);
  const maya = company.people[0]!;
  // Opened in the middle of a wait, the page takes the site's word; it saw a later decision open itself.
  const opened = waitClock(undefined, 'a', maya, 100_000, 100_100, true);
  assert.equal(opened.start, 58_000);
  // That first word was about the decision before.
  assert.equal(waitClock(opened, 'a', { ...maya, waited_ms: 12_000 }, 112_000, 112_000, true).start, 100_000);
  const seen = waitClock(undefined, 'b', maya, 100_000, 99_000, false);
  assert.deepEqual([seen.start, waitClock(seen, 'b', maya, 105_000, 105_000, false).start], [99_000, 99_000]);
  assert.equal(waitClock({ ...seen, start: 120_000 }, 'b', maya, 150_000, 150_000, false).start, 108_000);
  // Going on after a pause, the page finds the decision the game stood at open; one that came meanwhile it saw open itself.
  const stood = openedAt(openedAt(undefined, 'a', company), 'b', { ...company, people: [] });
  assert.deepEqual([stood, openedAt(stood, 'c', { ...company, people: [] }), openedAt(stood, 'b', company)].map(({ cursor }) => cursor), ['b', 'b', 'b']);
  // One used card of an opening hand is the one confirmation.
  const used = (more: object) => usedOpeningHand({ ...base, ...more } as unknown as Observation['view']);
  assert.deepEqual([used({}), used({ objects: [{ zone: { zone: 'battlefield' }, controller: 1 }] }), used({ objects: [{ zone: { zone: 'battlefield' }, controller: 0 }] }),
    used({ effects: [{ kind: 'delayed_trigger', origin: { controller: 0 } }] })], [false, false, true, true]);
});

test('a filter land announces its only payable hybrid half without asking, and a copied spell retarget omits the copying ability text', () => {
  const gate = productions({ handle: 'gate', options: [{ outputs: [['U', 'U']], hybrid: [{ colors: ['W', 'U'] }], reversible: true }] } as never, 'Mystic Gate')[0]!;
  const onlyBlue = announce(gate, c => c === 'U');
  assert.deepEqual([onlyBlue.ask, onlyBlue.p.plan.hybrid], [null, ['U']]);
  assert.deepEqual(announce(gate, c => c === 'W' || c === 'U').ask?.colors, ['W', 'U']);
  const retarget = { reason: { reason: 'resolve_entity_choice' }, candidates: [] } as unknown as Decision;
  assert.equal(choiceNote(retarget, { prompt: "Choose a new target · was Oona", detail: null, slots: [{ name: 'target', original: { name: 'Oona' }, empty: true }],
    instruction: { source_block: 1, text: 'Conspire (As you cast this spell, you may tap two untapped creatures you control that share a color with it. When you do, copy it and you may choose a new target for the copy.)' } } as never), null);
});
