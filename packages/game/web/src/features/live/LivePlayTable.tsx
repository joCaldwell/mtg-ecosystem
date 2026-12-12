import { coinPromptInterrupts, type QueuedCoin } from '../../presentation/coin-feed.ts';
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { CountPrompt, effectBoard, HotkeySheet, panelNames, PlayEffects, PlayLog, PlayManaChooser, type PlayManaChoice, PlayManaSymbol, PlayTable, PlayZoneView, TableAction, TableActionChip, TableActionFind, TableActionNote, TableActions, TableKeep, TableMenu, TableMulligan, TableSetAside, useSpaceAction, type PlayAdapter, type PlayBadge, type PlayCard, type PlayEffect, type PlayMenuItem, type PlayPlace, type PlayMenuTarget, type PlayRows, type PlaySettings, type PlayTableModel, type TableMenuItem } from '@multiverse/game-ui';
import type { CheckDraft } from '../../session/controller.ts';
import { useDraftCheck } from '../decisions/useDraftCheck.ts';
import { bindingKey, type DecisionCompletion, type DecisionRequest, type Label, type Option } from '../../decisions/controls.ts';
import { adviceAt, autoPayState, costText, finishAnswer, loadAdvice, paymentSources, paymentStack, poolText, productions, stagedKey, startAutoPay, type AdviceRead, type Advise, type AutoPayRun, type Pilot, type PlannedMana, type Production } from '../../decisions/payment.ts';
import { PaymentStrip } from './PaymentStrip.tsx';
import { addYield, autoPass, autoPassStep, declareNothing, DECLARE_LABELS, dropRule, expireYields, hostPassStops, priorityMoment, putRule, sameKey, stepName, toggleStop, triggerRun, yieldHolds, yieldLabel, type PassRule, type PassWhy, type PriorityStops, type PriorityYield, type RuleWhose, type StopStep, type TriggerKey } from '../../decisions/priority-stops.ts';
import { passLabel } from '../../presentation/your-move.ts';
import { decisionTitle } from '../../decisions/titles.ts';
import { useCtrlHeld, useMoveTitle, useMoveTone } from './your-move.ts';
import { admitsTablePick, cardOffers, chooseTablePick, draftedTablePicks, emptyTableDraft, offeredPass, onTableHandles, optionText, playOffers, promptTableOptions, removeTablePick, seatHandle, tableAnswer, tableDraftError, tablePick, targetPrompt, type TableDraft, type TableOption, type TablePick } from '../../decisions/table-choice.ts';
import { draftedPairs, dropTablePairs, pairTablePick, subjectSlots, tablePairing, type PairEnd, type PairSlot, type TablePairing } from '../../decisions/table-pairing.ts';
import type { CommandSnapshot, DecisionIntent } from '../../session/command.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../../session/live-decision.ts';
import { effectsPanel, effectsPanelAfter } from './effects-panel.ts';
import { voteProgress, type LiveLogPanel } from '../../presentation/live-log.ts';
import { decisionImage, stackAliases, type LiveTableModel, type PrintedSource, type View } from '../../presentation/live-play.ts';
import { LIVE_HOTKEYS } from './live-hotkeys.ts';
import { LiveDecision } from './LiveDecision.tsx';
import { LiveBar, type LiveBack, type LivePassed, type LivePrimary, type PassOffer } from './LiveBar.tsx';
import styles from './LivePlayTable.module.css';

const SETTINGS: PlaySettings = { textCards: false, activation: 'click' };
const NO_CARDS: readonly PlayCard[] = [];
/** Off-table cards to pick from open in a grid from this many. */
const GRID_FROM = 5;
/** Choices the row lists get a find field from this many. */
const FIND_FROM = 10;
/** Live cards are chosen through core's candidates, never selected. */
const NONE: ReadonlySet<string> = new Set();

/** The live game on the shared table under one top bar. Core supplies
 * every choice: the table lights exactly the candidates it offers, a click
 * on one chooses it, and the row above the hand holds the choices that name
 * nothing on the table, with confirming. Pass (Space) and the yields sit in
 * the bar. Combat declarations pair by clicking a creature, then what it
 * attacks or blocks. Phase stops and yields answer an offered priority
 * decision with its offered pass, and nothing else. Shapes the table cannot
 * answer by clicking use the compact form in the row. Nothing here decides
 * legality. */
const NO_PRINTED: ReadonlyMap<string, PrintedSource> = new Map();

