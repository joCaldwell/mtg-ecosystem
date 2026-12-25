import type { Answer, AutopilotRequest, AutopilotResult, Decision, DecisionContext, Observation, PassStops, PaymentAdviceResponse } from '@multiverse/game-server-sdk';
import { costSymbols, costText, costTotal, manaPool, partKey } from '../mana/cost.ts';
export type PlannedMana = NonNullable<NonNullable<AutopilotRequest['pay']>['plan']>[number];
/** What picked mana pays: a part of the payment, or a planned source's own cost. */
export type ManaUse = NonNullable<PlannedMana['pays']>;
/** Reserve mana, or mana a used source makes to spare, that the player picked for one use. */
export type ReservePick = NonNullable<NonNullable<AutopilotRequest['pay']>['reserve']>[number];
/** One colored symbol of the cost, its generic mana, or mana only some mana pays. */
export type CostPart = Extract<ManaUse, { use: 'part' }>['part'];
/** Core's judgement of the staged plan (view/src/pay_staged.rs). */
export type StagedPayment = NonNullable<PaymentAdviceResponse['staged']>;
export type PaymentProgress = StagedPayment['paid'];
/** The seat's pass stops (absent: kept), the payment to auto-pay and the
 * decision to answer now by the host's verdict; none of them reads the
 * host's status. */
export interface AutopilotAsk {
  readonly stops?: PassStops;
  readonly pay?: { readonly revision: string; readonly token: string; readonly plan?: PlannedMana[]; readonly taps?: StagedPayment['taps']; readonly reserve?: readonly ReservePick[] };
  readonly answer?: string;
}

export type { AutopilotResult, PassStops, PaymentActivation, PaymentAdviceResponse, PilotNamed, PilotPass, PilotStatus } from '@multiverse/game-server-sdk';

type View = Observation['view'];
export type PayShape = Extract<Decision['shape'], { shape: 'pay' }>;
/** Mana as core lists it, in a player's pool or in what a payment may spend. */
export type ManaPool = View['players'][number]['mana'];
type SpareMana = Extract<ReservePick['mana'], { from: 'spare' }>;
/** A `ReservePick` by its mana's key: its place in the pool can change between two decisions of one payment. `spare` is a
 * used source's mana, which is in no pool yet. */
export type HeldMana = Omit<ReservePick, 'mana'> & { readonly key: string; readonly spare?: SpareMana };
type Produce = Extract<PayShape['step'], { step: 'produce' }>;
type ManaOption = Produce['sources'][number]['options'][number];
type ManaCost = PayShape['cost'];

/** What the decision's payment is for, as core anchors it (a stack entry,
 * a special action's object or a declaration), when core's advice can
 * address it: the viewer's own producing or spending step. */
export type PaymentAnchor = NonNullable<PayShape['anchor']>;
export function paymentAnchor(decision: Decision | null | undefined, view: View): PaymentAnchor | null {
  if (!decision || decision.player !== view.viewer || decision.shape.shape !== 'pay') return null;
  const { reason } = decision, step = decision.shape.step.step;
  const own = (reason.reason === 'mana' && reason.source === null && step === 'produce')
    || (reason.reason === 'spend_mana' && reason.source === null && step === 'spend');
  return own ? decision.shape.anchor ?? null : null;
}

/** One string per anchor, for keys and comparison. */
export function anchorKey(anchor: PaymentAnchor | null): string | null {
  return !anchor ? null : anchor.anchor === 'stack' ? `stack:${anchor.stack}` : anchor.anchor === 'object' ? `object:${anchor.object}` : 'declaration';
}

interface PaymentSource {
  readonly index: number;
  readonly options: readonly ManaOption[];
  readonly handle: string;
  /** Core's word on a creature: `own` makes mana by itself, `other` only by a grant. */
  readonly creature?: Produce['sources'][number]['creature'];
}

/** Each producing source names one permanent and all of its abilities. */
export function paymentSources(request: Decision): PaymentSource[] | null {
  if (request.shape.shape !== 'pay' || request.shape.step.step !== 'produce') return null;
  return request.shape.step.sources.flatMap(({ candidate: index, options, creature }) => {
    const c = request.candidates[index];
    return c?.candidate === 'action' && c.action.action === 'activate_mana'
      ? [{ index, options, handle: c.action.object, ...(creature && { creature }) }] : [];
  });
}

