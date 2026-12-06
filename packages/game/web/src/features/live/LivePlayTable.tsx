import { coinPromptInterrupts, type QueuedCoin } from '../../presentation/coin-feed.ts';
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { effectBoard, PlayEffects, PlayPrompt, PlayTable, type PlayAdapter, type PlayBadge, type PlayCard, type PlayEffect, type PlayPromptAction, type PlaySettings, type PlayTableModel } from '@multiverse/game-ui';
import { bindingKey, type DecisionCompletion, type DecisionRequest, type Label, type Option } from '../../decisions/controls.ts';
import { activateAnswer, adviceAt, answerText, autoPayMove, costText, finishAnswer, loadAdvice, paymentSources, paymentStack, poolText, startAutoPay, type AdviceRead, type Advise, type AutoPayRun, type PaymentSource } from '../../decisions/payment.ts';
import { addYield, autoPass, autoPassStep, expireYields, priorityMoment, toggleStop, yieldHolds, type PriorityStops, type PriorityYield } from '../../decisions/priority-stops.ts';
import { admitsTablePick, chooseTablePick, draftedTablePicks, emptyTableDraft, offeredPass, onTableHandles, promptTableOptions, removeTablePick, seatHandle, tableAnswer, tableDraftError, tablePick, targetPrompt, type TableDraft, type TableOption } from '../../decisions/table-choice.ts';
import { draftedPairs, pairTablePick, subjectSlots, tablePairing, type PairEnd, type PairSlot, type TablePairing } from '../../decisions/table-pairing.ts';
import type { CommandSnapshot, DecisionIntent } from '../../session/command.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../../session/live-decision.ts';
import { effectsPanel, effectsPanelAfter } from './effects-panel.ts';
import { decisionImage, stackAliases, type PrintedSource, type View } from '../../presentation/live-play.ts';
import { LiveDecision } from './LiveDecision.tsx';
import { LiveStops } from './LiveStops.tsx';
import styles from './LivePlayTable.module.css';
import stopStyles from './LiveStops.module.css';

const SETTINGS: PlaySettings = { textCards: false, activation: 'click' };
/** Live cards are chosen through core's candidates, never selected. */
const NONE: ReadonlySet<string> = new Set();

/** The live game on the shared table. Core supplies every choice: the table
 * lights exactly the candidates it offers, a click on one chooses it, and
 * the prompt bar holds the choices that name nothing on the table, passing
 * (Space) and confirming. Combat declarations pair by clicking a creature,
 * then what it attacks or blocks. Phase stops and yields answer an offered
 * priority decision with its offered pass, and nothing else. Shapes the
 * table cannot answer by clicking use the compact form in the prompt bar.
 * Nothing here decides legality. */
const NO_PRINTED: ReadonlyMap<string, PrintedSource> = new Map();