export function LivePlayTable({ model, view, draft, request, enabled, onIntent, status, command, stops, onStopsChange, rules = NO_RULES, onRulesChange,
  manaWarning, onManaWarningChange, moveSound = false, onMoveSoundChange, effectsAuto = true, onEffectsAutoChange, effectMarks = false, onEffectMarksChange, rows = 'auto', onRowsChange, cardMarks = true, onCardMarksChange, textCards = false, onTextCardsChange, log, printed = NO_PRINTED, coin, coinSources, onCoinDone, checkDraft, advise, pilot, back, menu = [], menuNote, over = null }: {
  readonly model: LiveTableModel;
  readonly view: View;
  /** The decision captured with its command context; see LiveDecisionDraft. */
  readonly draft: LiveDecisionDraft | null;
  /** The decision in the latest observation. */
  readonly request: DecisionRequest | null;
  readonly enabled: boolean;
  readonly onIntent: (intent: DecisionIntent) => void;
  /** Notes for the row above the hand, such as a choice being saved or
   * sent, or the connection; none when there is nothing to say. */
  readonly status?: ReactNode;
  /** The command lifecycle, so an automatic pass is sent once per decision
   * and a refused one hands the decision back to the player. */
  readonly command: CommandSnapshot;
  /** The viewer's phase stops, kept by the host in this browser only. */
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  /** Always pass rules: every game's and this game's, kept by the host. */
  readonly rules?: TableRules;
  readonly onRulesChange?: ((rules: TableRules) => void) | undefined;
  /** A short tone when it becomes the viewer's move; the host keeps the choice. */
  readonly manaWarning: boolean;
  readonly onManaWarningChange: (on: boolean) => void;
  readonly moveSound?: boolean;
  readonly onMoveSoundChange?: ((on: boolean) => void) | undefined;
  /** Whether the Effects panel opens by itself when effects begin (a
   * setting the host keeps); the Effects button opens or closes it now. */
  readonly effectsAuto?: boolean;
  readonly onEffectsAutoChange?: ((on: boolean) => void) | undefined;
  /** Ongoing effects show as marks on the table; the host keeps the choice. */
  readonly effectMarks?: boolean;
  readonly onEffectMarksChange?: ((on: boolean) => void) | undefined;
  /** Battlefield rows (PlaySettings.rows); the host keeps the choice. */
  readonly rows?: PlayRows;
  readonly onRowsChange?: ((rows: PlayRows) => void) | undefined;
  /** Card marks on table cards (PlaySettings.cardMarks); the host keeps the choice. */
  readonly cardMarks?: boolean;
  readonly onCardMarksChange?: ((on: boolean) => void) | undefined;
  /** Cards drawn as text instead of images (PlaySettings.textCards); the host keeps the choice. */
  readonly textCards?: boolean;
  readonly onTextCardsChange?: ((on: boolean) => void) | undefined;
  /** The game's log since this page opened the table (live-log.ts). */
  readonly log: LiveLogPanel;
  /** Printed cards by oracle id, naming a decision source without an object. */
  readonly printed?: ReadonlyMap<string, PrintedSource>;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: (id: number) => void;
  readonly checkDraft: CheckDraft;
  /** Core's payment advice for the current decision; none means manual payment only. */
  readonly advise?: Advise | undefined;
  /** The host's autopilot for this seat: pass stops and auto-pay. */
  readonly pilot?: Pilot | undefined;
  /** The way out of the game, at the bar's start and in ⋯. */
  readonly back?: LiveBack | undefined;
  /** The host's session commands in ⋯, such as Release seat, and a line above them. */
  readonly menu?: readonly TableMenuItem[];
  readonly menuNote?: ReactNode;
  /** The game is over or stopped: the bar says so ("Seat 4 wins") in place of who acts. */
  readonly over?: string | null;
}) {
  const own = seatHandle(view.viewer);
  // The hand's order is the player's own: a drag reorders it here, as in
  // the playtester; cards that arrive join at the end.
  const [handOrder, setHandOrder] = useState<readonly string[]>([]);
  const ordered = useMemo(() => withHandOrder(model, handOrder), [model, handOrder]);
  const handIds = ordered.hand.cards.map((card) => card.id);
  const cards = useMemo(() => tableCards(model), [model]);
  const pileCards = model.pileCards;
  // Opens by itself as effects begin when the setting is on; see effectsPanel.
  const anyEffects = (model.effects?.length ?? 0) > 0;
  // Log and Effects share the side panel: opening one closes the other, and
  // effects beginning never take it from a log the player opened.
  const [logOpen, setLogOpen] = useState(false);
  const [panel, setPanel] = useState(() => effectsPanel(effectsAuto, anyEffects));
  const nextPanel = effectsPanelAfter(panel, effectsAuto && !logOpen, anyEffects);
  if (nextPanel !== panel) setPanel(nextPanel);
  const effectsOpen = nextPanel.open && !logOpen;
  const setEffectsOpen = (open: boolean) => { setPanel({ open, any: anyEffects }); if (open) setLogOpen(false); };
  const logId = useId();
  const logNames = useMemo(() => panelNames(log.seats), [JSON.stringify(log.seats)]);
  const scope = useRef<HTMLDivElement>(null);
  const effectsId = useId();
  const [hot, setHot] = useState<string | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  // A spell's object handle finds the stack card that shows it.
  const aliases = useMemo(() => stackAliases(view), [view]);
  const cardAt = (id: string) => cards.get(id) ?? cards.get(aliases.get(id) ?? '');
  const reachable = useMemo(() => clickable(model), [model]);
  const chipNames = useMemo(() => new Map([[model.player.id ?? own, model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]),
    [model.player, model.opponents, own]);
  const labels = useMemo<Label[]>(() => [
    ...[...cards.values()].map((card) => ({ handle: card.id, name: card.face.name, castName: card.hiddenFace?.name })),
    ...[...aliases].flatMap(([object, id]) => { const card = cards.get(id); return card ? [{ handle: object, name: card.face.name }] : []; }),
    ...[...printed.values()].map(({ oracle_id, name }) => ({ oracle_id, name })),
    // A player candidate reads as its seat chip does, not as core words it.
    ...[...chipNames].map(([handle, name]) => ({ handle, name })),
  ], [cards, aliases, printed, chipNames]);
  const binding = draft && liveDecisionBinding(draft);
  const current = !!(enabled && draft && binding && request && request.token === draft.request.token && request.player === draft.request.player);
  // The viewer's next decision shows before its draft can: the answer to the
  // last one is still in flight. The bar names it and Space is held for it.
  const catching = !current && !!request && request.player === view.viewer && draft?.request.token !== request.token;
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

  const picture = (image: string | null | undefined) =>
    image ? <img className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
  const thumb = (object: string | null | undefined, oracle: string | null | undefined) =>
    picture(decisionImage(object ? cardAt(object) : undefined, oracle ? printed.get(oracle) : undefined));

  function send(picks: TableDraft): boolean {
    if (!asked || tableDraftError(asked, picks)) return false;
    return respond(tableAnswer(asked, picks));
  }
  /** Sends an answer to the current decision; false when nothing was sent. */
  function respond(response: DecisionCompletion['response']): boolean {
    if (!current || !draft || !binding) return false;
    const intent = originalDecisionIntent(draft, { binding: { ...binding }, response });
    if (intent) onIntent(intent);
    return !!intent;
  }

  // Stops, rules and yields: judged on the decision's own view, they answer
  // only a priority decision with the pass it offers, at most once per token.
  const [yields, setYields] = useState<readonly PriorityYield[]>([]);
  const moment = useMemo(() => view.setup ? null : priorityMoment(view, request), [view, request]);
  const ruleList = useMemo(() => [...rules.game, ...rules.every], [rules]);
  // Every observation expires yields whose condition has ended, so none revives.
  useEffect(() => { if (moment) setYields((held) => expireYields(held, moment, ruleList)); }, [moment, ruleList]);
  // Full control: Ctrl held, or chosen for this turn. A decision met under
  // it keeps it, so letting go of Ctrl never passes what the player saw.
  const ctrl = useCtrlHeld();
  const [fullTurn, setFullTurn] = useState<number | null>(null);
  const full = ctrl || fullTurn === view.turn.number;
  // The host passes for the player wherever these stops certainly pass, so
  // a run of passes costs no round trip each; the client answers the rest.
  // Full control sends none. The host never answers the decision open when
  // they arrive, and forgets them on restart (the client still passes then).
  const hostStops = full ? null : hostPassStops(stops, yields, ruleList);
  const hostKey = pilot ? JSON.stringify(hostStops) : '';
  const hostSent = useRef('');
  const requestKey = request ? `${request.player}:${request.token}` : '';
  const latched = useRef(new Set<string>());
  if (full && requestKey) latched.current.add(requestKey);
  const judged = moment && request && request.player === view.viewer && offeredPass(request) !== null
    ? autoPass(moment, stops, yields, ruleList, latched.current.has(requestKey)) : null;
  const passIndex = current && asked ? offeredPass(asked) : null;
  const sent = useRef(new Set<string>());
  // A Space pressed while catching up, for that decision's key.
  const [spaceHeld, setSpaceHeld] = useState<string | null>(null);
  const hold = () => setSpaceHeld(requestKey);
  const passKey = asked ? `${asked.player}:${asked.token}` : '';
  // An empty combat declaration the client makes for the player (nothing
  // can attack or block, no combat stop, or a turn-long yield).
  const skip = request && request.player === view.viewer && moment
    ? declareNothing(request, stops, yields.filter((y) => yieldHolds(y, moment, ruleList)), latched.current.has(requestKey)) : null;
  const weighted = request?.shape.shape === 'pick' && request.shape.rules.some(rule => rule.rule === 'maximize');
  const declaration = useDraftCheck(checkDraft, binding,
    current && (pairing?.role === 'attack' || pairing?.role === 'block') && (!skip || weighted)
      ? { answer: 'pick', picks: state.picks.map(row => [...row]) } : null);
  // A turn yield cannot skip a required attack. Only the exact empty draft's verdict can permit it.
  const declareWhy = weighted && (!current || declaration.blocked || state.picks.some(row => row.length)) ? null : skip;
  // What the client answers is judged on the latest decision, so the row
  // never shows it, even before its draft is current or while the answer is
  // in flight; it is sent once per token, once the draft is current.
  // A pick with nothing to choose has one answer, none: the client gives it
  // once, as for a pass, and shows no step. Core still asks every seat about
  // opening-hand actions (CR 103.6) so no seat learns who holds one.
  const forced = !declareWhy && !!request && request.player === view.viewer && nothingToChoose(request);
  const auto = judged?.pass ? judged : null;
  const inFlight = command.phase === 'sending' || command.phase === 'unresolved';
  const step = auto || declareWhy || forced ? autoPassStep(requestKey, sent.current,
    { ready: command.phase === 'ready' && current && passKey === requestKey, settled: inFlight ? null : command.disposition }) : null;
  const skipping = !!declareWhy && step !== 'player';
  const forcing = forced && step !== 'player';
  const passing = (!!auto && step !== 'player') || skipping;
  // The safety valve ended the yields: the bar says why while that decision is open.
  const [broken, setBroken] = useState<string | null>(null);
  const valve = judged?.why.kind === 'valve';
  useEffect(() => {
    if (!judged) return;
    if (judged.yields !== yields) setYields(judged.yields);
    if (judged.why.kind === 'valve' && judged.why.broke && broken !== requestKey) setBroken(requestKey);
  });
  // What was passed for the player this turn, for the ↷ chip.
  const [passLog, setPassLog] = useState<{ readonly entries: readonly PassEntry[]; readonly running: number }>({ entries: [], running: 0 });
  const flip = coin?.outcome;
  const source = flip?.source;
  const flipCard = source?.object && !source.gone ? cardAt(source.object) : undefined;
  const flipPrinted = source?.oracle_id ? coinSources?.get(source.oracle_id) : undefined;
  const flipSeat = flip ? seatHandle(flip.player) : '';
  const flipPlayer = flipSeat === own ? model.player.name : model.opponents?.find((seat) => seat.id === flipSeat)?.name;
  const rollNotice = coin && flip && onCoinDone ? {
    outcome: { id: flip.id, coins: flip.kind === 'coin' ? flip.coins : [],
      dice: flip.kind === 'dice' ? flip.dice.map((die) => ({ sides: die.sides, value: die.natural })) : undefined, seat: flipSeat, player: flipPlayer ?? `Seat ${flip.player + 1}`,
      source: { card: flipCard?.id ?? null, name: flipCard?.face.name ?? flipPrinted?.name ?? null,
        image: decisionImage(flipCard, flipPrinted) } },
    early: coinPromptInterrupts(coin.prompt, current && request?.player === view.viewer ? request.token : null, passing),
    onDone: onCoinDone,
  } : null;
  const seatName = (player: number) => player === view.viewer ? 'You'
    : model.opponents?.find((seat) => seat.id === seatHandle(player))?.name ?? `Seat ${player + 1}`;
  const topEntry = view.stack.at(-1);
  const top = moment?.top ?? null;
  const topCard = top?.id ? cardAt(top.id) : undefined;
  const topOracle = topEntry ? topEntry.triggered?.oracle_id ?? topEntry.ability?.oracle_id
    ?? view.objects.find((o) => o.handle === topEntry.spell)?.oracle_id ?? null : null;
  /** A trigger's name for its rule: the rule's label, or its source card. */
  const ruleName = (key: TriggerKey, card: PlayCard | undefined) => key.origin === 'rule' ? key.label
    : printed.get(key.oracle)?.name ?? sourceName(card?.face.name) ?? 'Trigger';
  const [warning, setWarning] = useState<{ key: string; why: PassWhy | null } | null>(null);
  const warn = warning?.key === requestKey && current ? warning : null;
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (warn && dialog.current && !dialog.current.open) dialog.current.showModal();
  }, [warn]);
  const keepMana = () => {
    latched.current.add(requestKey);
    setWarning(null);
    setYields([]);
  };
  /** Sends the offered pass for the open decision, once per token, and logs it. */
  const passFor = (why: PassWhy | null, confirmed = false) => {
    if (passIndex === null || !moment || sent.current.has(passKey)) return;
    if (!confirmed && manaWarning && !view.stack.length && Object.keys(view.players.find((p) => p.player === view.viewer)?.emptying_mana ?? {}).length) {
      if (!warn) setWarning({ key: passKey, why });
      return;
    }
    if (!why) {
      if (send([[passIndex]]) && asked) setMoved({ token: asked.token, to: 'pass', id: '' });
      return;
    }
    sent.current.add(passKey);
    const entry = passEntry(why, moment, topCard, decisionImage(topCard, topOracle ? printed.get(topOracle) : undefined), seatName(view.turn_owner));
    setPassLog((was) => ({
      running: why.kind === 'yield' ? was.running + 1 : was.running,
      entries: [...was.entries.filter((e) => e.turn === moment.turn && e.id !== entry.id),
        { ...entry, times: (was.entries.find((e) => e.turn === moment.turn && e.id === entry.id)?.times ?? 0) + 1 }],
    }));
    send([[passIndex]]);
  };
  useEffect(() => { if (step === 'send' && auto) passFor(auto.why); });
  useEffect(() => {
    if (step !== 'send' || !asked || passKey !== requestKey || sent.current.has(passKey)) return;
    if (forced) { sent.current.add(passKey); respond(tableAnswer(asked, emptyTableDraft(asked))); return; }
    if (!declareWhy || !moment) return;
    sent.current.add(passKey);
    const attack = asked.reason.reason === 'attackers';
    const entry: PassEntry = { id: `declare:${moment.turn}:${asked.reason.reason}`, turn: moment.turn, image: null, times: 1,
      name: attack ? 'No attacks' : 'No blocks', sub: declareWhy === 'none' ? (attack ? 'Nothing can attack' : 'Nothing can block') : DECLARE_LABELS[declareWhy],
      ...(declareWhy === 'stops' ? { stop: { side: 'own', step: 'declare_attackers' } as const } : {}) };
    setPassLog((was) => ({ ...was, entries: [...was.entries.filter((e) => e.id !== entry.id), entry] }));
    send(emptyTableDraft(asked));
  });
  const shownYields = moment ? yields.filter((y) => yieldHolds(y, moment, ruleList)) : yields;
  // The running count starts again with each new yield.
  if (!shownYields.length && passLog.running) setPassLog({ ...passLog, running: 0 });
  const saveRule = (rule: PassRule, keep: 'game' | 'every') => onRulesChange?.({
    every: keep === 'every' ? putRule(rules.every, rule) : dropRule(rules.every, rule.key),
    game: keep === 'game' ? putRule(rules.game, rule) : dropRule(rules.game, rule.key),
  });
  const removeRule = (key: TriggerKey) => onRulesChange?.({ every: dropRule(rules.every, key), game: dropRule(rules.game, key) });
  // Taking a yield passes this decision now, even at a forced stop (the
  // valve, Ctrl, Full control, cleanup); only later forced stops interrupt it.
  const takeYield = (y: PriorityYield) => {
    setYields(addYield(yields, { ...y, at: asked?.token ?? null }));
    setBroken(null);
    if (passKey === requestKey && command.phase === 'ready') passFor({ kind: 'yield', yield: y });
  };
  const covers = moment?.stack.map((item) => item.id) ?? [];
  const topName = sourceName(topCard?.face.name) ?? 'This object';
  const triggers = moment ? triggerRun(moment) : null;
  // What Pass ▾ offers the open priority decision: yields (taking one passes
  // now and keeps passing), Always pass for a trigger on top, Full control.
  const offers: PassOffer[] = passIndex === null || !moment || passing ? [] : [
    ...(moment.stack.length ? [{ id: 'stack', group: 'yield', label: 'The stack is empty', key: 'S', onSelect: () => takeYield({ kind: 'stack', covers }) } as const] : []),
    ...(top?.id ? [{ id: 'object', group: 'yield', label: `${topName} leaves the stack`, key: 'O',
      onSelect: () => takeYield({ kind: 'object', id: top.id!, name: topName, covers }) } as const] : []),
    ...(triggers ? [{ id: 'run', group: 'yield', label: `Pass all of these (${triggers.count})`, key: 'R',
      onSelect: () => takeYield({ kind: 'run', ...triggers, name: topName }) } as const] : []),
    { id: 'turn', group: 'yield', label: 'End of turn', key: 'T', onSelect: () => takeYield({ kind: 'turn', turn: moment.turn }) },
    { id: 'next', group: 'yield', label: 'My next turn', key: 'N', onSelect: () => takeYield({ kind: 'next', turn: moment.turn }) },
    ...(top?.key && onRulesChange ? [{ id: 'rule', group: 'rule', label: `Always pass ${ruleName(top.key, topCard)}`, key: 'A',
      media: thumb(top.id, topOracle),
      onSelect: () => saveRule({ key: top.key!, name: ruleName(top.key!, topCard), whose: 'anyone', stopIfTargeted: true }, 'game') } as const] : []),
    ...(fullTurn !== view.turn.number ? [{ id: 'full', group: 'full', label: 'Full control this turn', key: 'F', onSelect: () => setFullTurn(view.turn.number) } as const] : []),
  ];
  // A stack object's own menu (its ⋯ or right-click): pass until it leaves,
  // and Always pass for a trigger that can be keyed.
  const [stackMenu, setStackMenu] = useState<{ readonly id: string; readonly anchor: HTMLElement; readonly draft: RuleDraft } | null>(null);
  const stackEnter = useRef<'first' | 'last' | null>(null);
  const stackEntry = (id: string) => view.stack.find((e) => (e.handle ?? e.spell) === id);
  const stackKey = (id: string) => {
    const entry = stackEntry(id);
    return entry && moment ? priorityMoment({ ...view, stack: [entry] }).top?.key ?? null : null;
  };
  const canYield = passIndex !== null && !passing;
  const stackItems = (): TableMenuItem[] => {
    if (!stackMenu) return [];
    const { id, draft: ruleDraft } = stackMenu;
    const key = onRulesChange ? stackKey(id) : null, card = cardAt(id), entry = stackEntry(id);
    const saved = key && ruleList.find((r) => sameKey(r.key, key));
    const set = (next: Partial<RuleDraft>) => setStackMenu({ ...stackMenu, draft: { ...ruleDraft, ...next } });
    const oracle = entry?.triggered?.oracle_id ?? null;
    return [
      ...(canYield ? [{ kind: 'action', id: 'until', label: 'Pass until it leaves the stack', keys: ['O'],
        onSelect: () => takeYield({ kind: 'object', id, name: sourceName(card?.face.name) ?? 'This object', covers }) } as const] : []),
      ...(canYield && key ? [{ kind: 'separator', id: 'line' } as const] : []),
      ...(key ? [
        { kind: 'heading', id: 'always', label: 'Always pass this trigger' } as const,
        { kind: 'text', id: 'name', label: ruleName(key, card), media: thumb(id, oracle) } as const,
        { kind: 'radio', id: 'whose', label: 'Whose', value: ruleDraft.whose, options: WHOSE, onChange: (v: string) => set({ whose: v as RuleWhose }) } as const,
        { kind: 'switch', id: 'targeted', label: 'Stop if it targets me', checked: ruleDraft.stopIfTargeted,
          onToggle: () => set({ stopIfTargeted: !ruleDraft.stopIfTargeted }) } as const,
        { kind: 'radio', id: 'keep', label: 'Keep for', value: ruleDraft.keep, options: KEEP, onChange: (v: string) => set({ keep: v as RuleDraft['keep'] }) } as const,
        { kind: 'button', id: 'save', label: saved ? 'Save' : 'Always pass',
          onSelect: () => saveRule({ key, name: ruleName(key, card), whose: ruleDraft.whose, stopIfTargeted: ruleDraft.stopIfTargeted }, ruleDraft.keep) } as const,
      ] : []),
    ];
  };
  const openStackMenu = (id: string, anchor: HTMLElement) => {
    const key = stackKey(id);
    const saved = key ? rules.game.find((r) => sameKey(r.key, key)) : undefined;
    const every = key ? rules.every.find((r) => sameKey(r.key, key)) : undefined;
    const rule = saved ?? every;
    stackEnter.current = anchor.matches(':focus-visible') ? 'first' : null;
    setStackMenu({ id, anchor, draft: rule ? { whose: rule.whose, stopIfTargeted: rule.stopIfTargeted, keep: saved ? 'game' : 'every' }
      : { whose: 'anyone', stopIfTargeted: true, keep: 'game' } });
  };
  // The menu closes once its object has left the stack.
  if (stackMenu && !stackEntry(stackMenu.id)) setStackMenu(null);
  const sources = useMemo(() => asked ? paymentSources(asked) : null, [asked]);
  const payStack = asked ? paymentStack(asked, view) : null;
  const payResolving = !!payStack && !!view.stack.at(-1)?.cast_complete;
  // Paying holds the board still: from the first payment step until the
  // entry is cast (or resolved) or leaves the stack, a permanent tapped for
  // it keeps its untapped place, dimmed, and the cost stays in the row.
  const tappedNow = useMemo(() => new Set(view.objects.flatMap((o) => o.tapped ? [o.handle] : [])), [view]);
  const [payHeld, setPayHeld] = useState<Payment | null>(null);
  const heldEntry = payHeld ? view.stack.find((entry) => entry.handle === payHeld.stack) : undefined;
  let payment = payHeld && heldEntry && !!heldEntry.cast_complete === payHeld.resolving ? payHeld : null;
  if (payStack && current && asked?.shape.shape === 'pay' && payment?.stack !== payStack)
    payment = { stack: payStack, resolving: payResolving, cost: asked.shape.cost, tapped: tappedNow };
  if (payment !== payHeld) setPayHeld(payment);
  const [run, setRun] = useState<AutoPayRun | null>(null);
  const [note, setNote] = useState<{ readonly stack: string; readonly resolving: boolean; readonly text: string } | null>(null);
  const runState = run ? autoPayState(run, request, view) : null;
  const running = runState === 'running' ? run : null;
  // New stops replace the host's auto-pay, so they wait for it to end.
  useEffect(() => {
    if (!pilot || running || hostSent.current === hostKey) return;
    hostSent.current = hostKey;
    pilot({ stops: hostStops }).catch(() => undefined);
  }, [hostKey, !!running]);
  const stopRun = (from: AutoPayRun, text: string) => { setRun((now) => now === from ? null : now); setNote({ stack: from.stack, resolving: from.resolving, text }); };
  useEffect(() => {
    if (run && runState === 'stopped') stopRun(run, 'Payment paused');
    else if (run && runState === 'done') setRun(null);
  });
  const shape = asked?.shape.shape === 'pay' ? asked.shape : null;
  const produce = shape?.step.step === 'produce' ? shape.step : null;
  const ready = current && !running;
  const nameOf = (id: string) => cardAt(id)?.face.name ?? 'source';
  const available = useMemo(() => new Map(sources?.map(s => [s.handle, productions(s, nameOf(s.handle))] as const)), [sources]);
  const offeredAs = (steps: readonly PlannedMana[]) => steps.flatMap(step => available.get(step.source)?.filter(p =>
    p.plan.option === step.option && (p.plan.output ?? null) === (step.output ?? null)) ?? []);
  // Null means the untouched, dotted suggestion. The first manual pick
  // replaces it. Even an empty edit inhibits automatic payment.
  const [edit, setEdit] = useState<{ key: string; picks: Production[] | null; chooser: string | null } | null>(null);
  const edited = edit?.key === identity ? edit : null;
  const manual = edited?.picks ?? [];
  const chooser = edited?.chooser;
  const stage = (picks: Production[] | null, chooser: string | null = null) => setEdit({ key: identity, picks, chooser });
  /** Opens a source's outputs on the card, keeping the picks staged now. */
  const openChooser = (id: string) => setEdit((e) => ({ key: identity, picks: e?.key === identity ? e.picks : null, chooser: id }));
  const equivalent = !!produce?.equivalent && !!payStack && !!pilot && !edited && note?.stack !== payStack;
  const [adviceRead, setAdviceRead] = useState<AdviceRead | null>(null);
  const [retries, setRetries] = useState(0);
  // The revision of the latest decision's own context.
  const revision = draft && request && draft.request.token === request.token ? draft.context.revision : null;
  // One read per decision, revision and staged plan, aborted when any
  // changes or the table closes. Core judges the staged plan on the host.
  const stagedPlan = manual.map(p => p.plan);
  const stagedNow = stagedKey(stagedPlan);
  const adviceFor = current && (payStack || produce) && draft && advise && !run && !equivalent ? draft.context : null;
  const adviceKey = adviceFor ? JSON.stringify([adviceFor.revision, adviceFor.token, stagedNow, retries]) : '';
  useEffect(() => adviceFor && advise ? loadAdvice(advise, { revision: adviceFor.revision, token: adviceFor.token, staged: stagedPlan }, setAdviceRead) : undefined, [adviceKey]);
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
  const plan = edited?.picks ?? suggested;
  const paid = staging && (edited?.picks ? staging.paid : staging.projected ?? staging.paid);
  const projected = !running && suggested.length ? staging?.projected ?? null : null;
  // While core's own fill auto-pays, its projection is what's committed.
  const committed = staging && (running && !manual.length ? staging.projected ?? staging.paid : staging.paid);
  const undo = manual.length ? () => stage(manual.slice(0, -1)) : null;
  const cancel = () => {
    if (asked?.cancel) respond({ answer: 'cancel' });
    else stage([]);
  };
  const refused = !inFlight && command.disposition !== null && command.disposition !== 'consumed';
  const runPlan = (next: AutoPayRun, explicit: boolean) => {
    if (!pilot || revision === null || !ready) return;
    setNote(null);
    setRun(next);
    hostSent.current = hostKey;
    pilot({ stops: hostStops, pay: { revision, token: next.token, ...(explicit && { plan: [...next.plan] }) } }).then(
      (paying) => { if (!paying) stopRun(next, 'Payment stopped'); },
      () => stopRun(next, 'Host unavailable'));
  };
  const attempted = useRef('');
  useEffect(() => {
    if (equivalent && !run && ready && asked && attempted.current !== identity) {
      attempted.current = identity;
      runPlan({ stack: payStack!, resolving: payResolving, token: asked.token, plan: [] }, false);
    }
  });
  // Without a stack entry the server accepts one activation per decision.
  const commit = (p: Production) => stage(payStack && pilot ? [...manual, p] : [p]);
  // A click commits core's one output for the source, staging on the staged
  // plan; until that answer arrives the click waits, at most one at a time.
  const [clicked, setClicked] = useState<{ key: string; id: string } | null>(null);
  const waitingOn = clicked?.key === identity ? clicked.id : null;
  const release = (id: string) => {
    setClicked(null);
    const best = answered ? offeredAs(staging!.recommended.filter(r => r.source === id))[0] : undefined;
    if (best) commit(best);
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
    if (!ready || !shape) return;
    if (manual.some(p => p.plan.source === id)) { stage(manual.filter(p => p.plan.source !== id)); return; }
    if (!available.get(id)?.length) return;
    if (inspect) openChooser(id);
    else if (answered) release(id);
    else setClicked({ key: identity, id });
  };
  const choices: PlayManaChoice[] = [];
  const reason = asked?.reason;
  const follow = pick?.single && (reason?.reason === 'mana_ability' || reason?.reason === 'mana_color') ? reason.source : null;
  if (chooser && shape) {
    // Core's recommended output first; restricted mana says whether this cost may spend it.
    const best = offeredAs(staging?.recommended.filter(r => r.source === chooser) ?? [])[0];
    const options = available.get(chooser) ?? [];
    for (const p of best ? [best, ...options.filter(o => o !== best)] : options) choices.push({ mana: p.mana,
      label: [p.ability.cost && costText(p.ability.cost), p.effect, p.ability.restricted && (p.ability.eligible ? 'restricted' : 'restricted · not for this cost'),
        !p.mana.length && 'Choose on activation'].filter(Boolean).join(' · '),
      choose: () => commit(p) });
  } else if (follow && pick && asked && !edited) {
    for (const o of pick.options) {
      const c = asked.candidates[o.index];
      const mana = c?.candidate === 'mana_bundle' ? c.symbols : o.color ? [o.color] : [];
      choices.push({ mana, label: mana.length ? '' : o.label, choose: () => take([o]) });
    }
  }
  const pay = () => {
    if (!ready || !asked) return;
    if (pilot && payStack) {
      runPlan({ stack: payStack, resolving: payResolving, token: asked.token, plan: plan.map(p => p.plan) }, true);
    } else {
      // Standalone mana abilities and off-stack costs have no autopilot
      // anchor. Confirm the atomic activation for the offered source.
      const first = plan[0]?.plan;
      const source = sources?.find(s => s.handle === first?.source);
      if (first && source) respond({ answer: 'pay', pay: { step: 'activate', ...first, source: source.index } });
      else respond(finishAnswer(true));
    }
  };
  // Keep the secondary route to an output prompt or an alternative
  // cost (such as convoke) separate from paying a fully funded plan.
  const proceed = !paid?.covered && !paid?.funding && !chooser && (!plan.length || answered) &&
    (!payStack || !pilot || offeredAdvice?.advice.kind === 'none' || adviceNow === 'failed' || plan.some(p => !p.mana.length));
  // Pay, Auto and Space wait for core's answer on the staged plan.
  const payable = answered && !!paid?.covered && !chooser;
  const paySpace = ready && produce && payable ? pay : null;
  const staged = running ? plan : manual;
  const tapKey = JSON.stringify(staged.map(p => p.plan.source));
  const attention = note && note.stack === payStack && note.resolving === payResolving ? note.text : null;
  useEffect(() => {
    if (!ready || !(asked?.cancel || produce) || choices.length) return;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.altKey || document.querySelector('dialog[open], [popover]:popover-open, [data-play-overlay]')) return;
      if (e.key === 'Escape') { e.preventDefault(); cancel(); }
      else if (undo && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' &&
        !(e.target as Element)?.closest('input, textarea, [contenteditable]')) { e.preventDefault(); undo(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  // A land played, a spell cast or a pass shows its result from the click
  // until core's next decision; a refused answer drops it.
  const [moved, setMoved] = useState<Move | null>(null);
  const move = moved && request?.token === moved.token && !refused ? moved : null;
  // A cast changes the object's handle. Pair the new spell with its
  // previous command-zone identity, even when cast through a form.
  const [origin, setOrigin] = useState({ view, tax: 0n });
  if (origin.view !== view) {
    const same = topEntry?.spell && topEntry.spell === origin.view.stack.at(-1)?.spell;
    const spell = !same && topEntry?.spell && view.objects.find(o => o.handle === topEntry.spell);
    const commander = spell && origin.view.objects.some(o => o.zone.zone === 'command' && o.oracle_id === spell.oracle_id && o.owner === spell.owner)
      && view.commanders.find(c => c.oracle_id === spell.oracle_id && c.history.owner === spell.owner);
    const casts = commander && commander.history.command_casts[String(view.viewer)];
    setOrigin({ view, tax: same ? origin.tax : casts ? 2n * BigInt(casts) : 0n });
  }
  const moveFor = (option: TableOption) => {
    const c = asked?.candidates[option.index];
    const to = c?.candidate === 'action' ? MOVES[c.action.action] : undefined;
    if (asked && to && (to === 'pass' || (option.handle && handIds.includes(option.handle)))) setMoved({ token: asked.token, to, id: option.handle ?? '' });
  };

  /** A click offering these options: one completes a single pick; otherwise
   * the draft takes the next pick core allows, or gives one back. */
  function take(options: readonly TableOption[]) {
    if (!asked || !pick) return;
    if (pick.single || openingAction) { if (options.length === 1 && send([[options[0]!.index]])) moveFor(options[0]!); return; }
    const next = chooseTablePick(asked, state.picks, options);
    if (next) setLocal({ ...state, picks: next, focus: null });
  }
  const offered = (handle: string) => pick?.options.filter((option) => option.handle === handle) ?? [];
  const openingAction = asked?.reason.reason === 'opening_hand_action';
  const bottoming = asked?.reason.reason === 'bottom_opening';
  // Declaring attackers and blockers works as in the playtester: drag a
  // creature onto the seat it attacks or the attacker it blocks, or back onto
  // your board to take it out; its menu and the seat's menu do the same.
  // Only core's slots say who may attack or block what.
  const declaring = current && asked && (pairing?.role === 'attack' || pairing?.role === 'block') ? pairing : null;
  const attacking = declaring?.role === 'attack' ? declaring : null;
  const dropOn = (place: PlayPlace): string | null | undefined =>
    place.card ?? (place.zone === 'battlefield' ? (place.seat ? undefined : null) : place.zone.startsWith('seat:') ? place.zone : undefined);
  const dropPairs = (ids: readonly string[], handle: string | null) => declaring && asked ? dropTablePairs(asked, declaring, state.picks, ids, handle) : null;
  const setPairs = (picks: TableDraft | null) => { if (picks) setLocal({ ...state, picks, armed: null }); };
  // A hand card dropped on your board plays it when core offers exactly one
  // way to; otherwise its menu opens there with every offer.
  const playing = current && !!pick && asked?.reason.reason === 'priority';
  const handDrop = (ids: readonly string[], place: PlayPlace) =>
    playing && ids.length === 1 && handIds.includes(ids[0]!) && place.zone === 'battlefield' && !place.seat && !place.card && offered(ids[0]!).length > 0;
  // A whole stack dropped on a seat asks how many of it attack.
  const [splitting, setSplitting] = useState<{ ids: readonly string[]; seat: string; identity: string } | null>(null);
  const [viewing, setViewing] = useState<string | null>(null);
  // The decision whose card grid the player closed, and the row's find text.
  const [gridShut, setGridShut] = useState<string | null>(null);
  const [found, setFound] = useState({ key: '', text: '' });
  const [keysOpen, setKeysOpen] = useState(false);
  const [alternate, setAlternate] = useState(false);
  const adapter = useMemo((): PlayAdapter => ({
    canAct: (seat) => seat === own,
    // Live cards move only by core's answers: no manual edit.
    activate: () => true,
    menu: ({ id, ids }) => {
      // Right-click lists what core offers on the card, as its hover list
      // does: the playtester's card menu, limited to the legal choices.
      if (!declaring) {
        if (running) return [];
        if (sources) return current && available.has(id) ? [{ id: 'mana', label: 'Choose mana', onSelect: () => chooseSource(id, true) }] : [];
        if (!current || !pick || !asked) return [];
        const here = [...new Map(offered(id).map((option) => [option.index, option])).values()];
        return here.map((option): PlayMenuItem => {
          const picked = state.picks[option.slot]?.includes(option.index) ?? false;
          return { id: `offer:${option.index}`, label: optionText(option), ...(picked ? { detail: 'Chosen' } : {}),
            disabled: !pick.single && !openingAction && !picked && !admitsTablePick(asked, state.picks, option), onSelect: () => take([option]) };
        });
      }
      const slots = ids.flatMap((id) => subjectSlots(declaring, id).slice(0, 1));
      if (!slots.length) return [];
      const ends = [...new Map(slots.flatMap((slot) => slot.allowed).filter((end) => end.handle).map((end) => [end.handle!, end])).values()];
      const paired = slots.some((slot) => (state.picks[slot.slot]?.length ?? 0) > 0);
      const verb = declaring.role === 'attack' ? 'Attack' : 'Block';
      return [{ id: verb.toLowerCase(), label: verb, items: [
        ...ends.map((end): PlayMenuItem => {
          const picks = dropPairs(ids, end.handle);
          return { id: `pair:${end.index}`, label: end.label, disabled: !picks, ...(picks ? {} : { detail: declaring.role === 'attack' ? 'Attacking' : 'Blocking' }), onSelect: () => setPairs(picks) };
        }),
        ...(paired ? [{ id: 'pair-none', label: declaring.role === 'attack' ? 'Remove from combat' : "Don't block", separated: true, onSelect: () => setPairs(dropPairs(ids, null)) }] : []),
      ] }];
    },
    ...(attacking ? { seatMenu: (seat: string): PlayMenuItem[] => {
      const all = attacking.slots.filter((slot) => slot.subject.handle).map((slot) => slot.subject.handle!);
      const on = attacking.slots.filter((slot) => (state.picks[slot.slot] ?? []).some((i) => slot.allowed.find((end) => end.index === i)?.handle === seat))
        .map((slot) => slot.subject.handle!);
      const picks = dropPairs(all.filter((id) => !on.includes(id)), seat);
      return [
        { id: 'attack-all', label: 'Attack with every creature that can', disabled: !picks, onSelect: () => setPairs(picks) },
        ...(on.length ? [{ id: 'attack-clear', label: 'Remove its attackers from combat', onSelect: () => setPairs(dropPairs(on, null)) }] : []),
      ];
    } } : {}),
    stackMenu: { has: (id) => !!stackEntry(id) && (canYield || (!!onRulesChange && stackKey(id) !== null)), open: openStackMenu },
    canDrag: (id, zone) => (zone === 'hand' && handIds.includes(id)) || (!!declaring && zone === 'battlefield' && subjectSlots(declaring, id).length > 0),
    // Attackers take blockers dropped on them.
    ...(declaring?.role === 'block' ? { cardDrops: true } : {}),
    canDrop: (ids, place) => {
      if (place.zone === 'hand') return ids.length > 0 && ids.every((id) => handIds.includes(id));
      if (handDrop(ids, place)) return true;
      const handle = dropOn(place);
      return handle !== undefined && dropPairs(ids, handle) !== null;
    },
    move: (ids, place): PlayMenuTarget | void => {
      if (handDrop(ids, place)) {
        const id = ids[0]!;
        const plays = playOffers(asked!, offered(id));
        if (plays.length === 1) { take(plays); return; }
        return { id, ids: [id], group: [id], zone: 'hand' };
      }
      const handle = dropOn(place);
      if (handle !== undefined) {
        // A stack of several that may attack there asks how many.
        const ready = attacking && handle && place.stack ? ids.filter((id) => dropPairs([id], handle) !== null) : [];
        if (ready.length > 1) { setSplitting({ ids: ready, seat: handle!, identity }); return; }
        setPairs(dropPairs(ids, handle));
        return;
      }
      if (place.zone !== 'hand' || !ids.every((id) => handIds.includes(id))) return;
      setHandOrder(moveBefore(handIds, ids, place.before ?? null));
    },
    openPile: (id) => { if (pileCards.has(id)) setViewing((open) => open === id ? null : id); },
    candidate: (id) => {
      if (current && pairing && asked) return pairCandidate(pairing, asked, state, id);
      if (sources) {
        if (!available.has(id)) return null;
        const committed = staged.find(p => p.plan.source === id);
        if (committed) return { label: `Undo ${nameOf(id)} ${committed.mana.join(' ')}`, grouped: true, quiet: true, output: committed.mana, locked: !!committed.effect };
        const suggested = fill.find(p => p.plan.source === id);
        return { label: 'Activate mana ability', grouped: true, ...(suggested && { suggest: suggested.mana, locked: !!suggested.effect }) };
      }
      if (follow === id) return { label: 'Choose mana', grouped: true };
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
      // A mana-only source stays clickable but unlit; the preview lists each action.
      const { quiet, offers } = cardOffers(asked!, here);
      const verb = bottoming ? 'Put on the bottom' : openingAction ? 'Use from your opening hand' : verbs.length === 1 ? verbs[0]! : `${here.length} choices`;
      return { label: places.length ? `${bottoming ? 'Bottom' : 'Order'} ${places.join(', ')}` : verb, picked,
        ...(count > 1 ? { count } : {}), ...(payment && pick.single ? { grouped: true } : {}), ...(quiet ? { quiet } : {}), ...(offers.length ? { offers: offers.map(({ label, mana }) => ({ label, quiet: mana })) } : {}) };
    },
    choose: (id) => {
      if (running) return;
      if (current && pairing && asked) {
        const next = pairChoose(pairing, asked, state, id);
        if (next) setLocal({ ...state, ...next });
        return;
      }
      if (sources) { chooseSource(id); return; }
      if (follow === id) { setEdit(null); return; }
      if (!current || !pick || !asked) return;
      const here = offered(id);
      // Several candidates on one card (two costs of one spell, two
      // triggers of one object) each stay selectable by index from the bar.
      if (new Set(here.map((option) => option.index)).size > 1) { setLocal({ ...state, focus: id }); return; }
      take(here);
    },
  }), [own, current, pick, pairing, declaring, asked, state, draft, binding, sources, running, advised, payment, edited, follow, view, canYield, rules, onRulesChange, handIds.join(' '), pileCards]);

  const media = (option: Option | TableOption) => option.color ? <PlayManaSymbol color={option.color} /> : thumb(option.object, option.oracle);
  const stepNote = step === 'player' ? 'Auto-pass not accepted' : null;
  // Cards off the table to pick from, such as a searched library: from
  // GRID_FROM they open in a grid with their art and a search. Priority's
  // off-table plays (flashback, escape) stay in the row.
  const gridIds = pick && asked && asked.reason.reason !== 'priority' && !passing && !forcing && !pairing && !sources && !running
    ? [...new Set(promptTableOptions(pick, (handle) => reachable.has(handle)).flatMap((option) => option.handle && cardAt(option.handle) ? [option.handle] : []))] : [];
  const gridCards = gridIds.length >= GRID_FROM ? gridIds.map((id) => cardAt(id)!) : NO_CARDS;
  const gridOpen = gridCards.length > 0 && gridShut !== requestKey;
  const row: Row | null = (() => {
    // While catching up, a payment's row stays, busy, so its buttons hold still.
    if (!request || !asked || !draft || !binding || passing || forcing || (catching && !sources)) return setupRow();
    const title = decisionTitle(asked);
    const instruction = explanation?.instruction?.text ?? null;
    const ballots = asked.reason.reason === 'choose_value' && asked.reason.kind === 'vote' ? voteProgress(view, chipNames) : null;
    if (produce) return null;
    if (follow) return { title, note: payment ? payLine(payment.cost, viewPool()) : nameOf(follow), actions: [], busy: !current };
    if (pairing) return pairRow();
    if (asked.shape.shape === 'pay') return payRow(title, instruction);
    if (pick && asked.reason.reason === 'opening_hand') return openingRow(asked.reason, pick);
    if (pick && openingAction) return openingActionRow(pick);
    if (!pick) return { title, note: instruction, actions: [], busy: !current,
      form: <LiveDecision checkDraft={checkDraft} draft={draft} request={request} labels={labels} enabled={enabled} media={media} onIntent={onIntent} /> };
    const focusId = state.focus;
    const focused = focusId ? offered(focusId) : null;
    const picked = (option: TableOption) => state.picks[option.slot]?.includes(option.index) ?? false;
    const button = (option: TableOption): RowAction => ({
      id: String(option.index), label: optionText(option), disabled: !current, media: media(option),
      ...(pick.single ? {} : { pressed: picked(option) }), onSelect: () => take([option]),
    });
    const error = pick.single ? null : tableDraftError(asked, state.picks);
    const targets = pick.single ? null : targetPrompt(asked, pick, state.picks);
    // Each drafted pick has its own remove chip, so a click on a card can
    // add it again where core allows repeats.
    const chips = pick.single ? [] : draftedTablePicks(pick, state.picks).map(({ slot, position, option }): RowChip => {
      const text = `${pick.ordered ? `${position + 1}. ` : ''}${optionText(option)}`;
      const of = targets?.names[slot];
      return { id: `remove:${slot}:${position}`, text, label: `Remove ${of ? `${of.toLowerCase()}: ` : ''}${text}`, title: of ? `${of}: ${text}` : text,
        disabled: !current,
        onRemove: () => setLocal({ ...state, picks: removeTablePick(state.picks, slot, position) }) };
    });
    // The bar's Pass answers a priority decision; the row keeps the rest.
    const barPass = passIndex !== null && pick.pass === passIndex;
    const listed = promptTableOptions(pick, (handle) => reachable.has(handle))
      .filter((option) => (!barPass || option.index !== passIndex) && !(gridCards.length && option.handle && gridIds.includes(option.handle)));
    const findable = !focused?.length && listed.length >= FIND_FROM;
    const needle = findable && found.key === requestKey ? found.text.trim().toLocaleLowerCase() : '';
    // The pass or none option stays, keeping Space's answer in the row.
    const matching = needle ? listed.filter((option) => option.index === pick.pass || optionText(option).toLocaleLowerCase().includes(needle)) : listed;
    const actions: RowAction[] = focused?.length
      ? [...focused.map(button), ...(state.focus ? [{ id: 'back', label: 'Back', onSelect: () => setLocal({ ...state, focus: null }) }] : [])]
      : [
        ...(gridCards.length ? [{ id: 'grid', label: `${gridCards.length} cards`, pressed: gridOpen, onSelect: () => setGridShut(gridOpen ? requestKey : null) }] : []),
        ...matching.map(button),
        ...(pick.single ? [] : [
          { id: 'clear', label: 'Clear', disabled: !current || state.picks.every((slot) => !slot.length), onSelect: () => setLocal({ ...state, picks: emptyTableDraft(asked) }) },
          { id: 'confirm', label: 'Confirm', disabled: !current || error !== null, ...(error ? { title: error } : {}), onSelect: () => send(state.picks) },
        ]),
      ];
    const chosen = state.picks.reduce((n, slot) => n + slot.length, 0);
    const bottom = bottoming && asked.shape.shape === 'order' ? asked.shape.min : 0;
    const progress = ballots ?? (focused?.length ? cards.get(focusId!)?.face.name ?? null
      : bottom ? `Bottom ${chosen} of ${bottom}`
      : targets && targets.total > 1 ? targets.progress : !pick.single && chosen > 0 ? `${chosen} chosen` : null);
    // A priority decision answered from the table and the bar needs no row.
    if (barPass && !actions.length && !stepNote) return null;
    const primary = focused?.length ? null : pick.single ? (pick.pass !== null && !barPass ? String(pick.pass) : null) : error === null ? 'confirm' : null;
    return { title, note: progress ?? instruction, about: instruction && progress ? instruction : null,
      ...(findable ? { find: { text: needle ? found.text : '', count: matching.length, onChange: (text: string) => setFound({ key: requestKey, text }) } } : {}),
      // Targets show their progress; other picks say why Confirm waits.
      alert: stepNote ?? (chosen > 0 && !targets && !bottom ? error : null), chips: focused?.length ? [] : chips, actions, primary, busy: !current };
  })();

  /** Keep or mulligan (CR 103.5), as the playtester's opening row: the
   * mulligans set aside, Mulligan (free when it costs no card, CR 103.5c)
   * and Keep with the hand's size, on Space. */
  function openingRow(reason: { mulligans_taken: number; bottom_if_mulligan: number }, choice: TablePick): Row | null {
    const flag = (name: string) => choice.options.find((option) => {
      const c = asked?.candidates[option.index];
      return c?.candidate === 'flag' && c.flag === name;
    });
    const keep = flag('keep'), mulligan = flag('mulligan');
    if (!keep) return null;
    return { title: 'Opening hand', aside: reason.mulligans_taken, busy: !current, primary: 'keep', actions: [
      ...(mulligan ? [{ id: 'mulligan', label: 'Mulligan', kind: 'mulligan', free: reason.bottom_if_mulligan === 0, disabled: !current, onSelect: () => take([mulligan]) } as const] : []),
      { id: 'keep', label: 'Keep', kind: 'keep', count: ordered.hand.cards.length, disabled: !current, onSelect: () => take([keep]) },
    ] };
  }
  /** CR 103.6: a card that acts from the opening hand, named with what its
   * own text says it does; one card per answer, until the player uses none. */
  function openingActionRow(choice: TablePick): Row {
    const named = choice.options.map((option) => ({ option, card: option.handle ? cards.get(option.handle) : undefined }));
    const only = named.length === 1 ? named[0]! : null;
    const words = only ? openingWords(only.card?.face.text) : null;
    return { title: 'Opening hand action', note: only ? `${only.card?.face.name ?? optionText(only.option)}${words ? `: ${words}` : ''}` : `${named.length} cards can act from your opening hand`,
      busy: !current, primary: null, actions: [
        ...named.map(({ option, card }): RowAction => ({ id: String(option.index), label: `Use ${card?.face.name ?? optionText(option)}`,
          ...(openingWords(card?.face.text) ? { title: openingWords(card?.face.text)! } : {}), media: thumb(option.object, option.oracle), disabled: !current, onSelect: () => take([option]) })),
        { id: 'none', label: only ? "Don't use it" : 'Use none', disabled: !current, onSelect: () => send(emptyTableDraft(asked!)) },
      ] };
  }
  /** While opening hands are chosen and nothing is the viewer's to answer:
   * the viewer's mulligans and who the table waits on. */
  function setupRow(): Row | null {
    const setup = view.setup;
    if (!setup) return null;
    const mine = setup.players.find((p) => p.player === view.viewer);
    const choosing = setup.players.filter((p) => p.player !== view.viewer && !p.kept).map((p) => seatName(p.player));
    const kept = mine?.kept ? `You kept ${ordered.hand.cards.length}` : null;
    const wait = choosing.length ? `Waiting for ${listNames(choosing)}` : 'Starting the game';
    return { title: 'Opening hands', note: [kept, wait].filter(Boolean).join(', '), aside: mine && !mine.kept ? mine.mulligans_taken : 0, actions: [], busy: false };
  }

  /** Declaring attackers or blockers: click a creature, then what it attacks
   * or blocks. Pairs show on the table, where clicking them again undoes
   * them; the row holds only what the table cannot show. */
  function pairRow(): Row | null {
    if (!pairing || !asked) return null;
    const armed = state.armed !== null ? pairing.slots[state.armed] ?? null : null;
    const error = tableDraftError(asked, state.picks) ?? (declaration.retry ? 'Could not check this choice.'
      : declaration.result?.admissible === false ? 'Choose a declaration that satisfies the most requirements.' : null);
    const blocked = !current || declaration.blocked || !!error;
    const pairs = draftedPairs(pairing, state.picks);
    const words = PAIR_WORDS[pairing.role];
    const set = (next: TableDraft | null, armedSlot: number | null) => { if (next) setLocal({ ...state, picks: next, armed: armedSlot }); };
    const unreachable = (end: PairEnd) => end.handle === null || !reachable.has(end.handle);
    const actions: RowAction[] = [
      ...(armed ? armed.allowed.filter(unreachable).map((end): RowAction => ({
        id: `pair:${armed.slot}:${end.index}`, label: `${words.partner}: ${end.label}`, disabled: !current,
        pressed: state.picks[armed.slot]?.includes(end.index) ?? false,
        onSelect: () => set(pairTablePick(asked, state.picks, armed.slot, end.index), armed.slot),
      })) : pairing.slots.filter((slot) => unreachable(slot.subject)).map((slot): RowAction => ({
        id: `arm:${slot.slot}`, label: `${words.subject}: ${slot.subject.label}`, disabled: !current,
        onSelect: () => setLocal({ ...state, armed: slot.slot }),
      }))),
      ...(armed ? [{ id: 'done', label: 'Done', onSelect: () => setLocal({ ...state, armed: null }) }] : []),
      { id: 'clear', label: 'Clear', disabled: !current || !pairs.length, onSelect: () => setLocal({ ...state, picks: emptyTableDraft(asked), armed: null }) },
      ...(declaration.retry ? [{ id: 'retry', label: 'Retry check', onSelect: declaration.retry }] : []),
      { id: 'confirm', label: pairs.length ? 'Confirm' : words.none, disabled: blocked,
        title: error ?? (declaration.pending ? 'Checking declaration…' : 'Confirm declaration'), onSelect: () => { if (!blocked) send(state.picks); } },
    ];
    const count = pairs.length ? `${pairs.length} ${pairs.length === 1 ? words.one : words.many}` : null;
    return { title: decisionTitle(asked), note: armed ? `${words.subject} with ${armed.subject.label}` : count ?? instruction(),
      about: instruction(), alert: error, actions, primary: blocked ? null : 'confirm', busy: !current };
  }
  /** Spending from the pool after production. */
  function payRow(title: string, instruction: string | null): Row | null {
    if (!asked || !draft || !request || asked.shape.shape !== 'pay') return null;
    const shape = asked.shape;
    // Core's Spend answer when the pool allows exactly one (CR 601.2h).
    const only = shape.step.step === 'spend' ? shape.step.forced : undefined;
    const actions: RowAction[] = only?.step === 'spend'
      ? [{ id: 'spend', label: `Spend ${poolText({ unrestricted: only.unrestricted })}`, onSelect: () => respond({ answer: 'pay', pay: only }) }]
      : advised && pilot ? [{ id: 'pay', label: 'Pay', onSelect: () => runPlan(advised, false) }] : [];
    return { title, note: payLine(shape.cost, shape.pool), about: instruction, alert: attention, actions,
      primary: actions[0]?.id ?? null, busy: !ready,
      form: only ? null : <LiveDecision checkDraft={checkDraft} draft={draft} request={request} labels={labels} enabled={ready} media={media} onIntent={onIntent} /> };
  }
  function payLine(cost: Payment['cost'], pool: Parameters<typeof poolText>[0]): string {
    return `${costText(cost)}; pool ${poolText(pool)}`;
  }
  /** The viewer's pool as the view states it. */
  function viewPool(): Parameters<typeof poolText>[0] {
    const me = view.players.find((p) => p.player === view.viewer);
    return { unrestricted: me?.mana ?? {}, restricted: (me?.restricted_mana ?? []).map((unit) => ({ amount: unit.amount, color: unit.color })) };
  }
  function instruction(): string | null {
    return explanation?.instruction?.text ?? explanation?.source?.text ?? null;
  }

  // The bar's middle: Pass while a priority decision is open, a yield in
  // force, or what the table waits on.
  const held = shownYields.at(-1);
  const yieldPrimary = held ? { kind: 'yield', held, onCancel: () => setYields(yields.filter((other) => other !== held)) } as const : null;
  const waiting = !request || forcing || (!asked && !catching);
  // Another seat holds priority, or declares its attackers (a turn-based
  // action, CR 508.1, with no priority): the bar names it and takes its colour.
  const othersDeclare = view.priority === null && view.turn.step === 'declare_attackers';
  const acting = !waiting || view.setup ? null
    : view.priority !== null ? (view.priority === view.viewer ? null : view.priority)
    : othersDeclare && view.turn_owner !== view.viewer ? view.turn_owner : null;
  const seatOf = (player: number) => model.opponents?.find((seat) => seat.id === seatHandle(player));
  const actingSeat = acting === null ? undefined : seatOf(acting);
  // A held yield stays in the bar while it answers priority for the player,
  // its pass in flight included.
  const priorityAsked = !!asked && offeredPass(asked) !== null;
  const holding = !!yieldPrimary && (waiting || !draft || !binding || (priorityAsked && (passing || !current)));
  const primary: LivePrimary = over !== null ? { kind: 'status', text: <b>{over}</b> }
    : holding ? yieldPrimary! : waiting ? (actingSeat
      ? { kind: 'status', busy: true, seat: actingSeat.tone ?? 1, title: declaring ? undefined : `${actingSeat.name} has priority`,
        text: <><b>{actingSeat.name}</b>{actingSeat.commander && ` (${actingSeat.commander})`} is {declaring ? 'declaring attackers' : 'deciding'}</> }
      : { kind: 'status', busy: true, text: waitingTitle(view) })
    : running ? { kind: 'status', busy: true, text: 'Auto-paying' }
    : skipping ? { kind: 'status', busy: true, text: request.reason.reason === 'attackers' ? 'No attacks' : 'No blocks' }
    : passing || move?.to === 'pass' ? { kind: 'status', busy: true, text: 'Passing' }
    : catching ? offeredPass(request) !== null ? { kind: 'pass', id: requestKey, label: passLabel(topCard?.face.name), disabled: false, onPass: hold, offers: [] }
      : { kind: 'status', busy: true, text: decisionTitle(request), move: requestKey }
    : passIndex !== null ? { kind: 'pass', id: requestKey, label: passLabel(topCard?.face.name), disabled: !current,
      onPass: () => passFor(null), offers }
    : { kind: 'status', busy: !current, text: decisionTitle(asked!), move: requestKey };
  const rowPrimary = row?.primary ? row.actions.find((action) => action.id === row.primary && !action.disabled) : undefined;
  // A card with several choices open in the row leaves Space to pass, as
  // its choices take a click. Space with Ctrl held counts too, so holding
  // Ctrl steps through stops.
  const spacePass = primary.kind === 'pass' && !primary.disabled ? primary.onPass : null;
  const space = choices.length || warn ? null : state.focus !== null ? spacePass : paySpace ?? (row && !row.busy && rowPrimary ? rowPrimary.onSelect : spacePass);
  useSpaceAction(scope, catching ? hold : space, { ctrl: true });
  // A held Space runs once its decision is current, as one press there; a
  // decision the game moves past drops it.
  useEffect(() => {
    if (spaceHeld === null || (catching && spaceHeld === requestKey)) return;
    setSpaceHeld(null);
    if (spaceHeld === requestKey && current) space?.();
  });
  // A yield the bar does not show, as another decision is open: its Cancel stays in reach.
  const yieldNote = yieldPrimary && !holding && <TableActionNote key="yield">{yieldLabel(yieldPrimary.held)}
    <TableAction tone="plain" aria-label={`Cancel: ${yieldLabel(yieldPrimary.held)}`} onClick={yieldPrimary.onCancel}>Cancel</TableAction></TableActionNote>;
  const notes = yieldNote || status ? <>{yieldNote}{status}</> : null;
  const spell = payStack && !payResolving && topEntry?.spell ? topEntry : null;
  const payingFor = reason?.reason === 'mana' && reason.source ? reason.source : payStack;
  const prompt = produce && shape && !equivalent ? <PaymentStrip name={payingFor ? nameOf(payingFor) : 'Pay mana'}
    shape={shape} paid={paid} committed={committed} projected={projected} plan={plan} pool={model.player.pool}
    spell={spell} base={spell && view.objects.find(o => o.handle === spell.spell)?.characteristics}
    tax={spell ? origin.tax : 0n} printed={spell?.spell ? cardAt(spell.spell)?.face.manaCost : null}
    pay={payable ? pay : null} auto={answered && suggested.length ? () => stage(fill) : null}
    undo={undo} cancel={cancel} busy={!ready} alert={attention} retry={readNow === 'failed' ? () => { setAdviceRead(null); setRetries(n => n + 1); } : null}
    proceed={proceed ? plan.length ? pay : () => respond(finishAnswer(true)) : null} /> : row ? <TableActions className={`${styles.row} ${gridOpen ? styles.inGrid : ''}`} label={row.title} busy={row.busy}>
    <TableActionNote className={styles.say} divided={!row.aside && (row.actions.length > 0 || !!row.chips?.length)}>
      <b title={row.about ?? undefined}>{row.title}</b>{row.note && <span className={styles.line} title={row.note} role="status">{row.note}</span>}
    </TableActionNote>
    {!!row.aside && <TableSetAside count={row.aside} />}
    {row.alert && <TableActionNote alert><b role="status">{row.alert}</b></TableActionNote>}
    {row.chips?.map((chip) => <TableActionChip key={chip.id} label={chip.label} title={chip.title}
      disabled={row.busy || chip.disabled} onRemove={chip.onRemove}>{chip.text}</TableActionChip>)}
    {row.form && <div className={styles.form}>{row.form}</div>}
    {row.find && <TableActionFind label={`Find: ${row.title}`} value={row.find.text} count={row.find.count} onChange={row.find.onChange} />}
    {row.actions.map((action) => {
      const main = action === rowPrimary;
      if (action.kind === 'keep') return <TableKeep key={action.id} count={action.count ?? 0} keys={main ? ['Space'] : undefined}
        disabled={row.busy || action.disabled} onClick={action.onSelect} />;
      if (action.kind === 'mulligan') return <TableMulligan key={action.id} free={action.free} disabled={row.busy || action.disabled} onClick={action.onSelect} />;
      return <TableAction key={action.id} tone={main ? 'go' : 'quiet'} keys={main ? ['Space'] : undefined} disabled={row.busy || action.disabled}
        title={action.title} aria-pressed={action.pressed} onClick={action.onSelect}>{action.media}{action.label}</TableAction>;
    })}
    {asked?.cancel && <TableAction disabled={!ready} onClick={cancel}>Cancel</TableAction>}
    {notes}
  </TableActions> : notes && <TableActions className={styles.row} label="Table status">{notes}</TableActions>;
  // In play the band is always there, at one height, so nothing in it moves the cards.
  // An open card grid covers the band: the row moves into the grid.
  const band = model.handReveal === 'full' ? prompt || null : <div className={styles.band}>{gridOpen ? null : prompt}</div>;

  // Pairs are drawn only while their decision is current.
  const fronted = useMemo(() => withAttackers(ordered, view, cards), [ordered, view, cards]);
  const shown = useMemo(() => withTapped(withMove(placed(), move), new Set(staged.map(p => p.plan.source)), payment?.tapped ?? null),
    [current, fronted, pairing, asked, state.picks, bottoming, pick, tapKey, move, payment]);
  function placed(): PlayTableModel {
    if (current && pairing && asked) return withPairs(fronted, pairing, asked, state.picks);
    // Cards chosen for the bottom sit lower and dimmer, as in the playtester.
    const bottom = current && bottoming && pick ? new Set(state.picks.flat().flatMap((index) => pick.options.filter((o) => o.index === index).map((o) => o.handle))) : null;
    return bottom?.size ? { ...fronted, hand: { ...fronted.hand, cards: fronted.hand.cards.map((card) => bottom.has(card.id) ? { ...card, setAside: true } : card) } } : fronted;
  }
  const effects = model.effects ?? [];
  // Digit keys show a board, as in the playtester: 0 yours, then each chip's hint.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!/^[0-5]$/.test(e.key) || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], dialog')) return;
      if (e.key === '0') { setFocus(null); return; }
      const seat = model.opponents?.find((s) => s.hint === e.key && !s.out);
      if (seat) setFocus(seat.id);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [model.opponents]);
  // Shift shows each card's other face; `?` lists the keys, as in the playtester.
  useEffect(() => {
    const shift = (e: KeyboardEvent) => setAlternate(e.shiftKey);
    const help = (e: KeyboardEvent) => {
      if (e.key !== '?' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], dialog')) return;
      e.preventDefault();
      setKeysOpen(true);
    };
    const blur = () => setAlternate(false);
    window.addEventListener('keydown', shift);
    window.addEventListener('keyup', shift);
    window.addEventListener('keydown', help);
    window.addEventListener('blur', blur);
    return () => { window.removeEventListener('keydown', shift); window.removeEventListener('keyup', shift); window.removeEventListener('keydown', help); window.removeEventListener('blur', blur); };
  }, []);
  // A right-click on empty table space opens the bar's Game menu there.
  const menuAt = useRef<((x: number, y: number) => void) | null>(null);
  const settings = useMemo(() => ({ ...SETTINGS, textCards, rows, cardMarks, ...(effectMarks ? { effectMarks } : {}) }), [textCards, cardMarks, effectMarks, rows]);
  // The pointed-at row lights the table, as core now states that effect.
  const lit = hot ? effects.find((effect) => effect.id === hot) ?? null : null;
  // The playtester's side panel: bare, filled by its feed; the bar's Effects closes it.
  const drawer = logOpen ? { open: true, id: logId, title: 'Log', bare: true, fill: true, onClose: () => setLogOpen(false),
    content: <PlayLog turns={log.turns} names={logNames} follow={log.follow} empty={log.empty} totals={log.totals} /> }
    : { open: effectsOpen, id: effectsId, title: 'Effects', bare: true, fill: true, onClose: () => { setEffectsOpen(false); setHot(null); },
    content: <PlayEffects effects={effects} active={lit?.id} seats={shown.opponents} onHover={(effect) => setHot(effect?.id ?? null)}
      onShow={(effect: PlayEffect) => { const board = effectBoard(shown, effect); if (board !== undefined) setFocus(board); }} /> };
  // The table waits on another seat: its chip says so. While the viewer
  // holds priority, the top of the stack is what Pass answers: it is ringed.
  const ringed = canYield && !move ? top?.id ?? null : null;
  const table = useMemo(() => {
    const base = focus && model.seatPiles.has(focus) ? { ...shown, piles: model.seatPiles.get(focus)! } : shown;
    const waits = acting === null || !base.opponents ? base
      : { ...base, opponents: base.opponents.map((seat) => seat.id === seatHandle(acting) ? { ...seat, acting: true } : seat) };
    return ringed && waits.stack ? { ...waits, stack: { ...waits.stack, cards: waits.stack.cards.map((card) => card.id === ringed ? { ...card, current: true } : card) } } : waits;
  }, [shown, acting, ringed, focus, model.seatPiles]);
  // One overlay at a time: the attack count beside its seat, else a pile's cards beside it.
  const viewed = viewing ? table.piles.find((pile) => pile.id === viewing) : undefined;
  const overlay = choices.length && ready ? {
    overlay: <PlayManaChooser choices={choices} />, overlayPlacement: 'card' as const, overlayAnchor: chooser ?? follow,
    onOverlayDismiss: () => { if (follow && asked?.cancel) cancel(); else if (follow || edited?.picks) stage(manual); else setEdit(null); },
  } : splitting && attacking && splitting.identity === identity ? {
    overlay: <CountPrompt title={`Attack ${chipNames.get(splitting.seat) ?? 'that seat'} with how many?`} verb="Attack" max={splitting.ids.length}
      onSubmit={(n) => { setPairs(dropPairs(splitting.ids.slice(-n), splitting.seat)); setSplitting(null); }} onClose={() => setSplitting(null)} />,
    overlayAnchor: splitting.seat, overlayPlacement: 'popover' as const, onOverlayDismiss: () => setSplitting(null),
  } : gridOpen ? {
    overlay: <PlayZoneView key={requestKey} label={row?.title ?? 'Choose'} cards={gridCards} zone="pick" search
      footer={() => prompt} onClose={() => setGridShut(requestKey)} />,
    overlayAnchor: null, overlayPlacement: 'pile' as const,
  } : viewed ? {
    // Look only: live cards move by core's answers.
    overlay: <PlayZoneView key={viewed.id} label={viewed.seat ? `${chipNames.get(viewed.seat) ?? 'Seat'}, ${viewed.label}` : viewed.label}
      cards={pileCards.get(viewed.id) ?? NO_CARDS} zone={viewed.id.split(':').at(-1)!} pile={viewed.id} onClose={() => setViewing(null)} />,
    overlayAnchor: viewed.id, overlayPlacement: 'pile' as const, onOverlayDismiss: () => setViewing(null),
  } : {};
  // The viewer's move: any decision of theirs the client does not answer.
  const yourMove = !!request && request.player === view.viewer && !passing && !forcing;
  useMoveTitle(yourMove);
  useMoveTone(yourMove, moveSound);
  const target = valve && broken === requestKey && top ? top.targetsMe : null;
  const notice = target ? target.objects.length
    ? { text: `Targets your ${sourceName(cardAt(target.objects[0]!)?.face.name) ?? 'permanent'}`, media: thumb(target.objects[0], null) }
    : { text: 'Targets you' } : null;
  const turnLog = moment ? passLog.entries.filter((e) => e.turn === moment.turn) : [];
  const last = turnLog.at(-1);
  const passed: LivePassed | null = shownYields.length || last ? {
    running: shownYields.length ? passLog.running : null,
    last: last ? { name: last.name, media: picture(last.image), times: last.times, title: last.sub } : null,
    entries: [...turnLog].reverse().map((e) => ({ id: e.id, name: e.times > 1 ? `${e.name} ×${e.times}` : e.name, sub: e.sub,
      media: picture(e.image), action: e.rule ? { label: 'Remove', run: () => removeRule(e.rule!) }
        : e.stop && !stops[e.stop.side].includes(e.stop.step) ? { label: 'Stop here', run: () => onStopsChange(toggleStop(stops, e.stop!.side, e.stop!.step)) }
        : undefined })),
  } : null;
  const owner = view.turn_owner === view.viewer ? null : seatOf(view.turn_owner);
  // A combat has first-strike damage only once core reaches it (CR 510.4);
  // a turn can have several combats (CR 500.8), so this keys by combat.
  const combats = view.turn.schedule.begun.filter((p) => p.phase === 'combat').length;
  const combatKey = `${view.turn.number}:${combats}`;
  // A combat is ahead if one was added, or the printed combat hasn't begun.
  const printedPhase = view.turn.schedule.begun.filter((p) => !p.added).at(-1)?.phase;
  const combatToCome = view.turn.schedule.to_come.includes('combat') || printedPhase === 'beginning' || printedPhase === 'precombat_main';
  const [firstStrike, setFirstStrike] = useState<string | null>(null);
  if (view.turn.step === 'first_strike_damage' && firstStrike !== combatKey) setFirstStrike(combatKey);
  return <div ref={scope} className={styles.live}>
    <LiveBar turn={view.turn.number} round={log.round} step={view.turn.step} own={view.turn_owner === view.viewer} setup={!!view.setup}
      owner={view.setup ? 'Opening hands' : owner ? `${owner.name}'s turn` : view.turn_owner === view.viewer ? 'Your turn' : `Seat ${view.turn_owner + 1}'s turn`}
      firstStrike={firstStrike === combatKey} combats={combats} combatToCome={combatToCome} stops={stops} onStopsChange={onStopsChange} primary={primary} back={back}
      rules={{ every: rules.every, game: rules.game, onChange: (next) => onRulesChange?.(next),
        image: (rule) => rule.key.origin === 'rule' ? null : printed.get(rule.key.oracle)?.image ?? null }}
      passed={passed} notice={notice} full={full || fullTurn === view.turn.number}
      onCancelFull={fullTurn === view.turn.number ? () => setFullTurn(null) : null}
      manaWarning={manaWarning} onManaWarningChange={onManaWarningChange}
      moveSound={moveSound} onMoveSoundChange={onMoveSoundChange}
      log={{ open: logOpen, id: logId, onToggle: () => { if (!logOpen) { setEffectsOpen(false); setHot(null); } setLogOpen(!logOpen); } }}
      effects={{ count: effects.length, open: effectsOpen, id: effectsId, onToggle: () => { setEffectsOpen(!effectsOpen); setHot(null); } }}
      effectMarks={effectMarks} onEffectMarksChange={onEffectMarksChange} rows={rows} onRowsChange={onRowsChange}
      cardMarks={cardMarks} onCardMarksChange={onCardMarksChange} textCards={textCards} onTextCardsChange={onTextCardsChange}
      onKeys={() => setKeysOpen(true)}
      effectsAuto={effectsAuto} onEffectsAutoChange={(on) => { onEffectsAutoChange?.(on); if (on && anyEffects) setEffectsOpen(true); }}
      menu={menu} menuNote={menuNote} menuAt={menuAt} />
    <div className={styles.field}>
      <PlayTable reserveStack model={table} adapter={adapter} settings={settings} label="Live table" prompt={band}
        selected={NONE} onSelectionChange={() => {}} drawer={drawer} highlight={effectsOpen ? lit : null}
        focus={focus} onFocusChange={setFocus} rollNotice={rollNotice} onTableMenu={(x, y) => menuAt.current?.(x, y)} alternate={alternate}
        {...overlay} />
    </div>
    {warn && <dialog ref={dialog} className={styles.warning} aria-label="Pass with mana floating?"
      onCancel={(e) => { e.preventDefault(); keepMana(); }}>
      <b>Pass with mana floating?</b>
      <p>{poolText(viewPool())} will empty at the end of this step.</p>
      <TableActions label="Floating mana">
        <TableAction onClick={keepMana}>Keep priority</TableAction>
        <TableAction tone="go" onClick={() => { setWarning(null); passFor(warn.why, true); }}>Pass</TableAction>
      </TableActions>
    </dialog>}
    {keysOpen && <HotkeySheet groups={LIVE_HOTKEYS} onClose={() => setKeysOpen(false)} />}
    <TableMenu label="Stack object" open={stackMenu !== null} anchor={stackMenu?.anchor ?? null} enter={stackEnter} align="start" manual
      onClose={() => setStackMenu(null)} items={stackItems()} />
  </div>;
}

/** One choice in the row above the hand. */
interface RowAction {
  readonly id: string;
  readonly label: string;
  readonly disabled?: boolean;
  /** Why the action is unavailable, or what it does. */
  readonly title?: string;
  /** A toggle, such as a candidate drafted into the answer. */
  readonly pressed?: boolean;
  /** A small picture before the label, such as the card the action names. */
  readonly media?: ReactNode;
  /** The opening hand's own buttons (game-ui TableKeep, TableMulligan). */
  readonly kind?: 'keep' | 'mulligan';
  /** Keep's count of cards. */
  readonly count?: number;
  /** A mulligan that costs no card. */
  readonly free?: boolean;
  readonly onSelect: () => void;
}
/** A drafted pick as a removable chip. */
interface RowChip {
  readonly id: string;
  readonly text: string;
  /** Its accessible name, such as "Remove target 2: Seat 3". */
  readonly label: string;
  readonly title: string;
  readonly disabled: boolean;
  readonly onRemove: () => void;
}
/** What the row above the hand asks now, kept short (no help prose): a
 * title, a quiet note (progress, cost, the step), an alert (why Confirm
 * waits), the drafted chips, the choices (the primary one is Space) and the
 * compact form a shape needs. `about` is core's instruction, as the title's
 * tooltip. `busy` while an answer is on its way. */
interface Row {
  readonly title: string;
  readonly note?: string | null;
  readonly about?: string | null;
  readonly alert?: string | null;
  readonly chips?: readonly RowChip[];
  readonly actions: readonly RowAction[];
  readonly primary?: string | null;
  readonly busy: boolean;
  readonly form?: ReactNode;
  /** A find field before the actions, filtering a long list of them. */
  readonly find?: { readonly text: string; readonly count: number; readonly onChange: (text: string) => void };
  /** The viewer's mulligans, set aside after the title (TableSetAside). */
  readonly aside?: number;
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

/** The creatures attacking the viewer as a front row on their board, as
 * the playtester shows them, so a blocker drops on the attacker it blocks.
 * They keep their controller's seat: only core's offers act on them. */
function withAttackers(model: PlayTableModel, view: View, cards: ReadonlyMap<string, PlayCard>): PlayTableModel {
  const attackers = view.combat.filter((attack) => attack.defender === view.viewer).flatMap((attack) => {
    const card = cards.get(attack.attacker);
    return card ? [card] : [];
  });
  if (!attackers.length) return model;
  return { ...model, battlefield: [[{ id: 'attackers', label: 'Attacking you', cards: attackers }], ...model.battlefield] };
}

/** A cost being paid for stack entry `stack`: its mana cost, and the
 * permanents already tapped when payment began. */
interface Payment {
  readonly stack: string;
  readonly resolving: boolean;
  readonly cost: Extract<DecisionRequest['shape'], { shape: 'pay' }>['cost'];
  readonly tapped: ReadonlySet<string>;
}

/** A move shown before core confirms it: where the card goes, or a pass. */
type Move = { readonly token: string; readonly to: 'lands' | 'stack' | 'pass'; readonly id: string };
const MOVES: Partial<Record<string, Move['to']>> = { play_land: 'lands', cast: 'stack', cast_granted: 'stack', pass: 'pass' };

/** The table as a move from the hand leaves it: a land at the end of the
 * lands row, a spell on top of the stack. Display only. */
function withMove(model: PlayTableModel, move: Move | null): PlayTableModel {
  const card = move && move.to !== 'pass' ? model.hand.cards.find((c) => c.id === move.id) : undefined;
  if (!move || !card) return model;
  const hand = { ...model.hand, cards: model.hand.cards.filter((c) => c !== card) };
  if (move.to === 'stack') return { ...model, hand, stack: { id: 'stack', label: 'Stack', ...model.stack, cards: [...model.stack?.cards ?? [], card] } };
  const land = { ...card, tapped: false };
  return { ...model, hand, battlefield: model.battlefield.map((row) => row.map((lane) => lane.id === 'lands' ? { ...lane, cards: [...lane.cards, land] } : lane)) };
}

/** The table with these permanents shown tapped. While a cost is paid
 * (`held`: what was tapped when it began), one tapped since is committed
 * instead, in its untapped place. Display only. */
function withTapped(model: PlayTableModel, ids: ReadonlySet<string>, held: ReadonlySet<string> | null): PlayTableModel {
  if (!ids.size && !held) return model;
  const card = (c: PlayCard): PlayCard => {
    if (ids.has(c.id)) return { ...c, committed: true };
    const attachments = c.attachments?.map(card);
    return { ...c, ...(attachments && { attachments }), ...(held && c.tapped && !held.has(c.id) && { tapped: false, committed: true }) };
  };
  return { ...model, battlefield: model.battlefield.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(card) }))) };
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