/** Finishing production; `undo` returns the produced mana if the payment fails. */
export function finishAnswer(undo: boolean): Answer {
  return { answer: 'pay', pay: { step: 'finish', undo_on_failure: undo } };
}

export const samePart = (a: CostPart, b: CostPart) => partKey(a) === partKey(b);
/** The parts a cost still owes, those the least mana pays first, each once. */
export const costParts = (cost: ManaCost): CostPart[] => [...(cost.parts ?? []).flatMap(({ amount, by }) => amount === '0' ? [] : [{ only: by }]),
  ...[...new Set(cost.colored)].map((color) => ({ color })), ...(cost.generic === '0' ? [] : ['generic' as const])];
/** Whether mana pays a part of the cost, not a planned source's own cost. */
export const paysPart = (pays: PaidRow['pays']): pays is CostPart => pays === 'generic' || !('source' in pays);
/** The part of the cost, or the source, that picked mana pays. */
export const usePart = (pays: ManaUse | null | undefined): CostPart | null => pays?.use === 'part' ? pays.part : null;
export const useSource = (pays: ManaUse | null | undefined): string | null => pays?.use === 'source' ? pays.source : null;
/** Mana core counted, and what it pays: a part of the cost, or a planned source's own cost. */
export type PaidRow = PaymentProgress['left'][number] & { readonly pays: CostPart | { readonly source: string } };
/** All that `progress` pays, by the parts of the `owed` cost it was told in, and what is picked for the source that waits. */
export function paidRows(progress: PaymentProgress, owed: ManaCost): PaidRow[] {
  return [...progress.colored.flatMap((paid, i) => paid ? [{ ...paid, pays: { color: owed.colored[i]! } }] : []),
    ...(progress.parts ?? []).flatMap((paid, i) => paid.map((mana) => ({ ...mana, pays: { only: owed.parts![i]!.by } }))),
    ...progress.generic.map((paid) => ({ ...paid, pays: 'generic' as const })),
    ...[...progress.funded, ...progress.funding ? [progress.funding] : []].flatMap(({ source, paid }) => paid.map((mana) => ({ ...mana, pays: { source } })))];
}
/** The planned sources core still waits to have paid, newest last: `planned` in order, less those `funded` once for each use. */
export function waitingSources(planned: readonly string[], costs: (source: string) => boolean, { funded }: Pick<PaymentProgress, 'funded'>): string[] {
  const paid = funded.map(({ source }) => source);
  return planned.filter((id) => { const at = paid.indexOf(id); if (at >= 0) paid.splice(at, 1); return at < 0 && costs(id); });
}
/** The sources whose mana paid `id`'s own cost by core's count, and theirs in turn; `only`: those whose mana all went there. */
export function funders(id: string, rows: readonly PaidRow[], only = false): string[] {
  const of = (row: PaidRow) => row.from.from === 'step' ? row.from.source : null, into = (row: PaidRow) => !paysPart(row.pays) && row.pays.source === id;
  const own = [...new Set(rows.flatMap((row) => into(row) ? of(row) ?? [] : []))].filter((source) => source !== id && (!only || rows.every((row) => of(row) !== source || into(row))));
  return own.flatMap((source) => [source, ...funders(source, rows, only)]);
}
/** The reserve mana core spent by itself, as the player's own picks, or the mana `made` by a source used since. Mana
 * with a rule never pays a source's own cost by hand. */
export function heldMana(rows: readonly PaidRow[], pool: ManaPool, made?: Production): HeldMana[] {
  return rows.flatMap(({ color, amount, from, pays }): HeldMana[] => {
    const key = made ? from.from === 'step' && from.source === made.plan.source && color ? made.ability.kinds?.[color] ?? color : null
      : from.from === 'pool' ? pool[from.group]?.key : null;
    if (!key) return [];
    return paysPart(pays) ? [{ key, amount, pays: { use: 'part', part: pays } }]
      : pool.find(mana => mana.key === key)?.rule ? [] : [{ key, amount, pays: { use: 'source', source: pays.source } }];
  });
}
/** Which of a by-hand payment's uses happened before core stopped the run with a question (which
 * creature to sacrifice): a use whose mana is new in the pool (`before` the run, `now`) becomes that
 * mana, paying what it paid; null stays picked, so a source used several times (Phyrexian Altar)
 * keeps the uses still to come. A source no longer offered, and the one that asked, were used. */
