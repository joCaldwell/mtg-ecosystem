import type { Answer, AutopilotRequest, Decision, Observation, PassStops, PaymentAdviceResponse } from '@multiverse/game-server-sdk';
export type PlannedMana = NonNullable<NonNullable<AutopilotRequest['pay']>['plan']>[number];
/** The seat's pass stops (none: the host passes nothing) and the payment to auto-pay. */
export interface AutopilotAsk {
  readonly stops: { readonly [K in keyof PassStops]: PassStops[K] extends readonly (infer T)[] ? readonly T[] : PassStops[K] } | null;
  readonly pay?: { readonly revision: string; readonly token: string; readonly plan?: PlannedMana[] };
}

export type { PaymentActivation, PaymentAdviceResponse } from '@multiverse/game-server-sdk';

type View = Observation['view'];
export type PayShape = Extract<Decision['shape'], { shape: 'pay' }>;
/** A pool as any generated wire type states it: exact amounts per color,
 * and restricted units in core's canonical order. */
interface ManaPool {
  readonly unrestricted: { readonly [color: string]: string | undefined };
  readonly restricted?: readonly { readonly amount: string; readonly color: string }[];
}
type Produce = Extract<PayShape['step'], { step: 'produce' }>;
type ManaOption = Produce['sources'][number]['options'][number];
type ManaCost = PayShape['cost'];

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

interface PaymentSource {
  readonly index: number;
  readonly options: readonly ManaOption[];
  readonly handle: string;
}

/** Each producing source names one permanent and all of its abilities. */
export function paymentSources(request: Decision): PaymentSource[] | null {
  if (request.shape.shape !== 'pay' || request.shape.step.step !== 'produce') return null;
  return request.shape.step.sources.flatMap(({ candidate: index, options }) => {
    const c = request.candidates[index];
    return c?.candidate === 'action' && c.action.action === 'activate_mana'
      ? [{ index, options, handle: c.action.object }] : [];
  });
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
export type Pilot = (request: AutopilotAsk) => Promise<boolean | null>;

/** A confirmed auto-pay: spell `stack`, the decision it started from and
 * the plan core advised, shown on the table while the host pays. */
export interface AutoPayRun {
  readonly stack: string;
  /** The entry was resolving, not being put on the stack, when the run began. */
  readonly resolving: boolean;
  readonly token: string;
  readonly plan: readonly PlannedMana[];
}

/** A run from advice for the current decision at `revision`, or null when
 * the advice is for another decision or offers nothing. */
export function startAutoPay(advice: PaymentAdviceResponse | 'failed' | null, decision: Decision | null | undefined, view: View, revision: string | null): AutoPayRun | null {
  if (!advice || advice === 'failed' || advice.kind === 'none' || !decision || revision === null || advice.token !== decision.token
    || advice.revision !== revision || decision.shape.shape !== 'pay' || paymentStack(decision, view) !== advice.stack) return null;
  return { stack: advice.stack, resolving: !!view.stack.at(-1)?.cast_complete, token: decision.token, plan: advice.kind === 'plan' ? advice.activations : [] };
}

export type ManaColor = 'W' | 'U' | 'B' | 'R' | 'G' | 'C';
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

/** An exact offered activation. Only the wire indices go back to the host. */
export interface Production {
  plan: PlannedMana;
  mana: ManaColor[];
  ability: ManaOption;
  effect: string;
}

export function productions(source: PaymentSource, name: string): Production[] {
  return source.options.flatMap((ability, option) => {
    const effects = ability.effects?.map((e) => {
      switch (e.effect) {
        case 'damage': return e.amount ? `${e.amount} damage` : 'damage';
        case 'life': return e.amount ? `${e.amount} life` : 'life';
        case 'sacrifice': return e.source ? `sacrifice ${name}` : 'sacrifice';
        case 'tap_other': return 'tap another';
        case 'other': return 'additional effect';
      }
    });
    const effect = effects?.join(', ') || (ability.reversible ? '' : 'irreversible');
    return (ability.outputs.length ? ability.outputs : [[]]).map((mana, output) => ({
      plan: { source: source.handle, option, ...(ability.outputs.length && { output }) }, mana, ability, effect,
    }));
  });
}

// Generic spending follows contracts/src/mana_spend.rs. Keep quantities exact
// and only expand the first few generic pips, even for very large X.
const ORDER: ManaColor[] = ['B', 'G', 'W', 'U', 'R', 'C'];
type Pool = Map<ManaColor, bigint>;
function allocate(pool: Pool, cost: ManaCost) {
  const missing: ManaColor[] = [];
  const colored = cost.colored.map((color) => {
    const have = pool.get(color) ?? 0n;
    if (have) pool.set(color, have - 1n);
    else missing.push(color);
    return { color, open: !have };
  });
  const generic: ManaColor[] = [];
  let due = BigInt(cost.generic);
  for (const color of ORDER) {
    const have = pool.get(color) ?? 0n;
    const take = have < due ? have : due;
    pool.set(color, have - take);
    due -= take;
    for (let i = 0; i < take && generic.length < 8; i++) generic.push(color);
  }
  return { colored, generic, missing, due, covered: !missing.length && !due };
}

/** Preview the staged pool. A producer that needs funding opens a nested
 * cost. Its output joins the pool only after that cost has been paid. */
export function preview(shape: PayShape, plan: readonly Production[]) {
  const pool: Pool = new Map(ORDER.map((color) => [color, BigInt(shape.pool.unrestricted[color] ?? '0')]));
  const add = (color: ManaColor, count = 1n) => pool.set(color, (pool.get(color) ?? 0n) + count);
  for (const unit of shape.pool.restricted ?? []) add(unit.color, BigInt(unit.amount));
  const pending: Production[] = [];
  for (const step of plan) {
    pending.push(step);
    while (pending.length) {
      const { ability, mana } = pending.at(-1)!;
      if (ability.cost) {
        if (!allocate(new Map(pool), ability.cost).covered) break;
        allocate(pool, ability.cost);
      }
      for (const c of mana) add(c);
      pending.pop();
    }
  }
  const paid = allocate(pool, shape.cost);
  return { ...paid, covered: paid.covered && !pending.length, funding: pending.at(-1)?.ability.cost };
}

/** Prefer still-needed symbols, then a harmless production for generic.
 * A tie or a side effect always leaves the choice on the source. */
export function rankOutputs(choices: Production[], paid: ReturnType<typeof preview>) {
  const need = paid.funding?.colored ?? paid.missing;
  const rank = (p: Production) => (p.mana.some(c => need.includes(c)) ? 0 : 4)
    + (p.effect ? 2 : 0) + (p.ability.cost || p.ability.restricted ? 1 : 0);
  choices.sort((a, b) => rank(a) - rank(b));
  const best = choices[0];
  return best && !best.effect && best.mana.length && (!choices[1] || rank(choices[1]) > rank(best)) ? best : null;
}

/** Keep manual picks in order, fill from core, then prune redundant
 * suggestions. A partial suggestion can still fund a nested ability. */
export function fillPlan(shape: PayShape, manual: readonly Production[], advice: readonly Production[]) {
  const result = [...manual];
  for (const step of advice) {
    if (preview(shape, result).covered) break;
    if (!result.some(p => p.plan.source === step.plan.source)) result.push(step);
  }
  for (let i = result.length - 1; i >= manual.length; i--) {
    if (preview(shape, result.filter((_, j) => j !== i)).covered) result.splice(i, 1);
  }
  return result;
}
