import assert from 'node:assert/strict';
import test from 'node:test';
import { bindingKey, completeDecision, decisionSurface, draftError, emptyDraft, reconcileDraft, reorderDraft, toggleDraft, type DecisionBinding, type DecisionRequest, type LocalControl } from '../web/src/decisions/controls.ts';
import { parseQuantity } from '../web/src/decisions/quantity.ts';

// All requests in this file are synthetic structural samples. They contain no
// source/card facts and prove no hosted-profile reachability or semantic legality.
const base = { player: 0, token: 'synthetic-token' };
const binding: DecisionBinding = { origin: 'fixture:lab', match: 'synthetic', seat: 0, token: base.token, incarnation: 1, revision: '9007199254740993' };
const labels = Object.freeze([{ handle: 'copy-a', name: 'Same label' }, { handle: 'copy-b', name: 'Same label' }]);
const select: LocalControl = { shape:{shape:'order',items:[0,1],min:2,max:2}, kind: 'selection', title: 'Structural', description: '', minimum: 2, maximum: 2, ordered: true, options: labels.map(value => ({ id: value.handle, label: value.name, detail: value.handle })) };

test('decision binding fences origin, match, seat, token, incarnation and revision', () => {
  for (const changed of [{ origin: 'fixture:other' }, { match: 'other' }, { seat: 1 }, { token: 'next' }, { incarnation: 2 }, { revision: '9007199254740994' }]) {
    assert.notEqual(bindingKey({ ...binding, ...changed }), bindingKey(binding));
  }
  assert.equal(bindingKey({ ...binding }), bindingKey(binding));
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

test('one indexed choice uses the declared slot and ignores display labels', () => {
  const decision: DecisionRequest = { ...base, reason:{reason:'opening_hand',mulligans_taken:0,bottom_if_mulligan:0}, candidates:[{candidate:'flag',flag:'keep'},{candidate:'flag',flag:'mulligan'}],
    shape:{shape:'pick',slots:[{role:{role:'choice'},subject:null,allowed:[1,0],min:1,max:1,repeat:false}],rules:[]} };
  assert.equal(completeDecision(decision, [], emptyDraft),null);
  assert.deepEqual(completeDecision(decision, [], {...emptyDraft, selected:['1']}),{answer:'pick',picks:[[1]]});
  assert.equal(completeDecision(decision, [], {...emptyDraft, selected:['5']}),null);
  const order: DecisionRequest = {...decision,shape:{shape:'order',items:[0,1],min:2,max:2}};
  assert.deepEqual(completeDecision(order, [], {...emptyDraft,selected:['1','0']}),{answer:'order',order:[1,0]});
  assert.equal(completeDecision(order, [], {...emptyDraft,selected:['0','0']}),null);
});
test('grouped combat damage is visible without a local answer control', () => {
  const decision: DecisionRequest = {
    ...base,
    reason: { reason: 'combat_damage', source: 'attacker', power: '2' },
    candidates: [],
    shape: { shape: 'combat_distribute', groups: [], lethal: [] },
  };
  assert.equal(decisionSurface(decision, []).status, 'unsupported');
  assert.equal(completeDecision(decision, [], emptyDraft), null);
});
test('replacement choices preserve source and hit labels and submit the offered index', () => {
  const decision: DecisionRequest = {
    ...base,
    reason: { reason: 'replacement', affected: { entity: 'player', player: 0 } },
    candidates: [
      { candidate: 'replacement', choice: { kind: 'source', object: 'copy-a' } },
      { candidate: 'replacement', choice: { kind: 'damage', effect: 'shield', damage: 'hit' } },
    ],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [1, 0], min: 1, max: 1, repeat: false }], rules: [] },
  };
  // SDK-1: the source choice carries its checked block and permitted source; the hit has no source.
  const source = { kind: 'effect' as const, oracle_id: 'synthetic', object: 'copy-a', text: 'Synthetic replacement text' };
  const context = { candidates: [{ text: 'Synthetic replacement text', source }, { text: 'Prevent damage to player 1' }] };
  const surface = decisionSurface(decision, labels, context);
  if (surface.status !== 'supported' || surface.control.kind !== 'choice') assert.fail('expected a choice');
  assert.deepEqual(
    surface.control.options.map(({ id, label, detail, object }) => [id, label, detail, object ?? null]),
    [['1', 'Prevent damage to player 1', '', null], ['0', 'Synthetic replacement text', 'Same label', 'copy-a']],
  );
  assert.deepEqual(
    completeDecision(decision, labels, { ...emptyDraft, selected: ['1'] }, context),
    { answer: 'pick', picks: [[1]] },
  );
});
test('number preserves canonical quantities and enforces the declared inclusive bounds', () => {
  const d: DecisionRequest = {...base,reason:{reason:'announce_x'},candidates:[],shape:{shape:'number',min:'2',max:'9007199254740993'}};
  const complete=(quantity:string)=>completeDecision(d,[],{...emptyDraft,quantity});
  assert.deepEqual(complete('9007199254740993'),{answer:'number',value:'9007199254740993'});
  for (const value of ['', '0','-1','01','1e20','9007199254740994']) assert.equal(complete(value),null);
});