export function spentUses(uses: readonly Production[], rows: readonly PaidRow[], before: ManaPool, now: ManaPool,
  offered: (source: string) => boolean, asker: string | null | undefined): (HeldMana[] | null)[] {
  const fresh = new Map<string, bigint>();
  const count = (pool: ManaPool, sign: bigint) => pool.forEach(({ key, amount }) => fresh.set(key, (fresh.get(key) ?? 0n) + sign * BigInt(amount)));
  count(now, 1n);
  count(before, -1n);
  const unpaid = rows.map((row) => ({ ...row, amount: BigInt(row.amount) }));
  const spent: (HeldMana[] | null)[] = uses.map(() => null);
  const keyOf = (use: Production, color: ManaColor) => use.ability.kinds?.[color] ?? color;
  const take = (use: Production, at: number, surely: boolean) => {
    const found = use.mana.length > 0 && use.mana.every((color) =>
      (fresh.get(keyOf(use, color)) ?? 0n) >= BigInt(use.mana.filter((other) => keyOf(use, other) === keyOf(use, color)).length));
    if (!found && !surely) return false;
    // Mana chosen on activation is known only by what core counted for the source.
    spent[at] = use.mana.length ? use.mana.flatMap((color): HeldMana[] => {
      const key = keyOf(use, color), left = fresh.get(key) ?? 0n;
      if (left < 1n) return [];
      fresh.set(key, left - 1n);
      const mine = unpaid.filter((row) => row.amount > 0n && row.from.from === 'step' && row.from.source === use.plan.source && row.color === color);
      const part = usePart(use.plan.pays), source = useSource(use.plan.pays);
      const row = mine.find(({ pays }) => paysPart(pays) ? part && samePart(pays, part) : pays.source === source) ?? mine[0];
      if (!row) return [];
      row.amount -= 1n;
      if (paysPart(row.pays)) return [{ key, amount: '1', pays: { use: 'part', part: row.pays } }];
      return now.find((mana) => mana.key === key)?.rule ? [] : [{ key, amount: '1', pays: { use: 'source', source: row.pays.source } }];
    }) : heldMana(rows, now, use);
    return true;
  };
  const at = (of: (source: string) => boolean) => uses.flatMap((use, i) => spent[i] === null && of(use.plan.source) ? [{ use, i }] : []);
  for (const { use, i } of at((source) => !offered(source))) take(use, i, true);
  at((source) => source === asker).forEach(({ use, i }, n) => take(use, i, n === 0));
  for (const { use, i } of at((source) => source !== asker)) take(use, i, false);
  return spent;
}
/** Core's own picks, those from `pool` held by key. */
export const heldPicks = (picks: readonly ReservePick[], pool: ManaPool): HeldMana[] => picks.flatMap(({ mana, ...pick }): HeldMana[] =>
  mana.from === 'spare' ? [{ ...pick, key: mana.color, spare: mana }] : pool[mana.group] ? [{ ...pick, key: pool[mana.group]!.key }] : []);
/** Picks as core takes them: each kind of mana for one use once, by its place in `pool`. */
export function reservePicks(picks: readonly HeldMana[], pool: ManaPool): ReservePick[] {
  const merged = new Map<string, ReservePick>();
  for (const { key, spare, amount, pays } of picks) {
    const group = pool.findIndex(mana => mana.key === key), mana = spare ?? (group >= 0 ? { from: 'pool' as const, group } : null);
    const use = JSON.stringify([mana, pays]), same = merged.get(use);
    if (mana) merged.set(use, { mana, pays, amount: String(BigInt(same?.amount ?? 0) + BigInt(amount)) });
  }
  return [...merged.values()];
}
/** CR 609.4b, 118.14, 106.1b: which mana pays the owed symbols, when not only their own.
 * Colorless is no color, so a {C} core still counts apart needs its own. */
export function anyManaText({ any_mana, cost }: PayShape): string | null {
  if (!any_mana) return null;
  return any_mana.spend === 'any_type' ? 'Any type can pay' : `Any color can pay${cost.colored.includes('C') ? ' all but {C}' : ''}`;
}
/** What an option costs now, as core labels it: "{X}{R}" keeps each {X} still to
 * choose (CR 107.3a), and says what reductions take off it. Empty when core names no price. */