/** Every card on the table by handle, for names and images, then every
 * other visible object (graveyard and exile cards below the top, library
 * cards a search shows). */
function tableCards(model: LiveTableModel): Map<string, PlayCard> {
  const all = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { all.set(card.id, card); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => seat.cards.forEach(add));
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  model.piles.forEach((pile) => { if (pile.top) add(pile.top); });
  for (const [id, card] of model.objects) if (!all.has(id)) all.set(id, card);
  return all;
}

function waitingTitle(view: View): string {
  if (view.setup) return 'Waiting for opening hands';
  if (view.priority === null) return 'Waiting for the game';
  return view.priority === view.viewer ? 'Waiting for the table' : `Seat ${view.priority + 1} has priority`;
}

/** Trigger rules as the host keeps them: every game's and this game's. */
export interface TableRules {
  readonly every: readonly PassRule[];
  readonly game: readonly PassRule[];
}
const NO_RULES: TableRules = { every: [], game: [] };
interface RuleDraft { readonly whose: RuleWhose; readonly stopIfTargeted: boolean; readonly keep: 'game' | 'every' }
const WHOSE = [{ value: 'anyone', label: "Anyone's" }, { value: 'opponents', label: "Opponents'" }, { value: 'mine', label: 'Mine' }] as const;
const KEEP = [{ value: 'game', label: 'This game' }, { value: 'every', label: 'Every game' }] as const;
const WHOSE_WORDS: Record<RuleWhose, string> = { anyone: "anyone's", opponents: "opponents'", mine: 'mine' };

