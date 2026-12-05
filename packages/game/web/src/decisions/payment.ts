import type { Answer, Decision, Observation, PaymentActivation, PaymentAdviceResponse } from '@multiverse/game-server-sdk';
import { candidateOption, type DecisionContext, type Label } from './controls.ts';
import { autoPassStep } from './priority-stops.ts';

export type { PaymentActivation, PaymentAdviceResponse } from '@multiverse/game-server-sdk';

/** Paying a spell's mana cost on the table (CR 601.2g–h). Core offers every
 * source and decides legality; the table lights the offered mana abilities
 * and a click activates one. Payment advice is core's read-only preview of
 * the current payment (`POST /v1/matches/{id}/payment-advice`): a plan of
 * activations with the pool after each, or one exact answer. Auto-pay runs
 * that preview one decision at a time and stops at the first difference. */

type View = Observation['view'];
type PayShape = Extract<Decision['shape'], { shape: 'pay' }>;
/** A pool as any generated wire type states it: exact amounts per color,
 * and restricted units in core's canonical order. */
interface ManaPool {
  readonly unrestricted: { readonly [color: string]: string | undefined };
  readonly restricted?: readonly { readonly amount: string; readonly color: string }[];
}
type ManaCost = PayShape['cost'];
type Candidate = Decision['candidates'][number];

/** The stack handle of the spell whose cost the viewer is paying now, when
 * core's advice can address it: the viewer's own outer payment, producing
 * or spending, for the top stack entry that is still being cast. */
export function paymentStack(decision: Decision | null | undefined, view: View): string | null {
  if (!decision || decision.player !== view.viewer || decision.shape.shape !== 'pay') return null;
  const { reason } = decision, step = decision.shape.step.step;
  const outer = (reason.reason === 'mana' && reason.source === null && step === 'produce')
    || (reason.reason === 'spend_mana' && reason.source === null && step === 'spend');
  const entry = view.stack.at(-1);
  return outer && entry && !entry.cast_complete && entry.handle ? entry.handle : null;
}

/** One offered payment source: a mana ability of `handle` the table lights,
 * or (no handle) another source the prompt bar offers as a button. */
export interface PaymentSource {
  readonly index: number;
  readonly label: string;
  readonly handle: string | null;
  readonly object: string | null;
  readonly oracle: string | null;
}

/** The sources of a producing payment step, in core's order. A mana ability
 * lights its object; when one object carries several offered sources, each
 * stays a separate prompt button. Other costs (such as paying life) are
 * always prompt buttons. */
export function paymentSources(request: Decision, labels: readonly Label[], context: DecisionContext | null | undefined): readonly PaymentSource[] | null {
  if (request.shape.shape !== 'pay' || request.shape.step.step !== 'produce') return null;
  const sources = request.shape.step.sources.map((index): PaymentSource => {
    const option = candidateOption(request, labels, context, index);
    return { index, label: option.label, handle: manaSource(request.candidates[index]), object: option.object ?? null, oracle: option.oracle ?? null };
  });
  const count = new Map<string, number>();
  for (const source of sources) if (source.handle) count.set(source.handle, (count.get(source.handle) ?? 0) + 1);
  return sources.map((source) => source.handle && count.get(source.handle)! > 1 ? { ...source, handle: null } : source);
}
function manaSource(c: Candidate | undefined): string | null {
  return c?.candidate === 'action' && c.action.action === 'activate_mana' ? c.action.object : null;
}

export function activateAnswer(index: number): Answer {
  return { answer: 'pay', pay: { step: 'activate', source: index } };
}
/** Finishing production; `undo` returns the produced mana if the payment fails. */
export function finishAnswer(undo: boolean): Answer {
  return { answer: 'pay', pay: { step: 'finish', undo_on_failure: undo } };
}

/** What an advised answer does, in words. */
export function answerText(answer: Answer): string {
  if (answer.answer !== 'pay') return 'answer';
  const pay = answer.pay;
  if (pay.step === 'finish') return 'finish producing mana';
  if (pay.step === 'activate') return 'activate a source';
  return `spend ${poolText({ unrestricted: pay.unrestricted, restricted: pay.step === 'spend_restricted' ? pay.restricted : [] })}`;
}

/** "{4}{G}{U}", core's exact generic amount included. */
export function costText(cost: ManaCost): string {
  return `${cost.generic !== '0' || !cost.colored.length ? `{${cost.generic}}` : ''}${cost.colored.map((color) => `{${color}}`).join('')}`;
}
/** "3 G · 1 U"; restricted mana says so. */
export function poolText(pool: ManaPool): string {
  const parts = [
    ...Object.entries(pool.unrestricted).filter(([, amount]) => amount && amount !== '0').map(([color, amount]) => `${amount} ${color}`),
    ...(pool.restricted ?? []).map((unit) => `${unit.amount} ${unit.color} (restricted)`),
  ];
  return parts.length ? parts.join(' · ') : 'empty';
}

/** Pools are equal when core states the same amounts: exact quantity
 * strings, restricted units in core's canonical order. */