export function LivePlayTable({ model, view, draft, request, enabled, onIntent, status, command, stops, onStopsChange, effectsOpen: wantedAtFirst = true, onEffectsOpenChange, effectMarks = false, onEffectMarksChange, printed = NO_PRINTED, coin, coinSources, onCoinDone, advise }: {
  readonly model: PlayTableModel;
  readonly view: View;
  /** The decision captured with its command context; see LiveDecisionDraft. */
  readonly draft: LiveDecisionDraft | null;
  /** The decision in the latest observation. */
  readonly request: DecisionRequest | null;
  readonly enabled: boolean;
  readonly onIntent: (intent: DecisionIntent) => void;
  /** Command progress, such as a choice being saved or sent. */
  readonly status?: ReactNode;
  /** The command lifecycle, so an automatic pass is sent once per decision
   * and a refused one hands the decision back to the player. */
  readonly command: CommandSnapshot;
  /** The viewer's phase stops, kept by the host in this browser only. */
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  /** Whether the Effects panel opens while there are effects (it does
   * unless the host says the player closed it); the host keeps each open or close. */
  readonly effectsOpen?: boolean;
  readonly onEffectsOpenChange?: ((open: boolean) => void) | undefined;
  /** Ongoing effects show as marks on the table; the host keeps the choice. */
  readonly effectMarks?: boolean;
  readonly onEffectMarksChange?: ((on: boolean) => void) | undefined;
  /** Printed cards by oracle id, naming a decision source without an object. */
  readonly printed?: ReadonlyMap<string, PrintedSource>;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: (id: number) => void;
  /** Core's payment advice for the current decision; none means manual payment only. */
  readonly advise?: Advise | undefined;
}) {
  const own = seatHandle(view.viewer);
  const cards = useMemo(() => tableCards(model), [model]);
  // Open while there are effects, unless the player closed it; see effectsPanel.
  const anyEffects = (model.effects?.length ?? 0) > 0;
  const [wanted, setWanted] = useState(wantedAtFirst);
  const [panel, setPanel] = useState(() => effectsPanel(wantedAtFirst, anyEffects));
  const nextPanel = effectsPanelAfter(panel, wanted, anyEffects);
  if (nextPanel !== panel) setPanel(nextPanel);
  const effectsOpen = nextPanel.open;
  const setEffectsOpen = (open: boolean) => { setWanted(open); setPanel({ open, any: anyEffects }); onEffectsOpenChange?.(open); };
  const effectsId = useId();
  const [hot, setHot] = useState<string | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  // A spell's object handle finds the stack card that shows it.
  const aliases = useMemo(() => stackAliases(view), [view]);
  const cardAt = (id: string) => cards.get(id) ?? cards.get(aliases.get(id) ?? '');
  const reachable = useMemo(() => clickable(model), [model]);
  const labels = useMemo<Label[]>(() => [
    ...[...cards.values()].map((card) => ({ handle: card.id, name: card.face.name })),
    ...[...aliases].flatMap(([object, id]) => { const card = cards.get(id); return card ? [{ handle: object, name: card.face.name }] : []; }),
    ...[...printed.values()].map(({ oracle_id, name }) => ({ oracle_id, name })),
  ], [cards, aliases, printed]);
  const binding = draft && liveDecisionBinding(draft);
  const current = !!(enabled && draft && binding && request && request.token === draft.request.token && request.player === draft.request.player);
  const asked = draft?.request ?? null;
  const explanation = draft?.explanation ?? null;
  // A candidate naming a spell's object (an additional cost's source) lights
  // the stack card that shows that spell.
  const pick = useMemo(() => {
    const found = asked ? tablePick(asked, labels, explanation) : null;
    return found && onTableHandles(found, aliases);
  }, [asked, labels, explanation, aliases]);
  const pairing = useMemo(() => asked && !pick ? tablePairing(asked, labels, explanation) : null, [asked, pick, labels, explanation]);
  // No current request (or a new one) drops the draft, pairs included.
  const identity = binding && asked && request ? JSON.stringify([bindingKey(binding), asked.candidates, asked.shape]) : '';
  const fresh = () => ({ identity, picks: asked ? emptyTableDraft(asked) : [], focus: null, armed: null });
  const [local, setLocal] = useState<{ identity: string; picks: TableDraft; focus: string | null; armed: number | null }>(fresh);
  // A new decision or binding drops the draft while rendering, so a stale
  // pick can never be confirmed for one frame.
  const state = local.identity === identity ? local : fresh();
  if (state !== local) setLocal(state);

  function send(picks: TableDraft) {
    if (!asked || tableDraftError(asked, picks)) return;
    respond(tableAnswer(asked, picks));
  }
  /** Sends an answer to the current decision; false when nothing was sent. */
  function respond(response: DecisionCompletion['response']): boolean {
    if (!current || !draft || !binding) return false;
    const intent = originalDecisionIntent(draft, { binding: { ...binding }, response });
    if (intent) onIntent(intent);
    return !!intent;
  }

  // Stops and yields: judged on the decision's own view, they answer only a
  // priority decision with the pass it offers, at most once per decision token.
  const [yields, setYields] = useState<readonly PriorityYield[]>([]);
  const moment = useMemo(() => view.setup ? null : priorityMoment(view), [view]);
  // Every observation expires yields whose condition has ended, so none revives.
  useEffect(() => { if (moment) setYields((held) => expireYields(held, moment)); }, [moment]);
  const passIndex = current && asked ? offeredPass(asked) : null;
  const auto = passIndex !== null && moment ? autoPass(moment, stops, yields) : null;
  const sent = useRef(new Set<string>());
  const passKey = asked ? `${asked.player}:${asked.token}` : '';
  const inFlight = command.phase === 'persisting' || command.phase === 'sending' || command.phase === 'unresolved';
  const step = auto?.pass ? autoPassStep(passKey, sent.current, { ready: command.phase === 'ready', settled: inFlight ? null : command.disposition }) : null;
  const passing = !!auto?.pass && step !== 'player';
  const flip = coin?.outcome;
  const source = flip?.source;
  const flipCard = source?.object && !source.gone ? cardAt(source.object) : undefined;
  const flipPrinted = source?.oracle_id ? coinSources?.get(source.oracle_id) : undefined;
  const flipSeat = flip ? seatHandle(flip.player) : '';
  const flipPlayer = flipSeat === own ? model.player.name : model.opponents?.find((seat) => seat.id === flipSeat)?.name;
  const coinNotice = coin && flip && onCoinDone ? {
    outcome: { id: flip.id, coins: flip.coins, seat: flipSeat, player: flipPlayer ?? `Seat ${flip.player + 1}`,
      source: { card: flipCard?.id ?? null, name: flipCard?.face.name ?? flipPrinted?.name ?? null,
        image: decisionImage(flipCard, flipPrinted) } },
    early: coinPromptInterrupts(coin.prompt, current && request?.player === view.viewer ? request.token : null, passing),
    onDone: onCoinDone,
  } : null;
  useEffect(() => {
    if (step !== 'send' || passIndex === null) return;
    sent.current.add(passKey);
    send([[passIndex]]);
  });
  const shownYields = moment ? yields.filter((y) => yieldHolds(y, moment)) : yields;
  // Yields the open priority decision can take; taking one passes now and keeps passing.
  const offers: PriorityYield[] = passIndex === null || !moment || passing ? [] : [
    { kind: 'turn', turn: moment.turn },
    ...(moment.stack.length ? [{ kind: 'stack' } as const] : []),
    ...[...new Set(moment.stack.filter((id): id is string => id !== null))]
      .map((id): PriorityYield => ({ kind: 'object', id, name: cardAt(id)?.face.name ?? 'this object' })),
  ];
  // Paying a spell's cost: offered mana abilities light their objects and a
  // click activates one. Core's advice previews an auto-pay, which runs only
  // when the player confirms it, one checked decision at a time.
  // The prompt keeps showing the payment while an answer is in flight; only
  // its actions and lighting need the decision to be current.
  const sources = useMemo(() => asked ? paymentSources(asked, labels, explanation) : null, [asked, labels, explanation]);
  const payStack = asked ? paymentStack(asked, view) : null;
  const [run, setRun] = useState<AutoPayRun | null>(null);
  const [note, setNote] = useState<{ readonly stack: string; readonly text: string } | null>(null);
  const [adviceRead, setAdviceRead] = useState<AdviceRead | null>(null);
  // The revision of the latest decision's own context.
  const revision = draft && request && draft.request.token === request.token ? draft.context.revision : null;
  // One read per decision and revision, aborted when either changes or the table closes.
  const adviceFor = current && payStack && draft && advise && (!run || run.stage === 'answer') ? draft.context : null;
  const adviceKey = adviceFor ? JSON.stringify([adviceFor.revision, adviceFor.token]) : '';
  useEffect(() => adviceFor && advise ? loadAdvice(advise, { revision: adviceFor.revision, token: adviceFor.token }, setAdviceRead) : undefined, [adviceKey]);
  // Advice for exactly this decision and revision: pending (null), failed, or core's.
  const adviceNow = current ? adviceAt(adviceRead, revision, asked?.token) : null;
  const offeredAdvice = adviceNow === 'failed' ? null : adviceNow;
  const paySent = useRef(new Set<string>());
  const move = run ? autoPayMove(run, { decision: request, view, revision, advice: adviceNow },
    { ready: command.phase === 'ready', settled: inFlight ? null : command.disposition }, paySent.current) : null;
  const stopRun = (from: AutoPayRun, text: string) => { setRun(null); setNote({ stack: from.stack, text }); };
  useEffect(() => {
    if (!run || !move) return;
    if (move.kind === 'wait') { if (move.run) setRun(move.run); return; }
    if (move.kind === 'send') {
      // Only the decision in the latest observation, with its own context.
      if (!current || !draft || draft.context.token !== move.token) return;
      paySent.current.add(move.token);
      setRun(move.run);
      if (!respond(move.answer)) stopRun(run, 'Auto-pay stopped: the payment step could not be sent.');
      return;
    }
    if (move.kind === 'stop') stopRun(run, `Auto-pay stopped: ${move.note}`);
    else setRun(null);
  });
  /** Where a source stands in the advised plan, 1-based; a running plan shows its remaining steps. */
  const planned = (id: string): number[] => {
    const plan = run?.plan ?? (offeredAdvice?.kind === 'plan' ? offeredAdvice.activations : []);
    return plan.flatMap((step, i) => step.source === id && i >= (run?.done ?? 0) ? [i + 1] : []);
  };
  const paying = (id: string): PaymentSource[] => sources?.filter((source) => source.handle === id) ?? [];

  /** A click offering these options: one completes a single pick; otherwise
   * the draft takes the next pick core allows, or gives one back. */
  function take(options: readonly TableOption[]) {
    if (!asked || !pick) return;
    if (pick.single) { if (options.length === 1) send([[options[0]!.index]]); return; }
    const next = chooseTablePick(asked, state.picks, options);
    if (next) setLocal({ ...state, picks: next, focus: null });
  }
  const offered = (handle: string) => pick?.options.filter((option) => option.handle === handle) ?? [];
  const adapter = useMemo((): PlayAdapter => ({
    canAct: (seat) => seat === own,
    // Live cards move only by core's answers: no drag, menu or manual edit.
    activate: () => true,
    menu: () => [],
    canDrag: () => false,
    move: () => {},
    candidate: (id) => {
      // A running auto-pay owns the payment: the table shows its plan only.
      if (run) {
        const places = planned(id);
        return places.length ? { label: `Auto-pay ${places.join(', ')}`, picked: true } : null;
      }
      if (current && pairing && asked) return pairCandidate(pairing, asked, state, id);
      if (current && sources) {
        const places = planned(id);
        if (!paying(id).length) return null;
        return { label: places.length ? `Auto-pay ${places.join(', ')}` : 'Activate mana ability', picked: places.length > 0 };
      }
      if (!current || !pick) return null;
      const here = offered(id);
      if (!here.length) return null;
      const picked = here.some((option) => state.picks[option.slot]?.includes(option.index));
      // No slot can take it and it holds no pick: unlit until a pick is removed.
      if (!pick.single && !picked && !here.some((option) => admitsTablePick(asked!, state.picks, option))) return null;
      const verbs = [...new Set(here.map((option) => option.verb))];
      // An ordered card shows its place in the order.
      const places = pick.ordered ? here.flatMap((option) => { const at = state.picks[0]?.indexOf(option.index) ?? -1; return at < 0 ? [] : [at + 1]; }) : [];
      // Each distinct candidate on this handle is one choice; a slot repeat is not.
      const count = new Set(here.map((option) => option.index)).size;
      return { label: places.length ? `Order ${places.join(', ')}` : verbs.length === 1 ? verbs[0]! : `${here.length} choices`, picked,
        ...(count > 1 ? { count } : {}) };
    },
    choose: (id) => {
      if (run) return;
      if (current && pairing && asked) {
        const next = pairChoose(pairing, asked, state, id);
        if (next) setLocal({ ...state, ...next });
        return;
      }
      if (current && sources) {
        const here = paying(id);
        if (here.length === 1) respond(activateAnswer(here[0]!.index));
        return;
      }
      if (!current || !pick || !asked) return;
      const here = offered(id);
      // Several candidates on one card (two costs of one spell, two
      // triggers of one object) each stay selectable by index from the bar.
      if (new Set(here.map((option) => option.index)).size > 1) { setLocal({ ...state, focus: id }); return; }
      take(here);
    },
  }), [own, current, pick, pairing, asked, state, draft, binding, sources, run, offeredAdvice]);

  const thumb = (object: string | null | undefined, oracle: string | null | undefined) => {
    const image = decisionImage(object ? cardAt(object) : undefined, oracle ? printed.get(oracle) : undefined);
    return image ? <img className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
  };
  const media = (option: Option) => thumb(option.object, option.oracle);
  const prompt = (() => {
    if (!request || !asked) return <PlayPrompt title={waitingTitle(view)} detail={turnLine(view)} status={status} actions={[]} />;
    if (!draft || !binding) return <PlayPrompt title="Checking your choice" detail="Checking the saved choice and table identity before showing controls." status={status} actions={[]} />;
    const title = reasonTitle(asked);
    const instruction = explanation?.instruction?.text ?? explanation?.source?.text ?? null;
    if (run) return runPrompt(run);
    if (passing) return <PlayPrompt title="Passing priority" detail={auto?.why ?? turnLine(view)} status={status} actions={[]} busy />;
    if (pairing) return pairPrompt();
    if (sources || payStack) return payPrompt(title, instruction);
    if (!pick) return <PlayPrompt title={title} detail={instruction ?? turnLine(view)} status={status} actions={[]}>
      <LiveDecision draft={draft} request={request} labels={labels} enabled={enabled} media={media} onIntent={onIntent} />
    </PlayPrompt>;
    const focused = state.focus ? offered(state.focus) : null;
    const picked = (option: TableOption) => state.picks[option.slot]?.includes(option.index) ?? false;
    const named = (option: TableOption) => option.sourceName ? `${option.label} — ${option.sourceName}` : option.label;
    const button = (option: TableOption): PlayPromptAction => ({
      id: String(option.index), label: named(option), disabled: !current, media: thumb(option.object, option.oracle),
      ...(pick.single ? {} : { pressed: picked(option) }), onSelect: () => take([option]),
    });
    const onTable = pick.options.some((option) => option.handle !== null && reachable.has(option.handle));
    // Each drafted pick has its own remove chip, so a click on a card can
    // add it again where core allows repeats.
    const chips = pick.single ? [] : draftedTablePicks(pick, state.picks).map(({ slot, position, option }): PlayPromptAction => ({
      id: `remove:${slot}:${position}`, label: `Remove: ${pick.ordered ? `${position + 1}. ` : ''}${named(option)}`, disabled: !current, title: 'Remove this choice',
      onSelect: () => setLocal({ ...state, picks: removeTablePick(state.picks, slot, position) }),
    }));
    const error = pick.single ? null : tableDraftError(asked, state.picks);
    const targets = pick.single ? null : targetPrompt(asked, pick, state.picks);
    const actions: PlayPromptAction[] = focused?.length
      ? [...focused.map(button), { id: 'back', label: 'Back', onSelect: () => setLocal({ ...state, focus: null }) }]
      : [
        ...promptTableOptions(pick, (handle) => reachable.has(handle)).map(button),
        ...chips,
        ...(pick.single ? [] : [
          { id: 'clear', label: 'Clear', disabled: !current || state.picks.every((slot) => !slot.length), onSelect: () => setLocal({ ...state, picks: emptyTableDraft(asked) }) },
          { id: 'confirm', label: 'Confirm', disabled: !current || error !== null, ...(error ? { title: error } : {}), onSelect: () => send(state.picks) },
        ]),
      ];
    const chosen = state.picks.reduce((n, slot) => n + slot.length, 0);
    const line = targets && targets.slots.length > 1 ? targets.slots.join(' · ')
      : !pick.single && chosen > 0 ? `${chosen} chosen${error ? ` · ${error}` : ''}` : null;
    const detail = focused?.length ? `Choose what to do with ${cards.get(state.focus!)?.face.name ?? 'this card'}.`
      : [step === 'player' ? 'The automatic pass was not accepted; choose what to do.' : null, instruction, targets?.next ?? null, onTable ? (pick.single ? 'Click a highlighted card or player.' : pick.ordered ? 'Click highlighted cards in order.' : 'Click highlighted cards or players to choose them.') : null].filter(Boolean).join(' ');
    const primary = focused?.length ? null : pick.single ? (pick.pass !== null ? String(pick.pass) : null) : error === null ? 'confirm' : null;
    return <PlayPrompt title={title} detail={detail || turnLine(view)} actions={actions} primary={primary} busy={!current}
      status={line || status ? <>{line && <span>{line}</span>}{status}</> : null} />;
  })();

  /** Declaring attackers or blockers: click a creature, then what it attacks
   * or blocks. Pairs show on the table, where clicking them again undoes
   * them; the prompt stays narrow so it covers as little of the table as it can. */
  function pairPrompt() {
    if (!pairing || !asked) return null;
    const armed = state.armed !== null ? pairing.slots[state.armed] ?? null : null;
    const error = tableDraftError(asked, state.picks);
    const pairs = draftedPairs(pairing, state.picks);
    const words = PAIR_WORDS[pairing.role];
    const set = (next: TableDraft | null, armedSlot: number | null) => { if (next) setLocal({ ...state, picks: next, armed: armedSlot }); };
    const unreachable = (end: PairEnd) => end.handle === null || !reachable.has(end.handle);
    const actions: PlayPromptAction[] = [
      ...(armed ? armed.allowed.filter(unreachable).map((end): PlayPromptAction => ({
        id: `pair:${armed.slot}:${end.index}`, label: `${words.partner}: ${end.label}`, disabled: !current,
        pressed: state.picks[armed.slot]?.includes(end.index) ?? false,
        onSelect: () => set(pairTablePick(asked, state.picks, armed.slot, end.index), armed.slot),
      })) : pairing.slots.filter((slot) => unreachable(slot.subject)).map((slot): PlayPromptAction => ({
        id: `arm:${slot.slot}`, label: `${words.subject}: ${slot.subject.label}`, disabled: !current,
        onSelect: () => setLocal({ ...state, armed: slot.slot }),
      }))),
      ...(armed ? [{ id: 'done', label: 'Done', onSelect: () => setLocal({ ...state, armed: null }) }] : []),
      { id: 'clear', label: 'Clear', disabled: !current || !pairs.length, onSelect: () => setLocal({ ...state, picks: emptyTableDraft(asked), armed: null }) },
      { id: 'confirm', label: pairs.length ? 'Confirm' : words.none, disabled: !current || error !== null, ...(error ? { title: error } : {}), onSelect: () => send(state.picks) },
    ];
    const detail = armed ? `${words.subject} with ${armed.subject.label}: click ${words.what}.`
      : [instruction(), `Click a creature, then ${words.what}.`].filter(Boolean).join(' ');
    const line = pairs.length ? `${pairs.length} ${pairs.length === 1 ? words.one : words.many}${error ? ` · ${error}` : ''}` : error;
    return <PlayPrompt title={reasonTitle(asked)} detail={detail} actions={actions} primary={error === null ? 'confirm' : null} busy={!current}
      status={line || status ? <>{line && <span>{line}</span>}{status}</> : null} />;
  }
  /** Paying mana: the cost and pool, core's auto-pay preview when it gives
   * one, the sources the table cannot show and the finishing answers. */
  function payPrompt(title: string, instruction: string | null) {
    if (!asked || !draft || !request || asked.shape.shape !== 'pay') return null;
    const shape = asked.shape;
    const nameOf = (handle: string) => cardAt(handle)?.face.name ?? 'a source';
    const plan = offeredAdvice?.kind === 'plan' ? offeredAdvice.activations : null;
    const auto: PlayPromptAction[] = offeredAdvice && offeredAdvice.kind !== 'none' ? [{ id: 'auto', label: 'Auto-pay', disabled: !current,
      onSelect: () => { const next = startAutoPay(offeredAdvice, asked, view, revision); if (next) { setNote(null); setRun(next); } } }] : [];
    // pool_after is the pool once the plan has produced, before any is spent.
    const preview = plan ? `Auto-pay: ${plan.map((step) => `${nameOf(step.source)}${step.color ? ` (${step.color})` : ''}`).join(' → ')}; pool before spending ${poolText(plan.at(-1)!.pool_after)}.`
      : offeredAdvice?.kind === 'answer' ? `Auto-pay: ${answerText(offeredAdvice.answer)}.` : null;
    const stopped = note && note.stack === payStack ? note.text : null;
    const line = `Cost ${costText(shape.cost)} · pool ${poolText(shape.pool)}`;
    if (!sources) return <PlayPrompt title={title} detail={[stopped, instruction, preview].filter(Boolean).join(' ') || line}
      status={<><span>{line}</span>{status}</>} actions={auto} primary={auto.length ? 'auto' : null}>
      <LiveDecision draft={draft} request={request} labels={labels} enabled={enabled} media={media} onIntent={onIntent} />
    </PlayPrompt>;
    const onTable = sources.some((source) => source.handle !== null && reachable.has(source.handle));
    const actions: PlayPromptAction[] = [
      ...auto,
      ...sources.filter((source) => source.handle === null || !reachable.has(source.handle)).map((source): PlayPromptAction => ({
        id: `source:${source.index}`, label: source.label, disabled: !current, media: thumb(source.object, source.oracle),
        onSelect: () => respond(activateAnswer(source.index)) })),
      { id: 'finish-undo', label: 'Finish payment and undo mana if it fails', disabled: !current, onSelect: () => respond(finishAnswer(true)) },
      { id: 'finish', label: 'Finish payment and keep mana if it fails', disabled: !current, onSelect: () => respond(finishAnswer(false)) },
    ];
    const detail = [stopped, instruction, preview, onTable ? 'Click a highlighted source to activate it.' : null].filter(Boolean).join(' ');
    return <PlayPrompt title={title} detail={detail || line} actions={actions} primary={auto.length ? 'auto' : null} busy={!current}
      status={<><span>{line}</span>{status}</>} />;
  }
  /** A running auto-pay, over every decision it answers (sources, mana
   * abilities, colors, finishing and spending): only Stop is offered. */
  function runPrompt(running: AutoPayRun) {
    const nameOf = (handle: string) => cardAt(handle)?.face.name ?? 'a source';
    const at = running.plan[running.done];
    const detail = at ? `Step ${running.done + 1} of ${running.plan.length}: ${nameOf(at.source)}${at.color ? ` for ${at.color}` : ''}.` : 'Finishing the payment.';
    return <PlayPrompt title="Auto-paying" detail={detail} status={status}
      actions={[{ id: 'stop', label: 'Stop auto-pay', onSelect: () => stopRun(running, 'Auto-pay stopped.') }]} />;
  }
  function instruction(): string | null {
    return explanation?.instruction?.text ?? explanation?.source?.text ?? null;
  }

  // Pairs are drawn only while their decision is current.
  const shown = useMemo(() => current && pairing && asked ? withPairs(model, pairing, asked, state.picks) : model, [current, model, pairing, asked, state.picks]);
  const effects = model.effects ?? [];
  const settings = useMemo(() => effectMarks ? { ...SETTINGS, effectMarks } : SETTINGS, [effectMarks]);
  // The pointed-at row lights the table, as core now states that effect.
  const lit = hot ? effects.find((effect) => effect.id === hot) ?? null : null;
  const drawer = { open: effectsOpen, id: effectsId, title: 'Effects', onClose: () => { setEffectsOpen(false); setHot(null); },
    content: <PlayEffects effects={effects} active={lit?.id} onHover={(effect) => setHot(effect?.id ?? null)}
      onShow={(effect: PlayEffect) => { const board = effectBoard(shown, effect); if (board !== undefined) setFocus(board); }} /> };
  return <div className={styles.live}>
    <LiveStops stops={stops} moment={moment} yields={shownYields} offers={offers}
      onToggle={(side, step) => onStopsChange(toggleStop(stops, side, step))}
      onCancel={(y) => setYields(yields.filter((other) => other !== y))}
      onYield={(y) => setYields(addYield(yields, y))}>
      <button type="button" className={stopStyles.tool} aria-expanded={effectsOpen} aria-controls={effectsOpen ? effectsId : undefined} aria-label={`Effects: ${effects.length}`}
        onClick={() => { setEffectsOpen(!effectsOpen); setHot(null); }}>
        Effects<span className={stopStyles.count}>{effects.length}</span>
      </button>
      {onEffectMarksChange && <button type="button" className={stopStyles.tool} aria-pressed={effectMarks}
        onClick={() => onEffectMarksChange(!effectMarks)}>Marks</button>}
    </LiveStops>
    <div className={styles.field}>
      <PlayTable model={shown} adapter={adapter} settings={settings} label="Live table" prompt={prompt}
        selected={NONE} onSelectionChange={() => {}} drawer={drawer} highlight={effectsOpen ? lit : null}
        focus={focus} onFocusChange={setFocus} coinNotice={coinNotice} />
    </div>
  </div>;
}