/** A stack card's name without its kind: "Impact Tremors: trigger" is Impact Tremors. */
function sourceName(name: string | undefined): string | undefined {
  return name?.replace(/: (trigger|ability)$/, '');
}

/** One line of what was passed this turn: by its cause, counted. */
interface PassEntry {
  readonly id: string;
  readonly turn: number;
  readonly name: string;
  readonly sub: string;
  /** The object's picture as it was passed: it has usually left since. */
  readonly image: string | null;
  readonly times: number;
  /** A rule's key: Remove drops the rule. */
  readonly rule?: TriggerKey;
  /** A step without a stop: Stop here adds it. */
  readonly stop?: { readonly side: 'own' | 'others'; readonly step: StopStep };
}
function passEntry(why: PassWhy, moment: ReturnType<typeof priorityMoment>, card: PlayCard | undefined, image: string | null | undefined, owner: string): PassEntry {
  const top = moment.top;
  const named = top ? sourceName(card?.face.name) ?? 'Stack object' : `${owner}, ${stepName(moment.step)}`;
  const base = { turn: moment.turn, image: top ? image ?? null : null, times: 0 };
  if (why.kind === 'rule') return { ...base, id: `rule:${JSON.stringify(why.rule.key)}`, name: why.rule.name,
    sub: `Always pass, ${WHOSE_WORDS[why.rule.whose]}`, rule: why.rule.key };
  const id = top ? `object:${top.id}` : `step:${moment.turn}:${moment.step}`;
  if (why.kind === 'yield') return { ...base, id, name: named, sub: yieldLabel(why.yield).replace(/^Passing until/, 'Until') };
  if (why.kind === 'own') return { ...base, id, name: named, sub: 'Yours' };
  const sub = why.kind === 'step' ? 'No stop' : why.kind === 'idle' ? 'Nothing to play' : 'No attack on you';
  return { ...base, id, name: named, sub, ...(why.kind === 'step' ? { stop: { side: moment.own ? 'own' : 'others', step: moment.step as StopStep } } : {}) };
}

