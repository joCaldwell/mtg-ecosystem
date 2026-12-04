import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision } from '@multiverse/game-server-sdk';
import { emptyTableDraft, optionForHandle, seatHandle, tableDraftError, tablePick, toggleTablePick } from '../web/src/decisions/table-choice.ts';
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

test('targets draft into the first slot with room, toggle off where held and confirm only within slot counts and joint rules', () => {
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
  assert.ok(pick.options.every(o => o.verb === 'Target'));
  let draft = emptyTableDraft(request);
  assert.ok(tableDraftError(request, draft));
  draft = toggleTablePick(request, draft, optionForHandle(request, pick, draft, 'h-a')!);
  draft = toggleTablePick(request, draft, optionForHandle(request, pick, draft, 'seat:2')!);
  assert.deepEqual(draft, [[0], [2]]);
  assert.equal(tableDraftError(request, draft), null);
  // Every slot is full: a third object has nowhere to go.
  assert.equal(optionForHandle(request, pick, draft, 'h-b'), null);
  // Clicking a held candidate removes it from its slot.
  draft = toggleTablePick(request, draft, optionForHandle(request, pick, draft, 'h-a')!);
  assert.deepEqual(draft, [[], [2]]);
  // A draft missing its slot lists still lands in the right slot.
  assert.deepEqual(toggleTablePick(request, [], { index: 2, slot: 1 }), [[], [2]]);
  // The same candidate in both slots breaks the distinct rule.
  assert.ok(tableDraftError(request, [[2], [2]]));
});

test('subject pairings, repeats and other shapes use the compact form', () => {
  const base = { reason: { reason: 'priority' }, player: 0, token: 't3', candidates: [{ candidate: 'object', object: 'h-a' }, { candidate: 'player', player: 1 }] } as const;
  const attack: Decision = { ...base, candidates: [...base.candidates], shape: { shape: 'pick', rules: [],
    slots: [{ role: { role: 'attack_with' }, subject: 0, allowed: [1], min: 0, max: 1, repeat: false }] } };
  assert.equal(tablePick(attack, labels, null), null);
  const repeat: Decision = { ...base, candidates: [...base.candidates], shape: { shape: 'pick', rules: [],
    slots: [{ role: { role: 'choice' }, subject: null, allowed: [0, 1], min: 0, max: 3, repeat: true }] } };
  assert.equal(tablePick(repeat, labels, null), null);
  const order: Decision = { ...base, candidates: [...base.candidates], shape: { shape: 'order', items: [0, 1], min: 2, max: 2 } };
  assert.equal(tablePick(order, labels, null), null);
});

test('decisions light the same seat handles the table renders', () => {
  for (const player of [0, 1, 3]) assert.equal(seatHandle(player), tableSeat(player));
});