export function priceText({ x = 0, mana, less }: Pick<NonNullable<DecisionContext['candidates']>[number], 'x' | 'mana' | 'less'>): string {
  const rest = mana && (!x || costTotal(mana)) ? costText(mana) : '';
  return `${'{X}'.repeat(x)}${rest}${x && less != null ? ` · {${less}} less` : ''}`;
}
type HybridSymbol = NonNullable<ManaOption['hybrid']>[number];
/** A hybrid or Phyrexian symbol's token as printed: `B/G`, `2/W`, `B/P`, `G/U/P` (CR 107.4e-f). */
export function hybridToken(symbol: HybridSymbol): string {
  const halves = symbol.colors.map(c => c === 'pay_two_life' ? 'P' : c === 'pay_two_generic' ? '2' : c);
  return halves.sort((a, b) => Number(b === '2') - Number(a === '2')).join('/');
}
type HybridPayment = HybridSymbol['colors'][number];
const colorHalf = (half: HybridPayment): half is ManaColor => half !== 'pay_two_life' && half !== 'pay_two_generic';
/** CR 107.4e: the production with its hybrid halves announced, in symbol
 * order, as far as they are decided: those given (core's or the player's),
 * then the player's pick for the next symbol, `ask`. Core's strip takes only
 * colour halves (pay_staged.rs `announced`), so a symbol with a life or
 * generic half leaves the whole announcement to the seat, which keeps that
 * half on offer. */
export function announce(p: Production, canPay?: (color: ManaColor) => boolean): { p: Production; ask: { symbol: HybridSymbol; colors: ManaColor[] } | null } {
  const symbols = p.ability.hybrid ?? [], chosen = [...p.plan.hybrid ?? []];
  while (chosen.length < symbols.length) {
    const symbol = symbols[chosen.length]!, all = symbol.colors.filter(colorHalf);
    if (all.length < symbol.colors.length) { const { hybrid: _, ...plan } = p.plan; return { p: { ...p, plan }, ask: null }; }
    const possible = canPay ? all.filter(canPay) : all, colors = possible.length ? possible : all;
    if (colors.length > 1 && colors[0] !== colors[1]) return { p: { ...p, plan: { ...p.plan, hybrid: chosen } }, ask: { symbol, colors } };
    chosen.push(colors[0]!);
  }
  return { p: symbols.length ? { ...p, plan: { ...p.plan, hybrid: chosen } } : p, ask: null };
}
/** Core's pick among an activation's hybrid outcomes (CR 107.4e, 602.2b)
 * that is the announced halves: the same total in any pip order. */
export function hybridPick(decision: Decision, halves: readonly HybridPayment[]): Answer | null {
  const { shape } = decision, count = (half: HybridPayment) => halves.filter(h => h === half).length;
  if (decision.reason.reason !== 'mana_cost_choices' || shape.shape !== 'pick' || shape.slots.length !== 1) return null;
  const colored = halves.filter(colorHalf).sort().join(), generic = String(2 * count('pay_two_generic')), life = String(2 * count('pay_two_life'));
  const index = shape.slots[0]!.allowed.find(i => { const c = decision.candidates[i];
    return c?.candidate === 'cost_outcome' && c.cost.generic === generic && [...c.cost.colored].sort().join() === colored && (c.life ?? '0') === life; });
  return index === undefined ? null : { answer: 'pick', picks: [[index]] };
}
/** A hybrid symbol of the spell or ability being paid for, announced as one `half` but open until that is paid: `at` is its place among the halves. */
export interface OpenHybrid { readonly symbol: HybridSymbol; readonly half: HybridPayment; readonly at: number }
/** Core's open symbols whose half is a matter of mana alone; one that life can pay stays as it was answered. */
export function openHybrids(hybrid: readonly Omit<OpenHybrid, 'at'>[] = []): OpenHybrid[] {
  return hybrid.flatMap(({ symbol, half }, at) => symbol.colors.includes('pay_two_life') ? [] : [{ symbol, half, at }]);
}
/** The part of the cost a half is, for the mana that pays it. */
export function halfPart(half: HybridPayment): CostPart { return colorHalf(half) ? { color: half } : 'generic'; }
/** The open symbols `cost` still owes whole: the printed symbols of a color, and other generic mana, are paid before them. */
export function owedHybrids(open: readonly OpenHybrid[], cost: ManaCost): OpenHybrid[] {
  const colored: string[] = [...cost.colored];
  let generic = BigInt(cost.generic);
  return open.filter(({ half }) => {
    if (half === 'pay_two_generic') { if (generic < 2n) return false; generic -= 2n; return true; }
    const at = colored.indexOf(half);
    if (at >= 0) colored.splice(at, 1);
    return at >= 0;
  });
}
/** The cost's symbols, each open one as it is printed: "{2}{R/W}", never the half it stands at. */
export function openSymbols(cost: ManaCost, open: readonly OpenHybrid[]): ReturnType<typeof costSymbols> {
  const owed = owedHybrids(open, cost), twos = owed.filter(({ half }) => half === 'pay_two_generic');
  const rest = costSymbols({ ...cost, generic: String(BigInt(cost.generic) - 2n * BigInt(twos.length)) }).filter(({ symbol }) => symbol !== '0' || !owed.length);
  const tokens = owed.filter(({ half }) => half !== 'pay_two_generic');
  for (const symbol of rest.toReversed()) {
    const { part } = symbol, at = tokens.findLastIndex(({ half }) => part !== 'generic' && 'color' in part && part.color === half);
    if (at >= 0) symbol.symbol = hybridToken(tokens.splice(at, 1)[0]!.symbol);
  }
  return [...rest, ...twos.map(({ symbol }, i) => ({ part: 'generic' as const, at: i + 1, symbol: hybridToken(symbol) }))];
}
/** The symbol, and its half, that mana of one of `colors` pays once it is announced anew: by its color, else, for mana
 * that pays nothing as it stands (`any`), as generic mana. */