const PAIR_WORDS = {
  attack: { subject: 'Attack', partner: 'Attack', what: 'the player or permanent it attacks', none: 'No attacks', one: 'attacker', many: 'attackers' },
  block: { subject: 'Block', partner: 'Block', what: 'the attacker it blocks', none: 'No blocks', one: 'block', many: 'blocks' },
  pair: { subject: 'Choose', partner: 'Pair with', what: 'what to pair it with', none: 'Confirm', one: 'pair', many: 'pairs' },
} as const;

type LocalState = { readonly picks: TableDraft; readonly armed: number | null };

/** What a card or seat offers while pairing: with a creature armed, what it
 * may pair with; otherwise the creatures. */
function pairCandidate(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string) {
  const words = PAIR_WORDS[pairing.role];
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined;
  if (armed) {
    const ends = armed.allowed.filter((end) => end.handle === id);
    const picked = ends.some((end) => state.picks[armed.slot]?.includes(end.index));
    if (ends.length && (picked || ends.some((end) => admitsTablePick(asked, state.picks, { slot: armed.slot, index: end.index }))))
      return { label: `${words.partner} with ${armed.subject.label}`, picked };
  }
  const slots = subjectSlots(pairing, id);
  if (!slots.length) return null;
  return { label: armed && slots.some((slot) => slot.slot === armed.slot) ? 'Done' : words.subject,
    picked: slots.some((slot) => slot.slot === state.armed || (state.picks[slot.slot]?.length ?? 0) > 0) };
}

