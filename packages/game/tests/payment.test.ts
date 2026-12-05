import assert from 'node:assert/strict';
import test from 'node:test';
import type { Decision, Observation } from '@multiverse/game-server-sdk';
import { adviceAt, autoPayMove, costText, loadAdvice, paymentSources, paymentStack, poolText, samePool, startAutoPay, type AdviceRead, type AutoPayMove, type AutoPayNow, type AutoPayRun, type PaymentAdviceResponse } from '../web/src/decisions/payment.ts';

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
const common = (token: string, revision = '7') => ({ protocol_version: 2, revision, token });
const plan = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'plan', stack: 'stack-1', activations: [
  { source: 'land-a', ability: { ability: 'intrinsic', color: 'G' }, pool_after: pool({ G: '1' }) },
  { source: 'lotus', ability: { ability: 'printed', index: 0 }, color: 'G', pool_after: pool({ G: '4' }) },
] });
const finish = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'finish', undo_on_failure: true } } });
const spent = (token: string): PaymentAdviceResponse => ({ ...common(token), kind: 'answer', stack: 'stack-1', answer: { answer: 'pay', pay: { step: 'spend', unrestricted: { G: '4' } } } });
const ready = { ready: true, settled: 'consumed' };
const at = (decision: Decision | null, advice: AutoPayNow['advice'] = null, revision = '7', complete = false): AutoPayNow => ({ decision, view: view(complete), revision, advice });

/** One render: a waiting move that advanced the run is kept, as the table
 * keeps it in state, and the next render moves again. */
function settle(run: AutoPayRun, now: AutoPayNow, command = ready, sent: ReadonlySet<string> = new Set()): { run: AutoPayRun; move: AutoPayMove } {
  for (;;) {
    const move = autoPayMove(run, now, command, sent);
    if (move.kind !== 'wait' || !move.run) return { run, move };
    run = move.run;
  }
}
/** Drives a run over successive host decisions: each answer is consumed
 * and the next decision replaces it, as the host would. */
function drive(run: AutoPayRun, steps: readonly AutoPayNow[]) {
  const sent = new Set<string>(), answers: unknown[] = [];
  for (const now of steps) {
    // While the answer is in flight, the same decision waits.
    if (run.sent) assert.deepEqual(autoPayMove(run, { ...now, decision: { ...now.decision!, token: run.sent } }, { ready: false, settled: null }, sent), { kind: 'wait' });
    const { run: kept, move } = settle(run, now, ready, sent);
    if (move.kind !== 'send') return { move, answers, run: kept };
    assert.equal(move.token, now.decision!.token, 'only the latest decision is answered');
    sent.add(move.token); answers.push(move.answer); run = move.run;
  }
  return { move: null, answers, run };
}

