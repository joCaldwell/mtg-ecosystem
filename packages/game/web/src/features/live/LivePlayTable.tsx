import { coinPromptInterrupts, type QueuedCoin } from '../../presentation/coin-feed.ts';
import { Fragment, useEffect, useId, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { CenterStage, commanderShort, CountPrompt, Gallery, GALLERY_DISPLAY, type GalleryDisplay, effectBoard, effectLine, HotkeySheet, type LibraryPlacement, panelNames, PlayEffects, PlayImg, PlayLog, PlayManaChooser, type PlayManaChoice, PlayManaSplit, PlayManaSymbol, PlayManaText, PlayTable, spokenMana, TableAction, TableActionFind, TableActionHeading, TableChoiceRow, TableDecisionBar, TableActionNote, TableActions, TableMenu, TableSetAsideMark, useSpaceAction, useTableMenu, type PlayAdapter, type PlayBadge, type PlayCard, type PlayEffect, type PlayFace, type PlayLane, type PlayMenuItem, type PlayPile, type PlayPlace, type PlayMenuTarget, type PlayReveal, type PlayRows, type PlaySettings, type PlayTableModel, type TableMenuItem } from '@multiverse/game-ui';
import type { CheckDraft } from '../../session/controller.ts';
import { useDraftCheck } from '../decisions/useDraftCheck.ts';
import { commandMessage } from '../opening/CommandStatus.tsx';
import { bindingKey, completeDecision, draftValue, setDraftValue, xCost, type DecisionCompletion, type DecisionRequest, type Label, type LocalDraft, type Option } from '../../decisions/controls.ts';
import { adviceAt, announce, autoPayState, costText, finishAnswer, hybridPick, hybridToken, loadAdvice, optionCostText, paymentSources, paymentStack, poolText, productions, stagedKey, startAutoPay, type AdviceRead, type Advise, type AutopilotAsk, type AutopilotResult, type AutoPayRun, type PassStops, type PayShape, type Pilot, type PilotPass, type PilotStatus, type PlannedMana, type Production } from '../../decisions/payment.ts';
import { PaymentCost, PaymentStrip } from './PaymentStrip.tsx';
import { addYield, autoPassStep, DECLARE_LABELS, dropRule, hostPassStops, hostYield, pausedLabel, putRule, sameKey, stepName, toggleStop, yieldLabel, type AbilityMute, type PassRule, type PriorityStops, type PriorityYield, type RuleWhose, type StopStep, type TriggerKey } from '../../decisions/priority-stops.ts';
import { muteItems } from './ability-mutes.ts';
import { passLabel } from '../../presentation/your-move.ts';
import { useCtrlHeld, useMoveTitle, useMoveTone } from './your-move.ts';
import { admitsTablePick, askedPrompt, cardOffers, chooseTablePick, countTablePick, detailNote, emptyTableDraft, hasLeft, lockedSlot, offerNote, openingTableDraft, offeredPass, onTableHandles, playOffers, promptTableOptions, saysName, seatHandle, stepProgress, tableAnswer, tableDraftComplete, tableMost, tableProgress, tablePick, tableSlotOrder, targetSlots, type TableDraft, type TableOption, type TablePick } from '../../decisions/table-choice.ts';
import { libraryLayout, stagedOrder, type StagedLibrary } from '../../decisions/library-view.ts';
import { draftedPairs, dropTablePairs, pairTablePick, subjectSlots, tablePairing, type PairEnd, type PairSlot, type TablePairing } from '../../decisions/table-pairing.ts';
import type { CommandSnapshot, DecisionIntent } from '../../session/command.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../../session/live-decision.ts';
import { effectsPanel, effectsPanelAfter } from './effects-panel.ts';
import { voteProgress, type LiveLogPanel } from '../../presentation/live-log.ts';
import { decisionImage, seatTones, stackAliases, type LiveTableModel, type PrintedSource, type TokenNamed, type View } from '../../presentation/live-play.ts';
import { heldSeat, type BeatSpeed } from '../../presentation/live-beats.ts';
import type { TrailStep } from '../../session/read-state.ts';
import { useStackBeats } from './use-stack-beats.ts';
import { useStackDecision } from './StackDecision.tsx';
import { answersSoFar, othersChoice, pickMarks, waitingTitle } from './choosing.ts';
import { useBoardFocus, useDecisionBoard } from './board-focus.ts';
import { LIVE_HOTKEYS } from './live-hotkeys.ts';
import { formStart, liveControl, liveForm, manaSplit, splitAmounts } from './live-form.tsx';
import { LiveBar, type LiveBack, type LivePassed, type LivePrimary, type PassOffer } from './LiveBar.tsx';
import styles from './LivePlayTable.module.css';

const SETTINGS: PlaySettings = { textCards: false, activation: 'click' };
const NO_CARDS: readonly PlayCard[] = [];
/** Off-table cards to pick from open in a grid from this many. */
const GALLERY_FROM = 5;
/** Choices the row lists get a find field from this many. */
const FIND_FROM = 10;
/** Live cards are chosen through core's candidates, never selected. */
const NONE: ReadonlySet<string> = new Set();
/** Zones whose cards a small pick shows on the centred stage, beside another
 * player's revealed hand. */
const PILED: ReadonlySet<string> = new Set(['library', 'graveyard', 'exile']);
/** Zones off the table, whose cards' choices name them. */
const OFF_TABLE: ReadonlySet<string> = new Set(['library', 'graveyard', 'exile', 'command']);

/** The live game on the shared table under one top bar. Core supplies
 * every choice: the table lights exactly the candidates it offers, a click
 * on one chooses it, and the row above the hand holds the choices that name
 * nothing on the table, with confirming. Pass (Space) and the yields sit in
 * the bar. Combat declarations pair by clicking a creature, then what it
 * attacks or blocks. The host's autopilot passes by the phase stops and
 * yields the bar edits. Shapes the table cannot
 * answer by clicking (amounts, splits, sections) are forms in the bar.
 * Nothing here decides legality. */
const NO_PRINTED: ReadonlyMap<string, PrintedSource> = new Map();
const NO_TRAIL: readonly TrailStep[] = [];

/** The live stack's resolution beats: the session's committed views with
 * their events, each view's stack zone, and the speed setting. */
export interface LiveBeats {
  readonly trail: readonly TrailStep[];
  readonly stackAt: (step: TrailStep) => readonly PlayCard[] | null;
  readonly speed: BeatSpeed;
  readonly onSpeedChange: (speed: BeatSpeed) => void;
}

export function LivePlayTable({ model, view, draft, request, enabled, onIntent, status, command, stops, onStopsChange, rules = NO_RULES, onRulesChange,
  manaWarning, onManaWarningChange, moveSound = false, onMoveSoundChange, effectsAuto = true, onEffectsAutoChange, effectMarks = false, onEffectMarksChange, rows = 'auto', onRowsChange, cardMarks = true, onCardMarksChange, textCards = false, onTextCardsChange, gallery = GALLERY_DISPLAY, onGalleryChange, log, printed = NO_PRINTED, tokenSource, coin, coinSources, onCoinDone, reveal, onRevealDone, checkDraft, advise, pilot, back, menu = [], menuNote, over = null, ended = false, winner, beats, departed }: {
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
  /** The Gallery's grid or list and card size; the host keeps the choice. */
  readonly gallery?: GalleryDisplay;
  readonly onGalleryChange?: ((display: GalleryDisplay) => void) | undefined;
  /** The game's log since this page opened the table (live-log.ts). */
  readonly log: LiveLogPanel;
  /** Printed cards by oracle id, naming a decision source without an object. */
  readonly printed?: ReadonlyMap<string, PrintedSource>;
  /** The token a passed ability names as its source (live-play.ts). */
  readonly tokenSource?: (named: TokenNamed) => PlayFace | null;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: (id: number) => void;
  /** The oldest reveal not yet shown (reveal-feed.ts), its cards and source resolved. */
  readonly reveal?: (Omit<PlayReveal, 'seat' | 'player'> & { readonly player: number }) | undefined;
  readonly onRevealDone?: (id: number) => void;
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
  /** The rules ended the game (a pause or stop does not): the felt shows the
   * winner's board, none on a draw, and the stack shows empty. */
  readonly ended?: boolean;
  readonly winner?: number | undefined;
  /** Resolution beats; without them the stack snaps to each view. */
  readonly beats?: LiveBeats | undefined;
  /** A departed option's card, by its supplied last-known face or as this seat last saw it. */
  readonly departed?: ((handle: string, oracle?: string | null, name?: string) => PlayCard | undefined) | undefined;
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
  // A log line pointed at lights its objects.
  const [logLit, setLogLit] = useState<PlayEffect | null>(null);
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
  // The seat still in that follows the viewer in the engine's turn order,
  // for the felt while a turn the viewer left is still theirs.
  const liveOrder = view.live_turn_order, mine = liveOrder.indexOf(view.viewer);
  const after = (p: number) => (p - view.viewer + view.players.length) % view.players.length;
  const next = mine >= 0 ? liveOrder.length > 1 ? liveOrder[(mine + 1) % liveOrder.length] : undefined
    : [...liveOrder].sort((a, b) => after(a) - after(b))[0];
  const boardFocus = useBoardFocus({ turn: view.turn.number, active: view.turn_owner, viewer: view.viewer, out: !!model.player.out, next, ended, winner });
  const { focus, setFocus } = boardFocus;
  // A spell's object handle finds the stack card that shows it.
  const aliases = useMemo(() => stackAliases(view), [view]);
  const cardAt = (id: string) => cards.get(id) ?? cards.get(aliases.get(id) ?? '');
  const reachable = useMemo(() => clickable(model), [model]);
  // Each opponent's permanent, to its seat.
  const opponentCards = useMemo(() => {
    const board = new Map<string, string>();
    for (const seat of model.opponents ?? []) {
      const add = (card: PlayCard) => { board.set(card.id, seat.id); card.attachments?.forEach(add); };
      seat.cards.forEach(add);
    }
    return board;
  }, [model]);
  const chipNames = useMemo(() => new Map([[model.player.id ?? own, model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]),
    [model.player, model.opponents, own]);
  const labels = useMemo<Label[]>(() => [
    ...[...cards.values()].map((card) => ({ handle: card.id, name: card.face.name })),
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
  // Join the host's original-target wording to the displayed seat, just
  // as for player candidates. The deciding seat already has a local label.
  const explanation = useMemo(() => {
    const context = draft?.explanation;
    if (!context?.slots?.some(({ original }) => original?.player != null && !original.name)) return context ?? null;
    let prompt = context.prompt;
    const slots = context.slots.map((slot) => {
      const old = slot.original;
      if (old?.player == null || old.name) return slot;
      const seat = chipNames.get(seatHandle(old.player));
      if (!seat) return slot;
      if (context.slots?.length === 1) prompt = `${prompt} · was ${seat}`;
      return { ...slot, name: `${slot.name} ${seat}` };
    });
    return { ...context, prompt, slots };
  }, [draft?.explanation, chipNames]);
  // A candidate naming a spell's object (an additional cost's source) lights
  // the stack card that shows that spell.
  // Library arrangements (scry, surveil, ordering) are answered in the
  // library panel or on the stage, never by table clicks.
  const handKey = handIds.join(' ');
  const library = useMemo(() => asked ? libraryLayout(asked, (h) => !!cardAt(h), (h) => handIds.includes(h),
    (h) => { const o = view.objects.find((x) => x.handle === h); return !!o && (PILED.has(o.zone.zone) || o.zone.zone === 'hand' && o.owner !== view.viewer); }, explanation) : null,
  [asked, explanation, cards, aliases, handKey, view]);
  const pick = useMemo(() => {
    const found = asked && !library ? tablePick(asked, labels, explanation) : null;
    return found && onTableHandles(found, aliases);
  }, [asked, library, labels, explanation, aliases]);
  const pairing = useMemo(() => asked && !pick && !library ? tablePairing(asked, labels, explanation) : null, [asked, pick, library, labels, explanation]);
  // No current request (or a new one) drops the draft, pairs included.
  const identity = binding && asked && request ? JSON.stringify([bindingKey(binding), asked.candidates, asked.shape]) : '';
  const fresh = (): DraftState => ({ identity, picks: asked ? openingTableDraft(asked) : [], focus: null, armed: null, past: [] });
  const [local, setLocal] = useState<DraftState>(fresh);
  // A new decision or binding drops the draft while rendering, so a stale
  // pick can never be confirmed for one frame. A moment with no decision
  // keeps the unsent draft in memory: the identical binding brings it back.
  // A seat switch remounts the table, so it never carries over.
  const state = local.identity === identity ? local : fresh();
  if (state !== local && identity) setLocal(state);
  /** One local step of the draft; Esc takes the last one back. */
  const draftStep = (next: Partial<DraftStep>) =>
    setLocal({ ...state, ...next, past: [...state.past, { picks: state.picks, focus: state.focus, armed: state.armed }] });
  const stepBack = (): boolean => {
    const last = state.past.at(-1);
    if (!last) return false;
    setLocal({ ...state, ...last, past: state.past.slice(0, -1) });
    return true;
  };
  // The library panel's arrangement or chosen cards, and whether it is
  // set aside to show the table.
  const [shelf, setShelf] = useState<{ identity: string; placement: LibraryPlacement; chosen: readonly string[]; hidden: boolean } | null>(null);
  const shelved = library ? shelf?.identity === identity ? shelf
    : { identity, placement: library.mode === 'arrange' ? library.start : {}, chosen: [], hidden: false } : null;
  const shelfDraft = library && shelved ? library.mode === 'arrange' ? library.draft(shelved.placement) : library.draft(shelved.chosen) : null;
  // A partition's arrangement answers core's follow-up orders of its top
  // and bottom groups when their cards are exactly those groups: each group
  // once, and a refused attempt (`tried`) leaves that order to the player.
  const kept = useRef<{ staged: StagedLibrary; tried: string } | null>(null);
  // The viewer's simultaneous triggers (CR 603.3b) order with the first to
  // resolve first, from core's listed order; the answer reads bottom to
  // top, so it is the shown order reversed.
  const ordering = current && pick && pick.ordered && explanation?.direction === 'resolves_last_first' && asked?.shape.shape === 'order'
    && asked.shape.min === asked.shape.items.length && asked.shape.max === asked.shape.items.length ? pick : null;
  // Those triggers, a pick among stack objects alone and a replacement's order show on the stage.
  const stackDecision = useStackDecision({ identity, current: !!current, ordering,
    choosing: current && pick && asked?.reason.reason !== 'priority' ? pick : null, replacing: asked?.reason.reason === 'replacement',
    outcomes: !!asked?.candidates.some((c) => c.candidate === 'replacement' && c.choice.kind === 'destroy'), picks: state.picks,
    stack: model.stack?.cards ?? NO_CARDS, cardAt, printed, player: model.player.name,
    effectOracle: (effect) => view.effects?.flatMap((e) => e.handle === effect && e.effect !== 'delayed_trigger' ? [e.origin.oracle_id] : [])[0], title: explanation?.prompt ?? '',
    source: explanation?.name ?? sourceName(explanation?.source?.object ? cardAt(explanation.source.object)?.face.name : undefined) ?? null,
    onTake: take });
  const { order: stackOrder, shown: orderShown } = stackDecision;

  const picture = (image: string | null | undefined) =>
    image ? <PlayImg className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
  /** A source's image by its object, else by its printed card. */
  const thumb = (object: string | null | undefined, oracle: string | null | undefined) =>
    picture(decisionImage(object ? cardAt(object) : undefined, oracle ? printed.get(oracle) : undefined));

  function send(picks: TableDraft): boolean {
    if (!asked || !tableDraftComplete(asked, picks)) return false;
    return respond(tableAnswer(asked, picks));
  }
  /** Sends an answer to the current decision; false when nothing was sent. */
  function sendIntent(intent: DecisionIntent) {
    answeredFor.current = requestKey;
    // An answer sent while browsing makes the browse serve this decision; a pass makes it serve none.
    const pass = sendingPass.current;
    setBrowse((was) => was && { ...was, served: pass ? undefined : requestKey });
    onIntent(intent);
  }
  function respond(response: DecisionCompletion['response']): boolean {
    if (!current || !draft || !binding) return false;
    const intent = originalDecisionIntent(draft, { binding: { ...binding }, response });
    if (intent) sendIntent(intent);
    return !!intent;
  }

  // Stops, rules and yields are the player's settings; the host's autopilot
  // alone decides every automatic pass and empty declaration by them. It
  // answers inside the host, so the client meets only the decisions it
  // stopped at, held back (Ctrl, floating mana) or could not answer; its
  // status names those and what it passed.
  const [yields, setYields] = useState<readonly PriorityYield[]>([]);
  const ruleList = useMemo(() => [...rules.game, ...rules.every], [rules]);
  // Full control: Ctrl held, or chosen for this turn. A decision met under
  // it stays the player's once Ctrl is let go: the host holds back the
  // decision open when stops arrive, and the client never asks for it.
  const ctrl = useCtrlHeld();
  const [fullTurn, setFullTurn] = useState<number | null>(null);
  const full = ctrl || fullTurn === view.turn.number;
  const hostStops = hostPassStops(stops, yields, ruleList, full, rules.mutes);
  const hostKey = pilot ? JSON.stringify(hostStops) : '';
  const hostSent = useRef('');
  // The decision the last answer went to (a refusal shows only there).
  const answeredFor = useRef('');
  // Set only while a pass is sent: a pass never closes a browse.
  const sendingPass = useRef(false);
  // The request whose primary was pressed: only that press spins it.
  const pressed = useRef('');
  const requestKey = request ? `${request.player}:${request.token}` : '';
  const carried = current && asked && kept.current && kept.current.tried !== requestKey ? stagedOrder(asked, kept.current.staged) : null;
  // The stack replays each view's events (design E); the rest follows the
  // latest view. An ended game shows its final board at once: automated
  // seats can queue turns of beats after the viewer is out.
  const tones = useMemo(() => seatTones(view), [view]);
  const [moved, setMoved] = useState<Move | null>(null);
  const beat = useStackBeats({ scope, trail: beats?.trail ?? NO_TRAIL, stackAt: beats?.stackAt ?? (() => null), view, tones,
    speed: over !== null ? 'instant' : beats?.speed ?? 'instant', yours: request?.player === view.viewer ? requestKey : '', objects: model.objects,
    played: moved?.to === 'lands' ? moved.id : '' });
  const latched = useRef(new Set<string>());
  if (full && requestKey) latched.current.add(requestKey);
  // Stops changed while a decision is open govern later steps only: that
  // decision stays the player's until they answer it.
  const stopsText = JSON.stringify(stops);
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
    { tail: Promise.resolve(), seq: 0, read: null, sent: new Map() });
  const exchange = (ask: AutopilotAsk): Promise<AutopilotResult | null> => {
    if (!pilot) return Promise.resolve(null);
    const q = exchanges.current, seq = ++q.seq, control = new AbortController();
    q.read?.abort();
    q.read = ask.stops || ask.pay || ask.answer ? null : control;
    for (const y of ask.stops?.yields ?? []) if (!q.sent.has(canonical(y))) q.sent.set(canonical(y), seq);
    const run = q.tail.then(() => control.signal.aborted ? null : pilot(ask, control.signal)).catch(() => null);
    q.tail = run;
    return run.then((result) => {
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
  // A Space pressed while catching up, for that decision's key; `unseen`
  // when its bar had not shown yet.
  const [spaceHeld, setSpaceHeld] = useState<string | null>(null);
  const unseen = useRef(false);
  const hold = () => { unseen.current = catching; setSpaceHeld(requestKey); };
  const passKey = asked ? `${asked.player}:${asked.token}` : '';
  const declaration = useDraftCheck(checkDraft, binding,
    current && (pairing?.role === 'attack' || pairing?.role === 'block')
      ? { answer: 'pick', picks: state.picks.map(row => [...row]) } : null);
  // A decision the table cannot answer by clicking: the bar's form, from
  // core's defaults. Combat damage waits on the host's check of the split.
  const control = useMemo(() => asked && !pick && !pairing && !(asked.shape.shape === 'pay' && asked.shape.step.step === 'produce')
    ? liveControl(asked, labels, explanation) : null, [asked, pick, pairing, labels, explanation]);
  const [formAt, setFormAt] = useState<{ identity: string; draft: LocalDraft } | null>(null);
  const opened = useMemo(() => control && asked && formStart(control, asked), [control, asked]);
  const formDraft = control ? formAt?.identity === identity ? formAt.draft : opened : null;
  // A combination of colours split on its source, in the mana chooser's place.
  const combo = formDraft ? manaSplit(asked) : null;
  const splitAt = combo?.source ? combo : null;
  const damage = current && control && formDraft && asked?.reason.reason === 'combat_damage' ? completeDecision(asked, labels, formDraft, explanation) : null;
  const damageCheck = useDraftCheck(checkDraft, binding, damage?.answer === 'distribute' ? damage : null);
  // A split whose amounts each name their own card or player (combat damage,
  // divided damage or counters) steps each card's amount on that card; the
  // bar keeps the players' amounts, the prompt, what is left and Confirm.
  const splitOn = (() => {
    const shape = asked?.shape;
    if (!asked || control?.kind !== 'quantities' || !formDraft || !shape) return null;
    const recipients = shape.shape === 'distribute' ? shape.buckets.map((bucket) => bucket.candidate)
      : shape.shape === 'combat_distribute' ? shape.groups.flatMap((group) => group.recipients) : null;
    if (!recipients) return null;
    const at = new Map<string, number>(), inPlace = new Set<string>();
    for (const [i, index] of recipients.entries()) {
      const c = asked.candidates[index];
      if (c?.candidate === 'player') continue;
      const handle = c?.candidate === 'object' && cardAt(c.object) ? c.object : null;
      if (!handle || at.has(handle)) return null;
      at.set(handle, i);
      inPlace.add(control.fields[i]!.id);
    }
    return at.size ? { at, inPlace, control, amounts: splitAmounts(asked, control, formDraft) } : null;
  })();
  const splitStep = (id: string) => {
    const i = splitOn?.at.get(id);
    if (!splitOn || i === undefined) return null;
    const field = splitOn.control.fields[i]!, step = splitOn.amounts.steps[i]!, value = splitOn.amounts.value(field.id);
    return { field, step, value, up: current && step.up && (step.max === null || value < BigInt(step.max)), down: current && value > BigInt(step.min) };
  };
  const stepSplit = (id: string, delta: 1 | -1) => {
    const at = splitStep(id);
    if (at && (delta > 0 ? at.up : at.down)) setFormAt({ identity, draft: at.step.to(String(at.value + BigInt(delta))) });
  };
  // When every card amount lives on one board, that board shows once per
  // decision; the viewer may look elsewhere after. Mixed boards keep the chips.
  const splitBoards = splitOn && current ? new Set([...splitOn.at.keys()].map((id) => opponentCards.get(id) ?? null)) : null;
  const splitBoard = splitBoards?.size === 1 ? [...splitBoards][0]! : undefined;
  // So does a pick whose every candidate sits on one other seat's board, such
  // as a set kept for that player; the table comes back to the viewer's own
  // board when the decision moves on, unless they looked elsewhere.
  const pickBoards = current && pick && asked?.reason.reason !== 'priority'
    ? new Set(pick.options.map((option) => (option.handle ? opponentCards.get(option.handle) : undefined) ?? null)) : null;
  const pickBoard = pickBoards?.size === 1 ? [...pickBoards][0] : null;
  useDecisionBoard(identity, splitBoard, pickBoard, !current && request?.player !== view.viewer, boardFocus);
  // A pick with nothing to choose has one answer, none: the client gives it
  // once and shows no step. Core still asks every seat about opening-hand
  // actions (CR 103.6) so no seat learns who holds one.
  const forced = !hostPass && !!request && request.player === view.viewer && nothingToChoose(request);
  const inFlight = command.phase === 'sending' || command.phase === 'unresolved';
  const step = forced ? autoPassStep(requestKey, sent.current,
    { ready: command.phase === 'ready' && current && passKey === requestKey, settled: inFlight ? null : command.disposition }) : null;
  const forcing = forced && step !== 'player';
  const passing = !!hostPass && askState !== 'player';
  const skipping = passing && hostPass.why.kind === 'declare';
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
  const revealNotice = reveal && onRevealDone ? { reveal: { ...reveal, seat: seatHandle(reveal.player), player: seatName(reveal.player) }, onDone: onRevealDone } : null;
  const topEntry = view.stack.at(-1);
  const topId = stackIds.at(-1) ?? null;
  const topCard = topId ? cardAt(topId) : undefined;
  const topSource = sourceName(topCard?.face.name);
  const passes = { label: passLabel(topCard?.face.name, topCard?.onStack?.copy),
    twin: Boolean(topSource) && stackIds.slice(0, -1).some((id) => id && sourceName(cardAt(id)?.face.name) === topSource) };
  const topOracle = topEntry ? topEntry.triggered?.oracle_id ?? topEntry.ability?.oracle_id
    ?? view.objects.find((o) => o.handle === topEntry.spell)?.oracle_id ?? null : null;
  // The host's trigger key per stack entry, while its stack is this one.
  const stackKeys = pilotStatus && pilotStatus.stack.length === stackIds.length
    && pilotStatus.stack.every((entry, i) => (entry.id ?? null) === stackIds[i]) ? pilotStatus.stack.map((entry) => entry.key ?? null) : null;
  const topKey = stackKeys?.at(-1) ?? null;
  /** A trigger's name for its rule: the rule's label, or its source card or token. */
  const ruleName = (key: TriggerKey, card: PlayCard | undefined, token?: string) => key.origin === 'rule' ? key.label
    : printed.get(key.oracle)?.name ?? sourceName(card?.face.name) ?? token ?? 'Trigger';
  const [warning, setWarning] = useState<{ key: string; go: () => void } | null>(null);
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
  // Floating mana: the host passes only when asked, so the warning comes first.
  const floatWarn = () => manaWarning && !view.stack.length;
  /** Mana the player would lose as this step ends (core's `emptying_mana`). */
  const emptying = () => Object.keys(view.players.find((p) => p.player === view.viewer)?.emptying_mana ?? {}).length > 0;
  useEffect(() => {
    if (!hostPass || !request || askState || inFlight || move) return;
    const token = request.token, key = requestKey;
    if (hostPass.floating && floatWarn()) { if (current && !warn) setWarning({ key, go: () => answerBy(token, key) }); return; }
    answerBy(token, key);
  });
  /** Passes the open decision for the player, warning first about floating mana. */
  const passNow = (confirmed = false) => {
    if (passIndex === null) return;
    if (!confirmed && floatWarn() && emptying()) {
      if (!warn) setWarning({ key: passKey, go: () => passNow(true) });
      return;
    }
    sendingPass.current = true;
    const passed = send([[passIndex]]);
    sendingPass.current = false;
    if (passed && asked) setMoved({ token: asked.token, to: 'pass', id: '' });
  };
  useEffect(() => {
    if (step !== 'send' || !asked || passKey !== requestKey || sent.current.has(passKey)) return;
    sent.current.add(passKey);
    sendingPass.current = true;
    respond(tableAnswer(asked, emptyTableDraft(asked)));
    sendingPass.current = false;
  });
  const saveRule = (rule: PassRule, keep: 'game' | 'every') => onRulesChange?.({
    ...rules, every: keep === 'every' ? putRule(rules.every, rule) : dropRule(rules.every, rule.key),
    game: keep === 'game' ? putRule(rules.game, rule) : dropRule(rules.game, rule.key),
  });
  const removeRule = (key: TriggerKey) => onRulesChange?.({ ...rules, every: dropRule(rules.every, key), game: dropRule(rules.game, key) });
  // Taking a yield passes this decision now, even at a forced stop (the
  // valve, Ctrl, Full control, cleanup); only later forced stops interrupt it.
  const takeYield = (y: PriorityYield) => {
    const next = addYield(yields, { ...y, at: asked?.token ?? null });
    setYields(next);
    if (!asked || passKey !== requestKey || command.phase !== 'ready') return;
    if (!pilot) { passNow(); return; }
    const token = asked.token, key = passKey, stopsNow = hostPassStops(stops, next, ruleList, full, rules.mutes);
    if (floatWarn() && emptying()) { if (!warn) setWarning({ key, go: () => answerBy(token, key, stopsNow) }); return; }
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
      media: thumb(topId, topOracle),
      onSelect: () => saveRule({ key: topKey, name: ruleName(topKey, topCard), whose: 'anyone', stopIfTargeted: true }, 'game') } as const] : []),
    ...(fullTurn !== view.turn.number ? [{ id: 'full', group: 'full', label: 'Full control this turn', key: 'F', onSelect: () => setFullTurn(view.turn.number) } as const] : []),
  ];
  // A stack object's own menu (its ⋯ or right-click): pass until it leaves,
  // and Always pass for a trigger that can be keyed.
  const [stackMenu, setStackMenu] = useState<{ readonly id: string; readonly anchor: HTMLElement; readonly draft: RuleDraft } | null>(null);
  const stackEnter = useRef<'first' | 'last' | null>(null);
  const stackEntry = (id: string) => view.stack.find((e) => (e.handle ?? e.spell) === id);
  const stackKey = (id: string) => stackKeys?.[stackIds.indexOf(id)] ?? null;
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
        onSelect: () => takeYield({ kind: 'object', id, name: sourceName(card?.face.name) ?? 'This object', covers: stackIds }) } as const] : []),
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
  const production = explanation?.production;
  const payStack = asked && !production ? paymentStack(asked, view) : null;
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
  const [note, setNote] = useState<{ readonly stack: string; readonly resolving: boolean; readonly text: string } | null>(null);
  const runState = run ? autoPayState(run, request, view) : null;
  const running = runState === 'running' ? run : null;
  // New stops replace the host's auto-pay, so they wait for it to end.
  useEffect(() => {
    if (!pilot || running || hostSent.current === hostKey) return;
    hostSent.current = hostKey;
    void exchange({ stops: hostStops }).then((result) => { if (!result) stopsFailed(hostKey); });
  }, [hostKey, !!running, resend]);
  const stopRun = (from: AutoPayRun, text: string) => { setRun((now) => now === from ? null : now); setNote({ stack: from.stack, resolving: from.resolving, text }); };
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
    .map(p => step.hybrid?.length ? { ...p, plan: { ...p.plan, hybrid: step.hybrid } } : p) ?? []);
  // Null means the untouched, dotted suggestion. The first manual pick
  // replaces it. Even an empty edit inhibits automatic payment.
  // `half`: the production chosen on the card whose hybrid halves the player picks next.
  const [edit, setEdit] = useState<{ key: string; picks: Production[] | null; chooser: string | null; from?: string; half?: Production } | null>(null);
  // Lands staged by hand stay staged across a tap reservation's new decision,
  // less any source the reservation took.
  const carryKey = payStack && produce ? `taps:${payStack}:${payResolving}` : null;
  if (edit?.from && identity && identity !== edit.from)
    setEdit(edit.key === carryKey ? { key: identity, picks: edit.picks?.filter(p => available.has(p.plan.source)) ?? null, chooser: null } : null);
  const edited = edit?.key === identity || (!!carryKey && edit?.key === carryKey) ? edit : null;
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
  for (const { candidate, pay } of useFill && !running ? staging?.taps ?? [] : []) {
    const id = objectAt(candidate);
    if (id && pay && !tapReserved.has(id)) {
      tapSuggest.set(id, [...tapSuggest.get(id) ?? [], pay.symbol === 'generic' ? '1' : pay.symbol.color]);
      tapVia.set(id, pay.via);
    }
  }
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
    const held = tapReserved.get(id), payer = tapPayers.get(id);
    if (held) reserveTaps(produce.tapped.filter(p => p !== held));
    else if (payer) reserveTaps([...produce.tapped, { candidate: payer.candidate }]);
  };
  // A source with mana abilities keeps its click for mana; tapping it for
  // the cost is in its menu.
  const tapsOnClick = (id: string) => tapPayers.has(id) && !available.has(id);
  const payer = produce?.tap_payers[0];
  const alternative = payer ? explanation?.candidates?.[payer.candidate]?.verb : explanation?.submit;
  const insufficient = hint === 'insufficient' && !paid?.covered && !suggested.length;
  // With nothing staged, Undo takes back the last tap reserved, then the
  // cost announcement (CR 601.2b).
  const undo = manual.length ? () => stage(manual.slice(0, -1))
    : produce?.tapped.length ? () => reserveTaps(produce.tapped.slice(0, -1))
    : asked?.back ? () => respond({ answer: 'back' }) : null;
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
    void exchange({ stops: hostStops, pay: { revision, token: next.token, ...(explicit && { plan: [...next.plan], taps: next.taps }) } }).then(
      (result) => { if (!result) stopRun(next, 'Host unavailable'); else if (!result.paying) stopRun(next, 'Payment stopped'); });
  };
  const attempted = useRef('');
  useEffect(() => {
    if (equivalent && !run && ready && asked && attempted.current !== identity) {
      attempted.current = identity;
      runPlan({ stack: payStack!, resolving: payResolving, token: asked.token, plan: [], taps: [] }, false);
    }
  });
  // Without a stack entry the server accepts one activation per decision.
  const commit = (p: Production) => stage(payStack && pilot ? [...manual, p] : [p]);
  // CR 107.4e: a production stages once each hybrid symbol has its half;
  // until then the card asks for the next one.
  const commitHalves = (p: Production) => {
    const next = announce(p);
    if (next.ask) setEdit((e) => ({ key: identity, picks: e?.key === identity ? e.picks : null, chooser: p.plan.source, half: next.p }));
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
  // The pile browsed in the Gallery, whether it shows or the table does, and
  // the decision answered from it: once that moves on, the browse closes.
  const [browse, setBrowse] = useState<{ pile: string; open: boolean; served?: string | undefined } | null>(null);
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
      choices.push({ mana, label: mana.length ? '' : o.label, choose: () => take([o]) });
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
    if (pilot && payStack) {
      const proposal = useFill && answered ? staging : null;
      runPlan({ stack: payStack, resolving: payResolving, token: asked.token,
        plan: [...stagedPlan, ...(proposal?.fill ?? [])], taps: proposal?.taps ?? [] }, true);
    } else {
      // Standalone mana abilities and off-stack costs have no autopilot
      // anchor. Confirm the atomic activation for the offered source.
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
  const manualRoute = !payStack || !pilot || !advise || readNow === 'failed' || !asked?.cancel;
  const continuing = (!payer || !!plan.length) && !insufficient && !paid?.covered && !paid?.funding && !chooser &&
    (plan.length ? (answered || !advise) && (manualRoute || offeredAdvice?.advice.kind === 'none' || plan.some(p => !p.mana.length))
      : manualRoute);
  const finishing = !!alternative && !!explanation?.submit && !manual.length && !chooser;
  const proceed = finishing || continuing || !!alternative;
  // Pay, Auto and Space wait for core's answer on the staged plan.
  const payable = answered && !!paid?.covered && !chooser;
  const paySpace = ready && produce && !production && payable ? pay : null;
  const staged = running ? plan : manual;
  const tapKey = JSON.stringify(staged.map(p => p.plan.source));
  const attention = note && note.stack === payStack && note.resolving === payResolving ? note.text : null;
  // Esc takes back one local step: a staged source, a pick, a pair, an
  // open card. Open menus, dialogs and viewers close first, and with nothing
  // to take back it does nothing: only Cancel cancels the action.
  useEffect(() => {
    if (!current || running || choices.length) return;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.altKey || document.querySelector('dialog[open], [popover]:popover-open:not([data-play-peek]), [data-play-overlay]')) return;
      const typing = (e.target as Element | null)?.closest?.('input, textarea, [contenteditable]');
      if (e.key === 'Escape') { if (!typing && (produce ? undo && (undo(), true) : stepBack())) e.preventDefault(); }
      else if (produce && undo && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' &&
        !typing) { e.preventDefault(); undo(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  // A land played, a spell cast or a pass shows its result from the click
  // until core's next decision; a refused answer drops it.
  const move = moved && request?.token === moved.token && !refused ? moved : null;
  const moveFor = (option: TableOption) => {
    const c = asked?.candidates[option.index];
    const to = c?.candidate === 'action' ? MOVES[c.action.action] : undefined;
    if (asked && to && (to === 'pass' || (option.handle && handIds.includes(option.handle)))) setMoved({ token: asked.token, to, id: option.handle ?? '' });
  };

  /** A click offering these options: one completes a single pick; otherwise
   * the draft takes the next pick core allows, or gives one back. */
  function take(options: readonly TableOption[]) {
    if (!asked || !pick) return;
    // In the Gallery a single pick is drafted too, and confirmed.
    if ((pick.single && !galleryOn) || openingAction) { if (options.length === 1 && send([[options[0]!.index]])) moveFor(options[0]!); return; }
    // A single pick in the Gallery: another card takes the slot, the same one gives it back.
    const next = chooseTablePick(asked, state.picks, options, pick.single ? 0 : targetSlots(asked, explanation) ? state.armed : null);
    if (next) draftStep({ picks: next, focus: null, armed: null });
  }
  // Whether `take` would change the answer: a held pick stays lit as chosen;
  // otherwise core's bounds, such as a slot at its max, must leave it room.
  const takes = (options: readonly TableOption[]) => !asked || !pick || pick.single || openingAction
    || options.some((option) => state.picks[option.slot]?.includes(option.index))
    || chooseTablePick(asked, state.picks, options, targetSlots(asked, explanation) ? state.armed : null) !== null;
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
  const setPairs = (picks: TableDraft | null) => { if (picks) draftStep({ picks, armed: null }); };
  // A hand card dropped on your board plays it when core offers exactly one
  // way to; otherwise its menu opens there with every offer.
  const playing = current && !!pick && asked?.reason.reason === 'priority';
  const handDrop = (ids: readonly string[], place: PlayPlace) =>
    playing && ids.length === 1 && handIds.includes(ids[0]!) && place.zone === 'battlefield' && !place.seat && !place.card && offered(ids[0]!).length > 0;
  // A whole stack dropped on a seat asks how many of it attack.
  const [splitting, setSplitting] = useState<{ ids: readonly string[]; seat: string; identity: string } | null>(null);
  if (browse?.served && browse.served !== requestKey) setBrowse(null);
  // A browsed pile belongs to the board it was opened on.
  useEffect(() => setBrowse(null), [focus]);
  // The decision whose Gallery is set aside to show the table, and the row's find text.
  const [galleryAway, setGalleryAway] = useState<string | null>(null);
  const [found, setFound] = useState({ key: '', text: '' });
  const [keysOpen, setKeysOpen] = useState(false);
  const [alternate, setAlternate] = useState(false);
  // The open Gallery's tile copies, by member (set below, read by the adapter).
  const tileCopies = useRef<ReadonlyMap<string, readonly string[]>>(new Map());
  const adapter = useMemo((): PlayAdapter => ({
    canAct: (seat) => seat === own,
    // Live cards move only by core's answers: no manual edit.
    activate: () => true,
    menu: ({ id, ids, group }) => {
      // Right-click lists what core offers on the card, as its hover list
      // does: the playtester's card menu, limited to the legal choices.
      if (!declaring) {
        if (running) return [];
        if (sources) return current && !insufficient ? [
          ...available.has(id) ? [{ id: 'mana', label: 'Choose mana', onSelect: () => chooseSource(id, true) }] : [],
          ...tapPayers.has(id) ? [{ id: 'tap', label: tapReserved.has(id) ? `Undo ${tapVerb(id)}` : tapVerb(id), onSelect: () => tapFor(id) }] : [],
          // A stack's face is a free copy; a reserved copy under it is taken back here.
          ...((held) => held && !tapReserved.has(id) ? [{ id: 'untap', label: `Undo ${alternative ?? 'tap'}`, onSelect: () => tapFor(held) }] : [])(group.find((g) => tapReserved.has(g))),
        ] : [];
        if (!current || !pick || !asked) return [];
        const here = [...new Map(offered(id).map((option) => [option.index, option])).values()];
        return [...here.map((option): PlayMenuItem => {
          const picked = state.picks[option.slot]?.includes(option.index) ?? false;
          return { id: `offer:${option.index}`, label: option.label, ...(picked ? { detail: 'Chosen' } : {}),
            ...(option.detail && option.detail !== option.object ? { title: option.detail } : {}), disabled: !takes([option]), onSelect: () => take([option]) };
        }), ...verdict && onRulesChange ? muteItems(here, pilotStatus?.abilities ?? [], rules.mutes,
          (key) => printed.get(key.oracle)?.name ?? sourceName(cardAt(id)?.face.name) ?? 'Ability', (mutes) => onRulesChange({ ...rules, mutes })) : []];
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
    openPile: (id) => { if (pileCards.has(id)) setBrowse((was) => was?.pile === id && was.open ? null : { pile: id, open: true }); },
    amount: (id) => {
      const at = splitStep(id);
      return at && { value: String(at.value), label: `${splitOn!.control.title}: ${at.field.label}`, up: at.up, down: at.down };
    },
    stepAmount: stepSplit,
    candidate: (id) => {
      // The hand's Play offer must not split the preview out of its land stack.
      if (move?.to === 'lands' && move.id === id) return null;
      if (splitOn) return splitOn.at.has(id) ? { label: splitOn.control.title } : null;
      if (current && pairing && asked) return pairCandidate(pairing, asked, state, id);
      if (sources) {
        if (!insufficient && tapsOnClick(id)) return tapReserved.has(id)
          ? { label: `Undo ${tapVerb(id)}`, grouped: true, quiet: true, picked: true }
          : { label: tapVerb(id), grouped: true, ...(tapSuggest.has(id) && { suggest: tapSuggest.get(id)! }) };
        if (insufficient || !available.has(id)) return null;
        const committed = staged.find(p => p.plan.source === id);
        if (committed) return { label: `Undo ${nameOf(id)} ${committed.mana.join(' ')}`, grouped: true, quiet: true, output: committed.mana, locked: !!committed.effect };
        const suggested = fill.find(p => p.plan.source === id);
        const suggest = [...suggested?.mana ?? [], ...tapSuggest.get(id) ?? []];
        return { label: 'Activate mana ability', grouped: true, ...(suggest.length > 0 && { suggest }), ...(suggested && { locked: !!suggested.effect }) };
      }
      if (follow === id) return { label: 'Choose mana', grouped: true };
      if (!current || !pick || ordering) return null;
      const here = offered(id);
      if (!here.length) return null;
      const picked = here.some((option) => state.picks[option.slot]?.includes(option.index));
      // One pick from a Gallery tile's copies: the picked copy alone answers, so the tile gives it back.
      if (pick.single && !picked && (tileCopies.current.get(id) ?? []).some((copy) => copy !== id && offered(copy).some((o) => state.picks[o.slot]?.includes(o.index)))) return null;
      // No slot can take it and it holds no pick: unlit until a pick is removed.
      if (!takes(here)) return null;
      const verbs = [...new Set(here.map((option) => option.verb))];
      // An ordered card shows its place in the order.
      const places = pick.ordered ? here.flatMap((option) => { const at = state.picks[0]?.indexOf(option.index) ?? -1; return at < 0 ? [] : [at + 1]; }) : [];
      // Each distinct candidate on this handle is one choice; a slot repeat is not.
      const count = new Set(here.map((option) => option.index)).size;
      // A mana-only source stays clickable but unlit; the preview lists each action.
      const { quiet, offers } = cardOffers(asked!, here);
      const verb = verbs.length === 1 ? verbs[0]! : `${here.length} choices`;
      // A seat's chip says core's action, not the target slot's name.
      const actions = [...new Set(here.map((option) => option.action))];
      const action = verbs.length === 1 && actions.length === 1 ? actions[0] : undefined;
      return { label: places.length ? `${verb} ${places.join(', ')}` : verb, picked, ...(action ? { short: action } : {}),
        ...(count > 1 ? { count } : {}), ...(payment && pick.single ? { grouped: true } : {}), ...(quiet ? { quiet } : {}), ...(offers.length ? { offers: offers.map(({ label, mana }) => ({ label, quiet: mana })) } : {}) };
    },
    choose: (id) => {
      if (running) return;
      // A click adds one, as + does.
      if (splitOn) { stepSplit(id, 1); return; }
      if (current && pairing && asked) {
        const next = pairChoose(pairing, asked, state, id);
        if (next) draftStep(next);
        return;
      }
      if (sources) { if (tapsOnClick(id)) tapFor(id); else chooseSource(id); return; }
      if (follow === id) { setEdit(null); return; }
      if (!current || !pick || !asked) return;
      const here = offered(id);
      // Several candidates on one card (two costs of one spell, two
      // triggers of one object) each stay selectable by index from the bar.
      // In an open panel of the viewer's own zone they open in the card's
      // menu, at the card, and the panel's bar stays.
      if (new Set(here.map((option) => option.index)).size > 1) {
        if (browse && model.piles.some((pile) => pile.id === browse.pile) && pileCards.get(browse.pile)?.some((card) => card.id === id)) return 'menu';
        draftStep({ focus: id });
        return;
      }
      take(here);
    },
  }), [own, current, pick, pairing, declaring, asked, state, draft, binding, sources, running, advised, payment, edited, follow, view, canYield, rules, onRulesChange, verdict, pilotStatus, printed, handIds.join(' '), pileCards, browse, model.piles, formDraft]);

  const media = (option: Option | TableOption) => option.color
    ? <PlayManaSymbol symbol={option.color} /> : thumb(option.object, option.oracle);
  // Each card in another seat's graveyard or exile by its owner's colour.
  const pileOwner = useMemo(() => new Map((model.opponents ?? []).flatMap((seat) =>
    (seat.piles ?? []).flatMap((pile) => (pile.ids ?? []).map((id) => [id, seat.tone ?? 1] as const)))), [model.opponents]);
  const holder = (option: Option) => option.object ? chipNames.get(opponentCards.get(option.object) ?? model.player.id ?? own) ?? null : null;
  const stepNote = step === 'player' ? 'Auto-pass not accepted' : null;
  // A refused answer says so in the bar's prompt slot; a stale one closes it.
  // Only a refusal of an answer to this decision; a later decision starts clean.
  const refusal = command.phase === 'ready' && answeredFor.current === requestKey ? commandMessage(command, true, true) : null;
  // Cards off the table to pick from, such as a searched library: from
  // GALLERY_FROM they open in the Gallery, every candidate card core shows
  // there, those no slot allows dimmed. Priority's off-table plays
  // (flashback, escape) stay in the row.
  useEffect(() => {
    if (!current || !asked) return;
    if (carried) {
      const group = asked.reason.reason === 'order_library_top' ? 'top' : 'bottom';
      kept.current = { staged: { ...kept.current!.staged, [group]: [] }, tried: requestKey };
      respond(carried);
    } else if (asked.reason.reason !== 'library_partition' && kept.current?.tried !== requestKey) kept.current = null;
  });
  /** Sends the panel's answer, or a stage's lone card's placement. */
  function libraryDone(placement?: LibraryPlacement) {
    if (!library || !shelved || !shelfDraft) return;
    const arranged = placement ?? (library.mode === 'arrange' ? shelved.placement : null);
    const staged = library.mode === 'arrange' && arranged ? library.staged(arranged) : null;
    kept.current = staged && { staged, tried: '' };
    if (!send(library.mode === 'arrange' && arranged ? library.draft(arranged) : shelfDraft)) kept.current = null;
  }
  // Scry, surveil, orders and a few looked-at cards show on the centred
  // stage, titled by count or by core's prompt; the table, set aside, keeps the draft.
  // Answered, it closes: the draft outlives its decision while another player acts.
  const stageAs = library?.stage && shelved && request ? library.stage : null;
  const onStage = stageAs && library;
  const stageTitle = stageAs ? stageAs.title ?? (explanation && askedPrompt(request!, explanation)) ?? '' : '';
  // Where the pile not chosen goes, under the question.
  const stageDetail = onStage && onStage.piles && explanation ? detailNote(explanation) : null;
  // A lone card whose every row has a move takes it straight from the bar.
  const lone = onStage?.mode === 'arrange' && onStage.rows.length > 1 && onStage.rows.every((row) => row.put)
    ? onStage.rows.flatMap((row) => shelved!.placement[row.id] ?? []) : [];
  const toggleStage = () => { if (shelved) setShelf({ ...shelved, hidden: !shelved.hidden }); };
  const stageSource = onStage ? explanation?.name ?? sourceName(explanation?.source?.object ? cardAt(explanation.source.object)?.face.name : undefined) ?? null : null;
  const allPiles = useMemo(() => [...model.piles, ...(model.opponents ?? []).flatMap((seat) => seat.piles ?? [])], [model]);
  const pileTitle = (pile: PlayPile) => pile.seat ? `${chipNames.get(pile.seat) ?? 'Seat'}, ${pile.label}` : pile.label;
  const browsed = browse ? allPiles.find((pile) => pile.id === browse.pile) ?? null : null;
  const galleryIds = useMemo(() => {
    if (!pick || !asked || !request || asked.reason.reason === 'priority' || passing || forcing || pairing || sources || running) return [];
    const seen = new Set<string>();
    for (const c of asked.candidates) {
      const id = c.candidate === 'object' ? aliases.get(c.object) ?? c.object : null;
      if (id && !reachable.has(id) && cardAt(id)) seen.add(id);
    }
    return [...seen];
  }, [pick, asked, request, passing, forcing, pairing, sources, running, aliases, reachable, cards]);
  // Core's identical search candidates (one oracle card and face) show as
  // one tile ×N, the group's first; a pick takes any copy.
  const galleryGroups = useMemo(() => {
    const groups = new Map<string, string[]>();
    for (const [i, c] of asked?.candidates.entries() ?? []) {
      const set = explanation?.candidates?.[i]?.group, first = asked!.candidates[set?.first ?? -1];
      if (!set || c.candidate !== 'object' || first?.candidate !== 'object') continue;
      const tile = aliases.get(first.object) ?? first.object, id = aliases.get(c.object) ?? c.object;
      const members = groups.get(tile) ?? [];
      if (id !== tile) members.push(id);
      groups.set(tile, members);
    }
    return new Map([...groups].map(([tile, members]) => [tile, [...members, tile]]));
  }, [asked, explanation, aliases]);
  const galleryCopies = useMemo(() => new Map([...galleryGroups.values()].flatMap((ids) => ids.map((id) => [id, ids] as const))), [galleryGroups]);
  // A search, or five or more off-table candidates. The candidates' zone when
  // they share one: a searched library shows every card core lets the viewer
  // see in it, those it does not offer dimmed; a public pile in its own
  // order. Named by the zone and its owner.
  const searching = asked?.reason.reason === 'search_library';
  const galleryShown = useMemo(() => {
    if (!galleryIds.length || (!searching && galleryIds.length < GALLERY_FROM)) return null;
    const homeOf = (o: View['objects'][number]) => o.owner === view.viewer ? o.zone.zone : `${seatHandle(o.owner)}:${o.zone.zone}`;
    const homes = new Set(galleryIds.map((id) => { const o = view.objects.find((x) => x.handle === id); return o ? homeOf(o) : ''; }));
    const home = homes.size === 1 ? [...homes][0]! : '';
    const pile = home ? allPiles.find((p) => p.id === home) : undefined;
    const shown = !pile ? galleryIds.map((id) => cardAt(id)!)
      // A library's browse list holds backs; a decision shows core's objects.
      : (home.endsWith('library') ? undefined : pileCards.get(home)) ?? view.objects.flatMap((o) => homeOf(o) === home && cardAt(o.handle) ? [cardAt(o.handle)!] : []);
    const tucked = new Set([...galleryGroups.values()].flatMap((ids) => ids.slice(0, -1)));
    return { title: pile ? pileTitle(pile) : 'Cards', noun: pile ? pile.label.toLowerCase() : 'cards', origin: pile?.id ?? null,
      cards: tucked.size ? shown.filter((card) => !tucked.has(card.id)) : shown };
  }, [galleryIds, galleryGroups, searching, pileCards, view, chipNames, cards]);
  const galleryOn = !!galleryShown;
  tileCopies.current = galleryOn ? galleryCopies : new Map();
  const galleryOpen = galleryOn && galleryAway !== requestKey;
  const eligible = useMemo(() => new Set(pick?.options.flatMap((option) => option.handle ? [aliases.get(option.handle) ?? option.handle] : []) ?? []), [pick, aliases]);
  const toggleGallery = () => setGalleryAway(galleryOpen ? requestKey : null);
  // The decision's Gallery stays mounted, hidden, under a browsed pile: Close
  // finds its search, filters and scroll as they were.
  const decisionGallery = galleryShown && !onStage ? <div key="decision" className={styles.held} data-held={browsed ? '' : undefined} inert={!!browsed}>
    <Gallery key={requestKey} title={galleryShown.title} detail={explanation?.detail} cards={galleryShown.cards} zone={galleryShown.origin?.split(':').at(-1) ?? 'pick'}
      eligible={eligible} groups={galleryGroups} display={gallery} onDisplay={onGalleryChange ?? (() => {})} onView={() => setGalleryAway(requestKey)} /></div> : null;
  // Whether core admits declaring nothing, read while the draft was empty:
  // "No attacks" is enabled from open and disabled only once core says no.
  const [noneOk, setNoneOk] = useState<{ identity: string; ok: boolean } | null>(null);
  if (declaring && state.picks.every((slot) => !slot.length) && !declaration.pending && declaration.result
    && (noneOk?.identity !== identity || noneOk.ok !== declaration.result.admissible)) setNoneOk({ identity, ok: declaration.result.admissible });
  const words = explanation && { name: explanation.name, prompt: asked && !galleryOpen ? askedPrompt(asked, explanation) : explanation.prompt,
    about: explanation.detail ?? explanation.instruction?.text ?? explanation.source?.text ?? null };
  const answers = answersSoFar(view, chipNames);
  const ownRow: Row | null = (() => {
    // Browsing a pile: the decision's row returns as it was on Close.
    const browsedCount = browsed ? pileCards.get(browsed.id)?.length ?? 0 : 0;
    if (browse && browsed) return { name: 'Browsing', progress: `${browsedCount} card${browsedCount === 1 ? '' : 's'}`, prompt: pileTitle(browsed),
      options: [galleryToggle(browsed.label.toLowerCase(), browse.open, () => setBrowse({ ...browse, open: !browse.open }))],
      commits: [{ id: 'close', label: 'Close', onSelect: () => setBrowse(null) }], primary: 'close', busy: false, layout: 'browse' };
    // While catching up, a payment's row stays, busy, so its buttons hold still.
    if (!request || !asked || !draft || !binding || passing || forcing || (catching && !sources)) return setupRow();
    if (!explanation || !words) return null;
    const ballots = asked.reason.reason === 'choose_value' && asked.reason.kind === 'vote' ? voteProgress(view, chipNames) : null;
    if (produce && !production) return null;
    if (follow) return { ...words, name: nameOf(follow), options: [], commits: [], busy: !current };
    if (orderAt) return { ...words, options: [], commits: [], busy: !current };
    if (pairing) return pairRow();
    if (onStage && stageAs && shelved && shelfDraft) {
      const view = { id: 'view', label: shelved.hidden ? 'Show cards' : 'View table', onSelect: toggleStage };
      // One card: a move per row, each sent at once, the first row primary.
      const rows = onStage.mode === 'arrange' ? onStage.rows : [];
      const moves = lone.length === 1 ? rows.map((row) => ({ id: `put:${row.id}`, label: row.put ?? row.short, disabled: !current || !!carried,
        onSelect: () => libraryDone(Object.fromEntries(rows.map((to) => [to.id, to === row ? lone : []]))) })) : null;
      // A counted stage ("Scry 3") names its source and commits with Confirm:
      // core's submit there names the move ("Bottom"), which each card's pick
      // already shows. Otherwise core's prompt, on the stage, leaves the bar
      // the card's name and core's own submit word.
      const counted = stageAs.title !== null;
      // Piles keep the split's own actions: Clear, core's empty pile, and its commit.
      if (onStage.mode === 'arrange' && onStage.piles) {
        const first = shelved.placement.pile1 ?? [], none = !current || !!carried;
        return { ...words, prompt: null, progress: stepProgress(asked, explanation.progress, null), busy: none, primary: 'done', options: [view], commits: [
          { id: 'clear', label: 'Clear', disabled: none || !first.length, onSelect: () => setShelf({ ...shelved, placement: onStage.start }) },
          ...(explanation.empty ? [{ id: 'none', label: explanation.empty, disabled: none, onSelect: () => libraryDone(onStage.start) }] : []),
          { id: 'done', label: explanation.submit ?? 'Confirm', disabled: none || !first.length || !tableDraftComplete(asked, shelfDraft), onSelect: () => libraryDone() }] };
      }
      return { ...words, ...counted ? { name: stageAs.title, prompt: stageSource } : { prompt: null },
        progress: stepProgress(asked, explanation.progress, moves ? null : onStage.mode === 'arrange' ? onStage.progress(shelved.placement) : onStage.progress(shelved.chosen)), busy: !current || !!carried,
        primary: moves ? moves[0]!.id : 'done', options: [view],
        commits: moves ?? [{ id: 'done', ...counted ? { label: 'Confirm' } : libraryLabel(explanation.submit, explanation.empty, shelfDraft.every((slot) => !slot.length)), disabled: !current || !tableDraftComplete(asked, shelfDraft) || !!carried, onSelect: () => libraryDone() }] };
    }
    if (halvesPick) return { ...words, options: [], commits: [], busy: true };
    if (asked.shape.shape === 'pay') return payRow();
    if (pick && asked.reason.reason === 'opening_hand') return openingRow(asked.reason, pick);
    if (pick && openingAction) return openingActionRow(pick);
    if (orderShown) return { ...words, prompt: null, options: stackDecision.view ? [stackDecision.view] : [], busy: !current, primary: 'confirm',
      commits: [{ id: 'confirm', label: explanation.submit!, disabled: !current, onSelect: () => send([[...orderShown].reverse()]) }] };
    if (!pick) return formRow();
    const focusId = state.focus;
    const focused = focusId ? offered(focusId) : null;
    const picked = (option: TableOption) => state.picks[option.slot]?.includes(option.index) ?? false;
    // Outcomes core proves unpayable stay in place, greyed (CR 601.2b).
    const short = asked.mana_hint?.kind === 'cost_outcomes' ? asked.mana_hint.short : [];
    // Every outcome short (mana or life): the cast cannot go on, and the bar says so.
    const unpayable = short.length > 0 && pick.options.every((option) => option.index === pick.pass || short.includes(option.index));
    const button = (option: TableOption): RowAction => {
      const at = pick.ordered ? state.picks[0]?.indexOf(option.index) ?? -1 : -1;
      const owner = option.handle ? pileOwner.get(option.handle) : undefined;
      const left = hasLeft(asked, option, view.objects);
      const name = explanation.candidates?.[option.index]?.text;
      const gone = left ? departed?.(option.handle!, option.oracle, name) : undefined;
      return { id: String(option.index), label: option.label, title: option.detail && option.detail !== option.object ? option.detail : option.label, disabled: !current || short.includes(option.index) || !takes([option]), media: left ? picture(gone?.face.image) : media(option),
        ...(owner !== undefined ? { owner } : {}), ...(gone ? { card: gone } : {}),
        ...(pick.single ? {} : { pressed: picked(option) }), ...(pick.ordered && at >= 0 ? { badge: at + 1 } : {}), onSelect: () => take([option]) };
    };
    const complete = tableDraftComplete(asked, state.picks);
    const most = tableMost(asked);
    // The bar's Pass answers a priority decision; the row keeps the rest,
    // the same while an answer is on its way, so no commit comes and goes.
    const barPass = pick.pass !== null && pick.pass === offeredPass(asked);
    // One button per choice the table cannot take, taking a click as the
    // table does: the active slot first, else the next open one. Cards on
    // any board and seats are picked in place; another seat's board shows
    // from its chip's count.
    const listed = promptTableOptions(pick, (handle) => reachable.has(handle))
      .filter((option) => option.index !== pick.pass && !(galleryOn && option.handle && galleryIds.includes(option.handle)) && !(stackDecision.view && option.hit));
    // Several targets: a button per slot, named by its spec; the active one
    // takes the next click on a card, and a click on a slot makes it active.
    const slots = pick.single || pick.ordered ? null : targetSlots(asked, explanation);
    const active = slots ? state.armed ?? tableSlotOrder(asked, state.picks)[0] ?? null : null;
    const slotButtons: RowOption[] = (slots ?? []).map(({ slot, name }, i) => ({ id: `slot:${slot}`, label: name, disabled: !current,
      current: slot === active, ...(state.picks[slot]?.length ? { badge: i + 1 } : {}), onSelect: () => draftStep({ armed: slot }) }));
    const group = (option: TableOption) => explanation.candidates?.[option.index]?.group;
    const groups = new Map<number, TableOption[]>();
    const visible = listed.filter((option) => {
      const set = group(option);
      if (!set) return true;
      const members = groups.get(set.first) ?? [];
      members.push(option);
      groups.set(set.first, members);
      return set.first === option.index;
    });
    const decline = visible.findIndex(({ index }) => {
      const c = asked.candidates[index];
      return c?.candidate === 'flag' && c.flag === 'decline';
    });
    if (pick.single && decline > 0) visible.unshift(...visible.splice(decline, 1));
    const findable = !focused?.length && visible.length >= FIND_FROM;
    const needle = findable && found.key === requestKey ? found.text.trim().toLocaleLowerCase() : '';
    const matching = needle ? visible.filter((option) => option.label.toLocaleLowerCase().includes(needle)) : visible;
    const passOption = pick.pass !== null && !barPass ? pick.options.find((option) => option.index === pick.pass) : undefined;
    // Choices name their card, after a "Cast" and set off from a "cost: effect", when they span more than one
    // card or come from off the table (a graveyard, exile, library or command zone).
    const cardsListed = new Set(matching.flatMap((option) => option.handle ? [option.handle] : [])).size > 1;
    const offTable = (handle: string) => OFF_TABLE.has(view.objects.find((o) => o.handle === handle)?.zone.zone ?? '');
    const named = (option: TableOption): TableOption => {
      const said = explanation.candidates?.[option.index]?.text, held = option.handle ? cardAt(option.handle) : undefined, card = held?.face.name;
      // A label that already names either face (a play or cast names its card) keeps its words.
      const says = (name?: string) => !!name && said!.includes(name);
      if (!said || !card || !(cardsListed || offTable(option.handle!)) || says(card) || says(held?.otherFace?.name) || !option.label.startsWith(said)) return option;
      const words = said.startsWith('Cast ') ? `Cast ${card} ${said.slice(5)}` : said.includes(': ') ? `${said} · ${card}` : `${said} ${card}`;
      return { ...option, label: words + option.label.slice(said.length) };
    };
    const asButtons = (list: readonly TableOption[]): RowOption[] => list.map(named).map<RowOption>((option) => {
      const set = group(option);
      if (set) return { id: `group:${set.first}`, label: `${explanation.candidates![set.first]!.text} ×${set.count}`,
        media: media(option), members: groups.get(set.first)!.map(button) };
      const same = option.handle ? offered(option.handle).filter((other) => other.index === option.index) : [option];
      return same.length > 1 ? { ...button(option), id: option.handle!, pressed: same.some(picked), disabled: !current || short.includes(option.index) || !takes(same), onSelect: () => take(same) } : button(option);
    });
    // Modes (CR 700.2) and additional costs (CR 601.2b): a row per printed
    // choice in the tray, its text and cost; a repeatable one counts (CR
    // 700.2d, 702.33c), a required one starts taken and locked, and a row
    // core's bounds leave no room for waits disabled.
    const printedRows = !focused?.length && (asked.reason.reason === 'choose_modes'
      || (asked.reason.reason === 'additional_costs' && !pick.single));
    const choices = printedRows ? <>
      {explanation.detail && <span className={styles.choiceNote}><PlayManaText text={explanation.detail} /></span>}
      {pick.options.filter((option, i, all) => option.index !== pick.pass && all.findIndex((other) => other.index === option.index) === i).map((option) => {
        const slot = asked.shape.shape === 'pick' ? asked.shape.slots[option.slot] : undefined;
        const said = explanation.candidates?.[option.index];
        const held = state.picks[option.slot]?.filter((index) => index === option.index).length ?? 0;
        const cost = said?.mana ? <PlayManaText text={costText(said.mana)} /> : null;
        const text = said?.text ?? option.label;
        return <TableChoiceRow key={option.index} label={text} cost={cost} disabled={!current}
          {...(slot?.repeat && !pick.single ? { count: { value: held, down: held > 0, up: admitsTablePick(asked, state.picks, option),
            onChange: (n: number) => draftStep({ picks: countTablePick(asked, state.picks, option, n) }) } }
            : asked.reason.reason === 'additional_costs' && slot && lockedSlot(slot) ? { locked: true }
            : { pressed: held > 0, onToggle: () => take([option]),
              ...(!held && !pick.single && !admitsTablePick(asked, state.picks, option) ? { disabled: true } : {}) })}>
          <PlayManaText text={text} />
        </TableChoiceRow>;
      })}
    </> : null;
    const options: RowOption[] = focused?.length ? focused.map(button)
      : choices ? []
      : [
        ...slotButtons,
        ...(galleryShown ? [galleryToggle(galleryShown.noun, galleryOpen, toggleGallery)] : []),
        ...asButtons(matching.filter((option) => !hasLeft(asked, option, view.objects))),
        ...asButtons(matching.filter((option) => hasLeft(asked, option, view.objects))).map((option, i) => i ? option : { ...option, heading: 'Left the battlefield' }),
      ];
    const empty = state.picks.every((slot) => !slot.length);
    const opening = openingTableDraft(asked);
    const untouched = state.picks.every((picks, i) => picks.length === (opening[i]?.length ?? 0));
    const back = focused?.length;
    // Single picks send on click, even when the empty answer is also legal;
    // in the Gallery they are confirmed.
    const confirmLabel = (!pick.single || galleryOn) && most > 0 ? explanation.submit ?? 'Confirm' : null;
    // Undo takes back the cost announcement behind these targets (CR 601.2b).
    const announced: RowAction[] = asked.back ? [{ id: 'undo', label: 'Undo', disabled: !current, onSelect: () => respond({ answer: 'back' }) }] : [];
    const commits: RowAction[] = back ? [{ id: 'back', label: 'Back', onSelect: () => { stepBack(); } }] : [
      ...announced,
      ...(most >= 3 ? [{ id: 'clear', label: 'Clear', disabled: !current || untouched, onSelect: () => draftStep({ picks: opening }) }] : []),
      // Offered only when nothing is a complete answer.
      ...(explanation.empty ? [{ id: 'none', label: explanation.empty, disabled: !current || !tableDraftComplete(asked, opening), onSelect: () => send(opening) }] : []),
      ...(passOption ? [{ id: 'pass', label: passOption.label, disabled: !current, onSelect: () => take([passOption]) }] : []),
      ...(confirmLabel ? [{ id: 'confirm', label: confirmLabel, disabled: !current || !complete || (!!explanation.empty && empty), onSelect: () => send(state.picks) }] : []),
    ];
    // A priority decision answered from the table and the bar needs no row.
    if (barPass && !options.length && !stepNote && !refusal) return null;
    const progress = ballots ?? (back ? null : stepProgress(asked, explanation.progress, pick.single || !most ? null : tableProgress(asked, state.picks)));
    const primary = back ? null : passOption ? 'pass' : confirmLabel ? 'confirm' : !pick.options.length ? 'none' : null;
    return { ...words, progress,
      note: galleryShown ? null : offerNote(asked, explanation), ...(unpayable ? { alert: "Can't pay any cost" } : {}),
      ...(choices ? { content: choices, trayed: true, trayLabel: asked.reason.reason === 'choose_modes' ? explanation.slots?.[0]?.name ?? 'Modes' : 'Costs' } : {}),
      ...(findable && !choices ? { find: { text: needle ? found.text : '', count: matching.length, onChange: (text: string) => setFound({ key: requestKey, text }) } } : {}),
      ...(stackDecision.view ? { prompt: null } : {}), options: stackDecision.view ? [stackDecision.view, ...options] : options, commits, primary, busy: !current };
  })();
  // While a "you may" goes round, what the players before answered reads
  // beside the question, and to those who wait under its source's name.
  const row: Row | null = ownRow ? answers && !ownRow.progress && !browsed ? { ...ownRow, progress: answers } : ownRow
    : answers && !request && over === null ? { name: sourceName(topCard?.face.name) ?? 'Choosing', progress: answers, prompt: waitingTitle(view, chipNames), options: [], commits: [], busy: false } : null;

  /** Keep or mulligan (CR 103.5), as the playtester's opening row: the
   * mulligans set aside, Mulligan (free when it costs no card, CR 103.5c)
   * and Keep with the hand's size, on Space. */
  function openingRow(reason: { mulligans_taken: number; bottom_if_mulligan: number }, choice: TablePick): Row | null {
    const flag = (name: string) => choice.options.find((option) => {
      const c = asked?.candidates[option.index];
      return c?.candidate === 'flag' && c.flag === name;
    });
    const keep = flag('keep'), mulligan = flag('mulligan');
    if (!keep || !words) return null;
    return { ...words, aside: reason.mulligans_taken, busy: !current, primary: 'keep', options: [], commits: [
      ...(mulligan ? [{ id: 'mulligan', label: mulligan.label, disabled: !current, onSelect: () => take([mulligan]) } as const] : []),
      { id: 'keep', label: keep.label, disabled: !current, onSelect: () => take([keep]) },
    ] };
  }
  /** CR 103.6, one card per answer until the player finishes. */
  function openingActionRow(choice: TablePick): Row | null {
    if (!words || !explanation?.empty) return null;
    return { ...words, busy: !current, primary: null,
      options: choice.options.map((option): RowAction => ({ id: String(option.index), label: `${option.verb} ${option.label}`,
        media: thumb(option.object, option.oracle), disabled: !current, onSelect: () => take([option]) })),
      commits: [{ id: 'none', label: explanation.empty, disabled: !current, onSelect: () => send(emptyTableDraft(asked!)) }] };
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
    return { name: 'Opening hands', prompt: [kept, wait].filter(Boolean).join(', '), aside: mine && !mine.kept ? mine.mulligans_taken : 0, options: [], commits: [], busy: false };
  }

  /** Declaring attackers or blockers: click a creature, then what it attacks
   * or blocks. Pairs show on the table, where clicking them again undoes
   * them; the bar holds only what the table cannot show, then Clear (three
   * or more creatures), the named decline and the declaration. */
  function pairRow(): Row | null {
    if (!pairing || !asked || !explanation || !words) return null;
    const armed = state.armed !== null ? pairing.slots[state.armed] ?? null : null;
    const pairs = draftedPairs(pairing, state.picks);
    const empty = !pairs.length;
    const gesture = PAIR_WORDS[pairing.role];
    const declare = !current || !tableDraftComplete(asked, state.picks) || (!!explanation.empty && empty)
      || (pairing.role !== 'pair' && declaration.blocked);
    // Core's reason this draft falls short (CR 508.1d) is the prompt while the
    // declaration waits; the last verdict stays while the next is checked.
    const short = current && pairing.role !== 'pair' && declaration.result?.admissible === false
      ? declaration.result.reason ?? null : null;
    const none = !current || (pairing.role !== 'pair' && (empty ? !declaration.pending && declaration.result?.admissible === false
      : noneOk?.identity === identity && !noneOk.ok));
    const set = (next: TableDraft | null, armedSlot: number | null) => { if (next) draftStep({ picks: next, armed: armedSlot }); };
    const unreachable = (end: PairEnd) => end.handle === null || !reachable.has(end.handle);
    // Every subject off the table keeps its button; armed, its partners follow it.
    const options: RowAction[] = pairing.slots.filter((slot) => slot.allowed.length && unreachable(slot.subject)).map((slot): RowAction => ({
      id: `arm:${slot.slot}`, label: slot.subject.label, title: slot.requirement ?? undefined, disabled: !current, pressed: state.armed === slot.slot || (state.picks[slot.slot]?.length ?? 0) > 0,
      onSelect: () => draftStep({ armed: state.armed === slot.slot ? null : slot.slot }),
    }));
    if (armed) options.push(...armed.allowed.filter(unreachable).map((end): RowAction => ({
      id: `pair:${armed.slot}:${end.index}`, label: `${gesture.partner}: ${end.label}`, disabled: !current,
      pressed: state.picks[armed.slot]?.includes(end.index) ?? false,
      onSelect: () => set(pairTablePick(asked, state.picks, armed.slot, end.index), armed.slot),
    })));
    const most = tableMost(asked);
    const commits: RowAction[] = [
      ...(most >= 3 ? [{ id: 'clear', label: 'Clear', disabled: !current || empty, onSelect: () => draftStep({ picks: emptyTableDraft(asked), armed: null }) }] : []),
      ...(explanation.empty ? [{ id: 'none', label: explanation.empty, disabled: none, onSelect: () => send(emptyTableDraft(asked)) }] : []),
      ...(most && explanation.submit ? [{ id: 'confirm', label: explanation.submit, disabled: declare && !declaration.retry,
        title: declaration.pending && !empty ? 'Checking declaration…' : undefined,
        onSelect: () => { if (declaration.retry) declaration.retry(); else if (!declare) send(state.picks); } }] : []),
    ];
    return { ...words, ...(short ? { prompt: short, about: short } : {}), progress: `${pairs.length} ${pairs.length === 1 ? gesture.one : gesture.many}`,
      alert: declaration.retry ? 'Could not check this declaration' : null, options, commits, primary: most ? 'confirm' : 'none', busy: !current,
      // With nothing declared, Space declares nothing.
      ...(most && explanation.empty ? { keyed: ['none'], space: empty && !none ? 'none' : null } : {}),
      layout: armed?.allowed.some(unreachable) ? `armed:${armed.slot}` : '' };
  }
  /** Declaration production and spending from the pool. */
  function payRow(): Row | null {
    if (!asked || !draft || !request || !words || !explanation || asked.shape.shape !== 'pay') return null;
    const shape = asked.shape;
    if (production) {
      // One off-stack activation per answer. Finish sees only committed
      // mana, so Redeclare never sends a staged source, even on a full pip.
      const staged = manual[0];
      // Keep the same slots even after the last source taps. Space can
      // advance to spending, but never abandon a declaration.
      const commits: RowAction[] = [
        { id: 'undo', label: 'Undo', disabled: !undo, onSelect: () => undo?.() },
        { id: 'finish', label: production.finish, disabled: !production.exit && !!staged,
          onSelect: () => respond(finishAnswer(true)) },
        { id: 'activate', label: production.activate, title: staged?.effect || undefined, disabled: !staged || !!chooser,
          onSelect: () => { if (staged) activate(staged.plan); } },
      ];
      return { ...words, options: [], commits, busy: !ready, primary: 'activate',
        ...(!production.exit && { keyed: ['finish'], space: staged ? 'activate' : 'finish' }),
        name: staged?.effect || words.name, about: payLine(shape),
        content: <PaymentCost shape={shape} paid={paid} committed={committed} projected={projected} /> };
    }
    // Core's Spend answer when the pool allows exactly one (CR 601.2h).
    const only = shape.step.step === 'spend' ? shape.step.forced : undefined;
    const commits: RowAction[] = only?.step === 'spend'
      ? [{ id: 'spend', label: explanation.submit!, onSelect: () => respond({ answer: 'pay', pay: only }) }]
      : pilot ? [{ id: 'pay', label: 'Auto-pay', disabled: !advised, onSelect: () => { if (advised) runPlan(advised, false); } }] : [];
    return { ...words, about: payLine(shape), alert: attention, options: [], commits,
      primary: commits[0]?.id ?? null, busy: !ready, ...(only ? {} : spendForm(commits)) };
  }
  /** Spending from the pool by hand: a stepper per colour, then Spend. */
  function spendForm(commits: RowAction[]): Partial<Row> {
    const form = control && formDraft && asked ? liveForm({ request: asked, labels, context: explanation, control, draft: formDraft,
      onDraft: (next) => setFormAt({ identity, draft: next }), onSend: respond, media, disabled: !ready }) : null;
    if (!form) return {};
    const answer = form.answer;
    commits.unshift({ id: 'spend', label: explanation!.submit!, disabled: !ready || !answer, onSelect: () => { if (answer) respond(answer); } });
    return { progress: form.progress, content: form.options, trayed: form.trayed, primary: pilot ? 'pay' : 'spend' };
  }
  /** A decision answered in the bar's form: amounts, a split or sections,
   * with Confirm once the draft is complete and, for combat damage, the
   * host has checked it. */
  function formRow(): Row | null {
    if (!words || !explanation || !asked) return null;
    if (splitAt) return { ...words, options: [], commits: [], busy: !current };
    const form = control && formDraft && asked ? liveForm({ request: asked, labels, context: explanation, control, draft: formDraft,
      onDraft: (next) => setFormAt({ identity, draft: next }), onSend: respond, media, owner: holder, disabled: !current, inPlace: splitOn?.inPlace,
      cost: asked.reason.reason === 'announce_x' ? xCost(explanation?.source, cardAt(explanation?.source?.object ?? '')?.face.manaCost) : null }) : null;
    if (!form || !control) return { ...words, options: [], commits: [], busy: !current };
    const combat = asked?.reason.reason === 'combat_damage';
    const done = !!form.answer && (!combat || (damageCheck.result?.admissible === true && !damageCheck.pending));
    const empty = form.answer?.answer === 'pick' && !!explanation.empty && form.answer.picks.every(p => !p.length);
    const commits: RowAction[] = control.kind === 'choice' || !explanation.submit ? [] : [{ id: 'confirm', label: explanation.submit, disabled: !current || empty || (!done && !(combat && damageCheck.retry)),
      ...(combat && damageCheck.pending && form.answer ? { title: 'Checking damage…' } : {}),
      onSelect: () => { if (combat && damageCheck.retry) damageCheck.retry(); else if (done && form.answer) respond(form.answer); } }];
    if (explanation.empty) commits.unshift({ id: 'none', label: explanation.empty, disabled: !current, onSelect: () => send(emptyTableDraft(asked)) });
    return { ...words, progress: stepProgress(asked, explanation.progress, form.progress), content: form.options, trayed: form.trayed, options: [], commits,
      primary: commits.at(-1)?.id ?? null, busy: !current };
  }
  function payLine({ cost, life, pool }: PayShape): string {
    return `${costText(cost)}${life && life !== '0' ? ` · ${life} life` : ''}; pool ${poolText(pool)}`;
  }
  /** The viewer's pool as the view states it. */
  function viewPool(): Parameters<typeof poolText>[0] {
    const me = view.players.find((p) => p.player === view.viewer);
    return { unrestricted: me?.mana ?? {}, restricted: (me?.restricted_mana ?? []).map((unit) => ({ amount: unit.amount, color: unit.color })) };
  }
  // The bar's middle: Pass while a priority decision is open, a yield in
  // force, or what the table waits on.
  const held = yields.at(-1);
  const yieldPrimary = held ? { kind: 'yield', held, onCancel: () => setYields(yields.filter((other) => other !== held)) } as const : null;
  const waiting = !request || forcing || (!asked && !catching);
  // Another seat holds priority or owes a public decision: the bar names it and takes its colour.
  const choosing = othersChoice(view, chipNames);
  // A finished match waits on nobody.
  const acting = !waiting || view.setup || over !== null ? null
    : view.priority !== null ? (view.priority === view.viewer ? null : view.priority)
    : choosing ? choosing.chooser : null;
  const seatOf = (player: number) => model.opponents?.find((seat) => seat.id === seatHandle(player));
  const actingSeat = acting === null ? undefined : seatOf(acting);
  // A held yield stays in the bar while it answers priority for the player,
  // its pass in flight included.
  const priorityAsked = !!asked && offeredPass(asked) !== null;
  const holding = !!yieldPrimary && (waiting || !draft || !binding || (priorityAsked && (passing || askState === 'sent' || !current)));
  const primary: LivePrimary = over !== null ? { kind: 'status', text: <b>{over}</b> }
    : holding ? yieldPrimary! : waiting ? (actingSeat
      ? { kind: 'status', busy: true, seat: actingSeat.tone ?? 1,
        title: declaring ? undefined : choosing ? `${actingSeat.name} is ${choosing.doing}` : `${actingSeat.name} has priority`,
        // The seat's chip names its commander.
        text: <><b>{actingSeat.name}</b> is {declaring ? 'declaring attackers' : choosing?.doing ?? 'deciding'}</> }
      : { kind: 'status', busy: true, text: waitingTitle(view, chipNames) })
    : running ? { kind: 'status', busy: true, text: 'Auto-paying' }
    : skipping ? { kind: 'status', busy: true, text: request.reason.reason === 'attackers' ? 'No attacks' : 'No blocks' }
    : passing || move?.to === 'pass' || askState === 'sent' ? { kind: 'status', busy: true, text: 'Passing' }
    : catching ? offeredPass(request) !== null ? { kind: 'pass', id: requestKey, ...passes, disabled: false, onPass: hold, offers: [] }
      : { kind: 'status', busy: true, text: 'Your move', move: requestKey }
    : passIndex !== null ? { kind: 'pass', id: requestKey, ...passes, disabled: !current,
      // While what led here plays, a click shows it to its end first.
      onPass: beat.hurried ? beat.skip : () => passNow(), offers }
    : { kind: 'status', busy: !current, text: 'Your move', move: requestKey };
  const spaceId = row?.space ?? row?.primary;
  const rowPrimary = spaceId ? row!.commits.find((action) => action.id === spaceId && !action.disabled) : undefined;
  const press = (action: RowAction, main: boolean) => () => { pressed.current = main ? requestKey : ''; action.onSelect(); };
  // A card with several choices open in the row leaves Space to pass, as
  // its choices take a click. Space with Ctrl held counts too, so holding
  // Ctrl steps through stops.
  const spacePass = primary.kind === 'pass' && !primary.disabled ? primary.onPass : null;
  // Browsing, Space presses the bar's Close and nothing else: never a payment or a pass.
  const space = choices.length || warn ? null : browsed ? rowPrimary ? press(rowPrimary, true) : null
    : state.focus !== null ? spacePass : paySpace ?? (row && !row.busy && rowPrimary ? press(rowPrimary, rowPrimary.id === row.primary) : spacePass);
  useSpaceAction(scope, catching || beat.hurried ? hold : space, { ctrl: true });
  // A held Space runs once its decision is current, as one press there; a
  // decision the game moves past drops it. Pressed before its bar showed,
  // it never declines (No attacks) a decision the player has not seen.
  useEffect(() => {
    if (spaceHeld === null || ((catching || beat.hurried) && spaceHeld === requestKey)) return;
    setSpaceHeld(null);
    if (spaceHeld === requestKey && current && !(unseen.current && rowPrimary && rowPrimary.id !== row?.primary)) space?.();
  });
  // A yield the bar does not show, as another decision is open: its Cancel stays in reach.
  const yieldNote = yieldPrimary && !holding && <TableActionNote key="yield">{yieldLabel(yieldPrimary.held)}
    <TableAction tone="plain" aria-label={`Cancel: ${yieldLabel(yieldPrimary.held)}`} onClick={yieldPrimary.onCancel}>Cancel</TableAction></TableActionNote>;
  const refusalNote = refusal && !row && <TableActionNote key="refused" alert><b role="status">{refusal}</b></TableActionNote>;
  const notes = yieldNote || status || refusalNote ? <>{yieldNote}{status}{refusalNote}</> : null;
  // R: the row's secondaries, Cancel when core allows it, the primary last.
  const commits = row ? [...row.commits.filter((action) => action.id !== row.primary),
    ...(request && asked?.cancel && explanation?.cancel ? [{ id: 'cancel', label: explanation.cancel, disabled: !ready, onSelect: cancel }] : []),
    ...row.commits.filter((action) => action.id === row.primary)] : [];
  // This decision's answer is on its way: the primary spins in place.
  const answering = inFlight && answeredFor.current === requestKey && pressed.current === requestKey;
  const rowButton = (action: RowAction, main: boolean) => {
    const disabled = action.id === 'cancel' ? action.disabled : row!.busy || action.disabled;
    const busy = main && answering;
    const keyed = main || !!row!.keyed?.includes(action.id);
    return <TableAction key={action.id} tone={main ? 'go' : 'quiet'} keys={keyed ? ['Space'] : undefined} keysIdle={keyed && action.id !== spaceId} badge={action.badge} disabled={disabled} busy={busy} card={action.card}
      className={action.owner !== undefined ? styles.owned : undefined}
      style={action.owner !== undefined ? { '--game-seat': `var(--game-seat-${action.owner})` } as CSSProperties : undefined}
      title={action.title && spokenMana(action.title)} aria-pressed={action.pressed} aria-current={action.current || undefined} onClick={press(action, main)}>{action.media}<PlayManaText text={action.label} /></TableAction>;
  };
  const rowOptions = row && (row.content || row.options.length) ? <>
    {row.content}
    {row.options.map((option) => <Fragment key={'members' in option ? identity + option.id : option.id}>{option.heading && <TableActionHeading>{option.heading}</TableActionHeading>}
      {'members' in option ? <GroupedChoice group={option} busy={row.busy} /> : rowButton(option, false)}</Fragment>)}
  </> : null;
  const barAlert = row ? stepNote ?? refusal ?? row.alert : null;
  const prompt = !browsed && produce && !production && shape && explanation && !equivalent ? <PaymentStrip name={explanation.name} prompt={explanation.prompt} cancelLabel={explanation.cancel}
    shape={shape} paid={paid} committed={committed} projected={projected} plan={plan} pool={model.player.pool}
    entry={payStack && !payResolving ? topEntry : undefined} view={view} cardAt={cardAt} makers={payment?.makers} tapped={produce.tapped}
    pay={payable ? pay : null} auto={answered && suggested.length ? () => stage(fill) : null}
    undo={undo} cancel={cancel} busy={!ready} alert={attention} retry={!insufficient && readNow === 'failed' ? () => { setAdviceRead(null); setRetries(n => n + 1); } : null}
    insufficient={insufficient} alternative={alternative ?? null} proceed={proceed ? {
      label: finishing || !continuing ? alternative ?? 'Continue' : 'Continue', disabled: !finishing && !continuing,
      onSelect: plan.length && !finishing ? pay : () => respond(finishAnswer(true)),
    } : null} /> : row ? <>
    <TableDecisionBar label={row.name} busy={row.busy}
      // A row of other commits under the same request, as the opening hand's
      // after the setup row its draft was not ready for, measures again.
      layoutKey={`${requestKey}:${state.focus ?? ''}:${row.layout ?? ''}:${commits.map((action) => action.id).join()}`}
      name={!row.progress && !barAlert && row.prompt && saysName(row.prompt, row.name) ? null : row.name} progress={row.aside ? <TableSetAsideMark count={row.aside} /> : row.progress} prompt={row.prompt ? <PlayManaText text={row.prompt} /> : null} promptTitle={row.about ?? row.prompt}
      alert={barAlert} options={rowOptions} note={row.note && <PlayManaText text={row.note} />} trayed={row.trayed || !!row.find} trayLabel={row.trayLabel}
      find={row.find && <TableActionFind label={`Find: ${row.prompt}`} value={row.find.text} count={row.find.count} onChange={row.find.onChange} />}
      commits={commits.length ? commits.map((action) => rowButton(action, action.id === row.primary)) : null}
      stack />
    {notes && <TableActions className={`${styles.row} ${styles.over}`} label="Table status">{notes}</TableActions>}
  </> : notes && <TableActions className={styles.row} label="Table status">{notes}</TableActions>;
  // In play the band is always there, at one height, so nothing in it moves the cards.
  const band = model.handReveal === 'full' ? prompt || null : <div className={styles.band}>{prompt}</div>;

  // Pairs are drawn only while their decision is current.
  const fronted = useMemo(() => withAttackers(ordered, view, cards), [ordered, view, cards]);
  // The card a choice is about, such as a land entering, rings as what the
  // viewer is answering; it is not a pick.
  const about = current ? explanation?.about ?? pick?.subject?.handle ?? null : null;
  // Copies a pick numbered apart (Lethal Scheme's next creature to connive)
  // stay apart through the viewer's later choices from the same source, so
  // no pile regroups and reflows between the steps. Held as "source|handles".
  const [apart, setApart] = useState('');
  const asker = explanation?.source?.object ?? '';
  const split = current && !about ? pick?.options.flatMap(({ ordinal, handle }) => {
    const offer = ordinal && handle ? adapter.candidate?.(handle) : null;
    return offer && !offer.quiet && !offer.grouped ? [handle!] : [];
  }).join(' ') ?? '' : null;
  const numbered = split == null ? null : split && asker ? `${asker}|${split}` : '';
  const stays = current ? !!asker && apart.startsWith(`${asker}|`) : request?.player === view.viewer;
  const nextApart = numbered ?? (stays ? apart : '');
  if (nextApart !== apart) setApart(nextApart);
  // Creatures or artifacts picked to tap for a cost show tapped, pending, as staged lands do.
  const costTaps = current && pick && asked?.reason.reason === 'chosen_object_cost' && asked.reason.action === 'tap'
    ? pick.options.flatMap((option) => option.handle && state.picks[option.slot]?.includes(option.index) ? [option.handle] : []) : [];
  const shown = useMemo(() => withTapped(withMove(withSlotMarks(placed()), move), new Set([...staged.map(p => p.plan.source), ...costTaps, ...tapReserved.keys()]), payment?.tapped ?? null),
    [current, fronted, pairing, asked, state.picks, bottoming, pick, tapKey, move, payment, aliases, explanation, chipNames, view.choosing, tones, request, apart]);
  /** Keep the announced target visible when the draft changes. A hit marks
   * its damaging object, never the source of the replacement effect. */
  function withSlotMarks(table: PlayTableModel): PlayTableModel {
    const marks = new Map<string, PlayBadge[]>();
    const mark = (id: string, badge: PlayBadge) => {
      const handle = aliases.get(id) ?? id;
      const list = marks.get(handle) ?? [];
      if (!list.some((item) => item.key === badge.key)) list.push(badge);
      marks.set(handle, list);
    };
    for (const [handle, badge] of pickMarks(view, chipNames, tones, request?.player === view.viewer)) mark(handle, badge);
    if (current && pick && asked && explanation) {
      for (const { hit, text } of explanation.candidates ?? []) {
        const id = hit?.damage_source.current;
        if (id && hit?.source_ordinal) mark(id, { key: 'hit', short: String(hit.source_ordinal), label: text, tone: 'accent' });
      }
      explanation.slots?.forEach(({ original, name }, i) => {
        if (!original) return;
        const offered = pick.options.find((option) => option.slot === i && option.index === original.candidate);
        const id = offered?.handle ?? original.object ?? original.stack;
        if (id) mark(id, { key: `original-${i}`, short: `↩${i + 1}`, label: name, tone: 'neutral' });
      });
      targetSlots(asked, explanation)?.forEach(({ slot, name }, i) => {
        for (const index of state.picks[slot] ?? []) {
          const handle = pick.options.find((option) => option.index === index && option.slot === slot)?.handle;
          if (handle) mark(handle, { key: `slot-${slot}`, short: String(i + 1), label: name, tone: 'accent' });
        }
      });
    }
    if (!marks.size) return table;
    const marked = (card: PlayCard) => {
      const rows = marks.get(card.id);
      if (!rows) return card;
      // Identical sources need separate badges even when normally piled.
      const split = rows.some((row) => row.key.startsWith('original-') || row.key === 'hit' || row.key === 'kept' || row.key === 'chosen');
      return { ...card, ...(split ? { stackKey: null } : {}), marks: [...rows.map((row) => ({ ...row, choice: true })), ...(card.marks ?? [])] };
    };
    const next = mapCards(table, marked);
    return table.stack ? { ...next, stack: { ...table.stack, cards: table.stack.cards.map(marked) } } : next;
  }
  function placed(): PlayTableModel {
    if (current && pairing && asked) return withPairs(fronted, pairing, asked, state.picks);
    if (about) return withCurrent(fronted, about, nextApart.slice(nextApart.indexOf('|') + 1));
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
  // S focuses the stack: its first object, or the first trigger being ordered.
  // Otherwise it opens the stack from its peek, focus following.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 's' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], [role="dialog"], [popover], dialog')) return;
      const item = scope.current?.querySelector<HTMLElement>('[data-play-stack] [data-order-id], [data-play-stack] [data-play-card]');
      const peek = scope.current?.querySelector<HTMLButtonElement>('[data-play-peek] button:enabled');
      if (!item && !peek) return;
      e.preventDefault();
      if (item) item.focus();
      else peek!.click();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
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
  // The pointed-at row lights the table, its alike effects joined, as core now states them.
  const lit = useMemo(() => hot ? effectLine(effects, hot) : null, [effects, hot]);
  // The playtester's side panel: bare, filled by its feed; the bar's Effects closes it.
  const drawer = logOpen ? { open: true, id: logId, title: 'Log', bare: true, fill: true, onClose: () => setLogOpen(false),
    content: <PlayLog turns={log.turns} names={logNames} follow={log.follow} empty={log.empty} totals={log.totals}
      onLight={(line) => setLogLit(line?.lights ? { id: `log:${line.key}`, text: '', source: { name: '' }, ends: 'ongoing', endsLabel: '', duration: '', cards: line.lights.cards ?? [], seats: line.lights.seats ?? [] } : null)} /> }
    : { open: effectsOpen, id: effectsId, title: 'Effects', bare: true, fill: true, onClose: () => { setEffectsOpen(false); setHot(null); },
    content: <PlayEffects effects={effects} active={lit?.id} seats={shown.opponents} onHover={(effect) => setHot(effect?.id ?? null)}
      onShow={(effect: PlayEffect) => { const board = effectBoard(shown, effect); if (board !== undefined) setFocus(board); }} /> };
  // The table waits on another seat: its chip says so.
  const table = useMemo(() => {
    const waits = !shown.opponents ? shown
      : { ...shown, opponents: shown.opponents.map((seat) => ({ ...seat, acting: acting !== null && seat.id === seatHandle(acting) })) };
    // Life and hand size a beat has still to land read as they were until then.
    const held = beat.owed.size ? { ...waits, player: heldSeat(waits.player, beat.owed),
      ...(waits.opponents ? { opponents: waits.opponents.map((seat) => heldSeat(seat, beat.owed)) } : {}) } : waits;
    // An ended game's stack never resolves: the finished table shows none.
    const cards = ended ? [] : beat.stack;
    return cards && held.stack ? { ...held, stack: { ...held.stack, cards } } : held;
  }, [shown, acting, beat.stack, beat.owed, ended]);
  // One overlay at a time: the attack count beside its seat, else a pile's cards beside it.
  // The panel takes most of the board's height, its cards readable.
  const splitCounts = splitAt && formDraft ? splitAt.colors.map((_, i) => Number(draftValue(formDraft, String(i)) || '0')) : [];
  const splitAnswer = splitAt && formDraft && asked ? completeDecision(asked, labels, formDraft, explanation) : null;
  const overlay = splitAt && formDraft && current ? {
    overlay: <PlayManaSplit title={explanation?.prompt || `Add ${splitAt.total} mana`} total={Number(splitAt.total)} colors={splitAt.colors}
      counts={splitCounts} max={splitAt.max.map(Number)} disabled={!ready}
      onCount={(i, n) => setFormAt({ identity, draft: setDraftValue(formDraft, String(i), String(n)) })}
      onConfirm={() => { if (splitAnswer) respond(splitAnswer); }} />,
    overlayPlacement: 'card' as const, overlayAnchor: splitAt.source, onOverlayDismiss: () => { if (asked?.cancel) cancel(); },
  } : choices.length && ready ? {
    overlay: <PlayManaChooser choices={choices} amount={manaAmount} label={orderAt ? explanation?.prompt : undefined} />,
    overlayPlacement: 'card' as const, overlayAnchor: chooser ?? follow ?? orderAt,
    // A cost order has nothing to take back: only the bar's Cancel gives up the action.
    onOverlayDismiss: orderAt ? undefined : () => { if (follow && asked?.cancel) cancel(); else if (follow || edited?.picks) stage(manual); else setEdit(null); },
  } : splitting && attacking && splitting.identity === identity ? {
    overlay: <CountPrompt title={`Attack ${chipNames.get(splitting.seat) ?? 'that seat'}`} verb="Attack" max={splitting.ids.length}
      onSubmit={(n) => { setPairs(dropPairs(splitting.ids.slice(-n), splitting.seat)); setSplitting(null); }} onClose={() => setSplitting(null)} />,
    overlayAnchor: splitting.seat, overlayPlacement: 'popover' as const, onOverlayDismiss: () => setSplitting(null),
  } : {};
  // The viewer's move: any decision of theirs the client does not answer.
  const yourMove = !!request && request.player === view.viewer && !passing && !forcing && askState !== 'sent';
  useMoveTitle(yourMove);
  useMoveTone(yourMove, moveSound);
  // Why the host stopped here, in the slot beside the primary: the safety
  // valve (something targets the viewer or theirs) or the viewer's own stop,
  // named by its step ("Upkeep stop").
  const why = verdict?.verdict === 'stop' ? verdict.why : null;
  const turnPasses = (pilotStatus?.passed ?? []).filter((p) => p.turn === view.turn.number);
  // A passed object has usually left: its pass names its printed card then, or its token source.
  const passedSource = (pass: PilotPass | undefined) => pass && (pass.oracle ? printed.get(pass.oracle) : tokenSource?.(pass));
  const passedName = (object: string) => sourceName(cardAt(object)?.face.name)
    ?? passedSource(turnPasses.find((p) => p.object === object))?.name;
  /** An object a pass waited out, as the stack last showed it when it was never itself passed. */
  const waitedName = (object: string) => passedName(object) ?? sourceName(lastStacked(beats, object)?.face.name);
  const passedImage = (pass: PilotPass) => decisionImage(pass.object ? cardAt(pass.object) : undefined, passedSource(pass));
  // A stop the stack emptied back into: the object the host passed last in
  // this step, once its departure is the latest thing that happened and has
  // played, as fresh priority follows its resolution (CR 117.3b).
  const lastPassed = !view.stack.length ? turnPasses.filter((p) => p.object && p.step === view.turn.step).at(-1) : undefined;
  const latest = (beats?.trail ?? NO_TRAIL).filter((step) => step.events?.length).at(-1)?.events;
  const stopAfter = lastPassed && !beat.pending.has(lastPassed.object!)
    && latest?.some((e) => e.kind === 'departed' && e.handle === lastPassed.object) && {
    name: passedName(lastPassed.object!) ?? 'Stack object',
    image: passedImage(lastPassed) };
  // The valve names a yield it paused (the latest) above what it targets.
  // The valve names a yield it paused (the latest), small above "→ what it
  // targets", in place of the image, so both lines fit a 1024 px bar.
  const paused = why?.kind === 'valve' ? why.paused.at(-1) : undefined;
  const head = paused && pausedLabel(paused);
  const target = why?.kind === 'valve' && why.objects.length ? sourceName(cardAt(why.objects[0]!)?.face.name) ?? 'permanent' : null;
  // Short of room the notice says less, never cut: a name to its first
  // part ("Maja"), then none beside its image; its title keeps it whole.
  const first = target?.split(',')[0];
  const fewer = (lead: string, last: string) => [...first !== target ? [`${lead}${first}`] : [], last];
  const stopWords = `${stepName(view.turn.step)} stop`;
  const notice = why?.kind === 'valve' ? target
    ? head ? { head, text: `→ ${target}`, shorter: fewer('→ ', '→ yours'), title: `${head}: targets your ${target}` }
      : { text: `Targets your ${target}`, shorter: fewer('Targets your ', 'Targets yours'), media: thumb(why.objects[0], null) }
    : why.player ? head ? { head, text: '→ you', title: `${head}: targets you` } : { text: 'Targets you' } : null
    : why?.kind === 'stop' ? stopAfter ? { text: `${stopWords} · after ${stopAfter.name}`, shorter: [stopWords], media: picture(stopAfter.image), quiet: true }
      : { text: stopWords, quiet: true } : null;
  // The bar counts a pass once its object's beat has played; a rule's
  // merged entry keeps its earlier passes meanwhile.
  const turnLog = turnPasses.flatMap((p) => !p.object || !beat.pending.has(p.object) ? [p] : p.times > 1 ? [{ ...p, times: p.times - 1 }] : []).map((p, i) => passEntry(p, i, {
    name: (key, object) => ruleList.find((r) => sameKey(r.key, key))?.name ?? ruleName(key, undefined, object ? passedName(object) : undefined),
    object: passedName, until: waitedName, image: passedImage,
    owner: seatName(view.turn_owner) }));
  const last = turnLog.at(-1);
  const passed: LivePassed | null = yields.length || last ? {
    running: yields.length ? turnLog.reduce((n, e) => n + (e.yielded ? e.times : 0), 0) : null,
    total: turnLog.reduce((n, e) => n + e.times, 0),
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
      rules={{ ...rules, onChange: (next) => onRulesChange?.(next), image: (oracle) => printed.get(oracle)?.image ?? null }}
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
      speed={beats?.speed} onSpeedChange={beats?.onSpeedChange}
      menu={menu} menuNote={menuNote} menuAt={menuAt} />
    <div className={styles.field}>
      <PlayTable model={table} adapter={adapter} settings={settings} label="Live table" prompt={band} stackOrder={stackOrder} stackDots={over === null ? beat.dots : null} turn={view.turn.number}
        selected={NONE} onSelectionChange={() => {}} drawer={drawer} highlight={effectsOpen ? lit : logOpen ? logLit : null}
        focus={focus} onFocusChange={setFocus} rollNotice={rollNotice} revealNotice={revealNotice} onTableMenu={(x, y) => menuAt.current?.(x, y)} alternate={alternate}
        stage={browse && browsed ? { open: browse.open, onToggle: () => setBrowse(null), origin: browsed.id,
          content: <><Gallery key={`browse ${browsed.id}`} title={pileTitle(browsed)} cards={pileCards.get(browsed.id) ?? NO_CARDS} zone={browsed.id.split(':').at(-1)!}
            display={gallery} onDisplay={onGalleryChange ?? (() => {})} onView={() => setBrowse({ ...browse, open: false })} />{decisionGallery}</> }
          : onStage && shelved ? { open: !shelved.hidden, onToggle: toggleStage,
          content: onStage.mode === 'arrange'
            ? <CenterStage key={identity} title={stageTitle} source={stageSource} detail={stageDetail} card={(id) => cardAt(id)!} busy={!current || !!carried}
              rows={onStage.rows} grouped={!!onStage.piles} placement={shelved.placement} onChange={(placement) => setShelf({ ...shelved, placement })} />
            : <CenterStage key={identity} title={stageTitle} source={stageSource} detail={stageDetail} card={(id) => cardAt(id)!} busy={!current || !!carried} {...onStage.piles}
              choose={{ ids: onStage.ids, max: onStage.max, chosen: shelved.chosen, onChoose: (chosen) => setShelf({ ...shelved, chosen }) }} /> }
          : stackDecision.stage ?? (galleryShown ? { open: galleryOpen, onToggle: toggleGallery, origin: galleryShown.origin, content: <>{decisionGallery}</> } : null)}
        {...overlay} />
    </div>
    {warn && <dialog ref={dialog} className={styles.warning} aria-label="Pass with mana floating?"
      onCancel={(e) => { e.preventDefault(); keepMana(); }}>
      <b>Pass with mana floating?</b>
      <p>{poolText(viewPool())} will empty at the end of this step.</p>
      <TableActions label="Floating mana">
        <TableAction onClick={keepMana}>Keep priority</TableAction>
        <TableAction tone="go" onClick={() => { setWarning(null); warn.go(); }}>Pass</TableAction>
      </TableActions>
    </dialog>}
    {keysOpen && <HotkeySheet groups={LIVE_HOTKEYS} onClose={() => setKeysOpen(false)} />}
    <TableMenu label="Stack object" open={stackMenu !== null} anchor={stackMenu?.anchor ?? null} enter={stackEnter} align="start" manual
      onClose={() => setStackMenu(null)} items={stackItems()} />
  </div>;
}

/** The library panel's commit: core's empty answer label while nothing is
 * picked ("Find nothing"), else its commit ("Find"), which core always sends
 * for every library pick. */
function libraryLabel(submit: string | null | undefined, empty: string | null | undefined, none: boolean): { label: string } {
  return { label: none && empty ? empty : submit ?? 'Confirm' };
}

/** The bar's way between the Gallery and the table. */
function galleryToggle(noun: string, open: boolean, onSelect: () => void): RowAction {
  return { id: 'view', label: open ? 'View table' : `Return to ${noun}`, onSelect };
}

/** One button of the decision bar. */
interface RowAction {
  readonly id: string;
  readonly label: string;
  readonly disabled?: boolean;
  /** Why the action is unavailable, or what it does. */
  readonly title?: string | undefined;
  /** A toggle, such as a candidate drafted into the answer. */
  readonly pressed?: boolean;
  /** A small picture before the label, such as the card the action names. */
  readonly media?: ReactNode;
  /** Its place in an order, once placed. */
  readonly badge?: number;
  /** The slot the next click fills, such as the second of two targets. */
  readonly current?: boolean;
  /** The seat colour of the card's owner, for a card in another seat's pile. */
  readonly owner?: number;
  /** The card it names that the table no longer shows, for its preview. */
  readonly card?: PlayCard;
  /** Said before it, over the options from it on. */
  readonly heading?: string;
  readonly onSelect: () => void;
}
interface RowGroup {
  readonly id: string;
  readonly heading?: string;
  readonly label: string;
  readonly media: ReactNode;
  readonly members: readonly RowAction[];
}
type RowOption = RowAction | RowGroup;

/** Keep the counted button and commits still while the chooser inspects individual copies. */
function GroupedChoice({ group, busy }: { group: RowGroup; busy: boolean }) {
  const { trigger, menu } = useTableMenu();
  return <>
    <TableAction {...trigger} disabled={busy} aria-pressed={group.members.some(member => member.pressed)}>
      {group.media}{group.label}
    </TableAction>
    <TableMenu {...menu} label={group.label} placement="above" items={group.members.map(member => ({
      kind: 'action', id: member.id, label: member.label, media: member.media,
      detail: member.pressed ? 'Chosen' : null, disabled: busy || !!member.disabled, onSelect: member.onSelect,
    }))} />
  </>;
}
/** What the decision bar asks now (TableDecisionBar): L the source's
 * `name`, the `progress` slot and core's `prompt` (`about` in full on
 * hover); C the `options`; R the `commits`, `primary` last on Space.
 * `alert` is red: only a refused answer, a failed check or a cost core
 * proves unpayable every way. Every button stays from open to close;
 * `busy` while an answer is on its way. */
interface Row {
  readonly name: string;
  readonly progress?: ReactNode;
  readonly prompt?: string | null;
  readonly about?: string | null | undefined;
  /** What the choice does, under the prompt. */
  readonly note?: string | null;
  readonly alert?: string | null;
  readonly options: readonly RowOption[];
  readonly commits: readonly RowAction[];
  readonly primary?: string | null;
  /** Other commits Space may press: they keep its hint's room from open. */
  readonly keyed?: readonly string[];
  /** The commit Space presses now, when not the primary. */
  readonly space?: string | null;
  readonly busy: boolean;
  /** A form's steppers or sections in C, before any options. */
  readonly content?: ReactNode;
  /** The options open in the tray from the start. */
  readonly trayed?: boolean;
  /** The tray's toggle, such as the slot's name: "Modes". */
  readonly trayLabel?: string;
  /** A find field before the options, filtering a long list of them. */
  readonly find?: { readonly text: string; readonly count: number; readonly onChange: (text: string) => void };
  /** The viewer's mulligans, as the pile mark in the progress slot (TableSetAsideMark). */
  readonly aside?: number;
  /** Changes when options arrive mid-decision, so the bar measures again. */
  readonly layout?: string;
}

const PAIR_WORDS = {
  attack: { subject: 'Attack', partner: 'Attack', one: 'attacker', many: 'attackers' },
  block: { subject: 'Block', partner: 'Block', one: 'block', many: 'blocks' },
  pair: { subject: 'Choose', partner: 'Pair', one: 'pair', many: 'pairs' },
} as const;

type LocalState = { readonly picks: TableDraft; readonly armed: number | null };
/** The draft at one step: the picks, a card whose several choices are open, a subject armed to pair. */
type DraftStep = { readonly picks: TableDraft; readonly focus: string | null; readonly armed: number | null };
type DraftState = DraftStep & { readonly identity: string; readonly past: readonly DraftStep[] };

/** What a card or seat offers while pairing: with a creature armed, what it
 * may pair with; otherwise the creatures. */
function pairCandidate(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string) {
  const words = PAIR_WORDS[pairing.role];
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined;
  if (armed) {
    const ends = armed.allowed.filter((end) => end.handle === id);
    const picked = ends.some((end) => state.picks[armed.slot]?.includes(end.index));
    if (ends.length && (picked || ends.some((end) => admitsTablePick(asked, state.picks, { slot: armed.slot, index: end.index }))))
      return { label: `${words.partner} with ${armed.subject.label}`, short: words.partner, picked };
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
 * a badge naming each other. A creature with an attack requirement carries
 * core's words for it from the start. Display only; the answer is the draft. */
function withPairs(model: PlayTableModel, pairing: TablePairing, asked: DecisionRequest, picks: TableDraft): PlayTableModel {
  const pairs = draftedPairs(pairing, picks);
  const required = pairing.slots.filter((slot) => slot.requirement && slot.subject.handle);
  if (!pairs.length && !required.length) return model;
  const tones = new Map(model.opponents?.map((seat) => [seat.id, seat.tone ?? 0]));
  const seatOf = new Map<string, string>();
  model.opponents?.forEach((seat) => seat.cards.forEach((card) => seatOf.set(card.id, seat.id)));
  const extra = new Map<string, { attack?: PlayCard['attack']; marks: PlayBadge[] }>();
  const at = (id: string) => { let e = extra.get(id); if (!e) extra.set(id, e = { marks: [] }); return e; };
  for (const slot of required) at(slot.subject.handle!).marks.push({ key: 'requirement', short: '', icon: 'attack', label: slot.requirement!, tone: 'accent' });
  const into = new Map<string, string[]>();
  for (const { slot, partner } of pairs) {
    const subject = slot.subject.handle;
    if (!subject) continue;
    const c = asked.candidates[partner.index];
    if (pairing.role === 'attack') {
      const seat = c?.candidate === 'player' ? seatHandle(c.player) : partner.handle ? seatOf.get(partner.handle) : undefined;
      const short = `→ ${c?.candidate === 'player' ? c.player + 1 : commanderShort(partner.label)}`;
      at(subject).attack = { seat: seat ?? '', short, label: `Will attack ${partner.label}`, tone: seat ? tones.get(seat) ?? 0 : 0 };
    } else {
      // A copy's number ("Saproling · 2") stays where the name does not fit.
      const [name = '', copy] = partner.label.split(' · ');
      at(subject).marks.push({ key: `pair:${partner.index}`, short: pairing.role === 'block' ? 'Blocks' : '→', named: commanderShort(name), ...(copy ? { value: `· ${copy}` } : {}),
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
    return { ...c, ...(e?.attack ? { attack: e.attack } : {}), ...(e?.marks.length ? { marks: [...(c.marks ?? []), ...e.marks.map((m) => ({ ...m, choice: true }))] } : {}), ...(attachments ? { attachments } : {}) };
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
  /** CR 400.7: keep the disclosed name even if the maker is sacrificed for mana. */
  readonly makers: ReadonlyMap<string, string>;
}

/** A move shown before core confirms it: where the card goes, or a pass. */
type Move = { readonly token: string; readonly to: 'lands' | 'stack' | 'pass'; readonly id: string };
const MOVES: Partial<Record<string, Move['to']>> = { play_land: 'lands', cast: 'stack', cast_granted: 'stack', pass: 'pass' };

/** The table as a move from the hand leaves it: a land in its matching
 * stack or a new slot, a spell on top of the stack. Display only. */
function withMove(model: PlayTableModel, move: Move | null): PlayTableModel {
  const card = move && move.to !== 'pass' ? model.hand.cards.find((c) => c.id === move.id) : undefined;
  if (!move || !card) return model;
  const hand = { ...model.hand, cards: model.hand.cards.filter((c) => c !== card) };
  if (move.to === 'stack') return { ...model, hand, stack: { id: 'stack', label: 'Stack', ...model.stack, cards: [...model.stack?.cards ?? [], card] } };
  const land = { ...card, tapped: false };
  return { ...model, hand, battlefield: model.battlefield.map((row) => row.map((lane) => lane.id === 'lands' ? { ...lane, cards: [...lane.cards, land] } : lane)) };
}

/** The table with card `id`, in hand or on the battlefield, shown as what
 * the viewer is answering, and the cards `apart` (handles, space-separated)
 * out of their piles. Display only. */
function withCurrent(model: PlayTableModel, id: string, apart: string): PlayTableModel {
  const alone = new Set(apart.split(' '));
  return mapCards(model, (card) => card.id === id ? { ...card, current: true, stackKey: null } : alone.has(card.id) ? { ...card, stackKey: null } : card);
}

/** The table with these permanents shown tapped. While a cost is paid
 * (`held`: what was tapped when it began), one tapped since is committed
 * instead, in its untapped place. Display only. */
/** Every card in play and in hand, opponents' included, through `card`. */
function mapCards(model: PlayTableModel, card: (c: PlayCard) => PlayCard): PlayTableModel {
  const each = (c: PlayCard): PlayCard => { const next = card(c); return next.attachments ? { ...next, attachments: next.attachments.map(each) } : next; };
  const rows = (rows: readonly (readonly PlayLane[])[]) => rows.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(each) })));
  return { ...model, hand: { ...model.hand, cards: model.hand.cards.map(each) }, battlefield: rows(model.battlefield),
    ...(model.opponents ? { opponents: model.opponents.map((seat) => ({ ...seat, cards: seat.cards.map(each), ...(seat.battlefield ? { battlefield: rows(seat.battlefield) } : {}) })) } : {}) };
}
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

/** Trigger rules as the host keeps them, every game's and this game's, and
 * this game's ability mutes. */
export interface TableRules {
  readonly every: readonly PassRule[];
  readonly game: readonly PassRule[];
  readonly mutes: readonly AbilityMute[];
}
const NO_RULES: TableRules = { every: [], game: [], mutes: [] };
interface RuleDraft { readonly whose: RuleWhose; readonly stopIfTargeted: boolean; readonly keep: 'game' | 'every' }
const WHOSE = [{ value: 'anyone', label: "Anyone's" }, { value: 'opponents', label: "Opponents'" }, { value: 'mine', label: 'Mine' }] as const;
const KEEP = [{ value: 'game', label: 'This game' }, { value: 'every', label: 'Every game' }] as const;
const WHOSE_WORDS: Record<RuleWhose, string> = { anyone: "anyone's", opponents: "opponents'", mine: 'mine' };

/** A stack card's name without its kind: "Impact Tremors: trigger" is Impact Tremors. */
function sourceName(name: string | undefined): string | undefined {
  return name?.replace(/: (trigger|ability)$/, '');
}

/** A stack object's card in the latest view that held it. */
function lastStacked(beats: LiveBeats | undefined, id: string): PlayCard | undefined {
  const step = beats?.trail.findLast((s) => s.observation.view.stack.some((e) => (e.handle ?? e.spell) === id));
  return step && beats!.stackAt(step)?.find((card) => card.id === id);
}

/** One line of what the host passed this turn: by its cause, counted. */
interface PassEntry {
  readonly id: string;
  readonly name: string;
  readonly sub: string;
  /** The object's picture as it was passed: it has usually left since. */
  readonly image: string | null;
  readonly times: number;
  /** Passed by a yield: counted while one holds. */
  readonly yielded: boolean;
  /** A rule's key: Remove drops the rule. */
  readonly rule?: TriggerKey;
  /** A step without a stop: Stop here adds it. */
  readonly stop?: { readonly side: 'own' | 'others'; readonly step: StopStep };
}
/** Names a log line needs from the table: a rule's, an object's, the
 * picture and the turn's owner. */
interface PassNames {
  readonly name: (key: TriggerKey, object?: string | null) => string;
  readonly object: (id: string) => string | undefined;
  readonly until: (id: string) => string | undefined;
  readonly image: (pass: PilotPass) => string | null | undefined;
  readonly owner: string;
}
function passEntry(pass: PilotPass, index: number, names: PassNames): PassEntry {
  const why = pass.why;
  const base = { id: `${index}`, image: pass.object ? names.image(pass) ?? null : null, times: pass.times, yielded: why.kind === 'yield' };
  if (why.kind === 'rule') return { ...base, name: names.name(why.key), sub: `Always pass, ${WHOSE_WORDS[why.whose]}`, rule: why.key };
  if (why.kind === 'declare') return { ...base, image: null, name: why.attack ? 'No attacks' : 'No blocks',
    sub: why.why === 'none' ? (why.attack ? 'Nothing can attack' : 'Nothing can block') : DECLARE_LABELS[why.why],
    ...(why.why === 'stops' ? { stop: { side: 'own', step: 'declare_attackers' } as const } : {}) };
  const name = pass.object ? names.object(pass.object) ?? 'Stack object' : `${names.owner}, ${stepName(pass.step)}`;
  if (why.kind === 'yield') {
    const until = why.until;
    const held: PriorityYield = until.kind === 'object' ? { ...until, name: names.until(until.id) ?? 'this object' }
      : until.kind === 'run' ? { ...until, name: names.name(until.key, pass.object) } : until;
    return { ...base, name, sub: yieldLabel(held).replace(/^Passing until/, 'Until') };
  }
  if (why.kind === 'own') return { ...base, name, sub: 'Yours' };
  if (why.kind === 'announce') return { ...base, name, sub: 'Only payable cost' };
  const sub = why.kind === 'step' ? 'No stop' : why.kind === 'idle' ? 'Nothing to play' : 'No attack on you';
  return { ...base, name, sub, ...(why.kind === 'step' ? { stop: { side: pass.own ? 'own' : 'others', step: pass.step as StopStep } } : {}) };
}

/** JSON with object keys sorted: one yield as both the client and the host write it. */
function canonical(value: unknown): string {
  return JSON.stringify(value, (_key, v: unknown) => v && typeof v === 'object' && !Array.isArray(v)
    ? Object.fromEntries(Object.entries(v).filter(([, x]) => x != null).sort(([a], [b]) => a < b ? -1 : 1)) : v);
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