/** A click while pairing: on an armed creature's partner, pairs or unpairs
 * them; on a creature, arms it, or pairs it at once when it has exactly one
 * choice; on the armed creature, disarms it. */
function pairChoose(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string): LocalState | null {
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined;
  if (armed) {
    const end = armed.allowed.find((e) => e.handle === id && state.picks[armed.slot]?.includes(e.index))
      ?? armed.allowed.find((e) => e.handle === id && admitsTablePick(asked, state.picks, { slot: armed.slot, index: e.index }));
    if (end) {
      const picks = pairTablePick(asked, state.picks, armed.slot, end.index);
      if (!picks) return null;
      // A creature that may take more pairs, such as a blocker of several attackers, stays armed.
      return { picks, armed: (picks[armed.slot]?.length ?? 0) >= armed.max ? null : armed.slot };
    }
  }
  const slot: PairSlot | undefined = subjectSlots(pairing, id)[0];
  if (!slot) return null;
  if (state.armed === slot.slot) return { picks: state.picks, armed: null };
  if (slot.allowed.length === 1) {
    const picks = pairTablePick(asked, state.picks, slot.slot, slot.allowed[0]!.index);
    return picks ? { picks, armed: null } : null;
  }
  return { picks: state.picks, armed: slot.slot };
}

