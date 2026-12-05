import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision, Observation } from '@multiverse/game-server-sdk';
import { autoPayMove, costText, loadAdvice, paymentSources, paymentStack, poolText, samePool, startAutoPay, type AutoPayRun, type PaymentAdviceResponse } from '../web/src/decisions/payment.ts';

// Hand-built decisions with opaque handles, shaped as the engine's payment
// witness drives them (game-engine witness tests/cards/payment_advice.rs
// `activate`): shape tests, not card facts.
type View = Observation['view'];
const cost = { generic: '3', colored: ['G'] } satisfies Extract<Decision['shape'], { shape: 'pay' }>['cost'];
const pool = (unrestricted: Record<string, string>) => ({ unrestricted, restricted: [] });
function view(complete = false): View {
  return { viewer: 0, stack: [{ handle: 'stack-1', spell: 'spell-1', controller: 0, cast_complete: complete, targets: [], player_targets: [] }] } as unknown as View;
}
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
const spend = (token: string): Decision => ({ player: 0, token, reason: { reason: 'spend_mana', source: null }, candidates: [],
  shape: { shape: 'pay', cost, pool: pool({ G: '4' }), step: { step: 'spend' } } });
const common = (token: string) => ({ protocol_version: 2, revision: '7', token });
const plan = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'plan', stack: 'stack-1', activations: [
  { source: 'land-a', ability: { ability: 'intrinsic', color: 'G' }, pool_after: pool({ G: '1' }) },
  { source: 'lotus', ability: { ability: 'printed', index: 0 }, color: 'G', pool_after: pool({ G: '4' }) },
] });
const finish = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } });
const spent = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '4' } } } });
const ready = { ready: true, settled: 'consumed' };

/** Drives a run over successive host decisions: each answer is consumed
 * and the next decision replaces it, as the host would. */
function drive(run: AutoPayRun, steps: readonly { decision: Decision | null; advice?: PaymentAdviceResponse; complete?: boolean }[]) {
  const sent = new Set<string>(), answers: unknown[] = [];
  for (const step of steps) {
    const now = { decision: step.decision, view: view(step.complete), advice: step.advice ?? null };
    // While the answer is in flight, the same decision waits.
    if (run.sent) assert.deepEqual(autoPayMove(run, { ...now, decision: { ...step.decision!, token: run.sent } }, { ready: false, settled: null }, sent), { kind: 'wait' });
    const move = autoPayMove(run, now, ready, sent);
    if (move.kind !== 'send') return { move, answers };
    assert.equal(move.token, step.decision!.token, 'only the latest decision is answered');
    sent.add(move.token); answers.push(move.answer); run = move.run;
  }
  return { move: null, answers };
}

test('auto-pay runs the plan one checked decision at a time, then core\'s finishing and spending answers', () => {
  const first = produce('t1', {});
  assert.equal(startAutoPay(plan('t0'), first, view()), null, 'advice for another decision starts nothing');
  const run = startAutoPay(plan('t1'), first, view())!;
  assert.equal(run.stage, 'activate');
  const { move, answers } = drive(run, [
    { decision: first }, { decision: produce('t2', { G: '1' }) }, { decision: ability('t3') }, { decision: color('t4') },
    // The plan is done; the next decision waits for its own advice.
    { decision: produce('t5', { G: '4' }), advice: finish('t5') }, { decision: spend('t6'), advice: spent('t6') },
    { decision: { ...spend('t7'), reason: { reason: 'priority' } }, complete: true },
  ]);
  assert.deepEqual(answers, [
    { answer: 'pay', pay: { step: 'activate', source: 0 } },
    { answer: 'pay', pay: { step: 'activate', source: 1 } },
    { answer: 'pick', picks: [[1]] },
    { answer: 'pick', picks: [[1]] },
    { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } },
    { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '4' } } },
  ]);
  assert.deepEqual(move, { kind: 'done' });
  // Without its own advice, the decision after the plan waits.
  const after = { ...run, done: 2, stage: 'answer' as const };
  assert.deepEqual(autoPayMove(after, { decision: produce('t5', { G: '4' }), view: view(), advice: finish('t4') }, ready, new Set()), { kind: 'wait' });
});

test('a pool that differs from the plan stops the run before the next activation', () => {
  const run = startAutoPay(plan('t1'), produce('t1', {}), view())!;
  const { move, answers } = drive(run, [{ decision: produce('t1', {}) }, { decision: produce('t2', { G: '2' }) }]);
  assert.equal(answers.length, 1);
  assert.equal(move?.kind, 'stop');
  assert.match(move?.kind === 'stop' ? move.note : '', /pool differs/);
  // Restricted mana is part of the pool.
  assert.equal(samePool(pool({ G: '1' }), { unrestricted: { G: '1' } }), true);
  assert.equal(samePool(pool({ G: '1' }), { unrestricted: { G: '1' }, restricted: [{ amount: '1', color: 'G', restriction: { permit: [] } }] } as never), false);
});