export function otherHalf(owed: readonly OpenHybrid[], colors: readonly ManaColor[], any = false): { at: number; half: HybridPayment } | null {
  for (const { symbol, half, at } of owed) {
    const color = symbol.colors.filter(colorHalf).find((other) => other !== half && colors.includes(other));
    if (color) return { at, half: color };
  }
  const two = any && colors.length ? owed.find(({ symbol, half }) => half !== 'pay_two_generic' && symbol.colors.includes('pay_two_generic')) : undefined;
  return two ? { at: two.at, half: 'pay_two_generic' } : null;
}
/** A mana option's own cost, hybrid symbols included; empty when it has none. */
export function optionCostText(option: Pick<ManaOption, 'cost' | 'hybrid'>): string {
  const hybrid = (option.hybrid ?? []).map(h => `{${hybridToken(h)}}`).join('');
  const mana = option.cost && (costTotal(option.cost) || !hybrid) ? costText(option.cost) : '';
  return mana + hybrid;
}
/** "3 G, 1 U", then what sets some of it apart: "3 G (1 from a snow source)". */
export function poolText(pool: ManaPool): string {
  const { mana, kinds = [] } = manaPool(pool);
  return Object.entries(mana).map(([color, amount]) => {
    const apart = kinds.filter((kind) => kind.color === color).map(({ text }) => text).join('; ');
    return `${amount} ${color}${apart && ` (${apart})`}`;
  }).join(', ') || 'empty';
}

/** The outcome of one advice read, for the decision and staged plan it
 * was made for: core's advice, or `failed` when the read failed or answered
 * another decision. No outcome yet means the read is pending. */
export interface AdviceRead {
  readonly revision: string;
  readonly token: string;
  /** The staged plan and reserve picks read, as `stagedKey` states them. */
  readonly staged: string;
  readonly advice: PaymentAdviceResponse | 'failed';
  /** `countFallsShort` for this decision: the player may continue on a short count. */
  readonly uncounted?: boolean;
}
export interface AdviceRequest {
  readonly revision: string;
  readonly token: string;
  readonly staged: readonly PlannedMana[];
  /** The reserve mana the player picked: present, even empty, when paying by hand, and core then spends no other. */
  readonly reserve?: readonly ReservePick[] | undefined;
}
export const stagedKey = (staged: readonly PlannedMana[], reserve?: readonly ReservePick[]) =>
  JSON.stringify([staged.map(p => [p.source, p.option, p.output ?? null, p.hybrid ?? [], p.pays ?? null, p.takes ?? []]), reserve?.map(p => [p.mana, p.pays, p.amount]) ?? null]);
/** CR 106.12a, 605.1b: core lays its whole plan out, staged or as the fill, yet
 * its count of those sources falls short, because it leaves out mana that a
 * doubler or a "tapped for mana" trigger adds. A pick that takes a creature the
 * plan taps breaks the plan, and so does another order once a source costs mana
 * (CR 605.3a): there the count is right. */