test('auto-pay runs the plan one checked decision at a time, then core\'s finishing and spending answers', () => {
  const first = produce('t1', {});
  assert.equal(startAutoPay(plan('t0'), first, view(), '7'), null, 'advice for another decision starts nothing');
  assert.equal(startAutoPay(plan('t1'), first, view(), '8'), null, 'advice from another revision starts nothing');
  const run = startAutoPay(plan('t1'), first, view(), '7')!;
  assert.equal(run.stage, 'activate');
  const { move, answers } = drive(run, [
    at(first), at(produce('t2', { G: '1' }), null, '8'), at(ability('t3'), null, '9'), at(color('t4'), null, '10'),
    at(produce('t5', { G: '4' }), finish('t5'), '11'), at(spend('t6'), spent('t6'), '12'),
    at({ ...spend('t7'), reason: { reason: 'priority' } }, null, '13', true),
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
});

test('a checked last activation is kept while its finishing advice is read', () => {
  // One planned land, as core plans a single source: activate, then the pool check.
  const single: PaymentAdviceResponse = { ...common('t1'), kind: 'plan', stack: 'stack-1', activations: [{ source: 'land-a', ability: { ability: 'intrinsic', color: 'G' }, pool_after: pool({ G: '1' }) }] };
  let run = startAutoPay(single, produce('t1', {}), view(), '7')!;
  const sent = new Set<string>();
  const first = autoPayMove(run, at(produce('t1', {})), ready, sent);
  assert.equal(first.kind, 'send');
  if (first.kind !== 'send') return;
  sent.add('t1'); run = first.run;
  // The pool matches: the run advances to `answer` and says so while advice is pending,
  // so the table asks for that decision's advice.
  const pending = autoPayMove(run, at(produce('t2', { G: '1' }), null, '8'), ready, sent);
  assert.equal(pending.kind, 'wait');
  const kept = pending.kind === 'wait' ? pending.run! : run;
  assert.deepEqual({ done: kept.done, stage: kept.stage, sent: kept.sent }, { done: 1, stage: 'answer', sent: null });
  assert.deepEqual(autoPayMove(kept, at(produce('t2', { G: '1' }), null, '8'), ready, sent), { kind: 'wait' }, 'nothing more to keep');
  const next = autoPayMove(kept, at(produce('t2', { G: '1' }), finish('t2'), '8'), ready, sent);
  assert.equal(next.kind, 'send');
  // A failed read hands the payment back instead of waiting.
  assert.equal(autoPayMove(kept, at(produce('t2', { G: '1' }), 'failed', '8'), ready, sent).kind, 'stop');
});

test('a confirmation binds to its decision and revision until the first answer', () => {
  const run = startAutoPay(plan('t1'), produce('t1', {}), view(), '7')!;
  // Another decision for the same spell, cost and sources: no answer under it.
  assert.equal(autoPayMove(run, at(produce('t2', {})), ready, new Set()).kind, 'stop');
  // The same token at a later revision.
  assert.equal(autoPayMove(run, at(produce('t1', {}), null, '8'), ready, new Set()).kind, 'stop');
  const move = autoPayMove(run, at(produce('t1', {})), ready, new Set());
  assert.equal(move.kind === 'send' && move.run.start, null, 'later decisions are the run\'s own');
  // Preview advice is offered only for the read's own decision and revision.
  const read: AdviceRead = { revision: '7', token: 't1', advice: plan('t1') };
  assert.equal(adviceAt(read, '7', 't1'), read.advice);
  assert.equal(adviceAt(read, '8', 't1'), null);
  assert.equal(adviceAt(read, '7', 't2'), null);
});

test('a pool that differs from the plan stops the run before the next activation', () => {
  const run = startAutoPay(plan('t1'), produce('t1', {}), view(), '7')!;
  const { move, answers } = drive(run, [at(produce('t1', {})), at(produce('t2', { G: '2' }), null, '8')]);
  assert.equal(answers.length, 1);
  assert.equal(move?.kind, 'stop');
  assert.match(move?.kind === 'stop' ? move.note : '', /pool differs/);
  // Restricted mana is part of the pool.
  assert.equal(samePool(pool({ G: '1' }), { unrestricted: { G: '1' } }), true);
  assert.equal(samePool(pool({ G: '1' }), { unrestricted: { G: '1' }, restricted: [{ amount: '1', color: 'G', restriction: { permit: [] } }] } as never), false);
});

test('a token change the run did not cause stops it, and a refused or ineffective step returns the payment', () => {
  const run = startAutoPay(plan('t1'), produce('t1', {}), view(), '7')!;
  const sent = new Set<string>();
  const move = autoPayMove(run, at(produce('t1', {})), ready, sent);
  assert.equal(move.kind, 'send');
  if (move.kind !== 'send') return;
  sent.add('t1');
  // Another action replaced the decision and ours was not consumed.
  const next = at(produce('t2', { G: '1' }), null, '8');
  assert.deepEqual(autoPayMove(move.run, next, { ready: false, settled: null }, sent), { kind: 'wait' });
  assert.equal(autoPayMove(move.run, next, { ready: true, settled: 'rejected' }, sent).kind, 'stop');
  // The host refused the step for the same decision.
  const same = at(produce('t1', {}));
  assert.equal(autoPayMove(move.run, same, { ready: true, settled: 'rejected' }, sent).kind, 'stop');
  // Consumed, yet the refreshed observation still holds the same decision.
  assert.deepEqual(autoPayMove(move.run, same, { ready: false, settled: 'consumed' }, sent), { kind: 'wait' }, 'before the refresh');
  assert.equal(autoPayMove(move.run, same, ready, sent).kind, 'stop');
  // Another player's decision, or a source no longer offered, stops too.
  assert.equal(autoPayMove(move.run, { ...next, decision: null }, ready, sent).kind, 'stop');
  assert.equal(autoPayMove(run, at(produce('t1', {}, ['lotus'])), ready, new Set()).kind, 'stop');
  // Not ready to send: wait, never a second answer for one token.
  assert.deepEqual(autoPayMove(run, same, { ready: false, settled: null }, new Set()), { kind: 'wait' });
  assert.equal(autoPayMove(run, same, ready, new Set(['t1'])).kind, 'stop');
});

test('an advised answer is one confirmed action; a spell cast ends the run', () => {
  const run = startAutoPay(finish('t1'), produce('t1', { G: '4' }), view(), '7')!;
  assert.equal(run.stage, 'answer');
  const { move, answers } = drive(run, [
    at(produce('t1', { G: '4' }), finish('t1')),
    at(spend('t2'), spent('t2'), '8'),
    at(null, null, '9', true),
  ]);
  assert.deepEqual(answers.map((a) => (a as { pay: { step: string } }).pay.step), ['finish', 'spend']);
  assert.deepEqual(move, { kind: 'done' });
  // No advice, or a failed read: nothing to start.
  assert.equal(startAutoPay({ ...common('t1'), kind: 'none' }, produce('t1', {}), view(), '7'), null);
  assert.equal(startAutoPay('failed', produce('t1', {}), view(), '7'), null);
  // Advice with no further step hands the payment back.
  assert.equal(autoPayMove(run, at(produce('t1', { G: '4' }), { ...common('t1'), kind: 'none' }), ready, new Set()).kind, 'stop');
});

test('advice reads abort when the decision changes or the table closes; failed and mismatched reads are failures, not pending', async () => {
  const signals: AbortSignal[] = [];
  const results: AdviceRead[] = [];
  let resolve: (advice: PaymentAdviceResponse) => void = () => {};
  const cancel = loadAdvice((_request, signal) => { signals.push(signal); return new Promise((done) => { resolve = done; }); },
    { revision: '7', token: 't1' }, (read) => results.push(read));
  cancel();
  assert.equal(signals[0]!.aborted, true);
  resolve(finish('t1'));
  await new Promise((done) => setTimeout(done, 0));
  assert.equal(results.length, 0, 'an aborted read never answers');
  for (const advice of [finish('t2'), { ...finish('t1'), revision: '8' }]) {
    loadAdvice(async () => advice, { revision: '7', token: 't1' }, (read) => results.push(read));
  }
  loadAdvice(async () => { throw new Error('unavailable'); }, { revision: '7', token: 't1' }, (read) => results.push(read));
  loadAdvice(async () => finish('t1'), { revision: '7', token: 't1' }, (read) => results.push(read));
  await new Promise((done) => setTimeout(done, 0));
  assert.deepEqual(results.map((read) => read.advice), ['failed', 'failed', 'failed', finish('t1')]);
  assert.ok(results.every((read) => read.token === 't1' && read.revision === '7'));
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
