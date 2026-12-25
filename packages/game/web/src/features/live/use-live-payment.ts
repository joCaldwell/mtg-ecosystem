import { useEffect, useMemo, useRef, useState } from 'react';
import { PLAY_MANA, type PlayCard, type PlayManaChoice, type PlayManaPool, type PlayReserveMana } from '@multiverse/game-ui';
import type { DecisionCompletion, DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { adviceAt, announce, autoPayState, costParts, finishAnswer, funders, hybridPick, hybridToken, loadAdvice, optionCostText, paidRows, paysPart, paymentAnchor, anchorKey, paymentSources, planEffects, productions, reservePicks, heldMana, heldPicks, samePart, halfPart, openHybrids, openSymbols, otherHalf, owedHybrids, sameButMana, spentUses, takeable, withinLimit, takeQuestion, takeWords, waitingSources, addsNothing, canPayWith, usePart, useSource, stagedKey, startAutoPay, type AdviceRead, type Advise, type AutoPayRun, type CostPart, type ManaColor, type PaidRow, type Pilot, type PaymentProgress, type PlannedMana, type Production, type HeldMana, type ManaPool, type StagedPayment } from '../../decisions/payment.ts';
import type { LateSpace } from '../../decisions/late-space.ts';
import { manaNote, manaPool, manaWord, partKey, partSymbol, unasked, type PoolMana } from '../../mana/cost.ts';
import { partWords } from '../../presentation/live-mana.ts';
import type { TableOption, TablePick } from '../../decisions/table-choice.ts';
import type { LiveDecisionDraft } from '../../session/live-decision.ts';
import type { View } from '../../presentation/live-printings.ts';
import { useSyncHostStops, type LiveAutopilot } from './use-live-autopilot.ts';
import type { BrowseState, Payment } from './live-table-model.ts';

/** One click of a payment by hand: a source's production, reserve mana, or a permanent tapped for the cost. Core holds
 * the tap; it is kept here for its place in the order and the picks `was` it replaced, its own mana and the mana meant for that. */
type HandPick = Used | HeldMana | { readonly tap: string; readonly was: readonly HandPick[] };
/** A production picked by hand; one moved to another source's cost keeps the picks as they were, for Undo, and its own as it `was`. */
type Used = Production & { readonly was?: Used | undefined; readonly back?: readonly HandPick[] | undefined };
const isProduction = (pick: HandPick): pick is Used => 'plan' in pick;
const isReserve = (pick: HandPick): pick is HeldMana => 'key' in pick;
/** A source's production, or reserve mana meant for that source. */
const isFor = (pick: HandPick, id: string) => isProduction(pick) ? pick.plan.source === id : isReserve(pick) && pick.pays.use === 'source' && pick.pays.source === id;
/** The picks still good: none for a source that is no longer used, nor spare mana of one. */
function standing(picks: readonly HandPick[]): readonly HandPick[] {
  const used = new Set(picks.filter(isProduction).map(p => p.plan.source));
  const kept = picks.filter(p => {
    if ('tap' in p) return true;
    const to = useSource(isProduction(p) ? p.plan.pays : p.pays);
    return (!to || used.has(to)) && (isProduction(p) || !p.spare || used.has(p.spare.source));
  });
  return kept.length === picks.length ? kept : standing(kept);
}
/** The note when the host hands back a cost its plan covered, without a question. */
const PAUSED = 'Payment paused';
/** One kind of the reserve's mana; `group` is its place in the payment's pool, if this payment may spend it. */
type ManaKind = Omit<PoolMana, 'until'> & { readonly key: string; readonly group?: number | undefined };
/** The rule on mana this payment makes, in core's words for its source. */
const madeRule = (label: string | undefined) => ({ key: `made:${label}`, label: label ?? 'Spend only on some costs', short_label: 'for some costs' });
/** The cost symbol the player chose to pay next: its part, and which of that color's symbols. */
export interface NextSymbol { readonly part: CostPart; readonly at: number }
type Turn = NonNullable<ReturnType<typeof otherHalf>>;
/** A source's own cost, asked for before the source is used. */
export interface PayStep {
  readonly source: string;
  readonly name: string;
  /** The source this one will pay for; none for the payment itself. */
  readonly outer: string | null;
  readonly cost: PaymentProgress['remaining'];
  /** The question, where its cost takes something the player picks: "Sacrifice a creature for Phyrexian Altar". */
  readonly asks?: string;
  /** What it adds once paid; empty while that is chosen as it is used. */
  readonly makes: readonly string[];
}
/** What the player has done to one decision's payment. */
interface PaymentEdit {
  readonly key: string;
  /** Null is the untouched, dotted suggestion. The first pick or chosen symbol replaces it, and until the
   * last is taken back core spends only the reserve mana picked. Even an edit without picks inhibits automatic payment. */
  readonly picks: readonly HandPick[] | null;
  readonly chooser: string | null;
  readonly next?: NextSymbol | undefined;
  /** Auto laid core's plan over the untouched payment: core may still spend any reserve mana. */
  readonly pool?: boolean | undefined;
  readonly from?: string | undefined;
  /** The production chosen on the card whose hybrid halves the player picks next. */
  readonly half?: Production | undefined;
  /** The chooser was opened from the card's menu: it lists every output. */
  readonly every?: boolean | undefined;
  /** The use whose cost takes something the player picks (`ManaOption.takes`), with what is picked so far: no use until it has all. */
  readonly taking?: { readonly p: Production; readonly picked: readonly string[]; readonly turned?: Turn | undefined } | undefined;
  /** What was picked for the source whose color is asked for once more. */
  readonly kept?: readonly string[] | undefined;
  /** Why the last pick was taken back. */
  readonly said?: string | undefined;
  /** The picks Auto laid its plan over, which one Undo brings back. */
  readonly before?: readonly HandPick[] | null | undefined;
}

export interface LivePaymentInput {
  readonly view: View;
  readonly asked: DecisionRequest | null;
  readonly draft: LiveDecisionDraft | null;
  readonly request: DecisionRequest | null;
  readonly explanation: DecisionContext | null;
  readonly current: boolean;
  readonly inFlight: boolean;
  readonly identity: string;
  readonly requestKey: string;
  readonly pick: TablePick | null;
  readonly browse: BrowseState | null;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly advise?: Advise | undefined;
  readonly pilot?: Pilot | undefined;
  readonly autopilot: LiveAutopilot;
  readonly late: LateSpace;
  readonly respond: (response: DecisionCompletion['response']) => boolean;
  readonly onTake: (options: readonly TableOption[]) => void;
}

/** The button's word for each keyword a card pays under: a permanent taps, and delve exiles from the graveyard. */
const TAP_VERB = { convoke: 'Convoke', improvise: 'Improvise', waterbend: 'Waterbend', delve: 'Delve' } as const;

/** Payment staging, advice reads, auto-pay execution, tap-payer reservations,
 * hybrid-half announcements and source mana choosers. */
export function useLivePayment({
  view, asked, draft, request, explanation, current, inFlight, identity, requestKey,
  pick, browse, cardAt, advise, pilot, autopilot, late, respond, onTake,
}: LivePaymentInput) {
  const { exchange, settleStops, hostSent, waiting, topEntry } = autopilot;
  const sources = useMemo(() => asked ? paymentSources(asked) : null, [asked]);
  const production = explanation?.production;
  // Attack and block costs anchor to their declaration (COR-120), so they auto-pay too.
  const payAnchor = asked ? paymentAnchor(asked, view) : null;
  const payKey = anchorKey(payAnchor);
  const payStack = payAnchor?.anchor === 'stack' ? payAnchor.stack : null;
  const payResolving = !!payStack && !!view.stack.at(-1)?.cast_complete;
  // Paying holds the board still: from the first payment step until the
  // entry is cast (or resolved) or leaves the stack, a permanent tapped for
  // it keeps its untapped place, dimmed, and the cost stays in the row.
  const tappedNow = useMemo(() => new Set(view.objects.flatMap((o) => o.tapped ? [o.handle] : [])), [view]);
  const [payHeld, setPayHeld] = useState<Payment & { readonly pool: ManaPool } | null>(null);
  const myPool = () => view.players.find((p) => p.player === view.viewer)?.mana ?? [];
  // The cast a Cancel was sent for, and what it couldn't take back (CR 734.1), said at the decision after it.
  const [cancelled, setCancelled] = useState<string | null>(null);
  const [stays, setStays] = useState<{ readonly key: string; readonly text: string } | null>(null);
  if (cancelled && payHeld?.stack === cancelled && !view.stack.some((entry) => entry.handle === cancelled)) {
    setCancelled(null);
    setStays({ key: requestKey, text: staysText(view, payHeld, (id) => cardAt(id)?.face.name ?? 'source') });
  }
  const heldEntry = payHeld ? view.stack.find((entry) => entry.handle === payHeld.stack) : undefined;
  let payment = payHeld && heldEntry && heldEntry.cast_complete === payHeld.resolving ? payHeld : null;
  if (payStack && current && asked?.shape.shape === 'pay' && payment?.stack !== payStack)
    payment = { stack: payStack, resolving: payResolving, cost: asked.shape.cost, tapped: tappedNow, pool: myPool(),
      makers: new Map(topEntry?.cost_changes?.flatMap(({ source, gone }) => {
        const name = source && !gone && cardAt(source)?.face.name;
        return source && name ? [[source, name] as const] : [];
      })) };
  if (payment !== payHeld) setPayHeld(payment);
  const [run, setRun] = useState<AutoPayRun | null>(null);
  const [note, setNote] = useState<{ readonly key: string | null; readonly resolving: boolean; readonly text: string } | null>(null);
  // A special action's or declaration's note ends with its payment: those anchors repeat, stack handles do not.
  if (note && note.key !== payKey && !note.key?.startsWith('stack:') && !/^(mana|spend_mana|mana_ability|mana_color)$/.test(asked?.reason.reason ?? '')) setNote(null);
  const runState = run ? autoPayState(run, request, view) : null;
  const running = runState === 'running' ? run : null;
  // New stops replace the host's auto-pay, so they wait for it to end; this
  // runs before the auto-pay effects below, as it must.
  useSyncHostStops(pilot, autopilot, !!running);
  const stopRun = (from: AutoPayRun, text: string) => { late.payStopped(); setRun((now) => now === from ? null : now); setNote({ key: anchorKey(from.anchor), resolving: from.resolving, text }); };
  // A Pay stands until its payment asks the player something again, or is over.
  if (autopilot.saidPay && !running && current && asked && asked.token !== autopilot.saidPay.token && !autopilot.spending) autopilot.sayPay(null);
  useEffect(() => {
    // The first part of a cost paid by hand, or a question the cost asks, leaves nothing to say; the empty note
    // keeps the rest from paying by itself.
    if (run && runState === 'stopped' && !autopilot.spending) stopRun(run, run.whole && request?.reason.reason === 'mana' ? PAUSED : '');
    else if (run && runState !== 'running') { late.payDone(performance.now()); setRun(null); setResume(null); }
  });
  const shape = asked?.shape.shape === 'pay' ? asked.shape : null;
  const produce = shape?.step.step === 'produce' ? shape.step : null;
  // An answer in flight holds the table until core's next decision arrives.
  const ready = current && !running && !inFlight;
  const nameOf = (id: string) => cardAt(id)?.face.name.replace(/ Token$/, '') ?? 'source';
  const available = useMemo(() => new Map(sources?.map(s => [s.handle, productions(s, nameOf(s.handle))] as const)), [sources]);
  const offeredAs = (steps: readonly PlannedMana[]) => steps.flatMap(step => available.get(step.source)?.filter(p =>
    p.plan.option === step.option && (p.plan.output ?? null) === (step.output ?? null))
    .map(p => ({ ...p, plan: { ...p.plan, ...(step.hybrid?.length && { hybrid: step.hybrid }), ...(step.pays && { pays: step.pays }), ...(step.takes?.length && { takes: step.takes }) } })) ?? []);
  const [edit, setEdit] = useState<PaymentEdit | null>(null);
  // Picks stay across a tap reservation's new decision, less any source the reservation took and the mana meant for it.
  const carryKey = payKey && produce ? `taps:${payKey}:${payResolving}` : null;
  if (edit?.from && identity && identity !== edit.from)
    setEdit(edit.key === carryKey ? { key: identity, picks: edit.picks && standing(edit.picks.filter(p => !isProduction(p) || available.has(p.plan.source))), chooser: null } : null);
  // A question inside a payment (which creature to tap or sacrifice) ends the run: core asks for the rest anew. The picks come
  // back, a use made since as the mana it made. One that asked may still be offered for its later uses.
  const [resume, setResume] = useState<{ key: string; from: string; picks: readonly HandPick[]; rows: readonly PaidRow[]; pool: ManaPool; asker?: string } | null>(null);
  const asker = resume && asked && !produce ? explanation?.source?.object : null;
  if (resume && asker && asker !== resume.asker) setResume({ ...resume, asker });
  // Its payment is over once priority or a declaration is asked: a special action's anchor names the next one too.
  if (resume && asked && ['priority', 'attackers', 'blockers'].includes(asked.reason.reason)) setResume(null);
  if (resume && shape && produce && identity !== resume.from) {
    const unused = (id: string) => available.has(id) && id !== resume.asker;
    const inReserve = (p: HeldMana) => BigInt(shape.pool.find(mana => mana.key === p.key)?.amount ?? 0) >= BigInt(p.amount) && (p.pays.use !== 'source' || unused(p.pays.source));
    setResume(null);
    const uses = resume.picks.filter(isProduction), spent = spentUses(uses, resume.rows, resume.pool, shape.pool, (id) => available.has(id), resume.asker);
    let use = 0;
    if (resume.key === carryKey) setEdit({ key: identity, chooser: null, picks: standing(resume.picks.flatMap((p): readonly HandPick[] =>
      isProduction(p) ? spent[use++]?.filter(inReserve) ?? [p]
        : isReserve(p) && p.pays.use === 'source' && !unused(p.pays.source) ? [] : [p])) });
  }
  const edited = edit?.key === identity || (!!carryKey && edit?.key === carryKey) ? edit : null;
  // CR 701.67a, 702.51a, 702.126a: the offered payers include the reserved ones.
  const objectAt = (candidate: number) => { const c = asked?.candidates[candidate]; return c?.candidate === 'object' ? c.object : null; };
  const tapPayers = new Map(produce?.tap_payers.flatMap(p => { const id = objectAt(p.candidate); return id ? [[id, p] as const] : []; }));
  const tapReserved = new Map(produce?.tapped.flatMap(p => { const id = objectAt(p.candidate); return id ? [[id, p] as const] : []; }));
  // A tap counts once core holds it: a refused one leaves the picks it would have replaced.
  const picks = edited?.picks?.flatMap(p => !('tap' in p) || tapReserved.has(p.tap) ? [p] : p.was) ?? [];
  const manual = picks.filter(isProduction);
  const chooser = edited?.chooser;
  // Without a payment anchor the server accepts one activation per decision: nothing is paid symbol by symbol.
  const handed = !!payKey && !!pilot;
  const reserve = handed && edited?.picks && !edited.pool ? reservePicks(picks.filter(isReserve), shape?.pool ?? []) : undefined;
  // What was picked for a source goes with it.
  const stage = (next: readonly HandPick[] | null) => {
    const kept = next && standing(next);
    // With the last pick gone the payment stands as it opened: core's suggestion, which Pay pays.
    setEdit({ key: identity, chooser: null, picks: kept?.length ? kept : null });
  };
  const resetEdit = () => setEdit(null);
  /** Opens a source's outputs on the card, or closes them, keeping everything picked so far. */
  const openChooser = (id: string | null, half?: Production, every = false) =>
    setEdit((e) => ({ picks: null, ...(e?.key === identity && e), key: identity, chooser: id, half, every, taking: undefined, said: undefined, ...(id === null && { kept: undefined }) }));
  // Hybrid symbols stay open while core lets them be announced again.
  const open = handed && !shape?.any_mana ? openHybrids(produce?.hybrid) : [];
  // An attack or block tax waits for Pay: the player sees it only once declaring.
  // Nor does core weigh the other half of an open symbol, where a source here makes it.
  const equivalent = !!produce?.equivalent && !otherHalf(open, [...available.values()].flatMap(all => all.flatMap(p => p.mana))) && !!payKey && !production && !!pilot && !edited && note?.key !== payKey;
  const [adviceRead, setAdviceRead] = useState<AdviceRead | null>(null);
  const [retries, setRetries] = useState(0);
  // The revision of the latest decision's own context.
  const revision = draft && request && draft.request.token === request.token ? draft.context.revision : null;
  // One read per decision, revision and staged plan, aborted when any
  // changes or the table closes. Core judges the staged plan on the host.
  const stagedPlan = manual.map(p => p.plan);
  const stagedNow = stagedKey(stagedPlan, reserve);
  const adviceFor = current && (payKey || produce) && draft && advise && !run && !equivalent ? draft.context : null;
  const adviceKey = adviceFor ? JSON.stringify([adviceFor.revision, adviceFor.token, stagedNow, retries]) : '';
  useEffect(() => adviceFor && asked && advise ? loadAdvice(advise, { revision: adviceFor.revision, token: adviceFor.token, staged: stagedPlan, reserve }, asked,
    // What core's count leaves out holds for every staged plan of one decision.
    (read) => setAdviceRead((last) => last?.uncounted && last.token === read.token && last.revision === read.revision ? { ...read, uncounted: true } : read)) : undefined, [adviceKey]);
  // Advice for exactly this decision and revision: pending (null), failed,
  // or core's. The last answer stays shown until the staged plan's arrives.
  const adviceNow = adviceAt(adviceRead, revision, asked?.token);
  const offeredAdvice = adviceNow === 'failed' ? null : adviceNow;
  const readNow = adviceNow !== null && adviceRead?.staged === stagedNow ? adviceNow : null;
  const staging = offeredAdvice?.staged ?? null;
  const answered = !!readNow && readNow !== 'failed' && !!staging;
  const advised = startAutoPay(offeredAdvice, asked, view, revision);
  const suggested = offeredAs(staging?.fill ?? []);
  const fill = [...manual, ...suggested];
  const laid = edited?.before !== undefined;
  // Pay does what the table shows: core's suggestion while untouched, a laid
  // plan with the taps core pairs with it, else the player's picks alone.
  const useFill = !edited?.picks || (laid && !!staging?.taps.length);
  const plan = useFill ? fill : manual;
  const paid = staging && (useFill ? staging.projected ?? staging.paid : staging.paid);
  // The symbols owed (CR 609.4b), and what is left of them: all until the
  // player pays by hand or a run starts, then as core counts it.
  const owed = shape?.any_mana?.owed ?? shape?.cost ?? null;
  const told = running || (edited?.picks && adviceRead?.staged !== stagedKey([])) ? paid : null;
  const remaining = told?.remaining ?? owed;
  const has = (parts: readonly CostPart[], part: CostPart) => parts.some(p => samePart(p, part));
  const owedParts = remaining ? costParts(remaining) : [];
  // A symbol chosen before core said the last pick pays it falls away, or to the one of its color still owed.
  const chosen = edited?.next, due: readonly number[] = chosen && remaining ? openSymbols(remaining, open).filter(({ part, symbol }) => symbol !== '0' && samePart(part, chosen.part)).map(({ at }) => at) : [];
  const next: NextSymbol | null = chosen && due.length > 0 ? { ...chosen, at: due.includes(chosen.at) ? chosen.at : due.at(-1)! } : null, funding = !next && told?.funding ? told.funding : null;
  const owedOpen = remaining ? owedHybrids(open, remaining) : [];
  /** The half that mana of one of these colors pays instead: of the symbol chosen, if one is. */
  const turnFor = (colors: Production['mana'], any = false) => handed && !funding && !told?.covered
    ? otherHalf(!next ? owedOpen : next.part === 'generic' ? owedOpen.filter(({ half }) => half === 'pay_two_generic').slice(next.at - 1, next.at || 0)
      : owedOpen.filter(({ half }) => partKey(next.part) === half), colors, any) : null;
  /** The same, for mana that pays none of the colored symbols as they stand, nor generic mana chosen as such. What pays nothing at all may
   * pay a symbol's generic half. */
  const turnInstead = (part: CostPart | null, colors: Production['mana']) => !part || part === 'generic' && (!next || next.at > 0) ? turnFor(colors, !part) : null;
  const rows = paid && owed ? paidRows(paid, owed) : [];
  // ---- A source with a mana cost asks for it before it is used. ----
  // The plan core's last answer was about: a pick since then waits for the next one.
  const counted: readonly string[] = adviceRead ? (JSON.parse(adviceRead.staged) as [string[][]])[0].map(([source]) => source!) : [];
  const costs = (id: string) => manual.some(p => p.plan.source === id && optionCostText(p.ability));
  const awaiting = handed && told && readNow !== 'failed' ? waitingSources(counted, costs, told) : [];
  // One just taken back waits no more, though core has yet to say what does.
  const step = funding && awaiting.includes(funding.source) ? funding.source : null;
  /** Not paid for, or not yet known to be: it makes nothing, and is not used. */
  const unpaid = (id: string) => awaiting.includes(id) || handed && readNow === null && !laid && costs(id) && !counted.includes(id);
  /** The sources picked for one that waits. */
  const putIn = (id: string) => manual.filter(p => useSource(p.plan.pays) === id);
  const stepPicks = step ? putIn(step) : [];
  // Which mana already used could pay for it instead, and Auto from there: core's word on the waiting sources alone.
  const asking = [...awaiting], waits = manual.toReversed().filter(p => { const at = asking.lastIndexOf(p.plan.source); if (at >= 0) asking.splice(at, 1); return at >= 0; }).reverse();
  const probePlan = step ? waits.map(p => p.plan) : [];
  const keptReserve = picks.filter(isReserve).filter(p => (p.pays.use !== 'source' || awaiting.includes(p.pays.source)) && (!p.spare || awaiting.includes(p.spare.source)));
  const probeReserve = reservePicks(keptReserve, shape?.pool ?? []);
  const probeKey = step && manual.some(p => !awaiting.includes(p.plan.source)) && adviceFor ? JSON.stringify([adviceFor.revision, adviceFor.token, stagedKey(probePlan, probeReserve), retries]) : '';
  const [probeRead, setProbeRead] = useState<{ readonly key: string; readonly read: AdviceRead } | null>(null);
  useEffect(() => probeKey && adviceFor && asked && advise ? loadAdvice(advise, { revision: adviceFor.revision, token: adviceFor.token, staged: probePlan, reserve: probeReserve }, asked,
    (read) => setProbeRead({ key: probeKey, read })) : undefined, [probeKey]);
  const probing = !!probeKey && probeRead?.key !== probeKey;
  const probeFailed = !!probeKey && !probing && probeRead?.read.advice === 'failed';
  const probe = probeKey && !probing && probeRead?.read.advice !== 'failed' ? probeRead?.read.advice.staged ?? null : null;
  /** What a used source makes to spare that could pay for the step's. */
  const spareOf = (id: string) => step ? staging?.uses.flatMap(({ mana, funds }) => funds && mana.from === 'spare' && mana.source === id ? [mana] : [])[0] : undefined;
  /** A used source whose mana could pay for the step's instead: some to spare, else all of it. One that paid for another source stays there. */
  const movable = (id: string) => {
    if (spareOf(id)) return true;
    const own = manual.find(p => p.plan.source === id)?.plan;
    return !!step && !!own && !awaiting.includes(id) && !stepPicks.some(p => p.plan.source === id) && !rows.some(r => !paysPart(r.pays) && r.from.from === 'step' && r.from.source === id)
      && !!probe?.uses.some(({ mana, funds }) => funds && mana.from === 'step' && mana.source === id && mana.option === own.option && (mana.output ?? null) === (own.output ?? null));
  };
  // ---- A source whose cost takes something of the player's choice asks for it before it is used. ----
  const takeFrom = ({ ability, plan }: Production, picked: readonly string[] = []) => takeable(ability, plan.source, manual, picked, objectAt);
  /** A production the payment left too little for. */
  const limit = [...available.values()].flat().find(p => p.ability.takes?.limit)?.ability.takes?.limit;
  const lacks = (p: Production) => handed && (!!limit && !withinLimit(limit, p.ability, p.plan.source, manual, objectAt) || !!p.ability.takes && takeFrom(p).length < p.ability.takes.count);
  const offered = (id: string) => (available.get(id) ?? []).filter(p => !lacks(p));
  const taking = !running && edited?.taking || null, takes = new Set(taking ? takeFrom(taking.p, taking.picked) : []);
  /** What is picked for a source's cost, by the use that takes it last. */
  const taken = new Map(manual.flatMap(p => (p.plan.takes ?? []).map(id => [id, p] as const)));
  /** What each source still only suggested would pay. */
  const planned = staging?.projected && owed ? paidRows(staging.projected, owed) : rows;
  const hint = asked?.mana_hint?.kind;
  // Core's proposed taps not yet reserved, by the symbol core assigned: marked like a suggested mana source until a run pays.
  const tapSuggest = new Map<string, string[]>(), tapVia = new Map<string, keyof typeof TAP_VERB>();
  for (const { candidate, pay: tapPay } of useFill && !laid && !running ? staging?.taps ?? [] : []) {
    const id = objectAt(candidate);
    if (id && tapPay && !tapReserved.has(id)) {
      tapSuggest.set(id, [...tapSuggest.get(id) ?? [], partSymbol(tapPay.symbol, '1')]);
      tapVia.set(id, tapPay.via);
    }
  }
  /** The taps of the plan Auto laid, which core holds only once it is paid: shown, and taken back, as those picked by hand. */
  const laidTaps = new Map<string, NonNullable<typeof produce>['tapped'][number]>();
  if (laid && !running) for (const tap of staging?.taps ?? []) {
    const id = objectAt(tap.candidate);
    if (id && tap.pay && !tapReserved.has(id)) laidTaps.set(id, tap);
  }
  /** What is tapped, or exiled, for the cost as the table shows it. */
  const tapHeld: ReadonlySet<string> = new Set([...tapReserved.keys(), ...laidTaps.keys()]);
  // Creatures the plan taps that make no mana of their own: Pay names them.
  const spared = (id: string) => (sources?.find(s => s.handle === id)?.creature ?? tapPayers.get(id)?.creature) === 'other';
  const advisedTaps = useFill ? (staging?.taps ?? []).flatMap(p => objectAt(p.candidate) ?? []) : [];
  const creatures = [...new Set([...plan.map(p => p.plan.source), ...tapReserved.keys(), ...advisedTaps])].filter(spared);
  // An ability good for once only (exhaust), where it is the source's one way to make mana here.
  const onceOnly = plan.flatMap(({ plan: { source }, name }) => {
    const limited = view.objects.find((o) => o.handle === source)?.limited_abilities?.filter((a) => a.ability.kind === 'mana' && a.once && !a.used);
    return limited?.length === 1 && sources?.find((s) => s.handle === source)?.options.length === 1
      ? [`uses ${name.split(',')[0]}'s ${/^(\p{Lu}[\p{L}-]*) — /u.exec(limited[0]!.text ?? '')?.[1]?.toLowerCase() ?? 'one-time ability'}`] : [];
  });
  const payLabel = ['Pay', [...planEffects(plan), ...onceOnly, creatures.length > 0 && `taps ${creatures.length === 1 ? 'a creature' : `${creatures.length} creatures`}`]
    .filter(Boolean).join(', ')].filter(Boolean).join(' · ');
  // Auto is offered only when it would settle the whole cost.
  const finishes = !!(staging?.projected ?? staging?.paid)?.covered || !!adviceRead?.uncounted;
  /** Lays core's plan on the table around the player's picks, and pays nothing. */
  const auto = answered && finishes && (suggested.length || (edited?.picks && !laid && (staging!.fill_reserve.length || staging!.taps.length)))
    ? () => setEdit({ key: identity, picks: [...picks, ...suggested, ...heldPicks(staging!.fill_reserve, shape?.pool ?? [])], chooser: null, pool: !reserve, before: edited?.picks ?? null })
    // In a step that only mana already used can pay: core's plan from the waiting sources on.
    : answered && probe?.projected?.covered ? () => setEdit({ key: identity, picks: [...picks.filter(p => 'tap' in p), ...keptReserve,
      ...waits, ...offeredAs(probe.fill), ...heldPicks(probe.fill_reserve, shape?.pool ?? [])], chooser: null, before: edited?.picks ?? null }) : null;
  const payer = produce?.tap_payers[0];
  const verb = production ? undefined : payer ? explanation?.candidates?.[payer.candidate]?.verb : explanation?.submit;
  // Convoke, improvise and delve have no step of their own to finish: their cards are picked, or left to Pay.
  const alternative = payer && !produce.tap_payers.some(p => p.pays.some(({ via }) => via === 'waterbend')) ? undefined : verb;
  // A payer under more than one keyword names the one core assigned it; any
  // other payer uses the spell's verb.
  const tapVerb = (id: string) => {
    const via = tapReserved.get(id)?.pay?.via ?? laidTaps.get(id)?.pay?.via ?? tapVia.get(id);
    return via && new Set(tapPayers.get(id)?.pays.map(p => p.via)).size > 1 ? TAP_VERB[via] : verb ?? 'Tap';
  };
  /** By hand each tap keeps the symbol it pays, as core would place it without knowing the mana picks; otherwise core
   * assigns them all anew. The payment is by hand until the last pick is taken back. */
  const reserveTaps = (taps: NonNullable<typeof produce>['tapped'], picks: readonly HandPick[]) => {
    if (carryKey && (picks.length || taps.length)) setEdit({ key: carryKey, picks, chooser: null, from: identity });
    respond({ answer: 'pay', pay: { step: 'tap', picks: taps.map(({ candidate, pay }) => ({ candidate, ...(handed && pay && { pay }) })) } });
  };
  // What Auto laid is the player's own from the first change to it.
  const laidPicks = (but?: string) => [...laidTaps.keys()].filter(tap => tap !== but).map(tap => ({ tap, was: [] }));
  /** Stages a change to the mana picked, with the taps Auto laid beside it. */
  const change = (next: readonly HandPick[]) => {
    if (produce && laidTaps.size) reserveTaps([...produce.tapped, ...laidTaps.values()], [...standing(next), ...laidPicks()]);
    else stage(next);
  };
  // Core's count of the mana picks says what is still owed; a tap waits for it, and pays nothing without it.
  const manaPicked = picks.some(p => !('tap' in p)), uncounted = handed && readNow === null && (manaPicked || !!told);
  /** The taps core would hold with this one added, or null when it can pay nothing: it pays the symbol chosen, the one its own
   * mana was picked for, or the first owed. Failing that a tap already held moves over, each only to a symbol core lists for it. */
  const tapsWith = (id: string): NonNullable<typeof produce>['tapped'] | null => {
    const payer = tapPayers.get(id), own = usePart(manual.find(p => p.plan.source === id)?.plan.pays);
    if (!produce || !payer) return null;
    if (!handed) return [...produce.tapped, { candidate: payer.candidate }];
    if (manaPicked && !answered) return null;
    const taps = new Map([...produce.tapped, ...laidTaps.values()].map(p => [p.candidate, p])), moved = new Set<number>();
    const place = ({ candidate, pays }: typeof payer, part: CostPart | null | undefined): boolean => {
      const pay = part && pays.find(p => samePart(p.symbol, part))
        || !next && pays.find(p => [...taps.values()].some(held => {
          const other = held.pay && samePart(held.pay.symbol, p.symbol) && !moved.has(held.candidate) && produce.tap_payers.find(o => o.candidate === held.candidate);
          return other && moved.add(held.candidate) && place(other, partFor(other.pays.map(q => q.symbol)));
        }));
      if (pay) taps.set(candidate, { candidate, pay });
      return !!pay;
    };
    const symbols = payer.pays.map(p => p.symbol);
    // The symbol its badge shows, which leaves the rest payable.
    const planned = next ? undefined : staging?.taps.find(p => p.candidate === payer.candidate)?.pay?.symbol;
    return place(payer, !next && own && has(symbols, own) ? own : planned && has(owedParts, planned) ? planned : partFor(symbols, id)) ? [...taps.values()] : null;
  };
  /** Whether a click on this payer does something: takes its tap back, adds it, or waits for core's count. */
  const tappable = (id: string) => tapHeld.has(id) || !step && !taken.has(id) && tapPayers.has(id) && (uncounted || !!tapsWith(id));
  const releaseTap = (id: string) => {
    if (!produce) return;
    const held = tapReserved.get(id), taps = held ? null : tapsWith(id);
    if (laidTaps.has(id)) { reserveTaps([...produce.tapped, ...[...laidTaps].flatMap(([tap, p]) => tap === id ? [] : [p])], [...handPicks(), ...laidPicks(id)]); return; }
    if (held) reserveTaps(produce.tapped.filter(p => p !== held), handPicks().filter(p => !('tap' in p) || p.tap !== id));
    else if (taps) reserveTaps(taps, [...handPicks().filter(p => !isFor(p, id)), ...laidPicks(id), { tap: id, was: handPicks().filter(p => isFor(p, id)) }]);
  };
  const tapFor = (id: string) => {
    if (!ready || !produce || dark(id)) return;
    if (tapHeld.has(id) ? editable : !uncounted) releaseTap(id);
    else setClicked({ key: identity, id, tap: true });
  };
  // A source whose mana can pay keeps its click for mana; tapping it for
  // the cost is in its menu, unless core's plan taps it for the cost, as its badge shows.
  const tapsOnClick = (id: string) => tapPayers.has(id) && (!canPayWith(available.get(id) ?? []) || !next && !step && !manual.some(p => p.plan.source === id) && !!staging?.taps.some(p => objectAt(p.candidate) === id));
  // Core counts the symbols as announced: another half may still be paid.
  const insufficient = hint === 'insufficient' && !paid?.covered && !suggested.length && !turnFor([...available.values()].flatMap(all => all.flatMap(p => p.mana)), true);
  // A click waits for core's answer on the picks before it, at most one at a time.
  // It takes a used source back; else core says whether it settles the output.
  const [clicked, setClicked] = useState<{ key: string; id: string; tap?: boolean } | null>(null);
  const waitingOn = clicked?.key === identity ? clicked.id : null, waitingTap = !!waitingOn && !!clicked?.tap;
  // Undo takes back a click still waiting, the symbol chosen, Auto's plan whole, or the last pick. With nothing picked, it takes back a tap core still
  // holds, then the cost announcement (CR 601.2b).
  const last = picks.at(-1);
  const undo = waitingOn ? () => setClicked(null) : taking ? () => taking.picked.length ? setEdit({ ...edited!, taking: { ...taking, picked: taking.picked.slice(0, -1) } }) : untake() : next ? () => picks.length ? stage(picks) : resetEdit()
    : edited?.before !== undefined ? () => stage(edited.before!)
    : last && isProduction(last) && last.back ? () => stage(last.back!.filter(p => picks.includes(p) || isProduction(p) && picks.some(q => isProduction(q) && (q.was === p || q.plan === p.plan))))
    : last ? () => 'tap' in last ? reserveTaps(produce!.tapped.filter(p => p !== tapReserved.get(last.tap)), [...picks.slice(0, -1), ...last.was]) : stage(picks.slice(0, -1))
    : produce?.tapped.length ? () => reserveTaps(produce.tapped.slice(0, -1), [])
    // Open symbols of color alone were never asked for, so there is no question to go back to.
    : asked?.back && !(asked.back === 'announcement' && open.length && open.every(({ symbol }) => !symbol.colors.includes('pay_two_generic'))) ? () => respond({ answer: 'back' }) : null;
  const cancel = () => {
    setClicked(null);
    if (asked?.cancel) { setCancelled(payment && !payment.resolving ? payment.stack : null); respond({ answer: 'cancel' }); }
    else if (produce?.tapped.length) reserveTaps([], []);
    else stage([]);
  };
  const runPlan = (next: AutoPayRun, explicit: boolean, pressed = explicit) => {
    if (!pilot || revision === null || !ready) return;
    setNote(null);
    setRun(next);
    const stops = settleStops();
    hostSent.current = JSON.stringify(stops);
    void exchange({ stops, pay: { revision, token: next.token, ...(explicit && { plan: [...next.plan], taps: next.taps, ...(next.reserve && { reserve: next.reserve }) }) } }).then(
      (result) => { if (!result) stopRun(next, 'Host unavailable'); else if (!result.paying) stopRun(next, pressed ? 'Payment stopped' : 'Pay by hand'); });
  };
  const attempted = useRef('');
  useEffect(() => {
    if (equivalent && !run && ready && !waiting && asked && attempted.current !== identity) {
      attempted.current = identity;
      late.payBegan(payKey!);
      runPlan({ anchor: payAnchor!, resolving: payResolving, token: asked.token, plan: [], taps: [], whole: true }, false);
    }
  });
  // ---- Paying by hand: which part each click pays, always from core's `uses`. ----
  const uses = handed && !running && staging ? staging.uses : [];
  const usesOf = (id: string) => uses.filter(u => u.mana.from === 'step' && u.mana.source === id);
  /** The part a click pays, of those the mana of `id` can: the symbol chosen, else one that nothing else left can pay, else the first owed. */
  function partFor(pays: readonly CostPart[], id?: string): CostPart | null {
    if (next) return has(pays, next.part) ? next.part : null;
    const able = owedParts.filter(part => has(pays, part));
    const others = able.length > 1 && id ? [...uses.flatMap(u => u.mana.from !== 'pool' && u.mana.source === id ? [] : u.pays),
      ...[...tapPayers].flatMap(([other, p]) => other === id || tapHeld.has(other) ? [] : p.pays.map(t => t.symbol))] : null;
    return others && able.find(part => part !== 'generic' && !has(others, part)) || (able[0] ?? null);
  }
  const payables = [...uses.flatMap(u => u.pays), ...ready && handed ? [...tapPayers].flatMap(([id, p]) => tapHeld.has(id) ? [] : p.pays.map(t => t.symbol)) : []];
  /** With a symbol chosen, or a source to pay for: one that can't pay it. */
  function dark(id: string): boolean {
    // What a source takes only goes back.
    if (taken.has(id) && !manual.some(p => p.plan.source === id)) return false;
    if (taking) return (available.has(id) || tapPayers.has(id)) && !takes.has(id) && id !== taking.p.plan.source && !awaiting.includes(id);
    if (step && !running) return available.has(id) || tapPayers.has(id) ? !tapHeld.has(id) && !awaiting.includes(id)
      && !(manual.some(p => p.plan.source === id) ? stepPicks.some(p => p.plan.source === id) || probing || movable(id) || !counted.includes(id) : usesOf(id).some(u => u.funds)) : false;
    return !!next && !running && !!staging && !manual.some(p => p.plan.source === id) && !tapHeld.has(id) && (available.has(id) || tapPayers.has(id))
      && !usesOf(id).some(u => has(u.pays, next.part)) && !turnFor((available.get(id) ?? []).flatMap(p => p.mana), true) && !tapPayers.get(id)?.pays.some(p => samePart(p.symbol, next.part));
  }
  // An edit of Auto's plan over the untouched payment names the reserve mana it spends.
  const handPicks = () => edited?.pool ? [...picks, ...heldMana(rows, shape?.pool ?? [])] : picks;
  const editable = answered || !edited?.pool;
  const chooseSymbol = (part: CostPart, at: number) => {
    if (!ready || !editable) return;
    if (next && samePart(next.part, part) && next.at === at) { if (picks.length) stage(picks); else resetEdit(); }
    else setEdit({ key: identity, picks: handPicks(), chooser: null, next: { part, at } });
  };
  const commit = (use: Production, turned?: Turn | null) => {
    const need = handed ? use.ability.takes : null, kept = edited?.kept;
    const p = need && !use.plan.takes && kept?.length === need.count ? { ...use, plan: { ...use.plan, takes: [...kept] } } : use;
    if (need && p.plan.takes?.length !== need.count) setEdit((e) => ({ picks: null, ...(e?.key === identity && e), key: identity, chooser: null, half: undefined, said: undefined, taking: { p, picked: [], turned: turned ?? undefined } }));
    else if (turned) turn(turned, part => named(p, part));
    else change(handed ? [...handPicks(), p] : [p]);
  };
  /** Picks one for the source that asks, or gives it back; the last one needed uses the source. */
  const take = (id: string) => {
    if (!ready || !taking) return;
    const { p, picked: was, turned } = taking, picked = was.includes(id) ? was.filter(other => other !== id) : [...was, id];
    if (!takes.has(id)) { if (id === p.plan.source) untake(); }
    else if (picked.length < p.ability.takes!.count) setEdit({ ...edited!, taking: { ...taking, picked } });
    else commit({ ...p, plan: { ...p.plan, takes: picked } }, turned);
  };
  /** Asks for nothing any more, or takes back the use that `id` was picked for. */
  function untake(id?: string) {
    if (!ready) return;
    const use = id && taken.get(id);
    if (use) change(handPicks().filter(p => p !== use));
    else if (edited?.picks || next) setEdit({ ...edited!, taking: undefined });
    else resetEdit();
  }
  const named = (p: Production, part: CostPart | null): Production => part ? { ...p, plan: { ...p.plan, pays: { use: 'part', part } } } : p;
  /** A production picked while a source waits: it pays for that one. */
  const forStep = (p: Production): Production => step ? { ...p, plan: { ...p.plan, pays: { use: 'source', source: step } } } : p;
  /** Colors that remaining pool/spare mana or unstaged sources can make for `p`'s hybrid cost;
   * if none match a symbol, falls back to already-staged sources (which can move to fund `p`). */
  const canPayHalf = (p: Production): ((color: ManaColor) => boolean) => {
    const left = new Set<ManaColor>(), staged = new Set<ManaColor>();
    let anyLeft = false, anyStaged = false;
    if (told) {
      for (const { color, amount, from } of told.left) {
        if (!color || BigInt(amount) <= 0n) continue;
        const restricted = from.from === 'pool' ? !!shape?.pool[from.group]?.rule : from.from === 'step' && !!manual.find(m => m.plan.source === from.source)?.ability.restricted;
        if (!restricted) left.add(color);
      }
    } else {
      for (const { color, amount, rule } of shape?.pool ?? []) if (BigInt(amount) > 0n && !rule) left.add(color);
    }
    for (const id of available.keys()) {
      if (tapHeld.has(id) || (id === p.plan.source && p.ability.taps)) continue;
      const inManual = manual.some(m => m.plan.source === id), opts = offered(id);
      if (!inManual || opts.some(o => !o.ability.taps)) {
        for (const o of opts) {
          if (o.ability.restricted || addsNothing(o.ability)) continue;
          if (!o.mana.length) { anyLeft = true; break; }
          for (const color of o.mana) left.add(color);
        }
      }
    }
    if (anyLeft) return () => true;
    for (const m of manual) {
      if (m.plan.source === p.plan.source || awaiting.includes(m.plan.source) || m.ability.restricted || addsNothing(m.ability)) continue;
      if (!m.mana.length) { anyStaged = true; break; }
      for (const color of m.mana) staged.add(color);
    }
    const hasLeft = (p.ability.hybrid ?? []).some(h => h.colors.some(c => c !== 'pay_two_life' && c !== 'pay_two_generic' && left.has(c)));
    return hasLeft ? (color: ManaColor) => left.has(color) : anyStaged ? () => true : (color: ManaColor) => staged.has(color);
  };
  // CR 107.4e: a production stages once each hybrid symbol has its half;
  // until then the card asks for the next one.
  const commitHalves = (p: Production) => {
    const next = announce(p, canPayHalf(p));
    if (next.ask) openChooser(p.plan.source, next.p);
    else commit(next.p);
  };
  const announced = useRef<{ from: string; halves: NonNullable<PlannedMana['hybrid']> } | null>(null);
  /** Announces the open symbol `at` as the half this mana pays, and picks the mana for it. The picks wait for the new price. */
  const turn = ({ at, half }: Turn, pick: (part: CostPart) => HandPick) => {
    if (!carryKey || !produce) return;
    const picks = [...handPicks(), pick(halfPart(half))];
    if (respond({ answer: 'pay', pay: { step: 'announce', halves: (produce.hybrid ?? []).map((was, i) => i === at ? half : was.half) } }))
      setEdit({ key: carryKey, picks, chooser: null, from: identity });
  };
  /** Whether a used source may be used once more, for all the page knows without core's answer: a click on it then never takes a use back. */
  const more = (id: string) => handed && !answered && !paid?.covered && manual.some(p => p.plan.source === id) && !unpaid(id) && offered(id).some(p => !p.ability.taps);
  // CR 605.3a: core still offers a picked source that can make more of what is owed.
  const again = (id: string) => more(id) || answered && !paid?.covered && usesOf(id).some(u => u.pays.length > 0 || u.funds);
  /** Has a used source pay for the waiting one: with one mana it has to spare, else whole, taken off what it paid. */
  const moveTo = (id: string) => {
    const spare = spareOf(id);
    if (spare) { change([...handPicks(), { key: spare.color, spare, amount: '1', pays: { use: 'source', source: step! } }]); return; }
    // Of a source used once for each thing it takes, the last use moves.
    const back = handPicks(), group = new Set([id, ...funders(id, rows)]), one = manual.findLast(p => p.plan.source === id && p.plan.takes);
    const goes = (p: HandPick) => isProduction(p) && (one && p.plan.source === id ? p === one : group.has(p.plan.source));
    const moved = [id, ...group].flatMap((source, i) => i === 1 ? [] : back.filter(isProduction).filter(p => goes(p) && p.plan.source === source)).map((was): Used => ({ ...was, ...(was.plan.source === id && { plan: forStep(was).plan }), was, back: undefined }));
    // What gives up a card whose mana moves, or one that mana's source tapped, still comes after it.
    const touched = new Set([...group, ...moved.flatMap(p => p.plan.takes ?? [])]);
    const stay = back.filter(p => !goes(p) && !(isReserve(p) && p.spare?.source === id)), after = stay.filter(isProduction).filter(p => p.plan.takes?.some(id => touched.has(id)));
    const uses = [...moved, ...after];
    change([...stay.filter(p => !(isProduction(p) && after.includes(p))), ...uses.slice(0, -1), { ...uses.at(-1)!, back }]);
  };
  const release = (id: string) => {
    setClicked(null);
    const kind = reserveMana.find(r => r.key === id);
    if (kind) { if (answered) takeReserve(id); return; }
    // The step's source again: its cost is no longer asked for, and mana moved to it goes back where it was.
    if (awaiting.includes(id)) {
      const at = picks.findLastIndex(p => isProduction(p) && p.plan.source === id);
      const gone = new Set<HandPick>([...putIn(id), ...picks.filter((p, i) => i >= at && isFor(p, id))]);
      change(handPicks().flatMap(p => !gone.has(p) ? [p] : isProduction(p) && p.was ? [p.was] : []));
      return;
    }
    if (movable(id)) { moveTo(id); return; }
    if (manual.some(p => p.plan.source === id) && !again(id)) {
      const one = manual.findLast(p => p.plan.source === id)!;
      if (one.plan.takes && !optionCostText(one.ability)) { change(handPicks().filter(p => p !== one)); return; }
      // What paid only for it goes back with it; what also pays something else stays for that.
      const spent = new Set(funders(id, rows, true));
      change(handPicks().filter(p => !isFor(p, id) && !(isProduction(p) && !usePart(p.plan.pays) && spent.has(p.plan.source)))
        .map(p => isProduction(p) && useSource(p.plan.pays) === id ? { ...p, plan: { ...p.plan, pays: null } } : p));
      return;
    }
    // The cost of a source already used comes first: core sends its mana there.
    const mine = answered ? usesOf(id) : [];
    if (mine.length && !(funding && mine.some(u => u.funds))) {
      const all = offered(id), useOf = (p: Production) => mine.find(({ mana }) => makes(mana, p));
      // Its badge: the activation core's plan has for it, which leaves the rest payable.
      const badge = next ? undefined : suggested.find(p => p.plan.source === id);
      const able = badge ? useOf(badge)?.pays ?? [] : mine.flatMap(u => u.pays), part = partFor(able, id), alike = sameButMana(all);
      // Core says whether it may be picked unasked: another of its outputs may be better for a card that reads the mana.
      const unasked = !part || (badge ? [useOf(badge)] : mine).some(u => has(u?.click ?? [], part));
      const other = unasked ? turnInstead(part, (badge ? [badge] : alike).flatMap(p => p.mana)) : null;
      const turned = other && (badge ? [badge] : alike).find(p => other.half === 'pay_two_generic' || p.mana.some(color => color === other.half));
      if (turned) { commit(turned, other); return; }
      if (badge && unasked) { commitHalves(named(badge, part)); return; }
      // An open symbol only some of its outputs pay, which differ in more than color: the player picks.
      if (!alike.length && turnInstead(part, all.flatMap(p => p.mana))) { openChooser(id); return; }
      const one = part && mine.find(u => has(u.click, part)), p = one && one.mana.from === 'step' && offeredAs([one.mana])[0];
      if (p) { commitHalves(named(p, part)); return; }
      if (part) { openChooser(id); return; }
      if (next || told?.covered) return;
    }
    const best = answered ? offeredAs(staging!.recommended.filter(r => r.source === id))[0] : undefined;
    // A source's own cost that asks for no color takes one mana of any: where they differ in nothing else, none is asked.
    const all = offered(id), funds = funding && !funding.cost.colored.length && !funding.cost.parts?.length ? mine.filter(u => u.funds) : [];
    const any = funds.length === all.length && all.every(p => p.mana.length === 1 && (!p.effect || p.ability.takes) && !p.ability.restricted && !optionCostText(p.ability)) && sameButMana(all).length ? all[0] : undefined;
    if (best ?? any) commitHalves(forStep((best ?? any)!));
    else openChooser(id);
  };
  useEffect(() => {
    if (!waitingOn) return;
    if (readNow && !probing) { if (waitingTap) { setClicked(null); releaseTap(waitingOn); } else release(waitingOn); return; }
    // A slow or lost read hands a source's click to its chooser; a tap or reserve mana has none, and waits.
    if (waitingTap || !available.has(waitingOn)) return;
    const timer = setTimeout(() => { setClicked(null); if (more(waitingOn) || !manual.some(p => p.plan.source === waitingOn)) openChooser(waitingOn); }, 2000);
    return () => clearTimeout(timer);
  }, [waitingOn, waitingTap, readNow, probing]);
  const chooseSource = (id: string, inspect = false) => {
    if (!ready || !shape || insufficient || dark(id)) return;
    if (taking) { take(id); return; }
    if (taken.has(id) && !again(id) && !(step && movable(id))) { untake(id); return; }
    const staged = manual.some(p => p.plan.source === id);
    if (!staged && !offered(id).length) return;
    // Used mana clicked before core has answered about the source it may pay for waits for that, and so does one that may be used once more.
    if (more(id)) setClicked({ key: identity, id });
    else if (staged && editable && (!awaiting.length && !manual.some(p => unpaid(p.plan.source)) || unpaid(id) || !probing && answered)) release(id);
    else if (inspect && !staged) openChooser(id, undefined, true);
    else if (answered && !(staged && probing)) release(id);
    else setClicked({ key: identity, id });
  };

  const choices: PlayManaChoice[] = [];
  let manaAmount: string | undefined;
  const reason = asked?.reason;
  const follow = pick?.single && (reason?.reason === 'mana_ability' || reason?.reason === 'mana_color') ? reason.source : null;
  // Cost orders name cards, too long for the bar: they open on their source, or stay in the bar when it is not on the battlefield.
  const orderSource = pick?.single && reason?.reason === 'order_costs' && !browse ? explanation?.source?.object : null;
  const orderAt = orderSource && view.objects.some((o) => o.handle === orderSource && o.zone.zone === 'battlefield') ? orderSource : null;
  const halfAsk = chooser && edited?.half ? announce(edited.half, canPayHalf(edited.half)) : null;
  if (chooser && shape && halfAsk?.ask) {
    // The chosen output's next hybrid symbol: one row per colour half.
    const { p, ask } = halfAsk, symbol = `{${hybridToken(ask.symbol)}}`;
    for (const color of ask.colors) choices.push({ mana: [color], label: `pays ${symbol}`,
      choose: () => commitHalves({ ...p, plan: { ...p.plan, hybrid: [...p.plan.hybrid ?? [], color] } }) });
  } else if (chooser && shape) {
    // Core's recommended output first; restricted mana says whether this cost may spend it,
    // unless every output is restricted and this cost may: then it tells none apart.
    // A hybrid cost's halves are the player's here, asked after the output.
    // With a symbol chosen, only the outputs that can pay it; each pays the part a click would.
    const uses = usesOf(chooser), useOf = (p: Production) => uses.find(({ mana }) => makes(mana, p));
    const all = offered(chooser), colored = owedParts.some(part => part !== 'generic') ? all.filter(p => useOf(p)?.pays.some(part => part !== 'generic') || turnFor(p.mana)) : [];
    // While a colored symbol it can pay is owed, a color that isn't owed is not offered; its menu lists all.
    const wanted = colored.length && !edited?.every ? all.filter(p => colored.includes(p) || p.mana.every(color => color === 'C')) : all;
    const able = next ? all.filter(p => has(useOf(p)?.pays ?? [], next.part) || turnFor(p.mana, true)) : step ? all.filter(p => useOf(p)?.funds) : wanted, options = able.length ? able : all;
    const alike = all.every(p => p.ability.restricted && p.ability.eligible && p.ability.rule === all[0]!.ability.rule);
    // What restricted mana may be spent on, in core's words (CR 106.6).
    const limit = (p: Production) => p.ability.rule?.replace(/^Spend /, '') ?? 'restricted';
    const best = options.find(o => staging?.recommended.some(r => r.source === chooser && r.option === o.plan.option && (r.output ?? null) === (o.plan.output ?? null)));
    for (const p of best ? [best, ...options.filter(o => o !== best)] : options) choices.push({ mana: p.mana,
      label: [optionCostText(p.ability), p.effect, p.ability.restricted && !alike && (p.ability.eligible ? limit(p) : `${limit(p)} · not for this cost`),
        !p.mana.length && (addsNothing(p.ability) ? 'Adds no mana now' : 'Choose on activation')].filter(Boolean).join(' · '),
      choose: () => { const use = useOf(p), other = funding && use?.funds ? null : turnInstead(use ? partFor(use.pays) : null, p.mana);
        if (other) commit(p, other); else commitHalves(funding && use?.funds ? forStep(p) : named(p, use ? partFor(use.pays) : null)); } });
  } else if ((follow || orderAt) && pick && asked && !edited) {
    // Bundles already show every symbol in the output.
    if (reason?.reason === 'mana_color' && pick.options.every(o => o.color)) manaAmount = reason.amount ?? undefined;
    for (const o of pick.options) {
      const c = asked.candidates[o.index];
      const mana = c?.candidate === 'mana_bundle' ? c.symbols : o.color ? [o.color] : [];
      choices.push({ mana, label: mana.length ? '' : o.label, choose: () => onTake([o]) });
    }
  }

  // An activation's hybrid halves: core asks them as a pick after the
  // activation, answered here from the player's halves, never asked again.
  const activate = ({ hybrid, pays: _, takes, ...first }: PlannedMana) => {
    const source = sources?.find(s => s.handle === first.source);
    // The answer names what the cost takes by candidate; one no longer offered is asked for.
    const taken = takes?.map(id => asked!.candidates.findIndex(c => c.candidate === 'object' && c.object === id)) ?? [];
    if (source && respond({ answer: 'pay', pay: { step: 'activate', ...first, source: source.index, ...(taken.length && !taken.includes(-1) && { takes: taken }) } }))
      announced.current = hybrid?.length ? { from: requestKey, halves: hybrid } : null;
  };
  const halvesPick = current && asked && announced.current && announced.current.from !== requestKey ? hybridPick(asked, announced.current.halves) : null;
  useEffect(() => {
    if (!announced.current || announced.current.from === requestKey || !current) return;
    announced.current = null;
    if (halvesPick) respond(halvesPick);
  });
  const pay = () => {
    if (!ready || !asked) return;
    autopilot.sayPay(asked);
    if (pilot && payAnchor) {
      const proposal = useFill && answered ? staging : null;
      setResume(edited?.picks && carryKey ? { key: carryKey, from: identity, picks: handPicks(), rows, pool: shape?.pool ?? [] } : null);
      runPlan({ anchor: payAnchor, resolving: payResolving, token: asked.token,
        plan: [...stagedPlan, ...(proposal?.fill ?? [])], taps: proposal?.taps ?? [], reserve, whole: !!paid?.covered }, true);
    } else {
      // Standalone mana abilities have no autopilot anchor. Confirm the atomic activation for the offered source.
      const first = plan[0]?.plan;
      if (first) activate(first);
      else respond(finishAnswer(true));
    }
  };
  // Pay, Auto and Space wait for core's answer on the staged plan.
  const payable = answered && !!paid?.covered && !chooser && !taking;
  // Keep the secondary route to an output prompt separate from paying a
  // fully funded plan. An alternative cost (waterbend) holds
  // the same slot from open, never swallowed by a suggested plan: it finishes
  // mana now. Lands staged by hand turn it into that plan's Continue when one
  // is due, else hold it disabled.
  const manualRoute = !payKey || !pilot || !advise || readNow === 'failed' || !asked?.cancel;
  // Core knows no plan, and nothing left here pays a part still owed.
  const deadEnd = offeredAdvice?.advice.kind === 'none' && !owedParts.some(part => has(payables, part));
  const continuing = (!payer || !!plan.length) && !insufficient && !paid?.covered && !paid?.funding && !chooser && !taking &&
    (plan.length ? (answered || !advise) && (manualRoute || deadEnd || !!adviceRead?.uncounted || plan.some(p => !p.mana.length))
      : manualRoute && !production?.exit);
  const finishing = !!alternative && !!explanation?.submit && !manual.length && !chooser;
  const proceed = finishing || continuing || !!alternative;
  const paySpace = ready && produce && payable ? pay : null;
  const staged = running ? plan : manual;
  // A source core's count leaves idle was not used, and must not look so.
  const used = staged.filter(p => !unpaid(p.plan.source) && !paid?.idle.includes(p.plan.source)).map(p => p.plan.source);
  /** What goes with a use, by the word that says how: its name for the source that takes it. */
  const givenUp = new Map([...taken].map(([id, p]) => [id, { word: takeWords(p.ability)[0], label: `Will be ${takeWords(p.ability)[1]} for ${p.name}` }] as const));
  const tapKey = JSON.stringify([...used, ...laidTaps.keys(), ...givenUp]);
  // ---- What the table shows of core's count. ----
  /** The symbols on a used or suggested card: the mana it makes, or for a creature tapped for the cost the part it pays.
   * Mana chosen on activation is known only by the part it pays. None before a source with a cost is paid for. */
  const markOf = (id: string): readonly string[] | null => {
    const own = staged.find(p => p.plan.source === id), tap = (tapReserved.get(id) ?? laidTaps.get(id))?.pay;
    if (own && unpaid(id)) return null;
    const makes = staged.filter(p => p.plan.source === id).flatMap(p => p.mana);
    const made = makes.length ? makes : !own ? fill.find(p => p.plan.source === id)?.mana ?? [] : [];
    if (made.length) return made;
    if (tap) return [partSymbol(tap.symbol, '1')];
    const paying = (own ? rows : planned).filter(r => r.from.from === 'step' && r.from.source === id);
    const part = usePart(own?.plan.pays) ?? paying.map(r => r.pays).find(paysPart);
    if (!part) return null;
    const amount = paying.reduce((sum, r) => paysPart(r.pays) && samePart(r.pays, part) ? sum + BigInt(r.amount) : sum, 0n);
    return [partSymbol(part, String(amount || 1n))];
  };
  /** The source whose own cost a used card pays, by name. */
  const paysFor = (id: string): string | null => { const to = lines.find(l => l.from === id)?.to; return to ? nameOf(to) : null; };
  /** From each source to the source whose cost it pays, or is picked to, as core counts it. */
  const lines = !edited?.picks ? [] : [...new Map(rows.flatMap(({ from, pays }) => !paysPart(pays) && from.from === 'step' && used.includes(from.source) ? [{ from: from.source, to: pays.source }] : [])
    .map(line => [`${line.from}>${line.to}`, line])).values()];
  const asks = step ? manual.findLast(p => p.plan.source === step) : undefined;
  const payStep: PayStep | null = taking ? { source: taking.p.plan.source, name: taking.p.name, outer: step ? nameOf(step) : null, cost: { generic: '0', colored: [] }, makes: taking.p.mana,
    asks: takeQuestion(taking.p.ability, explanation?.candidates?.[sources?.find(s => s.handle === taking.p.plan.source)?.index ?? -1]?.source?.text, taking.p.name) } : step && funding && asks ? { source: step, name: nameOf(step), outer: awaiting.length > 1 ? nameOf(awaiting.at(-2)!) : null,
    cost: funding.cost, makes: asks.mana } : null;
  const player = view.players.find(p => p.player === view.viewer);
  const pool = shape?.pool ?? [];
  /** The reserve by kind of mana. It is untouched until the player pays by hand; then it is what core says stays. */
  const reserveMana: (PlayReserveMana & ManaKind)[] = !handed || !player ? [] : (() => {
    const listed = pool.map(({ key, color, amount, rule, marks }, group): ManaKind => ({ key, color, amount, rule, marks, group }));
    // What this payment can't spend is not in core's list for it.
    for (const { key, color, amount, rule, marks } of player.mana.map(unasked))
      if (!shape || rule && !pool.some(mana => mana.color === color && mana.rule?.key === rule.key)) listed.push({ key, color, amount, rule, marks, group: undefined });
    const kinds = new Map(PLAY_MANA.flatMap(color => listed.filter(mana => mana.color === color).map(mana => [mana.key, mana] as const)));
    if (told) {
      // Restricted mana this cost can't spend is outside core's count, and stays.
      for (const [key, kind] of kinds) if (kind.group !== undefined) kinds.set(key, { ...kind, amount: '0' });
      for (const { color, amount, from } of told.left) {
        if (!color) continue;
        const made = from.from === 'step' ? madeBy(from.source) : undefined;
        const key = from.from === 'pool' ? pool[from.group]!.key : made?.kinds?.[color] ?? color;
        const kind = kinds.get(key) ?? { key, color, amount: '0', rule: made?.restricted ? madeRule(made.rule) : undefined, marks: made?.marks, group: undefined };
        kinds.set(key, { ...kind, amount: String(BigInt(kind.amount) + BigInt(amount)) });
      }
    }
    return [...kinds.values()].map(kind => {
      const use = ready && !taking ? kindUse(kind) : undefined, other = ready && !taking ? kindTurn(kind, use) : null;
      const part = other ? halfPart(other.half) : use && (step ? 'source' : partFor(use.pays));
      const pays = part === 'source' ? `for ${nameOf(step!)}` : part && partWords(part);
      return { ...kind, word: manaWord(kind), note: manaNote(kind, true), pays: pays ?? null, idle: !ready || pays ? undefined
        : taking ? `choose for ${taking.p.name} first` : told?.covered ? 'nothing left to pay' : step ? `can't pay for ${nameOf(step)}` : `can't pay what is left${kind.rule ? '' : ', only a source that asks for mana'}` };
    });
  })();
  /** The viewer's pool in a payment, what this payment tells apart first: as it is while untouched, then the reserve's
   * own count, so the table never shows two. */
  const poolLeft: PlayManaPool | null = !reserveMana.length || !player ? null
    : told ? manaPool([...reserveMana].sort((a, b) => Number(!a.pays) - Number(!b.pays) || Number(!a.word) - Number(!b.word)))
      : manaPool(player.mana.map(unasked).sort((a, b) => Number(!toldApart(a)) - Number(!toldApart(b))));
  function toldApart({ color, rule, marks }: Pick<ManaKind, 'color' | 'rule' | 'marks'>) {
    return pool.some(mana => mana.color === color && (mana.rule ? mana.rule.key === rule?.key : !rule && mana.marks?.some(mark => marks?.includes(mark))));
  }
  function madeBy(source: string) { return staged.find(p => p.plan.source === source)?.ability; }
  /** What one mana of a kind can be picked for next: floating mana first, then what a used source has to spare. */
  function kindUse({ key, group }: Pick<ManaKind, 'key' | 'group'>) {
    const able = uses.filter(use => step ? use.funds : partFor(use.pays));
    return able.find(({ mana }) => mana.from === 'pool' && mana.group === group)
      ?? able.find(({ mana }) => mana.from === 'spare' && (madeBy(mana.source)?.kinds?.[mana.color] ?? mana.color) === key);
  }
  /** The other half of an open symbol that a floating mana pays, where it pays no colored one as it is. */
  function kindTurn({ color, group, amount, rule }: ManaKind, use: ReturnType<typeof kindUse>) {
    const part = use && partFor(use.pays);
    return group === undefined || amount === '0' || rule ? null : turnInstead(part ?? null, [color]);
  }
  /** One reserve mana for the next part it can pay, or for the source waiting on its own cost. */
  function takeReserve(key: string) {
    if (!ready || taking) return;
    if (!answered) { setClicked({ key: identity, id: key }); return; }
    const kind = reserveMana.find(r => r.key === key), use = kind && kindUse(kind);
    const other = kind && kindTurn(kind, use);
    if (other) { turn(other, part => ({ key: kind.key, amount: '1', pays: { use: 'part', part } })); return; }
    if (!kind || !use) return;
    const part = step ? null : partFor(use.pays);
    change([...handPicks(), { key: kind.key, ...(use.mana.from === 'spare' && { spare: use.mana }), amount: '1', pays: step ? { use: 'source', source: step } : { use: 'part', part: part! } }]);
  }
  /** Who pays what, for pointing at either: a card or a kind of reserve mana, and the part of the cost or the source it pays. */
  const links = [...rows.map(({ from, pays }) => ({
    card: from.from === 'step' ? from.source : from.from === 'tap' ? objectAt(from.candidate) : null,
    reserve: from.from === 'pool' ? pool[from.group]?.key ?? null : null,
    part: paysPart(pays) ? partKey(pays) : null, source: paysPart(pays) ? null : pays.source,
  })), ...[...tapReserved].map(([card, { pay }]) => ({ card, reserve: null, part: pay ? partKey(pay.symbol) : null, source: null }))];
  /** What the bar shows of the cost: the symbols still owed, the one paid next and which can be chosen. */
  const symbols = { owed, remaining, open, paid: !!told?.covered, tapped: produce?.tapped ?? [],
    step: payStep, chosen: !!next,
    next: running ? null : next ?? (funding ? null : ((part) => part && { part, at: 0 })(owedParts.find(part => has(payables, part)))) ?? null,
    choose: editable && ready ? (part: CostPart, at: number) => has(payables, part) || owedOpen.some(({ half }) => partKey(part) === half) ? () => chooseSymbol(part, at) : null : () => null,
    // The reading for a screen reader, and by hand what each pick leaves.
    status: !paid ? 'checking' : told ? told.covered ? 'paid' : null : paid.covered ? 'covered by advice' : null, byHand: !!edited?.picks && !running };
  // Core judges no plan with a pick it can't spend that way; Undo takes the pick back.
  const refused = !!readNow && readNow !== 'failed' && !staging && handed && !!edited?.picks?.length;
  // A pick for a source's cost that core refuses is taken back, and the payment stays as it was.
  useEffect(() => {
    const last = picks.at(-1);
    if (!refused || !last || !isProduction(last) || !last.plan.takes?.length) return;
    const rest = last.back ?? picks.slice(0, -1);
    setEdit({ key: identity, picks: rest.length ? rest : null, chooser: null, said: `${nameOf(last.plan.takes[0]!)} can't be ${takeWords(last.ability)[1]} for this` });
  }, [refused, readNow]);
  /** Who reads the mana spent and may get less from this payment (CR 601.2h), once it can be made. */
  const leftOut = payable && !running ? [...new Map([...staging?.left_out ?? []].sort((a, b) => Number(!!b.read.saves) - Number(!!a.read.saves)).map(wish => [wish.by, wish])).values()]
    .map(({ by, read }) => `${cardAt(by)?.face.name ?? 'This'} may ${read.saves ? by === topEntry?.spell ? 'be sacrificed' : 'counter this' : 'get less from this mana'}`).join(' · ') : '';
  // What is picked or paid already covers the cost: nothing is paused, and Pay is ready.
  const resumed = note?.text === PAUSED && !!(told ?? staging?.paid)?.covered;
  const attention = edited?.said ? edited.said : refused ? "That mana can't pay for this" : note && !resumed && note.key === payKey && note.resolving === payResolving ? note.text || null : null;
  // Core has no plan of its own, which doesn't say the player has none.
  const unplanned = handed && !!produce && !run && !insufficient && !attention && !taking && !picks.length && !produce.tapped.length
    && !!readNow && readNow !== 'failed' && readNow.advice.kind === 'none' && !paid?.covered;
  const retryAdvice = !insufficient && (readNow === 'failed' || probeFailed) ? () => { setAdviceRead(null); setRetries(n => n + 1); } : null;

  return {
    payKey, sources, production, payStack, payResolving, payment, running, shape, produce, ready, nameOf, available,
    edited, manual, chooser, stage, openChooser, resetEdit, equivalent, readNow, staging, answered, advised, suggested, fill, plan, payLabel, auto,
    paid, symbols, links, lines, step, taking, takes, taken, take, givenUp, lacks, again, probing, probe, movable, awaiting, leftOut, markOf, paysFor, reserveMana, takeReserve, poolLeft, dark, handed, tapPayers, tapHeld, tapSuggest, tapVerb, tappable, tapFor, tapsOnClick, alternative,
    waterbend: produce?.waterbend ?? null, insufficient, undo, cancel, runPlan, chooseSource, choices, manaAmount, follow, orderAt, halvesPick,
    pay, finishing, continuing, proceed, payable, paySpace, staged, used, tapKey, attention, unplanned, retryAdvice,
    stays: stays?.key === requestKey && stays.text || null,
  };
}

/** Whether core tells this use of this activation. */
const makes = (mana: NonNullable<StagedPayment['uses']>[number]['mana'], { plan }: Production) =>
  mana.from === 'step' && mana.source === plan.source && mana.option === plan.option && (mana.output ?? null) === (plan.output ?? null);

/** What is still tapped and in the viewer's pool that wasn't when the payment began. */
function staysText(view: View, before: { readonly tapped: ReadonlySet<string>; readonly pool: ManaPool }, name: (id: string) => string): string {
  const tapped = view.objects.filter((o) => o.zone.zone === 'battlefield' && o.controller === view.viewer && o.tapped && !before.tapped.has(o.handle)).map((o) => name(o.handle));
  const held = (pool: ManaPool, color: string) => pool.reduce((sum, mana) => mana.color === color ? sum + Number(mana.amount) : sum, 0);
  const mana = PLAY_MANA.map((color) => {
    const more = held(view.players.find((p) => p.player === view.viewer)?.mana ?? [], color) - held(before.pool, color);
    return more > 5 ? `${more} {${color}}` : `{${color}}`.repeat(Math.max(0, more));
  }).filter(Boolean).join(' ');
  return [tapped.length > 0 && `${tapped.join(', ')} ${tapped.length > 1 ? 'stay' : 'stays'} tapped`, mana && `${mana} stays in your pool`].filter(Boolean).join(' · ');
}

export type LivePayment = ReturnType<typeof useLivePayment>;