export function countFallsShort({ advice, staged }: PaymentAdviceResponse, picks: readonly PlannedMana[], { candidates, shape }: Decision): boolean {
  const count = staged?.projected ?? staged?.paid;
  if (advice.kind !== 'plan' || !staged || !count || count.covered || count.funding || shape.shape !== 'pay' || shape.step.step !== 'produce') return false;
  const laid = [...picks, ...staged.fill].map(({ pays: _, takes: __, ...p }) => stagedKey([p]));
  const plan = advice.activations.map(({ source, option, output, hybrid }) => stagedKey([{ source, option, ...(output != null && { output }), ...(hybrid && { hybrid }) }]));
  if (shape.step.sources.some(s => s.options.some(o => o.cost || o.hybrid?.length))) return laid.join() === plan.join();
  return plan.every(step => laid.includes(step)) && !advice.taps.some(t => { const c = candidates[t.candidate]; return c?.candidate === 'object' && picks.some(p => p.source === c.object); });
}
/** Reads the advice for one decision and staged plan. The read is aborted
 * when either changes or the table closes, and a late answer is dropped. */
export type Advise = (request: AdviceRequest, signal: AbortSignal) => Promise<PaymentAdviceResponse | null>;
export function loadAdvice(advise: Advise, request: AdviceRequest, decision: Decision, done: (read: AdviceRead) => void): () => void {
  const abort = new AbortController();
  const staged = stagedKey(request.staged, request.reserve);
  const finish = (advice: PaymentAdviceResponse | 'failed') => {
    if (abort.signal.aborted) return;
    const uncounted = advice !== 'failed' && countFallsShort(advice, request.staged, decision);
    done({ revision: request.revision, token: request.token, staged, uncounted, advice });
  };
  advise(request, abort.signal).then(
    (advice) => finish(advice && advice.token === request.token && advice.revision === request.revision ? advice : 'failed'),
    () => finish('failed'),
  );
  return () => abort.abort();
}
/** The read's advice when it was made for this decision at this revision,
 * for any staged plan; null while no such read has finished. */
export function adviceAt(read: AdviceRead | null, revision: string | null, token: string | null | undefined): PaymentAdviceResponse | 'failed' | null {
  return read && revision !== null && read.revision === revision && read.token === token ? read.advice : null;
}

/** Asks the host to answer for the seat (`POST /v1/matches/{id}/autopilot`):
 * it keeps the seat's pass stops, passes and declares by them, answers the
 * asked decision by its verdict and, with `pay`, finishes the open payment
 * by core's advice inside the host, so the whole payment costs one round
 * trip. The result says whether the payment moved past that decision and
 * the autopilot's status; null without a session. */
export type Pilot = (request: AutopilotAsk, signal?: AbortSignal) => Promise<AutopilotResult | null>;

/** A confirmed auto-pay: the payment's `anchor`, the decision it started
 * from and the plan core advised, shown on the table while the host pays. */
export interface AutoPayRun {
  readonly anchor: PaymentAnchor;
  /** A stack anchor's entry was resolving, not being put on the stack, when the run began. */
  readonly resolving: boolean;
  readonly token: string;
  readonly plan: readonly PlannedMana[];
  readonly taps: StagedPayment['taps'];
  /** The reserve mana picked by hand; absent, core spends what it advised. */
  readonly reserve?: readonly ReservePick[] | undefined;
  /** By core's count it pays the whole cost: false for the first part of one, paid by hand. */
  readonly whole: boolean;
}

/** A run from advice for the current decision at `revision`, or null when
 * the advice is for another decision or offers nothing. */
export function startAutoPay(advice: PaymentAdviceResponse | 'failed' | null, decision: Decision | null | undefined, view: View, revision: string | null): AutoPayRun | null {
  const advised = advice && advice !== 'failed' ? advice.advice : null;
  if (!advice || advice === 'failed' || !advised || advised.kind === 'none' || !decision || revision === null || advice.token !== decision.token
    || advice.revision !== revision || decision.shape.shape !== 'pay' || anchorKey(paymentAnchor(decision, view)) !== anchorKey(advised.anchor)) return null;
  return { anchor: advised.anchor, resolving: advised.anchor.anchor === 'stack' && !!view.stack.at(-1)?.cast_complete, token: decision.token, plan: advised.kind === 'plan' ? advised.activations : [],
    taps: advised.kind === 'plan' ? advised.taps : [], whole: true };
}

export type ManaColor = 'W' | 'U' | 'B' | 'R' | 'G' | 'C';
/** Decisions core asks inside a payment: mana sources, their colours and spending. */
const MANA_REASONS = new Set(['mana', 'spend_mana', 'mana_ability', 'mana_color']);