/** The table with the drafted pairs on it: an attacker points at the seat
 * it will attack, in that seat's colour; blockers and what they block carry
 * a badge naming each other. Display only; the answer is the draft. */
function withPairs(model: PlayTableModel, pairing: TablePairing, asked: DecisionRequest, picks: TableDraft): PlayTableModel {
  const pairs = draftedPairs(pairing, picks);
  if (!pairs.length) return model;
  const tones = new Map(model.opponents?.map((seat) => [seat.id, seat.tone ?? 0]));
  const seatOf = new Map<string, string>();
  model.opponents?.forEach((seat) => seat.cards.forEach((card) => seatOf.set(card.id, seat.id)));
  const extra = new Map<string, { attack?: PlayCard['attack']; marks: PlayBadge[] }>();
  const at = (id: string) => { let e = extra.get(id); if (!e) extra.set(id, e = { marks: [] }); return e; };
  const into = new Map<string, string[]>();
  for (const { slot, partner } of pairs) {
    const subject = slot.subject.handle;
    if (!subject) continue;
    const c = asked.candidates[partner.index];
    if (pairing.role === 'attack') {
      const seat = c?.candidate === 'player' ? seatHandle(c.player) : partner.handle ? seatOf.get(partner.handle) : undefined;
      const short = c?.candidate === 'player' ? `→ ${c.player + 1}` : `→ ${partner.label}`;
      at(subject).attack = { seat: seat ?? '', short, label: `Will attack ${partner.label}`, tone: seat ? tones.get(seat) ?? 0 : 0 };
    } else {
      at(subject).marks.push({ key: `pair:${partner.index}`, short: pairing.role === 'block' ? `Blocks ${partner.label}` : `→ ${partner.label}`,
        label: `${pairing.role === 'block' ? 'Will block' : 'Paired with'} ${partner.label}`, tone: 'accent' });
    }
    if (partner.handle && !partner.handle.startsWith('seat:')) into.set(partner.handle, [...(into.get(partner.handle) ?? []), slot.subject.label]);
  }
  for (const [id, names] of into) {
    const verb = pairing.role === 'attack' ? 'Attacked' : pairing.role === 'block' ? 'Blocked' : 'Paired';
    at(id).marks.push({ key: 'paired', short: `${verb} ×${names.length}`, label: `${pairing.role === 'pair' ? verb : `Will be ${verb.toLowerCase()}`} by ${names.join(', ')}`, tone: 'bad' });
  }
  const card = (c: PlayCard): PlayCard => {
    const e = extra.get(c.id);
    const attachments = c.attachments?.map(card);
    return { ...c, ...(e?.attack ? { attack: e.attack } : {}), ...(e?.marks.length ? { marks: [...(c.marks ?? []), ...e.marks] } : {}), ...(attachments ? { attachments } : {}) };
  };
  const rows = (lanes: PlayTableModel['battlefield']) => lanes.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(card) })));
  return { ...model, battlefield: rows(model.battlefield),
    ...(model.opponents ? { opponents: model.opponents.map((seat) => ({ ...seat, cards: seat.cards.map(card), ...(seat.battlefield ? { battlefield: rows(seat.battlefield) } : {}) })) } : {}) };
}

