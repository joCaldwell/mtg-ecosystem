import { allByName, byName, seatName as tableName } from '../../presentation/seat-names.ts';
import type { Vote } from '../../presentation/reveal-feed.ts';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { GALLERY_DISPLAY, HotkeySheet, PlayReference, PlayTable, TableDecisionBar, TableAction, TableActions, TableMenu, type GalleryDisplay, type PlayCard, type PlayCasts, type PlayFace, type PlayReveal, type PlayRows, type PlaySettings, type TableMenuItem } from '@multiverse/game-ui';
import { seenFaceDown } from '@multiverse/game-ui/badges';
import { bindingKey, type DecisionCompletion, type DecisionRequest, type Label } from '../../decisions/controls.ts';
import { lateSpace } from '../../decisions/late-space.ts';
import { castPool, libraryCards, libraryLayout } from '../../decisions/library-view.ts';
import { unasked } from '../../mana/cost.ts';
import { finishAnswer, poolText, type Advise, type Pilot, type PilotNamed } from '../../decisions/payment.ts';
import type { HeldPasses, PriorityStops } from '../../decisions/priority-stops.ts';
import { chooseTablePick, keepsTargets, onTableHandles, modeSlotNames, openingTableDraft, pilePrompt, promptTableOptions, seatHandle, tableAnswer, tableDraftComplete, tablePick, namedSlots, type TableDraft, type TableOption } from '../../decisions/table-choice.ts';
import { dropTablePairs, pairHandles, redraft, tablePairing, type TablePairing } from '../../decisions/table-pairing.ts';
import type { QueuedCoin } from '../../presentation/coin-feed.ts';
import type { CombatForecast } from '../../presentation/combat-forecast.ts';
import { putsCastsAway } from '../../presentation/live-casts.ts';
import { fromTop } from '../../presentation/library-words.ts';
import type { LiveLogPanel } from '../../presentation/live-log-panel.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { seatTones, sourceOracle, type PrintedSource, type View } from '../../presentation/live-printings.ts';
import type { FindNames } from '../../presentation/live-names.ts';
import { aboutLine, askedBy, stackAliases, withReminder } from '../../presentation/live-stack.ts';
import { seatOwns } from '../../presentation/log-lines.ts';
import type { CommandSnapshot, DecisionIntent } from '../../session/command.ts';
import type { CheckDraft } from '../../session/controller.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../../session/live-decision.ts';
import type { TrailStep } from '../../session/read-state.ts';
import { useDraftCheck } from '../decisions/useDraftCheck.ts';
import { useDecisionMats, usePanorama } from './use-panorama.ts';
import { useBoardFocus, useDecisionBoard } from './board-focus.ts';
import { LIVE_HOTKEYS, REPLAY_HOTKEYS } from './live-hotkeys.ts';
import { liveThumb } from './live-media.tsx';
import { LiveBar, type LiveBack, type PassOffer } from './LiveBar.tsx';
import { muteOffers } from './ability-mutes.ts';
import type { Company } from './company.ts';
import { useLiveDecisionBand } from './LiveDecisionBand.tsx';
import { clickable, declareStep, foesOf, handByName, MOVES, NO_CARDS, NO_RULES, partnerBoard, sharedBoard, sourceName, tableCards, withHandOrder, type BrowseState, type DraftState, type DraftStep, type LiveBeats, type Move, type TableRules } from './live-table-model.ts';
import { useStackDecision } from './StackDecision.tsx';
import { useLiveAdapter } from './use-live-adapter.ts';
import { useOutLine } from './use-out-line.ts';
import { useLiveAutopilot } from './use-live-autopilot.ts';
import { useLiveBar } from './use-live-bar.tsx';
import { liveDungeons } from '../../presentation/live-dungeons.ts';
import { useLiveDrawers } from './use-live-drawers.tsx';
import { useLiveForm } from './use-live-form.tsx';
import { useLivePayment } from './use-live-payment.ts';
import { useLivePiles } from './use-live-piles.ts';
import { useLiveStage } from './use-live-stage.tsx';
import { useLiveTableView } from './use-live-table-view.ts';
import { useStackBeats } from './use-stack-beats.ts';
import { useTableSignals } from './use-table-signals.ts';
import { useMoveTitle, useMoveTone } from './your-move.ts';
import styles from './LivePlayTable.module.css';

export type { LiveBeats, TableRules } from './live-table-model.ts';

const SETTINGS: PlaySettings = { textCards: false, activation: 'click' };
/** Live cards are chosen through core's candidates, never selected. */
const NONE: ReadonlySet<string> = new Set();
/** Zones whose cards a small pick shows on the centred stage, beside another
 * player's revealed hand. */
const PILED: ReadonlySet<string> = new Set(['library', 'graveyard', 'exile']);
const NO_PRINTED: ReadonlyMap<string, PrintedSource> = new Map();
const NO_TRAIL: readonly TrailStep[] = [];
const NO_OFFERS: readonly PassOffer[] = [];

/** The live game on the shared table under one top bar. Core supplies
 * every choice: the table lights exactly the candidates it offers, a click
 * on one chooses it, and the row above the hand holds the choices that name
 * nothing on the table, with confirming. Pass (Space) and the yields sit in
 * the bar. Combat declarations pair by clicking a creature, then what it
 * attacks or blocks. The host's autopilot passes by the phase stops and
 * yields the bar edits. Shapes the table cannot
 * answer by clicking (amounts, splits, sections) are forms in the bar.
 * Nothing here decides legality. */