/** A run on the latest observation: running while its decision is open.
 * A cast or activation run is done once its entry is on the stack. A
 * resolution, special-action or declaration run is stopped while the host
 * hands back a mana step (for a resolution, of the still-resolving entry),
 * else done: a non-stack anchor has no entry to read. */
export function autoPayState(run: AutoPayRun, decision: Decision | null | undefined, view: View): 'running' | 'done' | 'stopped' {
  if (decision?.token === run.token) return 'running';
  const handedBack = decision?.player === view.viewer && MANA_REASONS.has(decision.reason.reason);
  if (run.anchor.anchor !== 'stack') return handedBack ? 'stopped' : 'done';
  const { stack } = run.anchor, entry = view.stack.find((row) => row.handle === stack);
  if (!run.resolving) return !entry || entry.cast_complete ? 'done' : 'stopped';
  return entry && handedBack ? 'stopped' : 'done';
}

/** An exact offered activation. Only the wire indices go back to the host. */
export interface Production {
  plan: PlannedMana;
  mana: ManaColor[];
  ability: ManaOption;
  /** The source's name, as its effects say it. */
  name: string;
  effect: string;
}

type ManaEffect = NonNullable<ManaOption['effects']>[number];
function effectText(e: ManaEffect, name: string): string {
  switch (e.effect) {
    case 'damage': return e.amount ? `${e.amount} damage` : 'damage';
    case 'life': return e.amount ? `${e.amount} life` : 'life';
    case 'sacrifice': return e.source ? `sacrifice ${name}` : 'sacrifice';
    case 'exile': return e.source ? `exile ${name}` : 'exile';
    case 'return_to_hand': return `return ${e.source ? name : 'another'} to hand`;
    case 'discard': return 'discard';
    case 'last_use': return `the only use of ${name}`;
    case 'tap_other': return 'tap another';
    case 'remove_counters': return 'remove counters';
    case 'energy': return `${e.amount} energy`;
    case 'step': return e.text.charAt(0).toLowerCase() + e.text.slice(1);
    case 'other': return 'additional effect';
  }
}

export function productions(source: PaymentSource, name: string): Production[] {
  return source.options.flatMap((ability, option) => {
    const effect = ability.effects?.map((e) => effectText(e, name)).join(', ') || (ability.reversible ? '' : 'irreversible');
    return (ability.outputs.length ? ability.outputs : [[]]).map((mana, output) => ({
      plan: { source: source.handle, option, ...(ability.outputs.length && { output }) }, mana, ability, name, effect,
    }));
  });
}

/** An activation listed with no mana at all (X at 0, no counters); no list means too many to name. */
export const addsNothing = ({ outputs }: Pick<ManaOption, 'outputs'>) => outputs.length === 1 && !outputs[0]!.length;

