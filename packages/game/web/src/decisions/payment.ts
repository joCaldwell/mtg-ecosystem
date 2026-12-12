import type { Answer, Decision, Observation, PaymentActivation, PassStops, PaymentAdviceResponse } from '@multiverse/game-server-sdk';
import { candidateOption, type DecisionContext, type Label } from './controls.ts';

export type { PaymentActivation, PaymentAdviceResponse } from '@multiverse/game-server-sdk';

/** Paying a spell's mana cost on the table (CR 601.2g–h). Core offers every
 * source and decides legality; the table lights the offered mana abilities
 * and a click activates one. Payment advice is core's read-only preview of
 * the current payment (`POST /v1/matches/{id}/payment-advice`): a plan of
 * activations with the pool after each, or one exact answer. Auto-pay asks
 * the host to follow that advice (Pilot). */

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

/** The stack entry the decision's payment belongs to, when core's advice
 * can address it: the viewer's own producing or spending step, for the top
 * entry (a spell or ability being put on the stack, or one resolving). */
export function paymentStack(decision: Decision | null | undefined, view: View): string | null {
  if (!decision || decision.player !== view.viewer || decision.shape.shape !== 'pay') return null;
  const { reason } = decision, step = decision.shape.step.step;
  const own = (reason.reason === 'mana' && reason.source === null && step === 'produce')
    || (reason.reason === 'spend_mana' && reason.source === null && step === 'spend');
  return own ? view.stack.at(-1)?.handle ?? null : null;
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
  const sources = request.shape.step.sources.map(({ candidate: index }): PaymentSource => {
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

/** The Spend answer when the pool allows exactly one (CR 601.2h): each
 * coloured symbol takes its colour, and the generic part takes either the
 * whole remainder or the only colour left. Null with restricted mana, when
 * the pool cannot pay, or when the generic part has a choice of colours. */
export function onlySpend(shape: PayShape): Answer | null {
  if (shape.step.step !== 'spend' || shape.pool.restricted?.length) return null;
  const left = new Map(Object.entries(shape.pool.unrestricted).map(([color, amount]) => [color, BigInt(amount ?? '0')]));
  const spent = new Map<string, bigint>();
  for (const color of shape.cost.colored) {
    const have = left.get(color) ?? 0n;
    if (have < 1n) return null;
    left.set(color, have - 1n);
    spent.set(color, (spent.get(color) ?? 0n) + 1n);
  }
  const generic = BigInt(shape.cost.generic);
  const rest = [...left].filter(([, amount]) => amount > 0n);
  const total = rest.reduce((n, [, amount]) => n + amount, 0n);
  if (total < generic || (generic > 0n && total !== generic && rest.length > 1)) return null;
  for (const [color, amount] of rest) {
    const take = total === generic ? amount : generic;
    if (take > 0n) spent.set(color, (spent.get(color) ?? 0n) + take);
  }
  return { answer: 'pay', pay: { step: 'spend', unrestricted: Object.fromEntries([...spent].map(([color, amount]) => [color, String(amount)])) } };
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
/** "3 G, 1 U"; restricted mana says so. */
export function poolText(pool: ManaPool): string {
  const parts = [
    ...Object.entries(pool.unrestricted).filter(([, amount]) => amount && amount !== '0').map(([color, amount]) => `${amount} ${color}`),
    ...(pool.restricted ?? []).map((unit) => `${unit.amount} ${unit.color} (restricted)`),
  ];
  return parts.length ? parts.join(', ') : 'empty';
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

/** Asks the host to answer for the seat (`POST /v1/matches/{id}/autopilot`):
 * it keeps the seat's pass stops (none under full control) and, with `pay`,
 * finishes the open payment by core's advice inside the host, so the whole
 * payment costs one round trip. True when the host started paying and the
 * payment moved past that decision; null without a session. */
export type Pilot = (request: { readonly stops: PassStops | null; readonly pay?: { readonly revision: string; readonly token: string } }) => Promise<boolean | null>;

/** A confirmed auto-pay: spell `stack`, the decision it started from and
 * the plan core advised, shown on the table while the host pays. */
export interface AutoPayRun {
  readonly stack: string;
  /** The entry was resolving, not being put on the stack, when the run began. */
  readonly resolving: boolean;
  readonly token: string;
  readonly plan: readonly PaymentActivation[];
}

/** A run from advice for the current decision at `revision`, or null when
 * the advice is for another decision or offers nothing. */
export function startAutoPay(advice: PaymentAdviceResponse | 'failed' | null, decision: Decision | null | undefined, view: View, revision: string | null): AutoPayRun | null {
  if (!advice || advice === 'failed' || advice.kind === 'none' || !decision || revision === null || advice.token !== decision.token
    || advice.revision !== revision || decision.shape.shape !== 'pay' || paymentStack(decision, view) !== advice.stack) return null;
  return { stack: advice.stack, resolving: !!view.stack.at(-1)?.cast_complete, token: decision.token, plan: advice.kind === 'plan' ? advice.activations : [] };
}

export type ManaColor = 'W' | 'U' | 'B' | 'R' | 'G' | 'C';
const COLORS: readonly ManaColor[] = ['W', 'U', 'B', 'R', 'G', 'C'];
/** The mana each source makes in an advised plan, by source handle: what
 * its step added to the pool (`start` is the pool before the plan). */
export function planMana(plan: readonly PaymentActivation[], start: ManaPool): ReadonlyMap<string, readonly ManaColor[]> {
  const total = (pool: ManaPool, color: ManaColor) => BigInt(pool.unrestricted[color] ?? '0')
    + (pool.restricted ?? []).reduce((n, unit) => unit.color === color ? n + BigInt(unit.amount) : n, 0n);
  const made = new Map<string, ManaColor[]>();
  let before = start;
  for (const step of plan) {
    // A pip per mana, at most four of one colour.
    const gained = COLORS.flatMap((color) => {
      const more = total(step.pool_after, color) - total(before, color);
      return Array<ManaColor>(more > 0n ? Number(more > 4n ? 4n : more) : 0).fill(color);
    });
    made.set(step.source, [...(made.get(step.source) ?? []), ...(gained.length ? gained : step.color ? [step.color] : [])]);
    before = step.pool_after;
  }
  return made;
}

const MANA_REASONS = new Set(['mana', 'spend_mana', 'mana_ability', 'mana_color']);

/** A run on the latest observation: running while its decision is open.
 * A cast or activation run is done once its entry is on the stack; a
 * resolution run is stopped while the host hands back a mana step for the
 * still-resolving entry, else done. */
export function autoPayState(run: AutoPayRun, decision: Decision | null | undefined, view: View): 'running' | 'done' | 'stopped' {
  if (decision?.token === run.token) return 'running';
  const entry = view.stack.find((row) => row.handle === run.stack);
  if (!run.resolving) return !entry || entry.cast_complete ? 'done' : 'stopped';
  return entry && decision?.player === view.viewer && MANA_REASONS.has(decision.reason.reason) ? 'stopped' : 'done';
}
