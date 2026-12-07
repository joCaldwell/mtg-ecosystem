import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision } from '@multiverse/game-server-sdk';
import { bindingKey, completeDecision, triggerSaw, decisionSurface, draftError, emptyDraft, reconcileDraft, reorderDraft, toggleDraft, type DecisionRequest, type LocalControl } from '../web/src/decisions/controls.ts';
import { parseQuantity } from '../web/src/decisions/quantity.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../web/src/session/live-decision.ts';

// All requests in this file are synthetic structural samples. They contain no
// source/card facts and prove no hosted-profile reachability or semantic legality.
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
const select: LocalControl = { shape: { shape: 'order', items: [0, 1], min: 2, max: 2 }, kind: 'selection', title: 'Structural', description: '', minimum: 2, maximum: 2, ordered: true, options: labels.map(value => ({ id: value.handle, label: value.name, detail: value.handle })) };

test('decision binding and live intent fence origin, match, seat, token, incarnation and revision', () => {
  const draft: LiveDecisionDraft = {
    context: { binding: { origin: 'http://127.0.0.1:18741', match: 'a1', seat: '0', engineBuild: 'engine', serverBuild: 'server', catalog: 'catalog', protocol: 'schema' }, incarnation: 7, revision: '9007199254740993', token: 'decision' },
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

test('explicit membership, count, same-label identity and ordering preserve immutable intent', () => {
  assert.equal(toggleDraft(select, emptyDraft, 'foreign'), emptyDraft);
  const first = toggleDraft(select, emptyDraft, 'copy-a');
  assert.equal(draftError(select, first), 'Choose 2 item(s).');
  const both = toggleDraft(select, first, 'copy-b');
  Object.freeze(both.selected); Object.freeze(both);
  assert.equal(draftError(select, both), null);
  assert.deepEqual(reorderDraft(both, 'copy-b', -1).selected, ['copy-b', 'copy-a']);
  assert.deepEqual(both.selected, ['copy-a', 'copy-b']);
  assert.equal(reorderDraft(both, 'foreign', 1), both);
  assert.equal(reorderDraft(both, 'copy-a', -1), both);
  assert.match(draftError(select, { ...both, selected: ['copy-a', 'copy-a'] })!, /no longer/);
  assert.match(draftError({ ...select, options: [select.options[0]!, select.options[0]!] }, first)!, /ambiguous/);
  assert.match(draftError({ ...select, maximum: Number.MAX_SAFE_INTEGER + 1 }, both)!, /count/);
  const replacement = { ...select, options: [{ id: 'copy-new', label: 'Same label', detail: '' }, select.options[1]!] };
  assert.deepEqual(reconcileDraft(both, replacement).selected, ['copy-b']);
});

test('indexed pick, order, and unsupported combat_distribute decode and validate cleanly', () => {
  const decision: DecisionRequest = { ...base, reason: { reason: 'opening_hand', mulligans_taken: 0, bottom_if_mulligan: 0 }, candidates: [{ candidate: 'flag', flag: 'keep' }, { candidate: 'flag', flag: 'mulligan' }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [1, 0], min: 1, max: 1, repeat: false }], rules: [] } };
  assert.equal(completeDecision(decision, [], emptyDraft), null);
  assert.deepEqual(completeDecision(decision, [], { ...emptyDraft, selected: ['1'] }), { answer: 'pick', picks: [[1]] });
  assert.equal(completeDecision(decision, [], { ...emptyDraft, selected: ['5'] }), null);
  const order: DecisionRequest = { ...decision, shape: { shape: 'order', items: [0, 1], min: 2, max: 2 } };
  assert.deepEqual(completeDecision(order, [], { ...emptyDraft, selected: ['1', '0'] }), { answer: 'order', order: [1, 0] });
  assert.equal(completeDecision(order, [], { ...emptyDraft, selected: ['0', '0'] }), null);
  const combatDist: DecisionRequest = { ...base, reason: { reason: 'combat_damage', source: 'attacker', power: '2' }, candidates: [], shape: { shape: 'combat_distribute', groups: [], lethal: [] } };
  assert.equal(decisionSurface(combatDist, []).status, 'unsupported');
  assert.equal(completeDecision(combatDist, [], emptyDraft), null);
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

test('counter removal offers the source and accepts zero through its payable balance', () => {
  const d: DecisionRequest = {
    ...base, reason: { reason: 'counter_removal_cost', source: 'copy-a', counter: { counter: 'named', name: 'charge' } },
    candidates: [], shape: { shape: 'number', min: '0', max: '3' },
  };
  const context = { source: { kind: 'activated' as const, oracle_id: 'synthetic', object: 'copy-a', text: 'Remove charge counters' } };
  const display = decisionSurface(d, labels, context);
  assert.ok(display.status === 'supported' && display.control.kind === 'quantity');
  assert.deepEqual(display.control.subject, { id: 'source', label: 'Same label', detail: 'Remove charge counters', object: 'copy-a', oracle: 'synthetic' });
  for (const value of ['0', '3']) {
    assert.deepEqual(completeDecision(d, labels, { ...emptyDraft, quantity: value }, context), { answer: 'number', value });
  }
  assert.equal(completeDecision(d, labels, { ...emptyDraft, quantity: '4' }, context), null);
});

test('decision surface labels replacements, sources, stack items, modes, costs, triggers and back-face actions without guessing', () => {
  // Replacement choices
  const replacement: DecisionRequest = {
    ...base, reason: { reason: 'replacement', affected: { entity: 'player', player: 0 } },
    candidates: [{ candidate: 'replacement', choice: { kind: 'source', object: 'copy-a' } }, { candidate: 'replacement', choice: { kind: 'damage', effect: 'shield', damage: 'hit' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [1, 0], min: 1, max: 1, repeat: false }], rules: [] },
  };
  const repCtx = { candidates: [{ text: 'Synthetic replacement text', source: { kind: 'effect' as const, oracle_id: 'synthetic', object: 'copy-a', text: 'Synthetic replacement text' } }, { text: 'Prevent damage to player 1' }] };
  const repSurface = decisionSurface(replacement, labels, repCtx);
  assert.ok(repSurface.status === 'supported' && repSurface.control.kind === 'choice');
  assert.deepEqual(repSurface.control.options.map(({ id, label, detail, object }) => [id, label, detail, object ?? null]),
    [['1', 'Prevent damage to player 1', '', null], ['0', 'Synthetic replacement text', 'Same label', 'copy-a']]);
  assert.deepEqual(completeDecision(replacement, labels, { ...emptyDraft, selected: ['1'] }, repCtx), { answer: 'pick', picks: [[1]] });

  // Number source + stack candidate labeling
  const num: DecisionRequest = { ...base, reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '0', max: null } };
  const numSrc = { kind: 'spell' as const, oracle_id: 'synthetic', text: 'Synthetic source text', object: 'copy-a' };
  const named = decisionSurface(num, labels, { source: numSrc });
  assert.ok(named.status === 'supported' && named.control.kind === 'quantity');
  assert.deepEqual(named.control.subject, { id: 'source', label: 'Same label', detail: 'Synthetic source text', object: 'copy-a', oracle: 'synthetic' });
  const unnamed = decisionSurface(num, [], { source: { ...numSrc, object: null } });
  assert.ok(unnamed.status === 'supported' && unnamed.control.kind === 'quantity');
  assert.deepEqual(unnamed.control.subject, { id: 'source', label: 'Synthetic source text', detail: '', oracle: 'synthetic' });
  assert.ok(decisionSurface(num, labels, null).status === 'supported');

  const stackDist: DecisionRequest = { ...base, reason: { reason: 'targets', specs: [] } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'stack', stack: 'copy-b' }, { candidate: 'stack', stack: 'h-unknown' }, { candidate: 'player', player: 1 }],
    shape: { shape: 'distribute', buckets: [{ candidate: 0, min: '0', max: '2' }, { candidate: 1, min: '0', max: '2' }, { candidate: 2, min: '0', max: '2' }], gates: [], total: '2' } as unknown as DecisionRequest['shape'] };
  const distPlain = decisionSurface(stackDist, labels, null);
  assert.ok(distPlain.status === 'supported' && distPlain.control.kind === 'quantities');
  assert.deepEqual(distPlain.control.fields.map(f => [f.label, f.object ?? null]), [['Same label', 'copy-b'], ['Stack item', 'h-unknown'], ['Seat 2', null]]);
  const dist = decisionSurface(stackDist, labels, { candidates: [{ text: 'Spell' }, { text: 'Ability on the stack' }, { text: 'Player' }] });
  assert.ok(dist.status === 'supported' && dist.control.kind === 'quantities');
  assert.deepEqual(dist.control.fields.map(f => [f.label, f.object ?? null]), [['Same label', 'copy-b'], ['Ability on the stack', 'h-unknown'], ['Player', null]]);

  // Trigger order with same-label source objects and departed printed source
  const triggered = (object: string | null) => ({ kind: 'triggered' as const, oracle_id: 'synthetic-oracle', object, text: 'Synthetic trigger text' });
  const triggers: DecisionRequest = { ...base, reason: { reason: 'order_triggers' } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }, { candidate: 'trigger', trigger: 't-3' }],
    shape: { shape: 'order', items: [0, 1, 2], min: 3, max: 3 } as unknown as DecisionRequest['shape'] };
  const trigCtx = { candidates: [{ text: 'Synthetic trigger text', source: triggered('copy-a') }, { text: 'Synthetic trigger text', source: triggered('copy-b') }, { text: 'Synthetic trigger text', source: triggered(null) }] };
  const trigSurface = decisionSurface(triggers, [...labels, { oracle_id: 'synthetic-oracle', name: 'Printed name' }], trigCtx);
  assert.ok(trigSurface.status === 'supported' && trigSurface.control.kind === 'selection' && trigSurface.control.ordered);
  assert.deepEqual(trigSurface.control.options.map(o => [o.label, o.detail, o.object ?? null, o.oracle ?? null]), [
    ['Synthetic trigger text', 'Same label', 'copy-a', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Same label', 'copy-b', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Printed name', null, 'synthetic-oracle'],
  ]);

  // Mana abilities, additional costs, modes, cost order, back-face priority
  const costs: DecisionRequest = { ...base, reason: { reason: 'additional_costs' } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'additional_cost', id: 'cost-1', mana: { generic: '0', colored: [] } }, { candidate: 'mana_ability', ability: { ability: 'printed', index: 0 } }] as unknown as DecisionRequest['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const costSurface = decisionSurface(costs, labels, { candidates: [
    { text: 'Synthetic cost text', source: { kind: 'spell' as const, oracle_id: 'o', object: 'copy-a', text: 'Synthetic cost text' } },
    { text: 'Synthetic mana text', source: { kind: 'mana_ability' as const, oracle_id: 'o', object: 'copy-b', text: 'Synthetic mana text' } },
  ] });
  assert.ok(costSurface.status === 'supported' && costSurface.control.kind === 'choice');
  assert.deepEqual(costSurface.control.options.map(o => [o.label, o.detail, o.object]), [['Synthetic cost text', 'Same label', 'copy-a'], ['Synthetic mana text', 'Same label', 'copy-b']]);

  const modes: Decision = { token: 'original', player: 0, reason: { reason: 'choose_modes' },
    candidates: [{ candidate: 'modes', mask: 3, labels: ['Draw a card.', 'Gain 3 life.'] }, { candidate: 'stack', stack: 's1' }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const modeSurface = decisionSurface(modes, []);
  assert.ok(modeSurface.status === 'supported' && modeSurface.control.kind === 'choice');
  assert.deepEqual(modeSurface.control.options.map(({ label, detail }) => [label, detail]), [['Draw a card. + Gain 3 life.', ''], ['Stack item', '']]);

  const costOrder: Decision = { ...structuredBase, reason: { reason: 'order_costs' },
    candidates: [{ candidate: 'cost_term', order: [0, 1] }, { candidate: 'cost_term', order: [1, 0] }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const orderCtx = { candidates: [{ text: 'Tap, then sacrifice' }, { text: 'Sacrifice, then tap' }] };
  const orderSurface = decisionSurface(costOrder, [], orderCtx);
  assert.ok(orderSurface.status === 'supported' && orderSurface.control.kind === 'choice');
  assert.deepEqual(orderSurface.control.options.map(({ label }) => label), ['Tap, then sacrifice', 'Sacrifice, then tap']);
  assert.deepEqual(completeDecision(costOrder, [], { ...emptyDraft, selected: ['1'] }, orderCtx), { answer: 'pick', picks: [[1]] });

  const backFace: Decision = { token: 'original', player: 0, reason: { reason: 'priority' },
    candidates: [{ candidate: 'action', action: { action: 'cast_back_face', card: 'h1' } }, { candidate: 'action', action: { action: 'play_land_back_face', object: 'h2' } }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] } };
  const bfLabels = [{ handle: 'h1', name: 'Front Spell' }, { handle: 'h2', name: 'Front Land' }];
  const bfCtx = { candidates: [{ text: 'Cast Back Spell' }, { text: 'Play Back Land' }] };
  const bfSurface = decisionSurface(backFace, bfLabels, bfCtx);
  assert.ok(bfSurface.status === 'supported' && bfSurface.control.kind === 'choice');
  assert.deepEqual(bfSurface.control.options.map(({ label, detail }) => [label, detail]), [['Cast Back Spell', 'h1'], ['Play Back Land', 'h2']]);
  assert.deepEqual(completeDecision(backFace, bfLabels, { ...emptyDraft, selected: ['0'] }, bfCtx), { answer: 'pick', picks: [[0]] });
});

test('multi-slot picks enforce per-slot membership, multiplicities and joint rules', () => {
  const slots = [0, 1].map((subject) => ({ role: { role: 'block_with' as const }, subject, allowed: [2], min: 0, max: 1, repeat: false }));
  const d: Decision = { ...structuredBase, reason: { reason: 'blockers' }, shape: { shape: 'pick', slots, rules: [{ rule: 'picked_at_least', candidates: [2], count: 2 }] } };
  assert.equal(completeValues(d, [['0', 'unused'], ['1', '2']]), null);
  assert.equal(completeValues(d, [['0', '1'], ['1', '2']]), null);
  const both: [string, string][] = [['0', '2'], ['1', '2']];
  assert.deepEqual(completeValues(d, both), { answer: 'pick', picks: [[2], [2]] });
  assert.equal(completeValues({ ...d, shape: { shape: 'pick', slots, rules: [{ rule: 'distinct', slots: [0, 1] }] } }, both), null);
  assert.equal(completeValues({ ...d, shape: { shape: 'pick', slots, rules: [{ rule: 'total', min: 0, max: 1 }] } }, both), null);
  const capped: Decision = { ...d, shape: { shape: 'pick', slots, rules: [{ rule: 'picked_at_most', candidates: [2], count: 1 }] } };
  assert.deepEqual(completeValues(capped, [['0', '2'], ['1', 'unused']]), { answer: 'pick', picks: [[2], []] });
  assert.equal(completeValues(capped, both), null);

  const multi: Decision = { ...structuredBase, reason: { reason: 'discard' }, shape: { shape: 'pick', rules: [], slots: [
    { role: { role: 'choice' }, subject: null, allowed: [2, 0], min: 2, max: 3, repeat: true },
    { role: { role: 'choice' }, subject: null, allowed: [1, 2], min: 1, max: 2, repeat: false },
  ] } };
  assert.deepEqual(completeValues(multi, [['0/2', '2'], ['1/2', '1']]), { answer: 'pick', picks: [[2, 2], [2]] });
  assert.equal(completeValues(multi, [['0/2', '1'], ['1/2', '1']]), null);
  assert.equal(completeValues(multi, [['0/2', '2'], ['1/2', '2']]), null);
});

test('distribute and payment preserve exact quantities, bounds, gates and finish policies', () => {
  const dist: Decision = {
    ...structuredBase, reason: { reason: 'combat_damage', source: 'a', power: '5' },
    shape: { shape: 'distribute', total: '5', buckets: [{ candidate: 1, min: '1', max: '5' }, { candidate: 2, min: '0', max: '4' }], gates: [{ bucket: 1, requires: [[0, '3']] }] },
  };
  for (const [a, b] of [['1', '4'], ['3', '1'], ['6', '0'], ['0', '5']]) assert.equal(completeValues(dist, [['0', a!], ['1', b!]]), null);
  assert.deepEqual(completeValues(dist, [['0', '3'], ['1', '2']]), { answer: 'distribute', amounts: ['3', '2'] });

  const cost = { generic: '9007199254740993', colored: ['U' as const] };
  const pool = { unrestricted: { U: '2', C: '9007199254740994' } };
  const pay: Decision = { ...structuredBase, reason: { reason: 'mana', source: null }, shape: { shape: 'pay', cost, pool, step: { step: 'produce', sources: [1] } } };
  for (const [id, expected] of [['1', { step: 'activate', source: 1 }], ['finish', { step: 'finish', undo_on_failure: false }], ['finish-undo', { step: 'finish', undo_on_failure: true }]] as const) {
    assert.deepEqual(completeDecision(pay, [], { ...emptyDraft, selected: [id] }), { answer: 'pay', pay: expected });
  }
  assert.equal(completeDecision(pay, [], { ...emptyDraft, selected: ['2'] }), null);
  const spend: Decision = { ...pay, shape: { shape: 'pay', cost, pool, step: { step: 'spend' } } };
  assert.deepEqual(completeValues(spend, [['U', '1'], ['C', '9007199254740993']]), { answer: 'pay', pay: { step: 'spend', unrestricted: { U: '1', C: '9007199254740993' } } });
  assert.equal(completeValues(spend, [['U', '0'], ['C', '9007199254740994']]), null);
});

test('trigger choices say what each trigger saw from its event reads', () => {
  type Label = NonNullable<Parameters<typeof triggerSaw>[0]>;
  const label = (event_reads: unknown[]) => ({ text: 'Structural', event_reads }) as unknown as Label;
  const nameOf = (handle: string) => ({ x: 'Placeholder X', s: 'Placeholder Spell' } as Record<string, string>)[handle] ?? null;
  assert.equal(triggerSaw(label([{ kind: 'object', object: 'x', role: 'entered' }]), nameOf), 'saw Placeholder X enter');
  assert.equal(triggerSaw(label([{ kind: 'object', object: 'gone', role: 'died', gone: true }]), nameOf), 'saw a card die');
  assert.equal(triggerSaw(label([{ kind: 'object', object: 'x', role: 'entered' }, { kind: 'object', object: 'x', role: 'entered' },
    { kind: 'player', player: 1, role: 'controller' }, { kind: 'amount', amount: '2' }, { kind: 'stack', stack: 's' }]), nameOf),
    'saw Placeholder X enter, saw Placeholder Spell');
  assert.equal(triggerSaw(label([]), nameOf), null);
  assert.equal(triggerSaw(undefined, nameOf), null);
});
