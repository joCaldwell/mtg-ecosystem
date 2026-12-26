import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import type { PlayCard } from '@multiverse/game-ui';
import type { DecisionContext, DecisionCompletion, DecisionRequest } from '../../decisions/controls.ts';
import type { AutopilotAsk, AutopilotResult, PassStops, Pilot, PilotStatus } from '../../decisions/payment.ts';
import { addYield, askedBefore, autoPassStep, dropRule, eitherStops, hostPassStops, hostYield, putRule, sawAim, stackAims, type HeldPasses, type AnswerRule, type PriorityStops, type PriorityYield, type TriggerKey, type TriggerRule } from '../../decisions/priority-stops.ts';
import { emptyTableDraft, offeredPass, tableAnswer, type TableDraft } from '../../decisions/table-choice.ts';
import type { CommandSnapshot } from '../../session/command.ts';
import type { PrintedSource, View } from '../../presentation/live-printings.ts';
import type { PassOffer } from './LiveBar.tsx';
import { liveThumb } from './live-media.tsx';
import { emptyLook, emptySearch, libraryCards } from '../../decisions/library-view.ts';
import { usedOpeningHand } from './company.ts';
import { canonical, nothingToChoose, paymentOf, sourceName, spendsItself, type Move, type TableRules } from './live-table-model.ts';
import { useCtrlHeld } from './your-move.ts';

/** How long presses on the stops pause before the host lets go of one taken away. */
const STOPS_PAUSE_MS = 700;
/** How long "No matching cards" stands before a search that found none is answered. */
const FRUITLESS_MS = 1600;

export interface LiveAutopilotInput {
  readonly view: View;
  readonly request: DecisionRequest | null;
  readonly asked: DecisionRequest | null;
  /** What the open question says and is from. */
  readonly context: DecisionContext | null | undefined;
  readonly current: boolean;
  readonly command: CommandSnapshot;
  readonly stops: PriorityStops;
  readonly rules: TableRules;
  readonly onRulesChange?: ((rules: TableRules) => void) | undefined;
  /** The passes held when the page last showed this game, and each change to them. */
  readonly held?: HeldPasses | null | undefined;
  readonly onHeldChange?: ((held: HeldPasses) => void) | undefined;
  readonly manaWarning: boolean;
  readonly pilot?: Pilot | undefined;
  readonly printed: ReadonlyMap<string, PrintedSource>;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly requestKey: string;
  readonly passKey: string;
  readonly inFlight: boolean;
  readonly move: Move | null;
  readonly send: (picks: TableDraft) => boolean;
  readonly respond: (response: DecisionCompletion['response']) => boolean;
  readonly sendingPass: RefObject<boolean>;
  readonly onPassed: (token: string) => void;
  /** The viewer took a yield, which answers the open decision. */
  readonly onYield?: (() => void) | undefined;
  /** Initial branched decision token held against auto-pass on mount. */
  readonly holdDecisionToken?: string | undefined;
  /** Other people play too: each confirms their opening hand once. */
  readonly shared: boolean;
}

/** Stops, rules, yields and host autopilot exchanges for the live table.
 * The host's autopilot alone decides every automatic pass and empty
 * declaration from these settings; the client forwards settings, reads the
 * host's per-seat status, warns on floating mana, and asks the host to
 * answer only the decision token that status judged. */
