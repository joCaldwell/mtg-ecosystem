import { useEffect, useMemo, useRef, useState } from 'react';
import type { PlayCard, PlayManaChoice } from '@multiverse/game-ui';
import type { DecisionCompletion, DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { adviceAt, announce, autoPayState, finishAnswer, hybridPick, hybridToken, loadAdvice, optionCostText, paymentAnchor, anchorKey, paymentSources, productions, stagedKey, startAutoPay, type AdviceRead, type Advise, type AutoPayRun, type Pilot, type PlannedMana, type Production } from '../../decisions/payment.ts';
import type { TableOption, TablePick } from '../../decisions/table-choice.ts';
import type { LiveDecisionDraft } from '../../session/live-decision.ts';
import type { View } from '../../presentation/live-printings.ts';
import { useSyncHostStops, type LiveAutopilot } from './use-live-autopilot.ts';
import type { BrowseState, Payment } from './live-table-model.ts';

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
  readonly respond: (response: DecisionCompletion['response']) => boolean;
  readonly onTake: (options: readonly TableOption[]) => void;
}

/** Payment staging, advice reads, auto-pay execution, tap-payer reservations,
 * hybrid-half announcements and source mana choosers. */
export function useLivePayment({
  view, asked, draft, request, explanation, current, inFlight, identity, requestKey,
  pick, browse, cardAt, advise, pilot, autopilot, respond, onTake,
}: LivePaymentInput) {
  const { exchange, hostStops, hostKey, hostSent, topEntry } = autopilot;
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
  const [payHeld, setPayHeld] = useState<Payment | null>(null);
  const heldEntry = payHeld ? view.stack.find((entry) => entry.handle === payHeld.stack) : undefined;
  let payment = payHeld && heldEntry && heldEntry.cast_complete === payHeld.resolving ? payHeld : null;
  if (payStack && current && asked?.shape.shape === 'pay' && payment?.stack !== payStack)
    payment = { stack: payStack, resolving: payResolving, cost: asked.shape.cost, tapped: tappedNow,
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
  const stopRun = (from: AutoPayRun, text: string) => { setRun((now) => now === from ? null : now); setNote({ key: anchorKey(from.anchor), resolving: from.resolving, text }); };
  useEffect(() => {
    if (run && runState === 'stopped') stopRun(run, 'Payment paused');
    else if (run && runState === 'done') setRun(null);
  });
  const shape = asked?.shape.shape === 'pay' ? asked.shape : null;
  const produce = shape?.step.step === 'produce' ? shape.step : null;
  // An answer in flight holds the table until core's next decision arrives.
  const ready = current && !running && !inFlight;
  const nameOf = (id: string) => cardAt(id)?.face.name ?? 'source';
  const available = useMemo(() => new Map(sources?.map(s => [s.handle, productions(s, nameOf(s.handle))] as const)), [sources]);
  const offeredAs = (steps: readonly PlannedMana[]) => steps.flatMap(step => available.get(step.source)?.filter(p =>
    p.plan.option === step.option && (p.plan.output ?? null) === (step.output ?? null))
    .map(p => ({ ...p, plan: { ...p.plan, ...(step.hybrid?.length && { hybrid: step.hybrid }), ...(step.pays && { pays: step.pays }) } })) ?? []);
  // Null means the untouched, dotted suggestion. The first manual pick
  // replaces it. Even an empty edit inhibits automatic payment.
  // `half`: the production chosen on the card whose hybrid halves the player picks next.
  // `before`: the picks Auto laid its plan over, which one Undo brings back.
  const [edit, setEdit] = useState<{ key: string; picks: Production[] | null; chooser: string | null; from?: string; half?: Production; before?: Production[] | null } | null>(null);
  // Lands staged by hand stay staged across a tap reservation's new decision,
  // less any source the reservation took.
  const carryKey = payKey && produce ? `taps:${payKey}:${payResolving}` : null;
  if (edit?.from && identity && identity !== edit.from)
    setEdit(edit.key === carryKey ? { key: identity, picks: edit.picks?.filter(p => available.has(p.plan.source)) ?? null, chooser: null } : null);
  const edited = edit?.key === identity || (!!carryKey && edit?.key === carryKey) ? edit : null;
  const manual = edited?.picks ?? [];
  const chooser = edited?.chooser;
  const stage = (picks: Production[] | null, nextChooser: string | null = null) => setEdit({ key: identity, picks, chooser: nextChooser });
  const resetEdit = () => setEdit(null);
  /** Opens a source's outputs on the card, or closes them, keeping the picks staged now and what Undo brings back. */
  const openChooser = (id: string | null, half?: Production) => setEdit((e) => ({ key: identity, picks: null,
    ...(e?.key === identity && { picks: e.picks, ...(e.before !== undefined && { before: e.before }) }), chooser: id, ...(half && { half }) }));
  // An attack or block tax waits for Auto-pay: the player sees it only once declaring.
  const equivalent = !!produce?.equivalent && !!payKey && !production && !!pilot && !edited && note?.key !== payKey;
  const [adviceRead, setAdviceRead] = useState<AdviceRead | null>(null);
  const [retries, setRetries] = useState(0);
  // The revision of the latest decision's own context.
  const revision = draft && request && draft.request.token === request.token ? draft.context.revision : null;
  // One read per decision, revision and staged plan, aborted when any
  // changes or the table closes. Core judges the staged plan on the host.
  const stagedPlan = manual.map(p => p.plan);
  const stagedNow = stagedKey(stagedPlan);
  const adviceFor = current && (payKey || produce) && draft && advise && !run && !equivalent ? draft.context : null;
  const adviceKey = adviceFor ? JSON.stringify([adviceFor.revision, adviceFor.token, stagedNow, retries]) : '';
  useEffect(() => adviceFor && asked && advise ? loadAdvice(advise, { revision: adviceFor.revision, token: adviceFor.token, staged: stagedPlan }, asked,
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
  // Core pairs a covered tap proposal with its exact fill, even when
  // all it needs beyond the manual sources is a reservation.
  const useFill = !edited?.picks || !!staging?.taps.length;
  const plan = useFill ? fill : manual;
  const paid = staging && (useFill ? staging.projected ?? staging.paid : staging.paid);
  const projected = running ? null : staging?.projected ?? null;
  // While core's own fill auto-pays, its projection is what's committed.
  const committed = staging && (running && !manual.length ? staging.projected ?? staging.paid : staging.paid);
  const hint = asked?.mana_hint?.kind;
  // CR 702.51a, 702.126a: the offered payers include the reserved ones.
  // Resend only indices so core can reassign every symbol, even after reload.
  const objectAt = (candidate: number) => { const c = asked?.candidates[candidate]; return c?.candidate === 'object' ? c.object : null; };
  const tapPayers = new Map(produce?.tap_payers.flatMap(p => { const id = objectAt(p.candidate); return id ? [[id, p] as const] : []; }));
  const tapReserved = new Map(produce?.tapped.flatMap(p => { const id = objectAt(p.candidate); return id ? [[id, p] as const] : []; }));
  // Core's proposed taps not yet reserved, by the symbol core assigned
  // ("1" for generic): marked like a suggested mana source until a run pays.
  const tapSuggest = new Map<string, string[]>(), tapVia = new Map<string, string>();
  for (const { candidate, pay: tapPay } of useFill && !running ? staging?.taps ?? [] : []) {
    const id = objectAt(candidate);
    if (id && tapPay && !tapReserved.has(id)) {
      tapSuggest.set(id, [...tapSuggest.get(id) ?? [], tapPay.symbol === 'generic' ? '1' : tapPay.symbol.color]);
      tapVia.set(id, tapPay.via);
    }
  }
  // Creatures the plan taps that make no mana of their own: Pay names them.
  const spared = (id: string) => (sources?.find(s => s.handle === id)?.creature ?? tapPayers.get(id)?.creature) === 'other';
  const advisedTaps = useFill ? (staging?.taps ?? []).flatMap(p => objectAt(p.candidate) ?? []) : [];
  const creatures = [...new Set([...plan.map(p => p.plan.source), ...tapReserved.keys(), ...advisedTaps])].filter(spared);
  const payLabel = ['Pay', [...plan.map(p => p.effect), creatures.length > 0 && `taps ${creatures.length === 1 ? 'a creature' : `${creatures.length} creatures`}`]
    .filter(Boolean).join(', ')].filter(Boolean).join(' · ');
  /** Lays core's plan on the table and pays nothing. */
  const auto = answered && suggested.length ? () => setEdit({ key: identity, picks: fill, chooser: null, before: edited?.picks ?? null }) : null;
  const laid = edited?.before !== undefined;
  // Such a creature the player has neither chosen nor been shown by Auto.
  const unseen = !laid && creatures.some(id => !manual.some(p => p.plan.source === id) && !tapReserved.has(id));
  const payer = produce?.tap_payers[0];
  const alternative = payer ? explanation?.candidates?.[payer.candidate]?.verb : explanation?.submit;
  // An artifact creature under both convoke and improvise names the keyword
  // core assigned it; any other payer uses the spell's verb.
  const tapVerb = (id: string) => {
    const via = tapReserved.get(id)?.pay?.via ?? tapVia.get(id);
    return via && new Set(tapPayers.get(id)?.pays.map(p => p.via)).size > 1 ? (via === 'convoke' ? 'Convoke' : 'Improvise') : alternative ?? 'Tap';
  };
  const reserveTaps = (picks: NonNullable<typeof produce>['tapped']) => {
    if (manual.length && carryKey) setEdit({ key: carryKey, picks: manual, chooser: null, from: identity });
    respond({ answer: 'pay', pay: { step: 'tap', picks: picks.map(({ candidate }) => ({ candidate })) } });
  };
  const tapFor = (id: string) => {
    if (!ready || !produce) return;
    const held = tapReserved.get(id), candidate = tapPayers.get(id);
    if (held) reserveTaps(produce.tapped.filter(p => p !== held));
    else if (candidate) reserveTaps([...produce.tapped, { candidate: candidate.candidate }]);
  };
  // A source with mana abilities keeps its click for mana; tapping it for
  // the cost is in its menu.
  const tapsOnClick = (id: string) => tapPayers.has(id) && !available.has(id);
  const insufficient = hint === 'insufficient' && !paid?.covered && !suggested.length;
  // Undo takes back Auto's plan whole. With nothing staged, it takes back the last tap reserved, then the
  // cost announcement (CR 601.2b).
  const undo = edited?.before !== undefined ? () => stage(edited.before!)
    : manual.length ? () => stage(manual.slice(0, -1))
    : produce?.tapped.length ? () => reserveTaps(produce.tapped.slice(0, -1))
    : asked?.back ? () => respond({ answer: 'back' }) : null;
  const cancel = () => {
    if (asked?.cancel) respond({ answer: 'cancel' });
    else stage([]);
  };
  const runPlan = (next: AutoPayRun, explicit: boolean) => {
    if (!pilot || revision === null || !ready) return;
    setNote(null);
    setRun(next);
    hostSent.current = hostKey;
    void exchange({ stops: hostStops, pay: { revision, token: next.token, ...(explicit && { plan: [...next.plan], taps: next.taps }) } }).then(
      (result) => { if (!result) stopRun(next, 'Host unavailable'); else if (!result.paying) stopRun(next, 'Payment stopped'); });
  };
  const attempted = useRef('');
  useEffect(() => {
    if (equivalent && !run && ready && asked && attempted.current !== identity) {
      attempted.current = identity;
      runPlan({ anchor: payAnchor!, resolving: payResolving, token: asked.token, plan: [], taps: [] }, false);
    }
  });
  // Without a payment anchor the server accepts one activation per decision.
  const commit = (p: Production) => stage(payKey && pilot ? [...manual, p] : [p]);
  // CR 107.4e: a production stages once each hybrid symbol has its half;
  // until then the card asks for the next one.
  const commitHalves = (p: Production) => {
    const next = announce(p);
    if (next.ask) openChooser(p.plan.source, next.p);
    else commit(next.p);
  };
  // A click commits core's one output for the source, staging on the staged
  // plan; until that answer arrives the click waits, at most one at a time.
  const [clicked, setClicked] = useState<{ key: string; id: string } | null>(null);
  const waitingOn = clicked?.key === identity ? clicked.id : null;
  const release = (id: string) => {
    setClicked(null);
    const best = answered ? offeredAs(staging!.recommended.filter(r => r.source === id))[0] : undefined;
    if (best) commitHalves(best);
    else openChooser(id);
  };
  useEffect(() => {
    if (!waitingOn) return;
    if (answered || readNow === 'failed') { release(waitingOn); return; }
    // A slow or lost read hands the click to the chooser.
    const timer = setTimeout(() => { setClicked(null); openChooser(waitingOn); }, 2000);
    return () => clearTimeout(timer);
  }, [waitingOn, answered, readNow]);
  const chooseSource = (id: string, inspect = false) => {
    if (!ready || !shape || insufficient) return;
    if (manual.some(p => p.plan.source === id)) { stage(manual.filter(p => p.plan.source !== id)); return; }
    if (!available.get(id)?.length) return;
    if (inspect) openChooser(id);
    else if (answered) release(id);
    else setClicked({ key: identity, id });
  };

  const choices: PlayManaChoice[] = [];
  let manaAmount: string | undefined;
  const reason = asked?.reason;
  const follow = pick?.single && (reason?.reason === 'mana_ability' || reason?.reason === 'mana_color') ? reason.source : null;
  // Cost orders name cards, too long for the bar: they open on their source, or stay in the bar when it is not on the battlefield.
  const orderSource = pick?.single && reason?.reason === 'order_costs' && !browse ? explanation?.source?.object : null;
  const orderAt = orderSource && view.objects.some((o) => o.handle === orderSource && o.zone.zone === 'battlefield') ? orderSource : null;
  const halfAsk = chooser && edited?.half ? announce(edited.half) : null;
  if (chooser && shape && halfAsk?.ask) {
    // The chosen output's next hybrid symbol: one row per colour half.
    const { p, ask } = halfAsk, symbol = `{${hybridToken(ask.symbol)}}`;
    for (const color of ask.colors) choices.push({ mana: [color], label: `pays ${symbol}`,
      choose: () => commitHalves({ ...p, plan: { ...p.plan, hybrid: [...p.plan.hybrid ?? [], color] } }) });
  } else if (chooser && shape) {
    // Core's recommended output first; restricted mana says whether this cost may spend it.
    // A hybrid cost's halves are the player's here, asked after the output.
    const best = available.get(chooser)?.find(o => staging?.recommended.some(r => r.source === chooser && r.option === o.plan.option && (r.output ?? null) === (o.plan.output ?? null)));
    const options = available.get(chooser) ?? [];
    for (const p of best ? [best, ...options.filter(o => o !== best)] : options) choices.push({ mana: p.mana,
      label: [optionCostText(p.ability), p.effect, p.ability.restricted && (p.ability.eligible ? 'restricted' : 'restricted · not for this cost'),
        !p.mana.length && 'Choose on activation'].filter(Boolean).join(' · '),
      choose: () => commitHalves(p) });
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
  const announced = useRef<{ from: string; halves: NonNullable<PlannedMana['hybrid']> } | null>(null);
  const activate = ({ hybrid, ...first }: PlannedMana) => {
    const source = sources?.find(s => s.handle === first.source);
    if (source && respond({ answer: 'pay', pay: { step: 'activate', ...first, source: source.index } }))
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
    if (pilot && payAnchor) {
      const proposal = useFill && answered ? staging : null;
      runPlan({ anchor: payAnchor, resolving: payResolving, token: asked.token,
        plan: [...stagedPlan, ...(proposal?.fill ?? [])], taps: proposal?.taps ?? [] }, true);
    } else {
      // Standalone mana abilities have no autopilot anchor. Confirm the atomic activation for the offered source.
      const first = plan[0]?.plan;
      if (first) activate(first);
      else respond(finishAnswer(true));
    }
  };
  // Keep the secondary route to an output prompt separate from paying a
  // fully funded plan. An alternative cost (convoke, improvise, delve) holds
  // the same slot from open, never swallowed by a suggested plan: it finishes
  // mana now. Lands staged by hand turn it into that plan's Continue when one
  // is due, else hold it disabled.
  const manualRoute = !payKey || !pilot || !advise || readNow === 'failed' || !asked?.cancel;
  const continuing = (!payer || !!plan.length) && !insufficient && !paid?.covered && !paid?.funding && !chooser &&
    (plan.length ? (answered || !advise) && (manualRoute || offeredAdvice?.advice.kind === 'none' || !!adviceRead?.uncounted || plan.some(p => !p.mana.length))
      : manualRoute);
  const finishing = !!alternative && !!explanation?.submit && !manual.length && !chooser;
  const proceed = finishing || continuing || !!alternative;
  // Pay, Auto and Space wait for core's answer on the staged plan.
  const payable = answered && !!paid?.covered && !chooser;
  const paySpace = ready && produce && !production && payable ? pay : null;
  const staged = running ? plan : manual;
  const tapKey = JSON.stringify(staged.map(p => p.plan.source));
  const attention = note && note.key === payKey && note.resolving === payResolving ? note.text : null;
  const retryAdvice = !insufficient && readNow === 'failed' ? () => { setAdviceRead(null); setRetries(n => n + 1); } : null;

  return {
    sources, production, payStack, payResolving, payment, running, shape, produce, ready, nameOf, available,
    edited, manual, chooser, stage, openChooser, resetEdit, equivalent, readNow, answered, advised, suggested, fill, plan, payLabel, auto, laid, unseen, creatures,
    paid, projected, committed, tapPayers, tapReserved, tapSuggest, tapVerb, tapFor, tapsOnClick, alternative,
    insufficient, undo, cancel, runPlan, chooseSource, choices, manaAmount, follow, orderAt, activate, halvesPick,
    pay, finishing, continuing, proceed, payable, paySpace, staged, tapKey, attention, retryAdvice,
  };
}

export type LivePayment = ReturnType<typeof useLivePayment>;