/** The hand in the player's order: cards they placed keep their places and
 * any others follow in core's order. */
function withHandOrder(model: PlayTableModel, order: readonly string[]): PlayTableModel {
  if (!order.length) return model;
  const rank = new Map(order.map((id, i) => [id, i]));
  const cards = [...model.hand.cards].sort((a, b) => (rank.get(a.id) ?? order.length) - (rank.get(b.id) ?? order.length));
  return cards.every((card, i) => card === model.hand.cards[i]) ? model : { ...model, hand: { ...model.hand, cards } };
}

/** A pick whose every slot offers nothing and needs nothing: its only answer is none. */
function nothingToChoose(request: DecisionRequest): boolean {
  return request.shape.shape === 'pick' && request.shape.slots.every((slot) => slot.allowed.length === 0 && slot.min === 0);
}

/** The sentence of a card's own text that acts from the opening hand (CR
 * 103.6), such as Leyline's "If ... is in your opening hand, you may begin
 * the game with it on the battlefield." Display only; core offers the action. */
function openingWords(text: string | null | undefined): string | null {
  return text?.split(/\n+/).flatMap((line) => line.match(/[^.]*opening hand[^.]*\.?/gi) ?? []).map((line) => line.trim()).join(' ') || null;
}

function listNames(names: readonly string[]): string {
  return names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}

/** The ids with the moving ones lifted out and put back before `before`
 * (at the end for null); unchanged when `before` is itself moving. */
function moveBefore(ids: readonly string[], moving: readonly string[], before: string | null): readonly string[] {
  if (before && moving.includes(before)) return ids;
  const rest = ids.filter((id) => !moving.includes(id));
  const at = before ? rest.indexOf(before) : rest.length;
  return [...rest.slice(0, at < 0 ? rest.length : at), ...moving, ...rest.slice(at < 0 ? rest.length : at)];
}