export function useLiveAutopilot({
  view, request, asked, context, current, command, stops, rules, onRulesChange, held, onHeldChange, manaWarning, pilot, printed, cardAt,
  requestKey, passKey, inFlight, move, send, respond, sendingPass, onPassed, onYield, holdDecisionToken, shared,
}: LiveAutopilotInput) {
  const [yields, setYields] = useState<readonly PriorityYield[]>(held?.yields ?? []);
  const ruleList = useMemo(() => [...rules.game, ...rules.every], [rules]);
  // Full control: Ctrl held, or chosen for this turn. A decision met under
  // it stays the player's once Ctrl is let go: the host holds back the
  // decision open when stops arrive, and the client never asks for it.
  const ctrl = useCtrlHeld();
  const [fullTurn, setFullTurn] = useState<number | null>(held?.fullTurn ?? null);
  useEffect(() => { onHeldChange?.({ yields, fullTurn }); }, [yields, fullTurn, onHeldChange]);
  const full = ctrl || fullTurn === view.turn.number;
  // Send additions at once. Send removals only after a pause or before the
  // player's next command (`flushStops`): until then the host stops wherever
  // the settled stops or the shown ones do.
  const stopsText = JSON.stringify(stops);
  const [settled, setSettled] = useState(stops);
  const waiting = !!pilot && JSON.stringify(settled) !== stopsText;
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => setSettled(stops), STOPS_PAUSE_MS);
    return () => clearTimeout(timer);
  }, [stopsText, waiting]);
  const hostStops = hostPassStops(waiting ? eitherStops(settled, stops) : settled, yields, ruleList, full, rules.mutes);
  const hostKey = pilot ? JSON.stringify(hostStops) : '';
  const hostSent = useRef('');
  const latched = useRef(new Set<string>());
  if (holdDecisionToken && request?.token === holdDecisionToken && requestKey) latched.current.add(requestKey);
  if (full && requestKey) latched.current.add(requestKey);
  // Stops changed while a decision is open govern later steps only: that
  // decision stays the player's until they answer it.
  const stopsAt = useRef({ key: requestKey, stops: stopsText });
  if (stopsAt.current.stops !== stopsText && stopsAt.current.key === requestKey && requestKey) latched.current.add(requestKey);
  stopsAt.current = { key: requestKey, stops: stopsText };
  // One exchange with the host at a time, in order; a newer one aborts a
  // status read still pending, as its own result carries the status too.
  const [pilotNow, setPilotNow] = useState<{ readonly seq: number; readonly status: PilotStatus } | null>(null);
  const [resend, setResend] = useState(0);
  /** Stops the host never took are sent again shortly. */
  const stopsFailed = (sent: string) => {
    if (hostSent.current !== sent) return;
    hostSent.current = '';
    window.setTimeout(() => setResend((n) => n + 1), 2000);
  };
  const exchanges = useRef<{ tail: Promise<unknown>; seq: number; read: AbortController | null; sent: Map<string, number> }>(
    { tail: Promise.resolve(), seq: 0, read: null, sent: new Map((held?.yields ?? []).map((y) => [canonical(hostYield(y)), 0])) });
  // Yields kept from before a reload may have ended since, in another tab:
  // the host's first status says which hold, before any stops are sent.
  const [unchecked, setUnchecked] = useState(!!pilot && !!held?.yields.length);
  const exchange = (ask: AutopilotAsk): Promise<AutopilotResult | null> => {
    if (!pilot) return Promise.resolve(null);
    const q = exchanges.current, seq = ++q.seq, control = new AbortController();
    q.read?.abort();
    q.read = ask.stops || ask.pay || ask.answer ? null : control;
    for (const y of ask.stops?.yields ?? []) if (!q.sent.has(canonical(y))) q.sent.set(canonical(y), seq);
    const run = q.tail.then(() => control.signal.aborted ? null : pilot(ask, control.signal)).catch(() => null);
    q.tail = run;
    return run.then((result) => {
      if (!control.signal.aborted) {
        if (unchecked && !result) setYields([]);
        setUnchecked(false);
      }
      if (result?.status) {
        const status = result.status, held = new Set(status.yields.map(canonical));
        setPilotNow((was) => was && was.seq > seq ? was : { seq, status });
        // A yield the host held when this exchange began and no longer holds has ended.
        setYields((was) => {
          const kept = was.filter((y) => { const key = canonical(hostYield(y)), at = q.sent.get(key); return at === undefined || at > seq || held.has(key); });
          return kept.length === was.length ? was : kept;
        });
      } else if (result && !ask.stops) {
        // The host lost the seat's stops (a restarted worker): send them again.
        hostSent.current = '';
        setResend((n) => n + 1);
      }
      return result;
    });
  };
  /** The stops on their way to the host: a command sent meanwhile waits for them. */
  const stopsOut = useRef<Promise<unknown> | null>(null);
  const pushStops = (next: PassStops) => {
    const key = JSON.stringify(next);
    hostSent.current = key;
    const run: Promise<unknown> = exchange({ stops: next }).then((result) => {
      if (!result) stopsFailed(key);
      if (stopsOut.current === run) stopsOut.current = null;
    });
    stopsOut.current = run;
  };
  /** Settles the stops still waiting out the pause, for an ask that carries them itself. */
  const settleStops = () => {
    setSettled(stops);
    return hostPassStops(stops, yields, ruleList, full, rules.mutes);
  };
  /** Set while the host runs an auto-pay, which new stops would end. */
  const paying = useRef(false);
  /** Before a player's command: sends the waiting stops, so the host judges
   * nothing after it by old ones. The command goes once this resolves; null
   * with nothing to wait for. */
  const flushStops = (): Promise<unknown> | null => {
    if (waiting && !unchecked && !paying.current) {
      const exact = settleStops();
      if (hostSent.current !== JSON.stringify(exact)) pushStops(exact);
    }
    return stopsOut.current;
  };
  const stackIds = view.stack.map((e) => e.handle ?? e.spell ?? null);
  // Each decision, turn and stack reads the host's status.
  const readKey = pilot && !view.setup ? JSON.stringify([requestKey, view.turn.number, stackIds]) : '';
  useEffect(() => { if (readKey) void exchange({}); }, [readKey]);
  const pilotStatus = pilotNow?.status ?? null;
  // The host's verdict on this very decision; any other token's is dropped.
  const verdict = request && request.player === view.viewer && pilotStatus?.open?.token === request.token ? pilotStatus.open.verdict : null;
  const hostPass = verdict?.verdict === 'pass' && !latched.current.has(requestKey) ? verdict : null;
  // Asked of the host for this decision: sent, or handed back to the player.
  const [asking, setAsking] = useState<{ readonly key: string; readonly to: 'sent' | 'player' } | null>(null);
  const askState = asking?.key === requestKey ? asking.to : null;
  const passIndex = current && asked ? offeredPass(asked) : null;
  const sent = useRef(new Set<string>());
  // A pick with nothing to choose has one answer, none: the client gives it
  // once and shows no step. Core still asks every seat about opening-hand
  // actions (CR 103.6) so no seat learns who holds one; between people each
  // confirms once, or their quick answers would tell.
  // A look that took in cards waits, though none may be taken: they are seen.
  // The Pay the player last said: the payment and the step it was said at.
  const [saidPay, setSaidPay] = useState<{ readonly payment: string; readonly token: string } | null>(null);
  const spending = saidPay && request && request.player === view.viewer ? spendsItself(request, saidPay.payment) : null;
  const sayPay = (at: DecisionRequest | null) => setSaidPay(at && { payment: paymentOf(at), token: at.token });
  const forced = !hostPass && !!request && request.player === view.viewer && (!!spending || (nothingToChoose(request)
    && !(shared && request.reason.reason === 'opening_hand_action' && !usedOpeningHand(view))
    && !(emptyLook(request) && libraryCards(view, (id) => !!cardAt(id)).length) && !emptySearch(request, view, (id) => !!cardAt(id)).length));
  // A search that finds nothing says so for a moment before it is answered.
  const fruitless = forced && request.reason.reason === 'search_library';
  const [read, setRead] = useState('');
  useEffect(() => {
    if (!fruitless) return;
    const timer = setTimeout(() => setRead(requestKey), FRUITLESS_MS);
    return () => clearTimeout(timer);
  }, [fruitless, requestKey]);
  const step = forced ? autoPassStep(requestKey, sent.current,
    { ready: command.phase === 'ready' && current && passKey === requestKey, settled: inFlight ? null : command.disposition }) : null;
  const forcing = forced && step !== 'player';
  const topEntry = view.stack.at(-1);
  const topId = stackIds.at(-1) ?? null;
  // The valve stops at every object aimed at the viewer, and a yield chosen
  // at that stop passes it: one chosen with the object in sight still does.
  const valve = verdict?.verdict === 'stop' && verdict.why.kind === 'valve' && !latched.current.has(requestKey) ? verdict.why : null;
  const knew = valve && topId ? yields.filter((y) => sawAim(y, topId, valve, view.viewer)) : [];
  const passing = (!!hostPass || knew.length > 0) && askState !== 'player';
  const skipping = passing && hostPass?.why.kind === 'declare';

  const topCard = topId ? cardAt(topId) : undefined;
  const topSource = sourceName(topCard?.face.name);
  const topOracle = topEntry ? topEntry.triggered?.oracle_id ?? topEntry.ability?.oracle_id
    ?? view.objects.find((o) => o.handle === topEntry.spell)?.oracle_id ?? null : null;
  // The host's trigger key per stack entry, while its stack is this one.
  const stackKeys = pilotStatus && pilotStatus.stack.length === stackIds.length
    && pilotStatus.stack.every((entry, i) => (entry.id ?? null) === stackIds[i]) ? pilotStatus.stack.map((entry) => entry.key ?? null) : null;
  const topKey = stackKeys?.at(-1) ?? null;
  /** Different effects of the same designation have separate pass rules. */
  const ruleName = (key: TriggerKey, card: PlayCard | undefined, kept?: string) => {
    const name = sourceName(card?.face.name) ?? kept;
    if (key.origin === 'rule') return name ? `${name} — ${key.label}` : key.label;
    return printed.get(key.oracle)?.name ?? name ?? 'Trigger';
  };
  const [warning, setWarning] = useState<{ key: string; go: () => void } | null>(null);
  const warn = warning?.key === requestKey && current ? warning : null;
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (!warn || !dialog.current || dialog.current.open) return;
    dialog.current.showModal();
    // Pass answers Space; Escape keeps priority.
    dialog.current.querySelector<HTMLElement>('[aria-keyshortcuts="Space"]')?.focus();
  }, [warn]);
  const keepMana = () => {
    latched.current.add(requestKey);
    setWarning(null);
    setYields([]);
  };
  /** Asks the host to answer this decision by its verdict; a stale token it
   * refuses quietly. Unanswered, the decision is the player's. */
  const answerBy = (token: string, key: string, stopsNow?: PassStops) => {
    setAsking({ key, to: 'sent' });
    if (stopsNow) hostSent.current = JSON.stringify(stopsNow);
    void exchange({ ...(stopsNow && { stops: stopsNow }), answer: token }).then((result) => {
      if (!result && stopsNow) stopsFailed(JSON.stringify(stopsNow));
      // Not answered (failed, or the host held it): the decision is the player's.
      // Without stops (a restarted worker) it asks again once they are resent.
      if (result && !result.status) setAsking((was) => was?.key === key ? null : was);
      else if (!result || result.status?.open?.token === token) setAsking((was) => was?.key === key ? { key, to: 'player' } : was);
    });
  };
  /** Mana the player would lose as this step ends (core's `emptying`). */
  const emptying = () => (view.players.find((p) => p.player === view.viewer)?.mana ?? []).filter((mana) => mana.emptying);
  /** Whether passing asks first: the host says the emptying mana could still do something; until it has judged this decision, any such mana counts. */
  const floatWarn = (token: string) => manaWarning && !view.stack.length && (pilotStatus?.open?.token === token ? !!pilotStatus.open.floating : emptying().length > 0);
  useEffect(() => {
    // A verdict by stops since changed waits for the host's next one.
    if (!passing || !request || askState || inFlight || move || waiting || hostSent.current !== hostKey) return;
    const token = request.token, key = requestKey;
    if (!hostPass) {
      const next = yields.map((y) => knew.includes(y) ? { ...y, at: token } : y);
      setYields(next);
      answerBy(token, key, hostPassStops(stops, next, ruleList, full, rules.mutes));
      return;
    }
    if (floatWarn(token)) { if (current && !warn) setWarning({ key, go: () => answerBy(token, key) }); return; }
    answerBy(token, key);
  });
  /** Passes the open decision for the player, warning first about floating mana. */
  const passNow = (confirmed = false) => {
    if (passIndex === null) return;
    if (!confirmed && asked && floatWarn(asked.token)) {
      if (!warn) setWarning({ key: passKey, go: () => passNow(true) });
      return;
    }
    sendingPass.current = true;
    const passed = send([[passIndex]]);
    sendingPass.current = false;
    if (passed && asked) onPassed(asked.token);
  };
  useEffect(() => {
    if (step !== 'send' || (fruitless && read !== requestKey) || waiting || !asked || passKey !== requestKey || sent.current.has(passKey)) return;
    sent.current.add(passKey);
    sendingPass.current = true;
    respond(spending ? { answer: 'pay', pay: spending } : tableAnswer(asked, emptyTableDraft(asked)));
    sendingPass.current = false;
  });
  const withRule = (rule: TriggerRule, keep: 'game' | 'every'): TableRules => ({
    ...rules, every: keep === 'every' ? putRule(rules.every, rule) : dropRule(rules.every, rule),
    game: keep === 'game' ? putRule(rules.game, rule) : dropRule(rules.game, rule),
  });
  const saveRule = (rule: TriggerRule, keep: 'game' | 'every') => onRulesChange?.(withRule(rule, keep));
  const removeRule = (rule: Parameters<typeof dropRule>[1]) => onRulesChange?.({ ...rules, every: dropRule(rules.every, rule), game: dropRule(rules.game, rule) });
  // "Always" on the bar: the open question again asks what an earlier trigger did.
  const again = pilot && onRulesChange && !full && asked && passKey === requestKey ? askedBefore(pilotStatus?.questions, topId, context, asked) : null;
  const always = again && { name: ruleName(again.key, topCard), ...again };
  /** Answers this and every later such question of this game: the host gives this answer too. */
  const takeAnswer = (rule: AnswerRule) => {
    const next = withRule(rule, 'game');
    onRulesChange?.(next);
    setSettled(stops);
    if (!asked || passKey !== requestKey || command.phase !== 'ready') return;
    answerBy(asked.token, passKey, hostPassStops(stops, yields, [...next.game, ...next.every], full, next.mutes));
  };
  // Taking a yield passes this decision now, even at a forced stop (the
  // valve, Ctrl, Full control, cleanup); only later forced stops interrupt it.
  const takeYield = (y: PriorityYield) => {
    onYield?.();
    const next = addYield(yields, { ...y, at: asked?.token ?? null, seen: stackAims(view.stack) });
    setYields(next);
    setSettled(stops);
    if (!asked || passKey !== requestKey || command.phase !== 'ready') return;
    if (!pilot) { passNow(); return; }
    const token = asked.token, key = passKey, stopsNow = hostPassStops(stops, next, ruleList, full, rules.mutes);
    if (floatWarn(token)) { if (!warn) setWarning({ key, go: () => answerBy(token, key, stopsNow) }); return; }
    answerBy(token, key, stopsNow);
  };
  const topName = topSource ?? 'This object';
  const triggers = stackKeys && pilotStatus?.run && topKey ? { key: topKey, count: pilotStatus.run } : null;
  // What Pass ▾ offers the open priority decision: yields (taking one passes
  // now and keeps passing), Always pass for a trigger on top, Full control.
  const offers: PassOffer[] = passIndex === null || passing ? [] : [
    ...(view.stack.length ? [{ id: 'stack', group: 'yield', label: 'The stack is empty', key: 'S', onSelect: () => takeYield({ kind: 'stack', covers: stackIds }) } as const] : []),
    ...(topId ? [{ id: 'object', group: 'yield', label: `${topName} leaves the stack`, key: 'O',
      onSelect: () => takeYield({ kind: 'object', id: topId, name: topName, covers: stackIds }) } as const] : []),
    ...(triggers ? [{ id: 'run', group: 'yield', label: `Pass all of these (${triggers.count})`, key: 'R',
      onSelect: () => takeYield({ kind: 'run', ...triggers, covers: stackIds, name: topName }) } as const] : []),
    { id: 'turn', group: 'yield', label: 'End of turn', key: 'T', onSelect: () => takeYield({ kind: 'turn', turn: view.turn.number }) },
    { id: 'next', group: 'yield', label: 'My next turn', key: 'N', onSelect: () => takeYield({ kind: 'next', turn: view.turn.number }) },
    ...(topKey && onRulesChange ? [{ id: 'rule', group: 'rule', label: `Always pass ${ruleName(topKey, topCard)}`, key: 'A',
      media: liveThumb(cardAt, printed, topId, topOracle),
      onSelect: () => saveRule({ key: topKey, name: ruleName(topKey, topCard), whose: 'anyone', stopIfTargeted: true }, 'game') } as const] : []),
    ...(fullTurn !== view.turn.number ? [{ id: 'full', group: 'full', label: 'Full control this turn', key: 'F', onSelect: () => setFullTurn(view.turn.number) } as const] : []),
  ];
  const canYield = passIndex !== null && !passing;

  return {
    yields, setYields, ruleList, full, fullTurn, setFullTurn, unchecked, hostStops, hostKey, hostSent, resend, exchange, waiting, pushStops, settleStops, flushStops, paying,
    pilotStatus, verdict, askState, passIndex, step, forcing, fruitless, passing, skipping, saidPay, spending, sayPay,
    topEntry, topId, topCard, topSource, stackIds, stackKeys, ruleName,
    warn, dialog, keepMana, emptying, clearWarn: () => setWarning(null), passNow, saveRule, removeRule, always, takeAnswer, takeYield, offers, canYield,
  };
}

export type LiveAutopilot = ReturnType<typeof useLiveAutopilot>;

/** Pushes updated stops to the host once any auto-pay run ends. */
export function useSyncHostStops(pilot: Pilot | undefined, autopilot: LiveAutopilot, running: boolean) {
  useEffect(() => {
    autopilot.paying.current = running;
    if (!pilot || running || autopilot.unchecked || autopilot.hostSent.current === autopilot.hostKey) return;
    autopilot.pushStops(autopilot.hostStops);
  }, [autopilot.hostKey, running, autopilot.unchecked, autopilot.resend]);
}