/** Handles a click on the visible table reaches: cards that take a choice
 * and every seat. Pile tops only show; their choices are prompt buttons. */
function clickable(model: PlayTableModel): Set<string> {
  const all = new Set<string>();
  const add = (card: PlayCard) => { all.add(card.id); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => { all.add(seat.id); seat.cards.forEach(add); });
  if (model.player.id) all.add(model.player.id);
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  return all;
}

/** Every card on the table by handle, for names and images. */
function tableCards(model: PlayTableModel): Map<string, PlayCard> {
  const all = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { all.set(card.id, card); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => seat.cards.forEach(add));
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  model.piles.forEach((pile) => { if (pile.top) add(pile.top); });
  return all;
}

const REASONS: Partial<Record<DecisionRequest['reason']['reason'], string>> = {
  priority: 'Your priority', targets: 'Choose targets', mana: 'Pay mana', attackers: 'Declare attackers',
  blockers: 'Declare blockers', opening_hand: 'Opening hand', bottom_opening: 'Put cards on the bottom',
};
function reasonTitle(request: DecisionRequest): string {
  const reason = request.reason.reason;
  const text = REASONS[reason] ?? reason.replaceAll('_', ' ');
  return text[0]!.toUpperCase() + text.slice(1);
}
function waitingTitle(view: View): string {
  if (view.setup) return 'Waiting for opening hands';
  if (view.priority === null) return 'Waiting for the game';
  return view.priority === view.viewer ? 'Waiting for the table' : `Seat ${view.priority + 1} has priority`;
}
function turnLine(view: View): string {
  if (view.setup) return 'Opening hands';
  const step = view.turn.step.replaceAll('_', ' ');
  const owner = view.turn_owner === view.viewer ? 'your turn' : `Seat ${view.turn_owner + 1}'s turn`;
  return `Turn ${view.turn.number} · ${step[0]!.toUpperCase()}${step.slice(1)} · ${owner}`;
}