export function samePool(a: ManaPool, b: ManaPool): boolean {
  return canonical({ ...a, restricted: a.restricted ?? [] }) === canonical({ ...b, restricted: b.restricted ?? [] });
}
function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  if (value && typeof value === 'object')
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonical((value as Record<string, unknown>)[key])}`).join(',')}}`;
  return JSON.stringify(value ?? null);
}

/** The outcome of one advice read, for the decision it was made for:
 * core's advice, or `failed` when the read failed or answered another
 * decision. No outcome yet means the read is pending. */
export interface AdviceRead {
  readonly revision: string;
  readonly token: string;
  readonly advice: PaymentAdviceResponse | 'failed';
}
/** Reads the advice for one decision. The read is aborted when the decision
 * changes or the table closes, and a late answer is dropped. */
export type Advise = (request: { readonly revision: string; readonly token: string }, signal: AbortSignal) => Promise<PaymentAdviceResponse | null>;
export function loadAdvice(advise: Advise, request: { readonly revision: string; readonly token: string }, done: (read: AdviceRead) => void): () => void {
  const abort = new AbortController();
  const finish = (advice: PaymentAdviceResponse | 'failed') => { if (!abort.signal.aborted) done({ revision: request.revision, token: request.token, advice }); };
  advise(request, abort.signal).then(
    (advice) => finish(advice && advice.token === request.token && advice.revision === request.revision ? advice : 'failed'),
    () => finish('failed'),
  );
  return () => abort.abort();
}
/** The read's advice when it was made for this decision at this revision;
 * null while that read is pending. */
export function adviceAt(read: AdviceRead | null, revision: string | null, token: string | null | undefined): PaymentAdviceResponse | 'failed' | null {
  return read && revision !== null && read.revision === revision && read.token === token ? read.advice : null;
}

/** A confirmed auto-pay: the plan core advised for spell `stack`, how far it
 * has got, and the token answered last until the host consumes it. After
 * the plan, each fresh decision for the same spell takes core's advised
 * answer (finishing, then spending) until the spell is cast. */
export interface AutoPayRun {
  readonly stack: string;
  readonly cost: ManaCost;
  readonly plan: readonly PaymentActivation[];
  /** Activations completed. */
  readonly done: number;
  /** What the current activation expects next: the source, its mana
   * ability choice, its color choice, or the pool check. `answer`: the plan
   * is done and advice answers. */
  readonly stage: 'activate' | 'ability' | 'color' | 'check' | 'answer';
  readonly sent: string | null;
  /** The decision and revision the player confirmed, until the first
   * answer is sent: confirmation never carries over to another decision. */
  readonly start: { readonly revision: string; readonly token: string } | null;
}

/** A confirmed run from advice for the current decision at `revision`, or
 * null when the advice is for another decision or offers nothing. */
export function startAutoPay(advice: PaymentAdviceResponse | 'failed' | null, decision: Decision | null | undefined, view: View, revision: string | null): AutoPayRun | null {
  if (!advice || advice === 'failed' || advice.kind === 'none' || !decision || revision === null || advice.token !== decision.token
    || advice.revision !== revision || decision.shape.shape !== 'pay' || paymentStack(decision, view) !== advice.stack) return null;
  const plan = advice.kind === 'plan' ? advice.activations : [];
  if (plan.length && decision.shape.step.step !== 'produce') return null;
  return { stack: advice.stack, cost: decision.shape.cost, plan, done: 0, stage: plan.length ? 'activate' : 'answer', sent: null, start: { revision, token: decision.token } };
}

export type AutoPayMove =
  /** Answer decision `token` and continue as `run`. */
  | { readonly kind: 'send'; readonly token: string; readonly answer: Answer; readonly run: AutoPayRun }
  /** Nothing to send yet; when `run` is given, the run has advanced (a step
   * checked, an answer consumed) and continues as `run`. */
  | { readonly kind: 'wait'; readonly run?: AutoPayRun }
  /** Hand the payment back to the player, saying why. */
  | { readonly kind: 'stop'; readonly note: string }
  /** The spell is cast. */
  | { readonly kind: 'done' };

/** What the driver sees: the latest observation's decision and view, the
 * revision of that decision's context, and the advice read for exactly that
 * decision and revision (null while pending). */
export interface AutoPayNow {
  readonly decision: Decision | null | undefined;
  readonly view: View;
  readonly revision: string | null;
  readonly advice: PaymentAdviceResponse | 'failed' | null;
}

/** The next move of a confirmed run on the latest observation. Each answer
 * goes to the decision in that observation, after checking the decision is
 * the one the plan expects: the offered source, its ability and color, and
 * after each activation exactly the advised pool. The command lifecycle is
 * the auto-pass one (autoPassStep): a token is answered at most once, and a
 * refused answer, an answer that was not consumed, a consumed answer that
 * left the same decision, another decision, a different pool or a failed
 * advice read stops the run. */