test('quantity syntax preserves values beyond Number precision and rejects coercion', () => {
  assert.equal(parseQuantity('9007199254740993', 20), 9007199254740993n);
  assert.equal(parseQuantity('0', 20), 0n);
  for (const text of ['', '-1', '+1', '01', '1.0', '1e4', ' 1', '1 ', '1\n', '1\r', '1\r\n', '١', '1000']) {
    assert.equal(parseQuantity(text, 3), null, text);
  }
});

test('a number decision names its source, and a stack candidate names its stack object', () => {
  const d: DecisionRequest = {...base,reason:{reason:'announce_x'},candidates:[],shape:{shape:'number',min:'0',max:null}};
  const ctx = { source: { kind: 'spell' as const, oracle_id: 'synthetic', text: 'Synthetic source text', object: 'copy-a' } };
  const named = decisionSurface(d, labels, ctx);
  assert.ok(named.status === 'supported' && named.control.kind === 'quantity');
  assert.deepEqual(named.control.subject, { id: 'source', label: 'Same label', detail: 'Synthetic source text', object: 'copy-a', oracle: 'synthetic' });
  const unnamed = decisionSurface(d, [], { source: { ...ctx.source, object: null } });
  assert.ok(unnamed.status === 'supported' && unnamed.control.kind === 'quantity');
  assert.deepEqual(unnamed.control.subject, { id: 'source', label: 'Synthetic source text', detail: '', oracle: 'synthetic' });
  const plain = decisionSurface(d, labels, null);
  assert.ok(plain.status === 'supported' && plain.control.kind === 'quantity' && plain.control.subject === undefined);
  const s: DecisionRequest = {...base,reason:{reason:'targets',specs:[]} as unknown as DecisionRequest['reason'],candidates:[{candidate:'stack',stack:'copy-b'},{candidate:'player',player:1}],
    shape:{shape:'distribute',buckets:[{candidate:0,min:'0',max:'2'},{candidate:1,min:'0',max:'2'}],gates:[],total:'2'} as unknown as DecisionRequest['shape']};
  const dist = decisionSurface(s, labels, null);
  assert.ok(dist.status === 'supported' && dist.control.kind === 'quantities');
  assert.deepEqual(dist.control.fields.map(f => [f.label, f.object ?? null]), [['Same label', 'copy-b'], ['Seat 2', null]]);
});

