import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision } from '@multiverse/game-server-sdk';
import { bindingKey, candidateOption, completeDecision, decisionSurface, emptyDraft, type DecisionRequest } from '../web/src/decisions/controls.ts';
import { idlePicks, type TablePick } from '../web/src/decisions/table-choice.ts';
import { parseQuantity } from '../web/src/decisions/quantity.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../web/src/session/live-decision.ts';

// All requests in this file are synthetic structural samples. They contain no
// source/card facts and prove no hosted-profile reachability or semantic legality.
const words = { name: 'Synthetic', prompt: 'Choose' };
const base = { player: 0, token: 'synthetic-token' };
const structuredBase = {
  token: 'original',
  player: 0,
  candidates: [
    { candidate: 'object', object: 'a' },
    { candidate: 'object', object: 'b' },
    { candidate: 'player', player: 1 },
  ],
} satisfies Partial<Decision>;
const completeValues = (d: Decision, values: [string, string][]) => completeDecision(d, [], { ...emptyDraft, values });
const labels = Object.freeze([{ handle: 'copy-a', name: 'Same label' }, { handle: 'copy-b', name: 'Same label' }]);

test('decision binding and live intent fence origin, match, seat, token, incarnation and revision', () => {
  const draft: LiveDecisionDraft = {
    context: { binding: { origin: 'http://127.0.0.1:18741', match: 'a1', seat: '0', engineBuild: 'engine', serverBuild: 'server', protocol: 'schema' }, incarnation: 7, revision: '9007199254740993', token: 'decision' },
    request: { reason: { reason: 'discard' }, token: 'decision', player: 0, candidates: [{ candidate: 'object', object: 'a' }], shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } },
  };
  const binding = liveDecisionBinding(draft);
  assert.ok(binding);
  assert.equal(bindingKey({ ...binding }), bindingKey(binding));
  const intent = originalDecisionIntent(draft, { binding, response: { answer: 'pick', picks: [[0]] } });
  assert.ok(intent);
  assert.equal(intent.context, draft.context);
  assert.equal(intent.context.revision, '9007199254740993');
  for (const patch of [{ origin: 'http://127.0.0.1:9' }, { match: 'b1' }, { seat: 1 }, { incarnation: 8 }, { revision: '9007199254740994' }, { token: 'next' }]) {
    assert.notEqual(bindingKey({ ...binding, ...patch }), bindingKey(binding));
    assert.equal(originalDecisionIntent(draft, { binding: { ...binding, ...patch }, response: { answer: 'pick', picks: [[0]] } }), null);
  }
  assert.equal(liveDecisionBinding({ ...draft, request: { ...draft.request, token: 'next' } }), null);
  assert.equal(liveDecisionBinding({ ...draft, request: { ...draft.request, player: 1 } }), null);
});
test('number and quantity syntax preserve canonical values beyond Number precision', () => {
  const d: DecisionRequest = { ...base, reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '2', max: '9007199254740993' } };
  assert.deepEqual(completeDecision(d, [], { ...emptyDraft, quantity: '9007199254740993' }), { answer: 'number', value: '9007199254740993' });
  for (const value of ['', '0', '-1', '01', '1e20', '9007199254740994']) assert.equal(completeDecision(d, [], { ...emptyDraft, quantity: value }), null);
  assert.equal(parseQuantity('9007199254740993', 20), 9007199254740993n);
  assert.equal(parseQuantity('0', 20), 0n);
  for (const text of ['', '-1', '+1', '01', '1.0', '1e4', ' 1', '1 ', '1\n', '1\r', '1\r\n', '١', '1000']) {
    assert.equal(parseQuantity(text, 3), null, text);
  }
});
test('decision surface labels replacements, sources, stack items, modes, costs, triggers and back-face actions without guessing', () => {
  // Replacement choices
  const replacement: DecisionRequest = {
    ...base, reason: { reason: 'replacement', affected: { entity: 'player', player: 0 } },
    candidates: [{ candidate: 'replacement', choice: { kind: 'effect', effect: 'copying', source: 'copy-a' } }, { candidate: 'replacement', choice: { kind: 'damage', effect: 'shield', damage: 'hit' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [1, 0], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const repCtx = { ...words, candidates: [{ text: 'Synthetic replacement text', source: { kind: 'effect' as const, oracle_id: 'synthetic', object: 'copy-a', text: 'Synthetic replacement text' } }, { text: 'Prevent damage to player 1' }] };
  const repSurface = decisionSurface(replacement, labels, repCtx);
  assert.ok(repSurface.status === 'supported' && repSurface.control.kind === 'choice');
  assert.deepEqual(repSurface.control.options.map(({ id, label, detail, object }) => [id, label, detail, object ?? null]),
    [['1', 'Prevent damage to player 1', '', null], ['0', 'Synthetic replacement text', 'Synthetic replacement text', 'copy-a']]);
  // Phantasmal Image's copy choice: core names the object by text alone, so no handle reaches the stage's line.
  const copy = decisionSurface({ ...replacement, candidates: [{ candidate: 'object', object: 'copy-a' }], shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } }, labels, { ...words, candidates: [{ text: 'Same label', verb: 'Copy', ordinal: 1 }] });
  assert.ok(copy.status === 'supported' && copy.control.kind === 'choice');
  assert.deepEqual(copy.control.options.map(({ detail, object }) => [detail, object]), [['', 'copy-a']]);
  assert.deepEqual(completeDecision(replacement, labels, { ...emptyDraft, selected: ['1'] }, repCtx), { answer: 'pick', picks: [[1]] });

  // Twin triggers that saw different defenders each name theirs.
  const twin = (player: number) => ({ text: 'Twin', source: { kind: 'triggered' as const, ability: 0, oracle_id: 'synthetic', object: 'copy-a', text: 'Trigger' }, event_reads: [{ kind: 'player' as const, label: 'Defending player', player, role: 'defending_player' as const }] });
  assert.deepEqual([0, 1].map((i) => candidateOption(replacement, labels, { ...words, candidates: [twin(1), twin(2)] }, i).detail), ['Defending player: Seat 2 · Trigger', 'Defending player: Seat 3 · Trigger']);
  // What a trigger saw starts its line with a capital; its own source, named already, is left out, and an amount is said.
  const saw = (object: string) => ({ ...twin(1), source: { ...twin(1).source, object }, event_reads: [{ kind: 'object' as const, label: 'It', object: 'copy-a', saw: 'saw {} enter' }, { kind: 'amount', amount: '3' }] });
  assert.deepEqual(['src', 'copy-a'].map((object) => candidateOption(replacement, labels, { ...words, candidates: [saw(object)] } as never, 0).detail), ['Amount: 3 · Saw Same label enter: Trigger', 'Amount: 3 · Trigger']);
  const died = ['gone', 'copy-a'].map((object, i) => ({ kind: 'object' as const, label: 'Died', object, saw: 'saw {} die', role: ['subject', 'zone_change_successor'][i] }));
  const diedWas = (...was: (object | null)[]) => candidateOption(replacement, labels, { ...words, candidates: [{ ...twin(1), source: { ...twin(1).source, object: 'src' }, event_reads: died.map((read, i) => ({ ...read, was: was[i] })) }] } as never, 0).detail;
  // CR 608.2h: a creature that left goes by its last name and size, once, though the card it became is named or left too.
  const bear = (size: string) => ({ name: 'Bear', power: size, toughness: size });
  assert.deepEqual([diedWas(), diedWas(bear('2')), diedWas(bear('5'), { name: 'Card' }), diedWas(null, { name: 'Card' })], ['Saw Same label die: Trigger', 'Saw Bear (2/2) die: Trigger', 'Saw Bear (5/5) die: Trigger', 'Saw Card die: Trigger']);

  // Number source + stack candidate labeling
  const num: DecisionRequest = { ...base, reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '0', max: null } };
  const numSrc = { kind: 'spell' as const, oracle_id: 'synthetic', text: 'Synthetic source text', object: 'copy-a' };
  const named = decisionSurface(num, labels, { ...words, source: numSrc });
  assert.ok(named.status === 'supported' && named.control.kind === 'quantity');
  assert.deepEqual(named.control.subject, { id: 'source', label: 'Same label', detail: 'Synthetic source text', object: 'copy-a', oracle: 'synthetic' });
  const unnamed = decisionSurface(num, [], { ...words, source: { ...numSrc, object: null } });
  assert.ok(unnamed.status === 'supported' && unnamed.control.kind === 'quantity');
  assert.deepEqual(unnamed.control.subject, { id: 'source', label: words.name, detail: '', oracle: 'synthetic' });
  assert.ok(decisionSurface(num, labels, null).status === 'supported');

  const stackDist: DecisionRequest = { ...base, reason: { reason: 'targets', specs: [] } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'stack', stack: 'copy-b' }, { candidate: 'stack', stack: 'h-unknown' }, { candidate: 'player', player: 1 }],
    shape: { shape: 'distribute', buckets: [{ candidate: 0, min: '0', max: '2' }, { candidate: 1, min: '0', max: '2' }, { candidate: 2, min: '0', max: '2' }], gates: [], total: '2', default_amounts: ['2', '0', '0'] } as unknown as DecisionRequest['shape'] };
  const dist = decisionSurface(stackDist, labels, { ...words, candidates: [{ text: 'Spell' }, { text: 'Ability on the stack' }, { text: 'Player' }] });
  assert.ok(dist.status === 'supported' && dist.control.kind === 'quantities');
  assert.deepEqual(dist.control.fields.map(f => [f.label, f.object ?? null]), [['Spell', 'copy-b'], ['Ability on the stack', 'h-unknown'], ['Player', null]]);

  // Trigger order with same-label source objects and departed printed source
  const triggered = (object: string | null) => ({ kind: 'triggered' as const, oracle_id: 'synthetic-oracle', object, text: 'Synthetic trigger text' });
  const triggers: DecisionRequest = { ...base, reason: { reason: 'order_triggers' } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }, { candidate: 'trigger', trigger: 't-3' }],
    shape: { shape: 'order', items: [0, 1, 2], min: 3, max: 3 } as unknown as DecisionRequest['shape'] };
  const trigCtx = { ...words, candidates: [{ text: 'Synthetic trigger text', source: triggered('copy-a') }, { text: 'Synthetic trigger text', source: triggered('copy-b') }, { text: 'Synthetic trigger text', source: triggered(null) }] };
  const trigSurface = decisionSurface(triggers, [...labels, { oracle_id: 'synthetic-oracle', name: 'Printed name' }], trigCtx);
  assert.ok(trigSurface.status === 'supported' && trigSurface.control.kind === 'selection' && trigSurface.control.ordered);
  assert.deepEqual(trigSurface.control.options.map(o => [o.label, o.detail, o.object ?? null, o.oracle ?? null]), [
    ['Synthetic trigger text', 'Synthetic trigger text', 'copy-a', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Synthetic trigger text', 'copy-b', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Synthetic trigger text', null, 'synthetic-oracle'],
  ]);

  // Mana abilities, additional costs, modes, cost order, back-face priority
  const costs: DecisionRequest = { ...base, reason: { reason: 'additional_costs' } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'cast_option', option: 0, label: 'Synthetic cost text', mana: { generic: '0', colored: [] }, source: 'copy-a' }, { candidate: 'mana_ability', ability: { ability: 'printed', index: 0 } }, { candidate: 'cast_option', option: 1, label: 'Gift a card', player: 2 }] as unknown as DecisionRequest['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] } };
  const costSurface = decisionSurface(costs, labels, { ...words, candidates: [
    { text: 'Synthetic cost text', source: { kind: 'spell' as const, oracle_id: 'o', object: 'copy-a', text: 'Synthetic cost text' } },
    { text: 'Synthetic mana text', source: { kind: 'mana_ability' as const, oracle_id: 'o', object: 'copy-b', text: 'Synthetic mana text' } },
    { text: 'Gift a card' },
  ] });
  assert.ok(costSurface.status === 'supported' && costSurface.control.kind === 'choice');
  assert.deepEqual(costSurface.control.options.map(o => [o.label, o.detail, o.object, o.bare]), [['Synthetic cost text (Same label)', 'Synthetic cost text', 'copy-a', 'Synthetic cost text (Same label)'], ['Synthetic mana text', 'Synthetic mana text', 'copy-b', undefined], ['Promise Seat 3 a card', 'Gift a card', undefined, 'Promise Seat 3 a card']]);

  const costOrder: Decision = { ...structuredBase, reason: { reason: 'order_costs' },
    candidates: [{ candidate: 'cost_term', order: [0, 1] }, { candidate: 'cost_term', order: [1, 0] }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const orderCtx = { ...words, candidates: [{ text: 'Tap, then sacrifice' }, { text: 'Sacrifice, then tap' }] };
  const orderSurface = decisionSurface(costOrder, [], orderCtx);
  assert.ok(orderSurface.status === 'supported' && orderSurface.control.kind === 'choice');
  assert.deepEqual(orderSurface.control.options.map(({ label }) => label), ['Tap, then sacrifice', 'Sacrifice, then tap']);
  assert.deepEqual(completeDecision(costOrder, [], { ...emptyDraft, selected: ['1'] }, orderCtx), { answer: 'pick', picks: [[1]] });

  const backFace: Decision = { token: 'original', player: 0, reason: { reason: 'priority' },
    candidates: [{ candidate: 'action', action: { action: 'cast_back_face', card: 'h1' } }, { candidate: 'action', action: { action: 'play_land_back_face', object: 'h2' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const graveyard: Decision = { ...backFace, candidates: [
    { candidate: 'action', action: { action: 'cast', card: 'g1' } },
    { candidate: 'action', action: { action: 'cast_granted', card: 'g2', face: 'front' } },
  ] };
  const offers = decisionSurface(graveyard, [{ oracle_id: 'self', name: 'Aura' }, { oracle_id: 'grant', name: 'Wizard' }], { ...words, candidates: [
    { text: 'Cast Aura', source: { kind: 'spell', oracle_id: 'self', text: '' }, permission_oracle_id: 'self', mana: { generic: '1', colored: ['B'] }, terms: ['Pay 3 life', 'Discard a card'] },
    { text: 'Flashback', ordinal: 1, permission_oracle_id: 'grant', mana: { generic: '1', colored: ['U'] } },
  ] });
  assert.ok(offers.status === 'supported' && offers.control.kind === 'choice');
  assert.deepEqual(offers.control.options.map((o) => o.label), ['Cast Aura {1}{B} · Pay 3 life, Discard a card', 'Flashback (Wizard) {1}{U}']);
  // CR 607.2a: a borrowed ability names the card it is printed on.
  const lent = decisionSurface({ ...backFace, candidates: [{ candidate: 'action', action: { action: 'activate_ability', object: 'i', ability: { ability: 'granted',
    grant: { grant: 'borrowed', grantor: 'i', via: 'x', member: 'x', effect: null, change: 0, static_ability: 0, position: { kind: 'activated', index: 0 } } } } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } },
  [{ handle: 'x', name: 'Hounds' }], { ...words, candidates: [{ text: 'Give +2/+2' }] });
  assert.ok(lent.status === 'supported' && lent.control.kind === 'choice');
  assert.deepEqual(lent.control.options.map((o) => o.label), ['Give +2/+2 (Hounds)']);
  const bfLabels = [{ handle: 'h1', name: 'Front Spell' }, { handle: 'h2', name: 'Front Land' }];
  const bfCtx = { ...words, candidates: [{ text: 'Cast Back Spell' }, { text: 'Play Back Land' }] };
  const bfSurface = decisionSurface(backFace, bfLabels, bfCtx);
  assert.ok(bfSurface.status === 'supported' && bfSurface.control.kind === 'choice');
  assert.deepEqual(bfSurface.control.options.map(({ label, detail }) => [label, detail]), [['Cast Back Spell', ''], ['Play Back Land', '']]);
  assert.deepEqual(completeDecision(backFace, bfLabels, { ...emptyDraft, selected: ['0'] }, bfCtx), { answer: 'pick', picks: [[0]] });
});
test('distribute and payment preserve exact quantities, bounds and finish policies', () => {
  const dist: Decision = {
    ...structuredBase, reason: { reason: 'combat_damage', source: 'a', power: '5' },
    shape: { shape: 'distribute', total: '5', default_amounts: ['3', '2'], buckets: [{ candidate: 1, min: '1', max: '5' }, { candidate: 2, min: '0', max: '4' }], gates: [{ bucket: 1, requires: [[0, '3']] }] },
  };
  for (const [a, b] of [['3', '1'], ['6', '0'], ['0', '5']]) assert.equal(completeValues(dist, [['0', a!], ['1', b!]]), null);
  assert.deepEqual(completeValues(dist, [['0', '3'], ['1', '2']]), { answer: 'distribute', amounts: ['3', '2'] });

  const cost = { generic: '9007199254740993', colored: ['U' as const] };
  const pool = [{ key: 'U', color: 'U' as const, amount: '2' }, { key: 'C', color: 'C' as const, amount: '9007199254740994' }];
  const pay: Decision = { ...structuredBase, reason: { reason: 'mana', source: null }, shape: { shape: 'pay', cost, pool, step: { step: 'produce', tap_payers: [], tapped: [], sources: [{ candidate: 1, options: [] }], equivalent: false } } };
  for (const [id, expected] of [['1', { step: 'activate', source: 1 }], ['finish', { step: 'finish', undo_on_failure: false }], ['finish-undo', { step: 'finish', undo_on_failure: true }]] as const) {
    assert.deepEqual(completeDecision(pay, [], { ...emptyDraft, selected: [id] }), { answer: 'pay', pay: expected });
  }
  assert.equal(completeDecision(pay, [], { ...emptyDraft, selected: ['2'] }), null);
  const declaration = { ...words, production: { activate: 'Activate', finish: 'Redeclare', exit: true } };
  assert.equal(completeDecision(pay, [], { ...emptyDraft, selected: ['finish'] }, declaration), null);
  assert.deepEqual(completeDecision(pay, [], { ...emptyDraft, selected: ['finish-undo'] }, declaration),
    { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } });
  const spend: Decision = { ...pay, shape: { shape: 'pay', cost, pool, step: { step: 'spend' } } };
  assert.deepEqual(completeValues(spend, [['U', '1'], ['C', '9007199254740993']]), { answer: 'pay', pay: { step: 'spend', units: [{ group: 0, amount: '1' }, { group: 1, amount: '9007199254740993' }] } });
  assert.equal(completeValues(spend, [['U', '0'], ['C', '9007199254740994']]), null);
  // CR 106.6: mana with a rule pays alongside mana without one.
  const unit = { key: 'U#0', color: 'U' as const, amount: '1', rule: { key: '0', label: 'Spend only to pay costs while an effect resolves', short_label: 'for costs while resolving' } };
  const restricted: Decision = { ...pay, shape: { shape: 'pay', cost: { generic: '1', colored: ['U'] }, pool: [{ key: 'C', color: 'C', amount: '1' }, unit], step: { step: 'spend' } } };
  assert.deepEqual(completeValues(restricted, [['C', '1'], ['U#0', '1']]), { answer: 'pay', pay: { step: 'spend', units: [{ group: 0, amount: '1' }, { group: 1, amount: '1' }] } });
});

test('colours, basic land types and seats read by name', () => {
  const pick: Decision = { ...base, reason: { reason: 'mana_color', source: null }, candidates: [{ candidate: 'color', color: 'G' }, { candidate: 'player', player: 1 }, { candidate: 'land_type', kind: 'Island' }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1, 2], min: 1, max: 1, repeat: false }], rules: [] } };
  const surface = decisionSurface(pick, [{ handle: 'seat:1', name: 'Ana' }], { ...words, candidates: [{ text: 'Green' }, { text: 'Player 2' }, { text: 'Island' }] });
  assert.ok(surface.status === 'supported' && surface.control.kind === 'choice');
  assert.deepEqual(surface.control.options.map(o => [o.label, o.color ?? null]), [['Green', 'G'], ['Ana', null], ['Island', 'U']]);
});

test('an untap choice stops advertising untapped cards unless nothing is tapped', () => {
  const pick = { options: ['a', 'b'].map((handle, index) => ({ index, handle, label: handle })) } as unknown as TablePick;
  const idle = (fate: 'untapped' | 'destroyed', ...tapped: string[]) => [...idlePicks(pick, fate, (handle) => tapped.includes(handle))];
  assert.deepEqual([idle('untapped', 'a'), idle('untapped'), idle('destroyed', 'a')], [['b'], [], []]);
});