export function LivePlayTable({ model, view, forecast, draft, request, enabled, onIntent, status, limit, command, stops, onStopsChange, rules = NO_RULES, onRulesChange, held, onHeldChange,
  manaWarning, onManaWarningChange, moveSound = false, onMoveSoundChange, effectsAuto = true, onEffectsAutoChange, effectMarks = false, onEffectMarksChange, mats, onMatsChange, rows = 'auto', onRowsChange, cardMarks = true, onCardMarksChange, textCards = false, onTextCardsChange, gallery = GALLERY_DISPLAY, onGalleryChange, log, printed = NO_PRINTED, passedSource, coin, coinSources, onCoinDone, reveal, onRevealDone, checkDraft, findNames, advise, pilot, back, replay, menu = [], over = null, endNote = null, company, cursor = '', ended = false, winner, beats, departed, stackFlight, casts, castsFolded = false, onCastsFoldedChange, onCastsSeen, startHand, keptHand, onHandOrder }: {
  readonly model: LiveTableModel;
  readonly view: View;
  /** The view's rows on what combat damage will do, by attacked player. */
  readonly forecast?: readonly CombatForecast[] | undefined;
  /** The decision captured with its command context; see LiveDecisionDraft. */
  readonly draft: LiveDecisionDraft | null;
  /** The decision in the latest observation. */
  readonly request: DecisionRequest | null;
  readonly enabled: boolean;
  readonly onIntent: (intent: DecisionIntent) => void;
  /** Notes for the row above the hand, such as a choice being saved or
   * sent, or the connection; none when there is nothing to say. */
  readonly status?: ReactNode;
  /** The bar of a game held at a limit (LimitPause); its Go on waits for `flushStops`. */
  readonly limit?: ((flushStops: () => Promise<unknown> | null) => ReactNode) | null;
  /** The command lifecycle, so an automatic pass is sent once per decision
   * and a refused one hands the decision back to the player. */
  readonly command: CommandSnapshot;
  /** The viewer's phase stops, kept by the host in this browser only. */
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  /** Always pass rules: every game's and this game's, kept by the host. */
  readonly rules?: TableRules;
  readonly onRulesChange?: ((rules: TableRules) => void) | undefined;
  /** The passes this tab held here before a reload, and each change to them. */
  readonly held?: HeldPasses | null | undefined;
  readonly onHeldChange?: ((held: HeldPasses) => void) | undefined;
  /** A short tone when it becomes the viewer's move; the host keeps the choice. */
  readonly manaWarning: boolean;
  readonly onManaWarningChange: ((on: boolean) => void) | undefined;
  readonly moveSound?: boolean;
  readonly onMoveSoundChange?: ((on: boolean) => void) | undefined;
  /** Whether the Effects panel opens by itself when effects begin (a
   * setting the host keeps); the Effects button opens or closes it now. */
  readonly effectsAuto?: boolean;
  readonly onEffectsAutoChange?: ((on: boolean) => void) | undefined;
  /** Ongoing effects show as marks on the table; the host keeps the choice. */
  readonly effectMarks?: boolean;
  readonly onEffectMarksChange?: ((on: boolean) => void) | undefined;
  readonly mats: number;
  readonly onMatsChange: (count: number) => void;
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
  /** The face of what the host kept with a pass. */
  readonly passedSource?: (named: PilotNamed) => PlayFace | null;
  readonly coin?: QueuedCoin | undefined;
  readonly coinSources?: ReadonlyMap<string, PrintedSource> | undefined;
  readonly onCoinDone?: (id: number) => void;
  /** The oldest reveal not yet shown (reveal-feed.ts), its cards and source resolved. */
  readonly reveal?: (Omit<PlayReveal, 'seat' | 'player' | 'votes'> & { readonly player: number; readonly vote?: Vote }) | undefined;
  readonly onRevealDone?: (id: number) => void;
  readonly checkDraft: CheckDraft;
  /** The host's search of every card's name. */
  readonly findNames?: FindNames | undefined;
  /** Core's payment advice for the current decision; none means manual payment only. */
  readonly advise?: Advise | undefined;
  /** The host's autopilot for this seat: pass stops and auto-pay. */
  readonly pilot?: Pilot | undefined;
  /** Playback controls in place of the live decision bar. */
  readonly replay?: ReactNode;
  /** The way out of the game, at the start of the bar. */
  readonly back?: LiveBack | undefined;
  /** Session details and actions for This game. */
  readonly menu?: readonly TableMenuItem[];
  /** The game is over or stopped: the bar says so ("Seat 4 wins") in place of who acts. */
  readonly over?: string | null;
  /** Why an interrupted game ended, shown in the end bar while the table is open. */
  readonly endNote?: string | null;
  /** The other people of a shared game. */
  readonly company?: Company | undefined;
  /** Where the game's events stand. */
  readonly cursor?: string | undefined;
  /** The rules ended the game (a pause or stop does not): the felt shows the
   * winner's board, none on a draw, and the stack shows empty. */
  readonly ended?: boolean;
  readonly winner?: number | undefined;
  /** Resolution beats; without them the stack snaps to each view. */
  readonly beats?: LiveBeats | undefined;
  /** A departed option's card, by its supplied last-known face or as this seat last saw it. */
  readonly departed?: ((handle: string, oracle?: string | null, name?: string) => PlayCard | undefined) | undefined;
  /** How long a new object travels to the stack, in ms. */
  readonly stackFlight: number;
  /** What the bots cast, listed beside the hand. */
  readonly casts?: Pick<PlayCasts, 'groups'> | null | undefined;
  /** That list folded to its title line; the host keeps the choice. */
  readonly castsFolded?: boolean;
  readonly onCastsFoldedChange?: ((folded: boolean) => void) | undefined;
  /** The viewer acted on their own turn. */
  readonly onCastsSeen?: (() => void) | undefined;
  /** The opening hand's card names, in the order the viewer had them. */
  readonly startHand?: readonly string[] | undefined;
  /** The hand's card ids as this tab last had them, and where each new order goes. */
  readonly keptHand?: readonly string[] | null | undefined;
  readonly onHandOrder?: ((order: readonly string[]) => void) | undefined;
}) {
  const scope = useRef<HTMLDivElement>(null);
  const own = seatHandle(view.viewer);
  // The hand's order is the player's own: a drag reorders it here, as in
  // the playtester; cards that arrive join at the end.
  const [handOrder, setHandOrder] = useState<readonly string[]>(() => keptHand ?? handByName(model.hand.cards, startHand ?? []));
  useEffect(() => { onHandOrder?.(handOrder); }, [handOrder, onHandOrder]);
  const ordered = useMemo(() => withHandOrder(model, handOrder), [model, handOrder]);
  const handIds = ordered.hand.cards.map((card) => card.id);
  // A cancelled cast brings its card back as a new object: it takes the place it was cast from.
  const casting = view.stack.some((entry) => entry.controller === view.viewer && !entry.cast_complete);
  const handWas = useRef(ordered.hand.cards);
  useLayoutEffect(() => {
    if (casting) return;
    const now = ordered.hand.cards, was = handWas.current, back = now.filter((card) => !was.some(({ id }) => id === card.id));
    handWas.current = now;
    let order = handIds;
    // `at` follows the old order: each returned card goes behind the one before it there, wherever that lies now.
    let at: string | null = null;
    for (const card of was) {
      if (handIds.includes(card.id)) { at = card.id; continue; }
      const again = back.findIndex(({ face }) => face.name === card.face.name);
      if (again < 0) continue;
      const [{ id }] = back.splice(again, 1) as [PlayCard], rest = order.filter((other) => other !== id);
      order = rest.toSpliced(at === null ? 0 : rest.indexOf(at) + 1, 0, id);
      at = id;
    }
    if (order !== handIds) setHandOrder(order);
  }, [casting, ordered]);
  const cards = useMemo(() => tableCards(model), [model]);
  // The seat still in that follows the viewer in the engine's turn order,
  // for the felt while a turn the viewer left is still theirs.
  const liveOrder = view.live_turn_order, mine = liveOrder.indexOf(view.viewer);
  const after = (p: number) => (p - view.viewer + view.players.length) % view.players.length;
  const next = mine >= 0 ? liveOrder.length > 1 ? liveOrder[(mine + 1) % liveOrder.length] : undefined
    : [...liveOrder].sort((a, b) => after(a) - after(b))[0];
  const boardFocus = useBoardFocus({ turn: view.turn.number, active: view.turn_owner, viewer: view.viewer, out: !!model.player.out, next, ended, winner });
  const layout = usePanorama(model, mats, boardFocus.setFocus);
  const { show: setFocus } = layout;
  const focus = layout.active ? null : boardFocus.focus;
  const goHome = useMemo(() => focus ? () => setFocus(null) : null, [focus, setFocus]);
  const since = layout.active ? undefined : boardFocus.since;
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
  const foes = useMemo(() => foesOf(view, cards), [view, cards]);
  const boardOf = (ids: readonly (string | null | undefined)[]) => sharedBoard(ids, opponentCards, foes, focus);
  const chipNames = useMemo(() => new Map([[model.player.id ?? own, model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]),
    [model.player, model.opponents, own]);
  const seatName = (player: number) => player === view.viewer ? 'You'
    : model.opponents?.find((seat) => seat.id === seatHandle(player))?.name ?? tableName(player);
  const labels = useMemo<Label[]>(() => [
    ...[...cards.values()].map((card) => ({ handle: card.id, name: card.face.name, ...(card.hiddenFace && { hidden: card.hiddenFace.name }) })),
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
  // Targets are chosen for the top entry, whose modes are announced (CR 601.2b-c).
  const modeLabels = view.stack.at(-1)?.chosen_mode_labels;
  // Join the host's original-target wording to the displayed seat or whose
  // card it is, just as for player candidates. The deciding seat already has a local label.
  const explanation = useMemo(() => {
    const said = modeSlotNames(allByName(draft?.explanation ?? null), asked, modeLabels);
    const piled = asked && said ? asked.reason.reason === 'separate_piles' ? asked.candidates.map((c) => c.candidate === 'object' ? c.object : '') : (said.candidates ?? []).flatMap((c) => c.objects ?? []) : [];
    const held = piled.map((h) => view.objects.find((o) => o.handle === h)), owner = held[0]?.owner;
    const theirs = owner !== undefined && owner !== view.viewer && held.every((o) => o?.owner === owner && o.zone.zone !== 'battlefield') ? chipNames.get(seatHandle(owner)) ?? null : null;
    const source = said?.source, does = source?.kind === 'activated' && asked?.reason.reason === 'targets' ? { source: { ...source, text: withReminder(source.text, printed.get(source.oracle_id)?.text) } } : {};
    const context = said && { ...said, ...does, ...(asked ? { prompt: pilePrompt(asked, said, theirs) } : {}), name: askedBy(said.name, said.source, view, model.stack?.cards ?? NO_CARDS) };
    // Effects on the same damage go by their cards, where each name stands for one line.
    const lines = new Map<string, Set<string>>(), byCard = (effect: string) => { const at = view.effects?.find((e) => e.handle === effect); return at && printed.get(at.origin.oracle_id ?? '')?.name; };
    for (const { hit } of context?.candidates ?? []) { const by = hit?.label && byCard(hit.effect); if (by) lines.set(by, (lines.get(by) ?? new Set()).add(hit.label!)); }
    if (context && lines.size) return { ...context, candidates: context.candidates!.map((c) => {
      const by = c.hit?.label ? byCard(c.hit.effect) : undefined;
      return by && lines.get(by)!.size === 1 ? { ...c, text: c.text.replace(c.hit!.label!, by) } : c;
    }) };
    if (!context?.slots?.some(({ original }) => original)) return context;
    // Whose the old target is tells it from its twins; its number stays only between one player's own.
    const whose = ({ name, object, stack }: NonNullable<NonNullable<typeof context.slots>[number]['original']>) => {
      const held = object ? view.objects.find((o) => o.handle === object) : undefined;
      const seat = held?.zone.zone === 'battlefield' ? held.controller : stack ? view.stack.find((row) => row.handle === stack)?.controller : undefined;
      if (!name || seat === undefined) return null;
      const alone = held && view.objects.filter((o) => o.zone.zone === 'battlefield' && o.controller === seat && o.oracle_id === held.oracle_id).length === 1;
      return `${seat === view.viewer ? 'your' : `${chipNames.get(seatHandle(seat)) ?? tableName(seat)}'s`} ${alone ? name.replace(/ · \d+$/, '') : name}`;
    };
    let prompt = context.prompt;
    const slots = context.slots.map((slot) => {
      const old = slot.original;
      if (!old) return slot;
      if (old.player == null || old.name) {
        const said = whose(old), was = `was ${old.name}`;
        if (!said) return slot;
        prompt = prompt.replace(was, `was ${said}`);
        return { ...slot, name: slot.name.replace(was, `was ${said}`) };
      }
      const seat = chipNames.get(seatHandle(old.player));
      if (!seat) return slot;
      if (context.slots?.length === 1) prompt = `${prompt} · was ${seat}`;
      return { ...slot, name: `${slot.name} ${seat}` };
    });
    return { ...context, prompt, slots };
  }, [draft?.explanation, asked, modeLabels, chipNames, printed, view.stack, model.stack]);

  // Library arrangements (scry, surveil, ordering) are answered in the
  // library panel or on the stage, never by table clicks.
  const handKey = handIds.join(' ');
  const theirs = (h: string) => { const o = view.objects.find((x) => x.handle === h); return o?.zone.zone === 'hand' && o.owner !== view.viewer ? o.owner : null; };
  const library = useMemo(() => asked ? libraryLayout(asked, (h) => !!cardAt(h), (h) => handIds.includes(h),
    (h) => theirs(h) !== null || PILED.has(view.objects.find((x) => x.handle === h)?.zone.zone ?? ''), explanation,
    (h) => { const seat = theirs(h); return seat === null ? [] : view.objects.flatMap((o) => (theirs(o.handle) === seat && cardAt(o.handle) ? [o.handle] : [])); },
    (h) => libraryCards(view, (id) => !!cardAt(id), h), fromTop, (h) => {
      const held = view.objects.find((o) => o.handle === h && o.zone.zone === 'library' && o.owner !== view.viewer);
      return held ? byName(seatOwns(view, held.owner)) : null;
    }) : null,
  [asked, explanation, cards, aliases, handKey, view]);
  const pick = useMemo(() => {
    const found = asked && !library ? tablePick(asked, labels, explanation) : null;
    return found && onTableHandles(found, aliases);
  }, [asked, library, labels, explanation, aliases]);
  const pairing = useMemo(() => asked && !pick && !library ? tablePairing(asked, labels, explanation) : null, [asked, pick, library, labels, explanation]);

  // No current request (or a new one) drops the draft, pairs included.
  const identity = binding && asked && request ? JSON.stringify([bindingKey(binding), asked.candidates, asked.shape]) : '';
  const opening = asked ? openingTableDraft(asked, castPool(asked, explanation, (id) => reachable.has(id), (id) => !!cardAt(id)).length) : [];
  // The attack or block last sent: Redeclare opens the question again with its picks.
  const [declared, setDeclared] = useState<{ readonly step: string; readonly role: TablePairing['role']; readonly pairs: ReturnType<typeof pairHandles>; readonly again?: true } | null>(null);
  const kept = () => declared?.again && asked && pairing?.role === declared.role && declared.step === declareStep(view) ? redraft(asked, pairing, declared.pairs) : null;
  const fresh = (): DraftState => ({ identity, picks: kept() ?? opening, focus: null, armed: null, past: [] });
  const [local, setLocal] = useState<DraftState>(fresh);
  // A new decision or binding drops the draft while rendering, so a stale
  // pick can never be confirmed for one frame. A moment with no decision
  // keeps the unsent draft in memory: the identical binding brings it back.
  // A seat switch remounts the table, so it never carries over.
  const state = local.identity === identity ? local : fresh();
  if (state !== local && identity) setLocal(state);
  /** One local step of the draft; Esc takes the last one back. A step to
   * where the draft already stood, such as un-choosing, takes back those after it. */
  const draftStep = (next: Partial<DraftStep>) => {
    const { picks, focus, armed, pack = null } = state, to = { picks, focus, armed, pack: 'armed' in next ? null : pack, ...next };
    const stood = state.past.findIndex((was) => was.picks === to.picks && was.focus === to.focus && was.armed === to.armed && was.pack?.join() === to.pack?.join());
    setLocal({ ...state, ...to, past: stood < 0 ? [...state.past, { picks, focus, armed, pack }] : state.past.slice(0, stood) });
  };
  const stepBack = (): boolean => {
    const last = state.past.at(-1);
    if (!last) return false;
    setLocal({ ...state, ...last, past: state.past.slice(0, -1) });
    return true;
  };

  // Esc undoes in the order things were done: a pick made on the shown board goes back before that board closes.
  const shownAt = useRef({ focus, identity, steps: 0 });
  if (shownAt.current.focus !== focus || shownAt.current.identity !== identity) shownAt.current = { focus, identity, steps: state.past.length };
  // Back can take back steps from before the board opened.
  shownAt.current.steps = Math.min(shownAt.current.steps, state.past.length);
  // An answered draft outlives its question; Esc is the table's again.
  const shownSince = Math.min(since ?? Infinity, shownAt.current.steps);
  const pickedHere = current && state.past.length > shownSince;

  const [browse, setBrowse] = useState<BrowseState | null>(null);
  const [moved, setMoved] = useState<Move | null>(null);
  // The attackers the viewer chose to exert: the view marks them only once the attack is paid for.
  const [exerted, setExerted] = useState<readonly string[]>([]);
  // The decision the last answer went to (a refusal shows only there).
  const answeredFor = useRef('');
  // Set only while a pass is sent: a pass never closes a browse.
  const sendingPass = useRef(false);
  const [late] = useState(lateSpace);
  // The request whose primary was pressed: only that press spins it.
  const pressed = useRef('');
  const requestKey = request ? `${request.player}:${request.token}` : '';
  const passKey = asked ? `${asked.player}:${asked.token}` : '';
  const inFlight = command.phase === 'sending' || command.phase === 'unresolved';
  const refused = !inFlight && command.disposition !== null && command.disposition !== 'consumed';
  // A land played, a spell cast or a pass shows its result from the click
  // until core's next decision; a refused answer drops it.
  const move = moved && request?.token === moved.token && !refused ? moved : null;
  const tones = useMemo(() => seatTones(view), [view]);

  // Sends the stops still waiting, set below by the autopilot.
  const flushStops = useRef<() => Promise<unknown> | null>(() => null);
  function send(picks: TableDraft): boolean {
    if (!asked || !tableDraftComplete(asked, picks)) return false;
    if (asked.reason.reason === 'attackers') setExerted([]);
    if (pairing && pairing.role !== 'pair') setDeclared({ step: declareStep(view), role: pairing.role, pairs: pairHandles(pairing, picks) });
    if (asked.reason.reason === 'optional_attack_costs')
      setExerted(picks.flat().flatMap((i) => { const c = asked.candidates[i]; return c?.candidate === 'object' && explanation?.candidates?.[i]?.verb === 'Exert' ? [c.object] : []; }));
    return respond(tableAnswer(asked, picks));
  }
  /** Sends an answer to the current decision; false when nothing was sent. */
  function sendIntent(intent: DecisionIntent) {
    answeredFor.current = requestKey;
    if (!autopilot.forcing) { actedOnTurn?.(); late.acted(); }
    // An answer sent while browsing makes the browse serve this decision; a pass makes it serve none.
    const pass = sendingPass.current;
    setBrowse((was) => was && { ...was, served: pass ? undefined : requestKey });
    // A second answer sent while the stops go out finds the first on its way, and the session drops it.
    const stopsOut = flushStops.current();
    if (stopsOut) void stopsOut.then(() => onIntent(intent));
    else onIntent(intent);
  }
  function respond(response: DecisionCompletion['response']): boolean {
    if (!current || !draft || !binding) return false;
    // Where core offers no Redeclare, Cancel is the way back to the picks.
    if (response.answer === 'cancel') setDeclared((sent) => sent && explanation?.production && !explanation.production.exit ? { ...sent, again: true } : null);
    const intent = originalDecisionIntent(draft, { binding: { ...binding }, response });
    if (intent) sendIntent(intent);
    return !!intent;
  }
  /** Gives up a declaration that costs too much, to choose again from its picks. */
  const redeclare = () => { if (respond(finishAnswer(true))) setDeclared((sent) => sent && { ...sent, again: true }); };
  const moveFor = (option: TableOption) => {
    const c = asked?.candidates[option.index];
    const to = c?.candidate === 'action' ? MOVES[c.action.action] : undefined;
    if (asked && to && (to === 'pass' || (option.handle && handIds.includes(option.handle)))) setMoved({ token: asked.token, to, id: option.handle ?? '' });
  };

  const openingAction = asked?.reason.reason === 'opening_hand_action';
  const offered = (handle: string) => pick?.options.filter((option) => option.handle === handle) ?? [];
  const galleryOnRef = useRef(false);
  /** A click offering these options: one completes a single pick; otherwise
   * the draft takes the next pick core allows, or gives one back. `worded`: a
   * bar button that says what it does, not a card. */
  function take(options: readonly TableOption[], worded = false) {
    if (!asked || !pick) return;
    // In the Gallery a single card picked is drafted too, and confirmed.
    if ((pick.single && (!galleryOnRef.current || worded)) || openingAction) { if (options.length === 1 && send([[options[0]!.index]])) moveFor(options[0]!); return; }
    // A single pick in the Gallery: another card takes the slot, the same one gives it back.
    const next = chooseTablePick(asked, state.picks, options, pick.single ? 0 : namedSlots(asked, explanation) ? state.armed : null);
    // The one card on offer stays chosen: a click on it means it.
    if (next && !(pick.single && !next[0]!.length && opening[0]?.length)) draftStep({ picks: next, focus: null, armed: null });
  }
  // Whether `take` would change the answer: a held pick stays lit as chosen;
  // otherwise core's bounds, such as a slot at its max, must leave it room.
  // `held` false asks it of a held pick too: one in a taken slot never changes.
  const takes = (options: readonly TableOption[], held = true) => !asked || !pick || pick.single || openingAction
    || (held && options.some((option) => state.picks[option.slot]?.includes(option.index)))
    || chooseTablePick(asked, state.picks, options, namedSlots(asked, explanation) ? state.armed : null) !== null;

  // Combat playback has no draft. Only the host's current priority can pass.
  const live = beats?.liveDuringCombat;
  const actedOnTurn = putsCastsAway(view) ? onCastsSeen : undefined;
  const pilotRequest = live ? live.decision : request;
  const autopilot = useLiveAutopilot({
    view: live?.view ?? view, request: pilotRequest, asked, context: draft?.explanation, current, command, stops, rules, onRulesChange, held, onHeldChange, manaWarning, pilot, printed, cardAt,
    requestKey: pilotRequest ? `${pilotRequest.player}:${pilotRequest.token}` : '', passKey, inFlight, move, send, respond, sendingPass,
    onYield: () => { actedOnTurn?.(); late.acted(); }, onPassed: (token) => setMoved({ token, to: 'pass', id: '' }), holdDecisionToken: back?.holdDecisionToken, shared: !!company,
  });
  flushStops.current = autopilot.flushStops;

  const payment = useLivePayment({
    view, asked, draft, request, explanation, current, inFlight, identity, requestKey,
    pick, browse, cardAt, advise, pilot, autopilot, late, respond, onTake: take,
  });

  const stage = useLiveStage({
    model, hand: ordered.hand.cards, view, request, asked, explanation, current, identity, requestKey, library, pick, pairing,
    passing: autopilot.passing, forcing: autopilot.forcing, sources: payment.sources, running: payment.running,
    aliases, reachable, cards, cardAt, chipNames, focus, gallery, onGalleryChange, browse, setBrowse, findNames, send, respond,
  });
  galleryOnRef.current = stage.galleryOn;

  // The viewer's simultaneous triggers (CR 603.3b) order with the first to
  // resolve first, from core's listed order; the answer reads bottom to
  // top, so it is the shown order reversed.
  const ordering = current && pick && pick.ordered && explanation?.direction === 'resolves_last_first' && asked?.shape.shape === 'order'
    && asked.shape.min === asked.shape.items.length && asked.shape.max === asked.shape.items.length ? pick : null;
  // Those triggers, a pick among stack objects alone and a replacement's order show on the stage; what to copy is picked where it lies.
  const stackDecision = useStackDecision({ identity, current: !!current, ordering,
    choosing: current && pick && asked?.reason.reason !== 'priority' ? pick : null, replacing: asked?.reason.reason === 'replacement' && asked.candidates.some((c) => c.candidate === 'replacement'),
    outcomes: !!asked?.candidates.some((c) => c.candidate === 'replacement' && c.choice.kind === 'destroy'), picks: state.picks,
    stack: model.stack?.cards ?? NO_CARDS, cardAt, printed, passedSource, player: model.player.name,
    aboutOf: (handles) => aboutLine(handles.map((h) => view.objects.find((o) => o.handle === h)), (o) => { const card = cardAt(o.handle); return card ? (seenFaceDown(card) ?? card.face).name : 'a card'; }),
    effectOracle: (effect) => view.effects?.flatMap((e) => e.handle === effect && e.kind !== 'delayed_trigger' ? [sourceOracle(e.origin) ?? ''] : [])[0], title: explanation?.prompt ?? '',
    source: explanation?.name ?? sourceName(explanation?.source?.object ? cardAt(explanation.source.object)?.face.name : undefined) ?? null,
    rests: keepsTargets(explanation), onTake: take });

  const declaring = current && asked && (pairing?.role === 'attack' || pairing?.role === 'block') ? pairing : null;
  const attacking = declaring?.role === 'attack' ? declaring : null;
  const declaration = useDraftCheck(checkDraft, binding,
    current && (pairing?.role === 'attack' || pairing?.role === 'block')
      ? { answer: 'pick', picks: state.picks.map(row => [...row]) } : null);

  // Core's word on the attack: about the draft while the viewer picks, from
  // the last reply until the next one, else the view's. An answered draft's
  // holds until the view moves on.
  const picked = (picks: readonly (readonly number[])[]) => picks.some((row) => row.length > 0);
  const drafting = (pairing?.role === 'attack' || pairing?.role === 'block') && !!request && request.token === asked?.token && picked(state.picks);
  const forecastRows = drafting && declaration.checked?.answer === 'pick' && picked(declaration.checked.picks) ? declaration.result?.forecast : forecast;

  const piles = useLivePiles({ view, asked, pick, attacking, stackOf: (id) => cardAt(id)?.stackKey ?? null, on: current && !payment.running && !payment.sources && !openingAction, fate: explanation?.fate, state, draftStep });

  const form = useLiveForm({
    asked, labels, explanation, current, identity, pick, pairing, attacking, binding,
    checkDraft, cardAt, boardOf, chipNames, payment, respond,
    onSplitAttack: (ids, seat) => {
      const next = declaring && asked ? dropTablePairs(asked, declaring, state.picks, ids, seat) : null;
      if (next) draftStep({ picks: next, armed: null });
    },
    piles,
  });

  // A pick whose every candidate sits on one other seat's board shows that board;
  // the table comes back to the viewer's own board when the decision moves on.
  const picking = !!current && !!pick && asked?.reason.reason !== 'priority';
  const pickBoard = picking ? boardOf(pick!.options.map((option) => option.handle)) ?? null : null;
  // A payment (but not the choice of targets it went back to), or a pick among the viewer's own permanents or those in its front row, shows the viewer's board.
  const ownField = useMemo(() => new Set(view.objects.flatMap((o) => o.zone.zone === 'battlefield' && o.controller === view.viewer ? [o.handle] : [])), [view]);
  const handles = picking ? pick!.options.flatMap((o) => o.handle ? [o.handle] : []) : [];
  const boardPick = handles.some((handle) => ownField.has(handle) || opponentCards.has(handle));
  const ownBoard = !model.player.out && (!!payment.payment && asked?.reason.reason !== 'targets' || current && asked?.shape.shape === 'pay' || handles.length > 0 && !pickBoard && [ownField, foes].some((all) => handles.every((handle) => all.has(handle))));
  const partner = partnerBoard(pairing, state.armed, opponentCards);
  boardFocus.aims.current = picking ? new Set(pick!.options.map((option) => opponentCards.get(option.handle ?? '') ?? null)) : null;
  useDecisionBoard(identity, form.splitBoard, pickBoard, partner, state.past.length, shownSince, ownBoard, catching || inFlight, !current && request?.player !== view.viewer,
    !!request && request.player !== view.viewer || current && asked?.reason.reason === 'priority', current && asked?.reason.reason === 'attackers', boardFocus);

  // While the same request waits for its answer, keep its mat in view.
  const needed = current ? partner ?? form.splitBoard ?? pickBoard ?? null
    : request && request.token === asked?.token && request.player === asked.player ? undefined : null;
  const panorama = useDecisionMats(layout, identity, needed);

  // The stack replays each view's events (design E); the rest follows the
  // latest view. An ended game shows its final board at once: automated
  // seats can queue turns of beats after the viewer is out.
  const beat = useStackBeats({ scope, manualRevision: layout.manualRevision, board: panorama ? `panorama:${model.player.out ? 'out:' : ''}${panorama.seats.join(',')}` : focus, trail: beats?.trail ?? NO_TRAIL, stackAt: beats?.stackAt ?? (() => null), view, tones,
    speed: beats?.speed ?? 'instant', until: beats?.until, finished: over !== null,
    atOnce: !!beats?.liveDuringCombat || !!beats?.brief, onStackIdle: beats?.onStackIdle,
    yours: request?.player === view.viewer ? requestKey : '', objects: model.objects,
    played: moved?.to === 'lands' ? moved.id : '' });

  // A Space pressed while catching up, for that decision's key; `unseen`
  // when its bar had not shown yet.
  const [spaceHeld, setSpaceHeld] = useState<string | null>(null);
  const unseen = useRef(false);
  const hold = () => { unseen.current = catching; setSpaceHeld(requestKey); };

  const barView = beat.playingView?.view ?? view;
  const muteName = (key: { readonly oracle: string }, handle: string | null) => printed.get(key.oracle)?.name ?? sourceName(handle ? cardAt(handle)?.face.name : undefined) ?? 'Ability';
  // The host stops on every offer between people, so there an ability can't be told not to.
  const mutable = current && !company && onRulesChange && asked?.reason.reason === 'priority' && autopilot.verdict?.verdict === 'stop' ? muteOffers(pick?.options ?? [], autopilot.pilotStatus?.abilities ?? [], rules.mutes,
    muteName, (key, handle) => liveThumb(cardAt, printed, handle, key.oracle), (mutes) => onRulesChange({ ...rules, mutes })) : NO_OFFERS;
  // A card on the table or in a pile is played there. What is left, such as a
  // library card below its top, has only Pass ▾.
  const piled = new Set([...model.piles, ...(model.opponents ?? []).flatMap((seat) => seat.piles ?? [])].flatMap((pile) => pile.ids ?? []));
  const unplaced = current && asked?.reason.reason === 'priority' && pick
    ? promptTableOptions(pick, (id) => reachable.has(id) || piled.has(id)).filter((option) => option.index !== pick.pass)
      .map((option): PassOffer => ({ id: `act:${option.index}`, group: 'act', label: option.label, media: liveThumb(cardAt, printed, option.object, option.oracle), onSelect: () => take([option], true) }))
    : NO_OFFERS;
  const bar = useLiveBar({
    model, view: barView, request, asked, draft, binding, current, catching, over, requestKey,
    stops, onStopsChange, rules, onRulesChange, printed, passedSource, cardAt, chipNames, seatName, company,
    beats, beat, move, declaring: !!declaring, paymentRunning: !!payment.running, autopilot, mutable, unplaced, onHold: hold,
  });

  const signals = useTableSignals({ company, viewer: view.viewer, moveSound, seatName });

  const adapter = useLiveAdapter({
    own, model, view, asked, explanation, binding, current, identity, handIds, setHandOrder,
    pick, pairing, declaring, attacking, ordering, state, draftStep, take, takes, offered,
    move, browse, setBrowse, autopilot, payment, stage, form, piles, goHome, stackMenu: bar.stackMenuAdapter, printed, cardAt, rules, onRulesChange: company ? undefined : onRulesChange,
    phrases: signals.canSpeak ? { ready: signals.phraseReady, speak: signals.speak } : undefined,
  });

  const tableStage = stage.buildStage(stackDecision.stage);
  const { band, deciding, passIdle } = useLiveDecisionBand({
    stageOpen: !!tableStage?.open,
    scope, own, model, ordered, view, request, asked, draft, binding, explanation, labels,
    current, catching, identity, requestKey, command, status, limit: limit?.(autopilot.flushStops), over, inFlight, answeredFor, pressed, company, nudge: signals.nudge, cursor,
    cardAt, chipNames, opponentCards, seatName, printed, departed, reachable, pick, pairing, declaring,
    declaration, state, draftStep, stepBack, take, takes, offered, openingAction, browse, setBrowse,
    send, respond, pilot, autopilot, payment, stage, stackDecision, form, bar, beatHurried: beat.hurried,
    spaceHeld, setSpaceHeld, unseen, hold, late, redeclare,
  });

  const { shown, table, rollNotice, revealNotice } = useLiveTableView({
    visibleSeats: panorama?.seats, focus, own, model, ordered, view, cards, cardAt, aliases, chipNames, seatName, tones,
    request, asked, explanation, current, inFlight, pick, pairing, boardPick, picks: state.picks, exerted, move, payment,
    company, bubbles: signals.bubbles, acting: bar.acting, passing: autopilot.passing, beat, ended, forecast: beat.playingView ? beat.playingView.combat_forecast : forecastRows, coin, coinSources, onCoinDone, reveal, onRevealDone,
  });

  const drawers = useLiveDrawers({
    dungeons: liveDungeons(view, seatName, tones, asked, explanation, pick?.options ?? [], state.picks[0]?.[0], current,
      (index) => draftStep({ picks: [[index]], focus: null, armed: null })),
    scope, model, shown, log, effectsAuto, focus, setFocus, pickedHere, toggleLayout: layout.available ? layout.toggle : undefined,
    current, paymentRunning: !!payment.running, hasChoices: payment.choices.length > 0,
    produce: !!payment.produce, undo: payment.undo, stepBack,
  });

  const { line: outs, fell } = useOutLine(beats?.trail ?? NO_TRAIL, beats?.recent ?? NO_TRAIL, view, seatName, (oracle) => printed.get(oracle)?.name,
    (hit) => { const card = hit.source ? cardAt(hit.source) : undefined; return card ? card.faceDown ? undefined : card.face.name : hit.oracle_id ? printed.get(hit.oracle_id)?.name : undefined; });

  // The viewer's move: any decision of theirs the client does not answer.
  const yourMove = !!request && request.player === view.viewer && !autopilot.passing && !autopilot.forcing && autopilot.askState !== 'sent';
  useMoveTitle(yourMove);
  useMoveTone(yourMove, moveSound);

  // The table stopped for the viewer to answer the stack, by the host's word where it has one, and shows it as it is.
  // An answer on its way and the wait for the host's word on the next decision keep the same object, so a land tapped for mana never makes it blink.
  const top = view.stack.at(-1), topId = top?.handle ?? top?.spell ?? null, stood = useRef<string | null>(null);
  const answering = yourMove && request.reason.reason === 'priority' && !!top && !beat.stack && !over && !replay && (!move || move.to === 'lands')
    && (!pilot || autopilot.verdict?.verdict === 'stop' || autopilot.askState === 'player' || !autopilot.verdict && !autopilot.askState && !!topId && stood.current === topId);
  useLayoutEffect(() => { stood.current = answering ? topId : null; });

  // A right-click on empty table space opens Settings there.
  const menuAt = useRef<((x: number, y: number) => void) | null>(null);
  const settings = useMemo(() => ({ ...SETTINGS, textCards, rows, cardMarks, ...(effectMarks ? { effectMarks } : {}) }), [textCards, cardMarks, effectMarks, rows]);

  // A match's score, with this game's result once the table has shown it.
  const match = back?.match, matchWon = ended && beat.resultReady && winner !== undefined;
  const wins = match?.wins.map((n, seat) => matchWon && seat === winner ? n + 1 : n);
  const decided = !!match && !!wins && Math.max(...wins) > match.length / 2;
  const score = match && wins && { number: match.number, wins, title: `${match.title}. ${wins.map((n, seat) => `${seatName(seat)} ${n}`).join(', ')}` };

  return <div ref={scope} className={styles.live}>
    <LiveBar turn={barView.turn.number} round={barView.setup || barView.players.length < 2 ? null : barView.turn.round} dayNight={barView.turn.day_night} step={barView.turn.step} own={barView.turn_owner === barView.viewer} setup={!!barView.setup}
      layout={layout.available ? { active: layout.active, toggle: layout.toggle, limit: layout.limit, mats, onMatsChange: n => { layout.changed(); onMatsChange(n); } } : undefined}
      owner={bar.ownerLabel} next={bar.next}
      firstStrike={bar.firstStrike} combatNumber={bar.combatNumber} toCome={bar.toCome} without={barView.turn.without} stops={stops} onStopsChange={onStopsChange} primary={bar.primary} passIdle={passIdle} back={back} score={score}
      rules={{ ...rules, mutesOff: !!company, onChange: (next) => onRulesChange?.(next), image: (oracle) => printed.get(oracle)?.image ?? null,
        questions: (autopilot.pilotStatus?.questions ?? []).flatMap(({ question, again }) => again ? [{ ...question, name: autopilot.ruleName(question.key, undefined) }] : []) }}
      passed={bar.passed} notice={bar.notice} warning={bar.warning} stack={bar.stack} full={autopilot.full || autopilot.fullTurn === view.turn.number}
      onCancelFull={autopilot.fullTurn === view.turn.number ? () => autopilot.setFullTurn(null) : null}
      manaWarning={manaWarning} onManaWarningChange={onManaWarningChange}
      moveSound={moveSound} onMoveSoundChange={onMoveSoundChange}
      stackSlot={drawers.setStackRoom} log={drawers.logBar}
      effects={drawers.effectsBar}
      effectMarks={effectMarks} onEffectMarksChange={onEffectMarksChange} rows={rows} onRowsChange={onRowsChange}
      cardMarks={cardMarks} onCardMarksChange={onCardMarksChange} textCards={textCards} onTextCardsChange={onTextCardsChange}
      onKeys={() => drawers.setKeysOpen(true)}
      effectsAuto={effectsAuto} onEffectsAutoChange={(on) => { onEffectsAutoChange?.(on); if (on && drawers.anyEffects) drawers.openEffects(); }}
      speed={beats?.speed} onSpeedChange={beats?.onSpeedChange}
      menu={menu} menuAt={menuAt} readOnly={Boolean(replay)} />
    <div className={styles.field}>
      <PlayTable model={table} choosing={current && ['targets', 'attackers', 'blockers'].includes(asked?.reason.reason ?? '')} adapter={adapter} settings={settings} label={replay ? "Replay table" : "Live table"} prompt={replay ?? ((ended && beat.resultReady || endNote) && back ?
        back.practice && back.replayBack ?
          <TableDecisionBar label="Practice result" layoutKey={`result:${ended ? over : endNote}`} name="Practice" prompt={<strong>{ended ? over : 'Game ended'}</strong>} note={!ended ? endNote : undefined}
            commits={<TableAction tone="go" onClick={back.replayBack}>Back to replay</TableAction>} />
        : <TableDecisionBar label="Game result" layoutKey={`result:${ended ? over : endNote}`} name={[match && match.title, view.setup ? null : match ? `round ${view.turn.round}` : `Round ${view.turn.round}`].filter(Boolean).join(', ') || null} prompt={<strong>{ended ? (decided ? `${seatName(winner!)} ${winner === view.viewer ? 'win' : 'wins'} the match` : over) : 'Game ended'}</strong>} note={back.rematch?.note || (!ended ? endNote : match && wins ? `Match ${wins.join('–')}` : fell && (fell.took ? <span>{fell.took.map((part, i) => typeof part === 'string' ? part : <PlayReference key={i} card={part.handle ? cardAt(part.handle) : null}>{part.name}</PlayReference>)}</span> : `You: ${fell.n ? `${fell.n} ` : ''}${fell.text}`))}
            commits={back.rematch && back.recap ? <>
              <TableAction onClick={() => back.recap?.(winner)}>View recap</TableAction>
              <TableAction tone="go" disabled={back.rematch.busy} onClick={back.rematch.join}>Rematch</TableAction>
            </> : <><TableAction tone={back.recap || (match?.sideboard && !decided) ? undefined : 'go'} onClick={back.go}>{back.label}</TableAction>{match?.sideboard && !decided ? <TableAction tone="go" onClick={match.sideboard}>Sideboard</TableAction>
              : back.recap ? <TableAction tone="go" onClick={() => back.recap?.(winner)}>View recap</TableAction> : null}</>} />
        : band)} stackSlot={drawers.stackSlot} stackOrder={stackDecision.order} stackDots={over === null ? beat.dots : null} stackFlight={stackFlight} answering={answering} turn={view.turn.number} casts={casts && (replay || over === null || limit) ? { ...casts, log: drawers.logBar, fold: { folded: castsFolded, onToggle: () => onCastsFoldedChange?.(!castsFolded) } } : null}
        selected={NONE} onSelectionChange={() => {}} drawer={drawers.drawer} highlight={drawers.highlight}
        panorama={panorama} focus={focus} onFocusChange={setFocus} keepFocus={pickedHere} rollNotice={rollNotice} revealNotice={revealNotice} onTableMenu={(x, y) => menuAt.current?.(x, y)} alternate={drawers.alternate}
        stage={tableStage}
        {...form.overlay} />
      {outs && over === null && <div key={outs.key} className={styles.feedback} role="status"><span>{outs.text}</span></div>}
      {company && <div className={styles.hidden} role="status" aria-live="polite" aria-atomic="true">
        {signals.announcement && <span key={signals.announcement.id}>{signals.announcement.text}</span>}
      </div>}
      {autopilot.pilotStatus && <PassFeedback turn={barView.turn.number} total={bar.passed?.total ?? 0}
        text={deciding || autopilot.warn || over !== null || outs || barView.setup ? null : bar.feedback} />}
    </div>
    {autopilot.warn && <dialog ref={autopilot.dialog} className={styles.warning} aria-label="Pass with mana floating?"
      onKeyDown={(e) => { if (e.repeat && e.key === ' ') e.preventDefault(); }}
      onCancel={(e) => { e.preventDefault(); autopilot.keepMana(); }}>
      <b>Pass with mana floating?</b>
      <p>{poolText(autopilot.emptying().map(unasked))} will empty at the end of this step.</p>
      <TableActions label="Floating mana">
        <TableAction onClick={autopilot.keepMana}>Keep priority</TableAction>
        <TableAction tone="go" keys={['Space']} onClick={() => { autopilot.clearWarn(); autopilot.warn!.go(); }}>Pass</TableAction>
      </TableActions>
    </dialog>}
    {drawers.keysOpen && <HotkeySheet groups={replay ? REPLAY_HOTKEYS : LIVE_HOTKEYS} onClose={() => drawers.setKeysOpen(false)} />}
    <TableMenu label="Stack object" open={bar.stackMenuOpen} anchor={bar.stackMenuAnchor} enter={bar.stackEnter} align="start" manual
      onClose={bar.closeStackMenu} items={bar.stackItems()} />
  </div>;
}

/** The first host status includes history from before joining. Only later passes
 * get a notice, starting at zero again when the turn changes. */
function PassFeedback({ turn, total, text }: { turn: number; total: number; text: string | null }) {
  const seen = useRef({ turn, total });
  const [run, setRun] = useState(0);
  useLayoutEffect(() => {
    const previous = seen.current;
    seen.current = { turn, total };
    if (!text) setRun(0);
    else if (turn !== previous.turn) setRun(total);
    else if (total < previous.total) setRun(0);
    else if (total > previous.total) setRun(count => count + (total - previous.total));
  }, [turn, total, text]);
  useEffect(() => {
    if (!run) return;
    const timer = setTimeout(() => setRun(0), 2800);
    return () => clearTimeout(timer);
  }, [run, turn]);
  return <div className={styles.feedback} role="status">
    {text && run > 0 && <span key={`${turn}:${run}`}><span aria-hidden="true">↷ </span>{text}{run > 1 && ` (+${run - 1} more)`}</span>}
  </div>;
}