test('a token change the run did not cause stops it, and a refused step returns the payment', () => {
  const run = startAutoPay(plan('t1'), produce('t1', {}), view())!;
  const sent = new Set<string>();
  const move = autoPayMove(run, { decision: produce('t1', {}), view: view(), advice: null }, ready, sent);
  assert.equal(move.kind, 'send');
  if (move.kind !== 'send') return;
  sent.add('t1');
  // Another action replaced the decision and ours was not consumed.
  const next = { decision: produce('t2', { G: '1' }), view: view(), advice: null };
  assert.deepEqual(autoPayMove(move.run, next, { ready: false, settled: null }, sent), { kind: 'wait' });
  assert.equal(autoPayMove(move.run, next, { ready: true, settled: 'rejected' }, sent).kind, 'stop');
  // The host refused the step for the same decision.
  assert.equal(autoPayMove(move.run, { ...next, decision: produce('t1', {}) }, { ready: true, settled: 'rejected' }, sent).kind, 'stop');
  // Another player's decision, or a source no longer offered, stops too.
  assert.equal(autoPayMove(run, { ...next, decision: null }, ready, new Set()).kind, 'stop');
  assert.equal(autoPayMove(run, { ...next, decision: produce('t1', {}, ['lotus']) }, ready, new Set()).kind, 'stop');
  // Not ready to send: wait, never a second answer for one token.
  assert.deepEqual(autoPayMove(run, { ...next, decision: produce('t1', {}) }, { ready: false, settled: null }, new Set()), { kind: 'wait' });
  assert.equal(autoPayMove(run, { ...next, decision: produce('t1', {}) }, ready, new Set(['t1'])).kind, 'stop');
});

test('an advised answer is one confirmed action; a spell cast ends the run', () => {
  const run = startAutoPay(finish('t1'), produce('t1', { G: '4' }), view())!;
  assert.equal(run.stage, 'answer');
  const { move, answers } = drive(run, [
    { decision: produce('t1', { G: '4' }), advice: finish('t1') },
    { decision: spend('t2'), advice: spent('t2') },
    { decision: null, complete: true },
  ]);
  assert.deepEqual(answers.map((a) => (a as { pay: { step: string } }).pay.step), ['finish', 'spend']);
  assert.deepEqual(move, { kind: 'done' });
  // No advice: nothing to start.
  assert.equal(startAutoPay({ ...common('t1'), kind: 'none' }, produce('t1', {}), view()), null);
  // Advice with no further step hands the payment back.
  const stop = autoPayMove(run, { decision: produce('t1', { G: '4' }), view: view(), advice: { ...common('t1'), kind: 'none' } }, ready, new Set());
  assert.equal(stop.kind, 'stop');
});

test('advice reads abort when the decision changes or the table closes, and drop late or mismatched results', async () => {
  const signals: AbortSignal[] = [];
  const results: unknown[] = [];
  let resolve: (advice: PaymentAdviceResponse) => void = () => {};
  const cancel = loadAdvice((_request, signal) => { signals.push(signal); return new Promise((done) => { resolve = done; }); },
    { revision: '7', token: 't1' }, (advice) => results.push(advice));
  cancel();
  assert.equal(signals[0]!.aborted, true);
  resolve(finish('t1'));
  await new Promise((done) => setTimeout(done, 0));
  assert.equal(results.length, 0, 'an aborted read never answers');
  // A read for another token or revision, or a failed read, is no advice.
  for (const advice of [finish('t2'), { ...finish('t1'), revision: '8' }]) {
    loadAdvice(async () => advice, { revision: '7', token: 't1' }, (got) => results.push(got));
  }
  loadAdvice(async () => { throw new Error('unavailable'); }, { revision: '7', token: 't1' }, (got) => results.push(got));
  loadAdvice(async () => finish('t1'), { revision: '7', token: 't1' }, (got) => results.push(got));
  await new Promise((done) => setTimeout(done, 0));
  assert.deepEqual(results, [null, null, null, finish('t1')]);
});

test('click to pay: offered mana abilities light their objects; other sources and shared objects stay in the bar', () => {
  const request = produce('t1', {}, ['land-a', 'lotus', 'lotus']);
  const withOther: Decision = { ...request, candidates: [...request.candidates, { candidate: 'flag', flag: 'accept' }],
    shape: { ...request.shape, step: { step: 'produce', sources: [0, 1, 2, 3] } } as Decision['shape'] };
  const sources = paymentSources(withOther, [{ handle: 'land-a', name: 'Card A' }], null)!;
  assert.deepEqual(sources.map((s) => [s.index, s.handle]), [[0, 'land-a'], [1, null], [2, null], [3, null]]);
  assert.equal(paymentSources(spend('t1'), [], null), null, 'spending uses the compact form');
  assert.equal(paymentStack(request, view()), 'stack-1');
  assert.equal(paymentStack(request, view(true)), null, 'a cast spell has no payment');
  assert.equal(paymentStack({ ...request, reason: { reason: 'mana', source: 'lotus' } }, view()), null, 'a nested payment has no advice');
  assert.equal(costText(cost), '{3}{G}');
  assert.equal(poolText({ unrestricted: { G: '9007199254740993', U: '0' } }), '9007199254740993 G');
  assert.equal(poolText({ unrestricted: {} }), 'empty');
});