export function autoPayMove(run: AutoPayRun, now: AutoPayNow, command: { readonly ready: boolean; readonly settled: string | null }, sent: ReadonlySet<string>): AutoPayMove {
  const move = nextMove(run, now, command, sent);
  return move.kind === 'wait' && move.run === run ? { kind: 'wait' } : move;
}
function nextMove(run: AutoPayRun, now: AutoPayNow, command: { readonly ready: boolean; readonly settled: string | null }, sent: ReadonlySet<string>): AutoPayMove {
  const { decision, view } = now;
  const wait = (): AutoPayMove => ({ kind: 'wait', run });
  if (run.start && (decision?.token !== run.start.token || now.revision !== run.start.revision))
    return { kind: 'stop', note: 'The game changed before auto-pay started; check the payment and confirm again.' };
  if (run.sent !== null) {
    if (decision?.token === run.sent) {
      if (autoPassStep(run.sent, sent, command) === 'player') return { kind: 'stop', note: 'The host did not accept the payment step.' };
      // Ready again only after the refresh that follows the outcome: a
      // consumed answer that left this decision did not advance the payment.
      return command.ready && command.settled === 'consumed' ? { kind: 'stop', note: 'The payment did not advance.' } : wait();
    }
    if (!command.ready) return wait();
    if (command.settled !== 'consumed') return { kind: 'stop', note: 'The game changed before the payment step was taken.' };
    run = { ...run, sent: null };
  }
  const entry = view.stack.find((row) => row.handle === run.stack);
  if (entry?.cast_complete) return { kind: 'done' };
  if (!entry) return { kind: 'stop', note: 'The spell is no longer being cast.' };
  if (!decision || decision.player !== view.viewer) return { kind: 'stop', note: 'Another player acted during the payment.' };
  if (sent.has(decision.token)) return { kind: 'stop', note: 'The payment did not advance.' };
  const send = (answer: Answer | null, next: AutoPayRun, why: string): AutoPayMove =>
    !answer ? { kind: 'stop', note: why } : command.ready ? { kind: 'send', token: decision.token, answer, run: { ...next, sent: decision.token, start: null } } : wait();
  const paying = paymentStack(decision, view) === run.stack && decision.shape.shape === 'pay' && canonical(decision.shape.cost) === canonical(run.cost);
  const step = run.plan[run.done];
  let stage = run.stage;
  if (step && stage === 'ability') {
    if (decision.reason.reason === 'mana_ability') {
      if (decision.reason.source !== step.source) return { kind: 'stop', note: 'A different source asked for its mana ability.' };
      return send(pickOne(decision, (c) => c.candidate === 'mana_ability' && canonical(c.ability) === canonical(step.ability)), { ...run, stage: 'color' }, 'The planned mana ability is not offered.');
    }
    stage = 'color';
  }
  if (step && stage === 'color') {
    if (step.color != null) {
      if (decision.reason.reason !== 'mana_color' || decision.reason.source !== step.source) return { kind: 'stop', note: 'The planned color choice did not come.' };
      const color = step.color;
      return send(pickOne(decision, (c) => c.candidate === 'color' && c.color === color), { ...run, stage: 'check' }, 'The planned color is not offered.');
    }
    stage = 'check';
  }
  if (step && stage === 'check') {
    if (!paying || decision.shape.shape !== 'pay' || decision.shape.step.step !== 'produce') return { kind: 'stop', note: 'An unexpected decision interrupted the payment.' };
    if (!samePool(decision.shape.pool, step.pool_after)) return { kind: 'stop', note: 'The mana pool differs from the plan.' };
    // The checked step is kept even when the next move waits (for advice).
    return nextMove({ ...run, done: run.done + 1, stage: run.done + 1 < run.plan.length ? 'activate' : 'answer' }, now, command, sent);
  }
  if (!paying || decision.shape.shape !== 'pay') return { kind: 'stop', note: 'An unexpected decision interrupted the payment.' };
  if (step && stage === 'activate') {
    const { step: pay } = decision.shape;
    const offered = pay.step === 'produce' ? pay.sources.filter((index) => manaSource(decision.candidates[index]) === step.source) : [];
    return send(offered.length === 1 ? activateAnswer(offered[0]!) : null, { ...run, stage: 'ability' }, 'A planned source is no longer offered.');
  }
  const { advice } = now;
  if (advice === null) return wait();
  if (advice === 'failed') return { kind: 'stop', note: 'Payment advice is unavailable; pay the rest yourself.' };
  if (advice.token !== decision.token) return wait();
  return send(advice.kind === 'answer' && advice.stack === run.stack ? advice.answer : null, { ...run, stage: 'answer' }, 'Auto-pay has no further step; pay the rest yourself.');
}

/** A one-of pick of the single candidate matching, when the decision is a
 * plain one-slot pick that allows it. */
function pickOne(decision: Decision, match: (c: Candidate) => boolean): Answer | null {
  const { shape } = decision;
  const found = decision.candidates.flatMap((c, index) => match(c) ? [index] : []);
  const slot = shape.shape === 'pick' && shape.slots.length === 1 ? shape.slots[0] : undefined;
  if (found.length !== 1 || !slot || slot.subject != null || slot.min > 1 || slot.max < 1 || !slot.allowed.includes(found[0]!)) return null;
  return { answer: 'pick', picks: [[found[0]!]] };
}