/** What a mana ability does to the objects picked for its cost: the word that asks for one, and what one then is. */
const TAKE_WORDS = { sacrifice: ['Sacrifice', 'sacrificed'], exile: ['Exile', 'exiled'], return_to_hand: ['Return', 'returned'], discard: ['Discard', 'discarded'], tap_other: ['Tap', 'tapped'] } as const;
const takesSource = ({ effects = [] }: ManaOption) => effects.some((e) => 'source' in e && e.source);
function takeEffect({ effects = [] }: ManaOption): keyof typeof TAKE_WORDS | null {
  const kinds = effects.flatMap((e) => e.effect in TAKE_WORDS && !('source' in e && e.source) ? [e.effect as keyof typeof TAKE_WORDS] : []);
  return kinds.find((kind) => kind !== 'tap_other') ?? kinds[0] ?? null;
}
export const takeWords = (ability: ManaOption): readonly [string, string] => { const effect = takeEffect(ability); return effect ? TAKE_WORDS[effect] : ['Choose', 'chosen']; };
/** The question for that pick, in the cost's own printed words where `text` has them once: "Sacrifice a creature for Phyrexian Altar". */
export function takeQuestion(ability: ManaOption, text: string | null | undefined, name: string): string {
  const verb = takeWords(ability)[0], costs = (text ?? '').replace(/\([^)]*\)/g, '').split('\n').flatMap((line) => /^([^:"]+): Add\b/.exec(line)?.[1]?.split(', ') ?? []);
  const said = [...new Set(costs.filter((cost) => cost.startsWith(`${verb} `)))];
  return `${said.length === 1 ? said[0]!.replace(/ you control$/, '') : `Choose what to ${verb === 'Choose' ? 'use' : verb.toLowerCase()}`} for ${name}`;
}
/** What the `staged` uses give up, and what they tap. */
function spentBy(staged: readonly Production[]) {
  const gone = new Set<string>(), tapped = new Set<string>();
  for (const { plan, ability: used } of staged) {
    const effect = takeEffect(used);
    if (used.taps) tapped.add(plan.source);
    if (takesSource(used)) gone.add(plan.source);
    if (effect) for (const id of plan.takes ?? []) (effect === 'tap_other' ? tapped : gone).add(id);
  }
  return { gone, tapped };
}
/** Whether using `source` up for `ability` too leaves what `limit` keeps for the rest of the cost. */
export function withinLimit(limit: NonNullable<NonNullable<ManaOption['takes']>['limit']>, ability: ManaOption, source: string, staged: readonly Production[], at: (candidate: number) => string | null): boolean {
  const { gone, tapped } = spentBy(staged), among = new Set(limit.among.flatMap((candidate) => at(candidate) ?? []));
  const usedUp = (id: string) => gone.has(id) || limit.tapped && tapped.has(id);
  return !among.has(source) || usedUp(source) || !(takesSource(ability) || limit.tapped && ability.taps) || [...among].filter(usedUp).length < limit.most;
}
/** What `ability` of `source` can still take after the `staged` uses, those `picked` for it included: of what core offers, less what a use before it
 * gave up or tapped, and less what `limit` keeps for the rest of the cost. `at` reads a candidate's handle. */
export function takeable(ability: ManaOption, source: string, staged: readonly Production[], picked: readonly string[], at: (candidate: number) => string | null): string[] {
  const { from = [], limit } = ability.takes ?? {}, { gone, tapped } = spentBy(staged), taps = takeEffect(ability) === 'tap_other';
  const handles = (of: readonly number[]) => of.flatMap((candidate) => at(candidate) ?? []), among = new Set(handles(limit?.among ?? []));
  const usedUp = (id: string) => gone.has(id) || !!limit?.tapped && tapped.has(id) || id === source && (takesSource(ability) || !!limit?.tapped && !!ability.taps);
  const counts = (id: string) => (!taps || !!limit?.tapped) && among.has(id) && !usedUp(id);
  const room = limit ? limit.most - [...among].filter(usedUp).length - picked.filter(counts).length : 0;
  return handles(from).filter((id) => !gone.has(id) && !(taps && tapped.has(id)) && (picked.includes(id) || !counts(id) || room > 0));
}

/** Whether any of a source's mana can pay here: not spend-restricted away from this cost (CR 106.6),
 * and more than nothing. */
export const canPayWith = (productions: readonly Production[]) =>
  productions.some(({ ability }) => (!ability.restricted || ability.eligible) && !addsNothing(ability));

/** The activations of one source when they differ in nothing but the mana they make; none when a cost, an effect or a rule tells some apart. */
export function sameButMana(all: readonly Production[]): readonly Production[] {
  const kind = (p: Production) => JSON.stringify([p.effect, optionCostText(p.ability), p.ability.rule ?? null, p.ability.restricted, p.mana.length]);
  return all.every((p) => p.mana.length > 0 && kind(p) === kind(all[0]!)) ? all : [];
}

/** What a whole plan does besides its mana: one total each of the damage,
 * life and energy its sources name, one count of like sacrifices, every other effect source by source. */
export function planEffects(plan: readonly Production[]): string[] {
  const totals = new Map<string, bigint>(), gone = new Map<string, number>();
  const said = plan.flatMap((p) => p.ability.effects?.length ? p.ability.effects.flatMap((e) => {
    if (e.effect === 'sacrifice' || e.effect === 'exile' || e.effect === 'return_to_hand') {
      // A source that goes counts under its name, anything else it takes as one count.
      const key = `${e.effect}:${e.source ? p.name : ''}`, n = gone.get(key) ?? 0;
      gone.set(key, n + 1);
      return n ? [] : [() => `${effectText(e, p.name)}${gone.get(key)! > 1 ? ` ×${gone.get(key)}` : ''}`];
    }
    if ((e.effect !== 'damage' && e.effect !== 'life' && e.effect !== 'energy') || !e.amount) return [() => effectText(e, p.name)];
    const { effect } = e, sum = totals.get(effect);
    totals.set(effect, (sum ?? 0n) + BigInt(e.amount));
    return sum === undefined ? [() => effectText({ ...e, amount: String(totals.get(effect)) }, p.name)] : [];
  }) : [() => p.effect]);
  return said.map((say) => say());
}