test('a stack candidate shows its table name, else core text as given', () => {
  const s: DecisionRequest = {...base,reason:{reason:'targets',specs:[]} as unknown as DecisionRequest['reason'],candidates:[{candidate:'stack',stack:'copy-b'},{candidate:'stack',stack:'h-unknown'}],
    shape:{shape:'distribute',buckets:[{candidate:0,min:'0',max:'2'},{candidate:1,min:'0',max:'2'}],gates:[],total:'2'} as unknown as DecisionRequest['shape']};
  const ctx = { candidates: [{ text: 'Spell' }, { text: 'Ability on the stack' }] };
  const dist = decisionSurface(s, labels, ctx);
  assert.ok(dist.status === 'supported' && dist.control.kind === 'quantities');
  assert.deepEqual(dist.control.fields.map(f => [f.label, f.detail, f.object]), [['Same label', '', 'copy-b'], ['Ability on the stack', '', 'h-unknown']]);
});

// SDK-1 sources on synthetic handles: a trigger, a mana ability and an additional cost.
const triggered = (object: string | null) => ({ kind: 'triggered' as const, oracle_id: 'synthetic-oracle', object, text: 'Synthetic trigger text' });

test('trigger order shows each trigger with its source card, told apart by source object', () => {
  const d: DecisionRequest = {...base, reason: { reason: 'order_triggers' } as unknown as DecisionRequest['reason'],
    candidates: [{ candidate: 'trigger', trigger: 't-1' }, { candidate: 'trigger', trigger: 't-2' }, { candidate: 'trigger', trigger: 't-3' }],
    shape: { shape: 'order', items: [0, 1, 2], min: 3, max: 3 } as unknown as DecisionRequest['shape']};
  const printed = [{ oracle_id: 'synthetic-oracle', name: 'Printed name' }];
  const ctx = { candidates: [
    { text: 'Synthetic trigger text', source: triggered('copy-a') },
    { text: 'Synthetic trigger text', source: triggered('copy-b') },
    // A source that left: no object, named by its printed card.
    { text: 'Synthetic trigger text', source: triggered(null) },
  ] };
  const surface = decisionSurface(d, [...labels, ...printed], ctx);
  assert.ok(surface.status === 'supported' && surface.control.kind === 'selection' && surface.control.ordered);
  assert.deepEqual(surface.control.options.map(o => [o.label, o.detail, o.object ?? null, o.oracle ?? null]), [
    ['Synthetic trigger text', 'Same label', 'copy-a', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Same label', 'copy-b', 'synthetic-oracle'],
    ['Synthetic trigger text', 'Printed name', null, 'synthetic-oracle'],
  ]);
  // Without a source the text stands alone.
  const bare = decisionSurface(d, labels, { candidates: ctx.candidates.map(({ text }) => ({ text })) });
  assert.ok(bare.status === 'supported' && bare.control.kind === 'selection');
  assert.deepEqual(bare.control.options.map(o => [o.label, o.detail, o.object ?? null]), Array(3).fill(['Synthetic trigger text', '', null]));
});

test('mana abilities and additional costs show their source beside their text', () => {
  const d: DecisionRequest = {...base, reason: { reason: 'additional_costs' } as unknown as DecisionRequest['reason'],
    candidates: [
      { candidate: 'additional_cost', id: 'cost-1', mana: { generic: '0', colored: [] } },
      { candidate: 'mana_ability', ability: { ability: 'printed', index: 0 } },
    ] as unknown as DecisionRequest['candidates'],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 1, max: 1, repeat: false }], rules: [] }};
  const ctx = { candidates: [
    { text: 'Synthetic cost text', source: { kind: 'spell' as const, oracle_id: 'o', object: 'copy-a', text: 'Synthetic cost text' } },
    { text: 'Synthetic mana text', source: { kind: 'mana_ability' as const, oracle_id: 'o', object: 'copy-b', text: 'Synthetic mana text' } },
  ] };
  const surface = decisionSurface(d, labels, ctx);
  assert.ok(surface.status === 'supported' && surface.control.kind === 'choice');
  assert.deepEqual(surface.control.options.map(o => [o.label, o.detail, o.object]), [
    ['Synthetic cost text', 'Same label', 'copy-a'], ['Synthetic mana text', 'Same label', 'copy-b'],
  ]);
});
