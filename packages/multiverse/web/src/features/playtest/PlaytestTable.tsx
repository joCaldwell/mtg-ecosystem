import { TableAppearance } from "../../app/TableAppearance.tsx";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { CenterStage, CountPrompt, PLAY_MANA, PlayManaChooser, PlayManaSplit, departStack, effectBoard, effectLine, Gallery, GalleryBar, galleryDisplay, GameSurface, HotkeySheet, NameCards, nameRule, placeAll, placementSteps, PlayEffects, PlayTable, TableAction, TableActionGroup, TableActionNote, TableActions, TableDecisionBar, TableKeep, TableMulligan, TableSetAside, type LibraryPlacement, type LibraryRow, type PlayCard, type PlayTableModel, useClickKeepsNoFocus } from "@multiverse/game-ui";
import type { DeckState, PlaytestAction, PlaytestView, Zone } from "../../api/client.ts";
import { listRevision } from "../../api/guest-client.ts";
import { useTokenPrintings } from "../../api/useTokenPrintings.ts";
import { deckFace } from "../../domain/commander.ts";
import { faceOf, ZONE_LABELS } from "../../domain/table.ts";
import { Dialog, pressesFocusedControl, useHotkeys, useLocalStorage, useToast } from "../../ui/index.ts";
import { EffectDialog } from "./EffectDialog.tsx";
import { PLAYTEST_HOTKEYS } from "./playtestHotkeys.ts";
import { LIBRARY_VERBS, LibraryPanel, type LibraryVerb } from "./LibraryPanel.tsx";
import { drawOffer, type DrawOfferDeps } from "./drawOffer.ts";
import { tableOffers } from "./tableOffers.ts";
import { decodeToggles, nextTurn, stepBack, stepForward } from "./phaseTrack.ts";
import { playtestActions } from "./playAdapter.ts";
import { livePick, type Destination, type PlaytestPick } from "./playPicks.ts";
import {
  PLAYER_SEAT, activeSide, buildModel, cardMaker, openingOf, opponentsOf, ownedIds, playsDeck, publicNames, seatId, seatName, seatOf, type ModelOptions,
} from "./playModel.ts";
import { namedIn, nameSearch } from "./cardNames.ts";
import { PlaytestBar, RuleMenu, type TableDrawer, type TableSettings } from "./PlaytestBar.tsx";
import { logCard, PlaytestLog } from "./PlaytestLog.tsx";
import { PlaytestNotes } from "./PlaytestNotes.tsx";
import { PlaytestRules, type NameAsked } from "./PlaytestRules.tsx";
import { ProliferateDialog } from "./ProliferateDialog.tsx";
import { RollTray, type TableRoll } from "./RollTray.tsx";
import { SeatDeckDialog } from "./SeatDeckDialog.tsx";
import { TokenSearch } from "./TokenSearch.tsx";
import type { PlaytestController } from "./usePlaytest.ts";
import styles from "./PlaytestTable.module.css";

/** How long a drawn card keeps its arrival mark. */
const DRAWN_MARK_MS = 3000;
/** How long a draw's toast offers Undo. */
const DRAW_UNDO_MS = 3000;
const TOP: LibraryRow = { id: "top", label: "Top of library", short: "Top", key: "t", ordered: true, first: "Next draw", put: "Keep on top" };
const BOTTOM: LibraryRow = { id: "bottom", label: "Bottom of library", short: "Bottom", key: "b", ordered: true, last: "Deepest", put: "Put on bottom" };
const HAND: LibraryRow = { id: "hand", label: "Hand", short: "Hand", key: "h", ordered: false };
const GRAVEYARD: LibraryRow = { id: "graveyard", label: "Graveyard", short: "Graveyard", key: "g", ordered: false, put: "Put in graveyard" };
const EXILE: LibraryRow = { id: "exile", label: "Exile", short: "Exile", key: "e", ordered: false };
/** The colours a combination splits among (CR 106.1a). */
const COMBINED = PLAY_MANA.filter((c) => c !== "C");
/** The verbs that place cards on the centred stage, each with its rows and
 * title: the library's top cards, or hand cards put back on it; a lone card
 * goes straight from the bar when every row has a move. */
const STAGED = {
  put: { rows: [{ ...TOP, put: "Put on top" }, BOTTOM], title: (n: number) => `Put back ${n}` },
  look: { rows: [TOP, BOTTOM, HAND, GRAVEYARD, EXILE], title: (n: number) => `Look at ${n}` },
  scry: { rows: [TOP, { ...BOTTOM, all: "All to the bottom" }], title: (n: number) => `Scry ${n}` },
  surveil: { rows: [TOP, { ...GRAVEYARD, all: "All to the graveyard" }], title: (n: number) => `Surveil ${n}` },
} as const;
type StagedVerb = keyof typeof STAGED;
const DEFAULT_SETTINGS: TableSettings = { textCards: false, activation: "click", rows: "auto", cardMarks: true, effectMarks: false };
type Build = (latest: PlaytestView) => PlaytestAction | null;
// Live's own departure flight (live-beats.ts: 450 ms × .45).
const PEEK_DEPART_MS = 200;
/** Whether the action moves `id` off the stack. */
function leavesStack(action: PlaytestAction, id: string): boolean {
  if (action.type === "batch") return action.actions.some((one) => leavesStack(one, id));
  return action.type === "move" && action.zone !== "stack" && action.ids.includes(id);
}
type Dialogs = "library" | "roll" | "proliferate" | "hotkeys" | "effect" | null;

function decodeSettings(raw: string | null): TableSettings {
  try {
    const value = raw ? JSON.parse(raw) as Partial<TableSettings> : {};
    return { textCards: value.textCards === true, activation: value.activation === "double" ? "double" : "click",
      rows: value.rows === 2 || value.rows === 3 ? value.rows : "auto", cardMarks: value.cardMarks !== false, effectMarks: value.effectMarks === true };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export function PlaytestTable({ controller: c, deck, onDeckReload }: {
  controller: PlaytestController;
  deck: DeckState;
  onDeckReload: () => void;
}) {
  const v = c.view!, s = v.session, f = s.frame, format = formatOf(deck.deck.format);
  // Your own game has begun: the turn counter counts your turns.
  const kept = f.opening.stage === "playing";
  // Only a change the table cannot show yet holds controls back: every
  // other change shows at once and queues in order behind the last.
  const busy = c.behind > 0;
  const rollButton = useRef<HTMLButtonElement>(null);
  const surface = useRef<HTMLDivElement>(null);
  useClickKeepsNoFocus(surface);
  const [throwState, setThrowState] = useState<"rolling" | "landed" | null>(null);
  // The bar's room for the stack's button, which PlayTable fills.
  const [stackRoom, setStackRoom] = useState<HTMLElement | null>(null);
  const [dialog, setDialog] = useState<Dialogs>(null),
    [rolls, setRolls] = useState<TableRoll[]>([]),
    [alternate, setAlternate] = useState(false),
    [drawn, setDrawn] = useState<string[]>([]),
    // The side drawer: notes or the log, or closed.
    [drawer, setDrawer] = useState<TableDrawer | null>(null),
    // The number each card to fix wears while the rules panel is open.
    [fixes, setFixes] = useState<ReadonlyMap<string, number>>(new Map()),
    // The Effects line the table lights, and the cards or seat an effect is being added to.
    [lit, setLit] = useState<string | null>(null),
    [effectFor, setEffectFor] = useState<{ cards: readonly string[]; seats: readonly number[] } | null>(null),
    // A look, scry or surveil on the centred stage: its cards top first,
    // their draft rows, and whether the stage is set aside to view the table.
    [scry, setScry] = useState<{ verb: StagedVerb; looked: string[]; placement: LibraryPlacement; past: readonly LibraryPlacement[]; hidden: boolean } | null>(null),
    // The seat whose token search is open under its token button (0 is you).
    [tokenSeat, setTokenSeat] = useState<number | null>(null),
    // A stack dropped on a seat: how many of it attack.
    [splitting, setSplitting] = useState<{ ids: readonly string[]; seat: number; value: string } | null>(null),
    // The seat whose board is shown at full size; view state only, never saved.
    [focus, setFocus] = useState<string | null>(() => activeSide(v)),
    // The seat whose deck is being chosen.
    [deckSeat, setDeckSeat] = useState<number | null>(null),
    // The pile browsed in the Gallery (a zone, or another seat's `zone:seat`)
    // and whether it shows or the table does: view state only, never saved,
    // so it opens and closes at once and no save's echo can reopen it.
    [browse, setBrowse] = useState<{ pile: string; open: boolean } | null>(null),
    // What is being picked on the table: targets, a host or a seat.
    [pickState, setPick] = useState<PlaytestPick | null>(null),
    // The permanent whose mana chooser is open.
    [manaFor, setManaFor] = useState<string | null>(null),
    // A permanent about to merge, and the one it merges with: over or under?
    [mergeAsk, setMerging] = useState<{ id: string; into: string } | null>(null),
    // The mana combination being split: the count, the cost and each colour's share so far.
    [combining, setCombining] = useState<{ total: number; cost: string; counts: number[] } | null>(null);
  // A focused seat that plays a deck shows its own side: its hand, piles and
  // panel in place of yours (you play every seat). A focused board-only seat
  // shows its board in place of yours.
  const focusSeat = focus === null ? 0 : seatOf(focus) ?? 0;
  const side = focusSeat > 0 && playsDeck(v, focusSeat) ? focusSeat : 0;
  const mine = side ? { seat: side } : {};
  // A pile's Gallery shows only while its seat's board does.
  const opened = browse?.pile ?? null;
  const cut = opened?.indexOf(":") ?? -1;
  const viewZone = (cut < 0 ? opened : opened!.slice(0, cut)) as Zone | null;
  const viewSeat = cut < 0 ? side : seatOf(opened!.slice(cut + 1));
  const viewer = opened && viewSeat !== null && (cut < 0 ? focusSeat === side : focus === seatId(viewSeat)) ? opened : null;
  const opening = openingOf(v, side) ?? f.opening;
  const [settings, setSettings] = useLocalStorage("playtest.table", decodeSettings, (x) => JSON.stringify(x));
  // A right-click on empty table space opens the bar's Game menu there.
  const gameMenuAt = useRef<((x: number, y: number) => void) | null>(null);
  // What stepping through the turn does: the track's right-click toggles.
  const [toggles, setToggles] = useLocalStorage("playtest.track", decodeToggles, (x) => JSON.stringify(x));
  // The library panel remembers its last verb and count.
  const [verb, setVerb] = useLocalStorage<LibraryVerb>("playtest.verb",
    (raw) => LIBRARY_VERBS.includes(raw as LibraryVerb) ? raw as LibraryVerb : "look", (value) => value);
  const [count, setCount] = useLocalStorage("playtest.count", (raw) => raw ?? "3", (value) => value);
  // An open panel works on its own copy, taken when it opens: another tab's
  // choices are remembered for the next panel, never changed under this one.
  const [draft, setDraft] = useState<{ verb: LibraryVerb; count: string }>({ verb, count });
  // Focus returns to whatever opened the library panel or the look (the library, or the table).
  const lookOpener = useRef<HTMLElement | null>(null);
  // Another game on this table, started here or synced from another tab, or
  // undone back to: nothing of the last one stays open, so no Gallery, look or
  // panel shows the new game's hidden cards in the old one's place. Reset
  // while rendering, so the stale panel never paints.
  const game = f.game?.step ?? 0;
  const [shownGame, setShownGame] = useState(game);
  if (shownGame !== game) {
    setShownGame(game);
    setFocus(null);
    setBrowse(null);
    setScry(null);
    setSplitting(null);
    setDeckSeat(null);
    setDialog(null);
    setDrawn([]);
    setThrowState(null);
  }
  // Whoever's turn it becomes, by Next turn, undo, redo or another tab, their
  // side shows (yours for a board-only seat); within a turn the pick holds.
  const turnKey = `${game}:${f.turn}:${f.active}`;
  const [shownTurn, setShownTurn] = useState(turnKey);
  if (shownTurn !== turnKey) {
    setShownTurn(turnKey);
    setFocus(activeSide(v));
  }
  const hovered = useRef<string | null>(null);
  const { toast, dismiss } = useToast();
  const latest = useRef(v);
  latest.current = v;

  // A draw's toast and its Undo offer: the table's, gone when the table goes.
  const offerDeps = useRef<DrawOfferDeps | null>(null);
  offerDeps.current = {
    act: c.act, toast, dismiss, drawn: setDrawn, duration: DRAW_UNDO_MS,
    message: (next, ids) => {
      const only = next.session.frame.objects[ids[0]!]!;
      return ids.length === 1 ? `Drew ${faceOf(next.session.cards[only.oracle_id], only.face).name}.` : `Drew ${ids.length} cards.`;
    },
  };
  const [offer] = useState(() => drawOffer({
    act: (a) => offerDeps.current!.act(a), toast: (m, o) => offerDeps.current!.toast(m, o), dismiss: (id) => offerDeps.current!.dismiss(id),
    message: (n, ids) => offerDeps.current!.message(n, ids), drawn: (ids) => offerDeps.current!.drawn(ids), duration: DRAW_UNDO_MS,
  }));
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    offer.open();
    return () => { mounted.current = false; offer.close(); };
  }, [offer]);
  // Edits queue behind any save in flight (such as a selection) and apply to
  // the latest table, so a control never looks enabled and drops the edit.
  const acted = useRef(false);
  const act = (action: PlaytestAction | Build) => {
    acted.current = true;
    // The top object moved off a closed stack lifts its art off the button, as live's departure beat does.
    const top = latest.current.session.frame.zones.stack.at(-1);
    if (top && typeof action !== "function" && leavesStack(action, top) && !document.querySelector("[data-play-stack]")) departStack(document, top, PEEK_DEPART_MS);
    void perform(action);
  };
  async function perform(action: PlaytestAction | Build) {
    if (typeof action === "function") { await c.act(action); return; }
    // Any undo retires the draw's offer.
    if (action.type === "undo") offer.retire();
    // Only a draw toasts, for its Undo offer: the table itself shows a
    // reveal, an undo and every other change. A step into Draw draws.
    if (action.type === "draw" || (action.type === "phase" && action.draw)) { await offer.draw(action, latest.current); return; }
    const next = await c.act(action);
    // The table may have gone while the edit was in flight.
    if (!next || !mounted.current) return;
    if (action.type === "seat-deck" && action.deck_id !== null) setFocus(seatId(action.seat));
  }
  // One undo step, so undo returns to the game it replaced.
  const newGame = () => { if (!busy) act({ type: "new-game" }); };
  // A change the table showed and the server refused: the table is back to
  // the saved one, and says why.
  useEffect(() => { if (c.rollback) toast(`That move didn't save, so the table stepped back. ${c.rollback.error}`, { tone: "error" }); }, [c.rollback, toast]);
  // Any other change to the table retires the draw's Undo offer.
  useEffect(() => { offer.seen(v); }, [v, offer]);
  useEffect(() => {
    if (!drawn.length) return;
    const timer = setTimeout(() => setDrawn([]), DRAWN_MARK_MS);
    return () => clearTimeout(timer);
  }, [drawn]);

  // Shift shows the other face in the preview.
  useEffect(() => {
    const track = (e: KeyboardEvent) => setAlternate(e.shiftKey);
    const reset = () => setAlternate(false);
    addEventListener("keydown", track);
    addEventListener("keyup", track);
    addEventListener("blur", reset);
    return () => {
      removeEventListener("keydown", track);
      removeEventListener("keyup", track);
      removeEventListener("blur", reset);
    };
  }, []);

  // The selection is what the shown side can act on: the shared zones and its
  // own cards, never a hand or pile of a seat no longer shown, nor a card merged under another.
  const selectedIds = c.ui.selected.filter((id) =>
    !!f.objects[id] && !f.zones.battlefield.some((top) => f.objects[top]!.covered?.includes(id)) && (f.objects[id]!.owner === side || f.zones.battlefield.includes(id) || f.zones.stack.includes(id)));
  const selected = useMemo(() => new Set(selectedIds), [selectedIds.join(" ")]); // eslint-disable-line react-hooks/exhaustive-deps
  const pinned = c.ui.pinned && f.objects[c.ui.pinned] ? c.ui.pinned : null;
  const looking = scry !== null;
  const boardShown = focusSeat > 0 && side === 0 && opponentsOf(v)[focusSeat - 1]?.defeated_turn === null;
  // The table itself shows under a look or a Gallery, and for another seat's board.
  const tableShown = looking || viewer !== null || boardShown;
  const options: ModelOptions = { drawn, looking, side, board: boardShown ? focusSeat : side, tableShown };
  const picking = livePick(v, pickState);
  // A pick ends for good once its source leaves: an undo that brings it back does not resume it.
  useEffect(() => { if (pickState && !picking) setPick(null); }, [pickState, picking]);
  const built = useMemo(() => buildModel(v, options), [v, drawn, looking, side, options.board, tableShown]); // eslint-disable-line react-hooks/exhaustive-deps
  // A pick's source wears the accent ring while it lasts, and a card the rules
  // panel lists its number, apart from the stack it would join.
  const model = useMemo(() => {
    const sources = new Set(!picking ? [] : picking.kind === "control" ? picking.ids : [picking.id]);
    if (!sources.size && !fixes.size) return built;
    const ring = (x: PlayCard): PlayCard => ({ ...x, ...(sources.has(x.id) ? { current: true } : {}),
      ...(fixes.has(x.id) ? { stackKey: null, marks: [{ key: "rules", short: String(fixes.get(x.id)), label: "To fix", tone: "alert" as const, choice: true }, ...settings.cardMarks ? x.marks ?? [] : []] }
        : fixes.size && !settings.cardMarks ? { marks: [] } : {}),
      ...(x.attachments ? { attachments: x.attachments.map(ring) } : {}) });
    const rows = (field: PlayTableModel["battlefield"]) => field.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(ring) })));
    return { ...built, battlefield: rows(built.battlefield), hand: { ...built.hand, cards: built.hand.cards.map(ring) },
      ...(built.opponents ? { opponents: built.opponents.map((seat) => seat.battlefield ? { ...seat, battlefield: rows(seat.battlefield) } : seat) } : {}),
      ...(built.stack ? { stack: { ...built.stack, cards: built.stack.cards.map(ring) } } : {}) };
  }, [built, picking, fixes, settings.cardMarks]);
  // The pointed-at Effects line, its alike effects joined, as the table lights it.
  const litLine = useMemo(() => lit ? effectLine(model.effects ?? [], lit) : null, [model, lit]);
  const card = useMemo(() => cardMaker(v, options), [v, drawn, looking, side, options.board]); // eslint-disable-line react-hooks/exhaustive-deps
  const library = ownedIds(v, "library", side);
  // A pile's press opens its Gallery, closes it while it shows, or swaps to it
  // from another pile's; searching the library opens the library's.
  const openGallery = (pile: string) => {
    setScry(null);
    setBrowse((open) => (open?.pile === pile && open.open ? null : { pile, open: true }));
  };
  const [display, setDisplay] = useLocalStorage("game.gallery", (raw) => {
    try { return galleryDisplay(JSON.parse(raw ?? "null")); } catch { return galleryDisplay(null); }
  }, (x) => JSON.stringify(x));
  // A card's name asked for by the rules panel, while that is open.
  const [nameAsked, setNameAsked] = useState<(NameAsked & { open: boolean; name: string | null }) | null>(null);
  const naming = drawer === "rules" ? nameAsked : null;
  const askName = (asked: NameAsked | null) => { if (!asked) return setNameAsked(null); setScry(null); setBrowse(null); setNameAsked({ ...asked, open: true, name: null }); };
  const nameFilter = naming?.filter, findNames = useMemo(() => nameFilter && nameSearch(nameFilter), [nameFilter]);
  const quickNames = useMemo(() => {
    const cards = nameFilter ? namedIn([...f.zones.battlefield, ...f.zones.stack, ...ownedIds(v, "hand", 0), ...f.zones.graveyard, ...f.zones.exile]
      .filter((id) => !f.objects[id]!.face_down && !f.objects[id]!.token).map(card), nameFilter) : [];
    return { cards, captions: new Map(cards.map(({ id }) => { const seat = f.objects[id.slice(5)]!.controller; return [id, seat ? seatName(v, seat) : "You"]; })) };
  }, [nameFilter, card, f, v]); // eslint-disable-line react-hooks/exhaustive-deps
  /** The top bar stays live over the stage, but what it opens on the table
   * would sit inert under it: the stage steps aside, its draft kept. */
  const viewTable = () => {
    setScry((look) => look && { ...look, hidden: true });
    setBrowse((pile) => pile && { ...pile, open: false });
    setNameAsked((asked) => asked && { ...asked, open: false });
  };
  /** Opens the library panel on a verb (Shift+D, Shift+M, S). */
  const askCount = (kind: LibraryVerb) => {
    setVerb(kind);
    setDraft({ verb: kind, count });
    viewTable();
    setBrowse(null);
    lookOpener.current = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null;
    setDialog("library");
  };
  const counting = dialog === "library";
  const openLibrary = () => (counting ? setDialog(null) : askCount(verb));
  const closePanel = () => { setDialog(null); returnFocus(); };
  // The seat's token button toggles its search; the top bar opens yours.
  const tokenOpener = useRef<HTMLElement | null>(null);
  const openToken = (seat: number) => {
    setDialog((open) => (open === "library" ? null : open));
    setSplitting(null);
    viewTable();
    tokenOpener.current = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null;
    setTokenSeat(token === seat ? null : seat);
  };
  const closeToken = (refocus: boolean) => {
    // Focus goes back to its opener (the seat's button, or the table after a menu)
    // while the seat's button still shows, expanded; once focused it stays shown.
    const opener = tokenOpener.current?.isConnected ? tokenOpener.current : null;
    if (refocus && tokenSeat !== null)
      (opener ?? document.querySelector<HTMLElement>(`[data-play-seat="${seatId(tokenSeat)}"] [data-play-add]`))?.focus({ preventScroll: true });
    tokenOpener.current = null;
    setTokenSeat(null);
  };
  const askAttack = (ids: readonly string[], seat: number) => { setDialog(null); setSplitting({ ids, seat, value: String(ids.length) }); };
  const chooseDeck = (seat: number) => setDeckSeat(seat);
  // A seat that left the game (or an undo that removed it) shows your side again.
  const focusValid = focusSeat > 0 && (side === focusSeat || boardShown);
  useEffect(() => { if (focus !== null && !focusValid) setFocus(null); }, [focus, focusValid]);
  // A seat that left the game (or an undo that removed it) makes no tokens.
  const token = tokenSeat !== null && (tokenSeat === 0 || opponentsOf(v)[tokenSeat - 1]?.defeated_turn === null) ? tokenSeat : null;
  // Each card's own tokens, for its menu's Create token.
  const printings = useTokenPrintings(useMemo(() => [...new Set(Object.values(f.objects).flatMap((o) => o.token ? [] : [o.oracle_id]))], [f.objects]));
  const play = playtestActions(v, act, { browsing: viewer, openGallery, openLibrary, openToken, tokenFor: token, tapAttackers: toggles.tapAttackers, askAttack, chooseDeck,
    tokensOf: (oracleId) => printings.get(oracleId), addEffect: (cards, seats) => setEffectFor({ cards, seats }), picking, pick: setPick,
    putBack: (ids) => { setBrowse(null); setScry({ verb: "put", looked: [...ids], placement: { top: [...ids] }, past: [], hidden: false }); },
    addMana: (id: string) => { setCombining(null); setManaFor(id); }, askMerge: (id, into) => { closeMana(); setMerging({ id, into }); } }, boardShown ? focusSeat : side, side);
  // The standing offers: a lost commander's "Command zone", a search's "Shuffle".
  const actNow = useRef(act);
  actNow.current = act;
  const [offers] = useState(() => tableOffers({ act: (a) => actNow.current(a), toast, dismiss }));
  useEffect(() => () => offers.close(), [offers]);
  useEffect(() => { offers.seen(v); }, [v, offers]);
  const searching = viewer && viewZone === "library" ? viewSeat : null;
  useEffect(() => { offers.searching(searching, latest.current); }, [searching, offers]);
  // An Aura asks what it goes on as it resolves or is cast: a click on the table
  // says, and Skip or Escape lets it arrive on nothing. Escape ends any other pick.
  const ask = picking?.kind === "attach" && picking.arriving ? picking : null, asking = ask?.id ?? null;
  const skipAsk = useRef(() => {});
  skipAsk.current = () => { if (ask) (ask.arriving === "stack" ? play.resolve : play.cast)([ask.id]); };
  const endPick = () => (asking ? skipAsk.current() : setPick(null));
  const askingName = asking && publicNames(v)(asking);
  useEffect(() => {
    if (!asking) return;
    // Cast from a browsed pile, the table it asks about shows.
    setBrowse((pile) => pile && { ...pile, open: false });
    const id = toast(`What does ${askingName} go on?`, { standing: true, action: { label: "Skip", onAction: () => skipAsk.current() } });
    return () => dismiss(id);
  }, [asking, askingName, toast, dismiss]);
  const mana = manaFor && f.zones.battlefield.includes(manaFor) ? manaFor : null;
  // The chooser closes for good once its permanent leaves: a redo never reopens it.
  const closeMana = () => { setManaFor(null); setCombining(null); };
  useEffect(() => { if (manaFor && !mana) closeMana(); }, [manaFor, mana]);
  const merging = mergeAsk && [mergeAsk.id, mergeAsk.into].every((id) => f.zones.battlefield.includes(id)) ? mergeAsk : null;
  useEffect(() => { if (mergeAsk && !merging) setMerging(null); }, [mergeAsk, merging]);
  const mergeChoice = (label: string, over: boolean) => ({ mana: [], label, choose: () => { setMerging(null); act({ type: "merge", ...merging!, over }); } });
  /** Shows a seat by its number, or yours with 0. */
  const showSeat = (seat: number) => () => {
    if (seat === 0) setFocus(null);
    else if (opponentsOf(v)[seat - 1]?.defeated_turn === null) setFocus(seatId(seat));
  };
  function returnFocus() {
    const opener = lookOpener.current;
    lookOpener.current = null;
    // After the panel unmounts: back to the opener, else the library pile.
    requestAnimationFrame(() => {
      const target = opener?.isConnected ? opener : document.querySelector<HTMLElement>('[data-play-pile="library"] button');
      target?.focus({ preventScroll: true });
    });
  }
  // A look belongs to the cards it took: once the library top changes under
  // it (an undo, a draw from the board), it closes. Until then a stale one
  // is not drawn: its cards may be gone.
  const hand = ownedIds(v, "hand", side);
  const scryStale = scry !== null && (scry.verb === "put" ? scry.looked.some((id) => !hand.includes(id))
    : scry.looked.join(" ") !== library.slice(0, scry.looked.length).join(" "));
  useEffect(() => { if (scryStale) setScry(null); }, [scryStale]);

  const setSelection = (ids: Iterable<string>) => {
    const list = [...ids];
    c.editUi({ selected: list, pinned: list.length === 1 ? list[0] : list.includes(pinned ?? "") ? pinned : null });
  };
  // A card that leaves the battlefield leaves the selection, or the next menu
  // in its pile would act on every creature that died with it. Only the tab
  // that acted says so: another would write its older selection over a new one.
  const fieldSeen = useRef(f.zones.battlefield);
  useEffect(() => {
    const field = f.zones.battlefield, left = fieldSeen.current.filter((id) => !field.includes(id)), ours = acted.current;
    fieldSeen.current = field;
    acted.current = false;
    if (ours && selectedIds.some((id) => left.includes(id))) setSelection(selectedIds.filter((id) => !left.includes(id)));
  }, [v]); // eslint-disable-line react-hooks/exhaustive-deps
  const closeDrawer = () => { setDrawer(null); setLit(null); setNameAsked(null); };
  /** Shows what a row of the rules panel is about: a seat's side, or the card
   * chosen on the board or hand it is on, or in its pile's Gallery. */
  const showFix = (at: { card: string } | { seat: number }) => {
    if ("seat" in at) return showSeat(at.seat)();
    const obj = f.objects[at.card], zone = (Object.keys(f.zones) as Zone[]).find((z) => f.zones[z].includes(at.card));
    if (!obj || !zone) return;
    const seat = zone === "battlefield" ? obj.controller : obj.owner;
    showSeat(seat)();
    setSelection([at.card]);
    if (zone === "graveyard" || zone === "exile" || zone === "library") {
      setScry(null);
      setBrowse({ pile: seat && !playsDeck(v, seat) ? `${zone}:${seatId(seat)}` : zone, open: true });
    }
  };
  /** Card hotkeys act on the card under the pointer, otherwise the selection. */
  const targets = () => {
    const hover = hovered.current;
    return hover && f.objects[hover] ? [hover] : selectedIds;
  };
  const onTargets = (run: (ids: string[]) => void) => () => {
    const ids = targets();
    if (ids.length) run(ids);
  };
  const moveKey = (to: Destination) => onTargets((ids) => play.moveTo(ids, to));
  // With every opponent out, the game is won on the turn the last one fell.
  const seats = opponentsOf(v);
  const won = seats.length && seats.every((o) => o.defeated_turn !== null)
    ? Math.max(...seats.map((o) => o.defeated_turn!)) : null;
  const undo = () => v.computed.can_undo && act({ type: "undo" });
  const redo = () => v.computed.can_redo && act({ type: "redo" });
  useHotkeys({
    t: onTargets(play.toggleTap),
    f: onTargets(play.flip),
    "shift+f": onTargets(play.faceDown),
    h: moveKey("hand"),
    b: moveKey("battlefield"),
    g: moveKey("graveyard"),
    e: moveKey("exile"),
    c: moveKey("command"),
    l: moveKey("library"),
    "shift+l": moveKey("library-bottom"),
    x: onTargets(play.tokenCopy),
    "+": onTargets((ids) => play.stepCounter(ids, 1)),
    "=": onTargets((ids) => play.stepCounter(ids, 1)),
    "-": onTargets((ids) => play.stepCounter(ids, -1)),
    d: () => act({ type: "draw", count: 1, ...mine }),
    // The key that opens the panel must not type into its focused field.
    "shift+d": (e) => { e.preventDefault(); askCount("draw"); },
    m: () => act({ type: "mill", count: 1, ...mine }),
    "shift+m": (e) => { e.preventDefault(); askCount("mill"); },
    s: (e) => { e.preventDefault(); askCount("look"); },
    n: () => !busy && act(nextTurn(toggles)),
    // Space steps through the turn, Shift+Space back; a focused control keeps its Space.
    space: (e) => {
      if (pressesFocusedControl(e) || won !== null) return;
      e.preventDefault();
      if (busy) return;
      const phase = f.phase ?? "main";
      const action = e.shiftKey ? stepBack(phase, toggles) : stepForward(phase, toggles);
      if (action) act(action);
    },
    u: () => act({ type: "untap-all", ...mine }),
    "mod+s": (e) => {
      e.preventDefault();
      act({ type: "shuffle", ...mine });
    },
    "shift+n": newGame,
    r: () => setDialog("roll"),
    "?": () => setDialog("hotkeys"),
    z: undo,
    "shift+z": redo,
    "mod+z": (e) => { e.preventDefault(); undo(); },
    "mod+shift+z": (e) => { e.preventDefault(); redo(); },
    // The panel's opener (the pile) may hold focus: Escape closes the panel first.
    // An open zone panel, where targets may be picked too, closes before picking ends.
    // A browsed pile takes Esc itself (PlayTable's stage): it closes.
    escape: (e) => {
      if (picking || counting) { e.preventDefault(); return picking ? endPick() : closePanel(); }
      if (!browse) return selectedIds.length || focus === null ? setSelection([]) : setFocus(null);
    },
    0: showSeat(0),
    1: showSeat(1),
    2: showSeat(2),
    3: showSeat(3),
    4: showSeat(4),
    5: showSeat(5),
    // A look or the mana chooser owns the keyboard (its own keys, Esc to view the table or close).
  }, { enabled: scry === null && !naming?.open && !mana && !merging });

  const current = rolls[0];
  // A revealed top card or hand cards show beside the seat's chip for a
  // beat, as a live reveal does. It reads the steps the frame moved forward through (undo
  // reuses step numbers); the frame the table mounts on replays nothing, and
  // undoing past a shown reveal takes it away.
  const [reveal, setReveal] = useState<{ id: number; step: number; seat: number; from: Zone; cards: readonly string[] } | null>(null);
  const frameSeen = useRef<number | null>(null), reveals = useRef(0);
  useEffect(() => {
    const now = f.step, seen = frameSeen.current;
    frameSeen.current = now;
    if (seen === null) return;
    if (now < seen) return setReveal((was) => (was && was.step > now ? null : was));
    const shown = [...s.log].reverse().find((e) => e.step > seen && e.step <= now && e.kind === "reveal" && e.cards?.length);
    if (shown) setReveal({ id: ++reveals.current, step: shown.step, seat: shown.seat, from: shown.from ?? "library", cards: shown.cards! });
  }, [f.step, s.log]);
  const revealNotice = reveal ? {
    reveal: { id: reveal.id, seat: seatId(reveal.seat), player: seatName(v, reveal.seat), zone: ZONE_LABELS[reveal.from],
      cards: reveal.cards.map((oracle) => logCard(v, oracle, s.cards[oracle]?.name ?? "")) },
    onDone: (id: number) => setReveal((was) => (was?.id === id ? null : was)),
  } : null;
  const rollNotice = current && throwState && current.kind !== "number" ? {
    outcome: current.kind === "coin" ? current : { ...current, coins: [] },
    early: false,
    onLand: () => setThrowState("landed"),
    onDone: () => setThrowState(null),
  } : null;
  const mode = f.opening.mode;
  const handSize = ownedIds(v, "hand", side).length;
  // CR 103.5c: with more than two players (CR 100.1b) the first mulligan puts
  // no card on the bottom. Commander gives it to two players as well.
  const free = mode !== "practice" && seats.length >= (format.commanders ? 2 : 3);
  const counted = mode === "practice" ? 0 : Math.max(0, opening.mulligans - (free ? 1 : 0));
  const hint = Math.min(counted, handSize);
  const bottomNote = `${seatId(side)}-bottom`;
  const prompt = opening.stage === "choosing" && (
    <TableActions label={side ? `${seatName(v, side)}: opening hand` : "Opening hand"} backdrop>
      {/* The mode is the table's, changeable until your own hand is kept. */}
      {!kept && <TableActionGroup className={styles.ruleSlot} divided><RuleMenu className={styles.rule} view={v} format={format} busy={busy} act={act} /></TableActionGroup>}
      <TableSetAside count={opening.mulligans} word={mode === "practice" ? "redraw" : "mulligan"} />
      <TableActionNote id={bottomNote} divided>
        {opening.bottom.length ? <><b>{opening.bottom.length}</b> to bottom</> : "Click cards to put on the bottom"}
        {hint > 0 && ` (${hint} suggested)`}
      </TableActionNote>
      <TableMulligan disabled={busy} onClick={() => act({ type: "mulligan", ...mine })}
        label={mode === "practice" ? "Redraw seven" : "Mulligan"} free={free && opening.mulligans === 0} />
      <TableKeep disabled={busy} count={handSize - opening.bottom.length}
        aria-describedby={bottomNote} onClick={() => act({ type: "keep", ...mine })} />
    </TableActions>
  );

  function submitCount(n: number) {
    if (!counting || busy) return;
    setCount(String(n));
    setDialog(null);
    const verb = draft.verb;
    if (verb === "look" || verb === "scry" || verb === "surveil") {
      setBrowse(null);
      const looked = library.slice(0, n);
      setScry({ verb, looked, placement: { top: looked }, past: [], hidden: false });
    } else {
      act({ type: verb, count: n, ...mine });
      returnFocus();
    }
  }
  // A look places its cards as one recorded move, sending the looked-at
  // order so the server refuses it if the library changed underneath.
  const scrying = scry && !scryStale ? scry : null;
  const staging = scrying && STAGED[scrying.verb];
  const scryDone = (placement: LibraryPlacement) => {
    if (!scrying || busy) return;
    setScry(null);
    const at = (id: string) => [...placement[id] ?? []];
    // Hand cards put back: one step, the top run in order above the library.
    if (scrying.verb === "put") act({ type: "batch", actions: [
      ...at("top").length ? [{ type: "move" as const, ids: at("top"), zone: "library" as const, index: 0 }] : [],
      ...at("bottom").length ? [{ type: "move" as const, ids: at("bottom"), zone: "library" as const }] : [],
    ] });
    else act({ type: "arrange-top", looked: scrying.looked, top: at("top"), bottom: at("bottom"), hand: at("hand"), graveyard: at("graveyard"), exile: at("exile"), ...mine });
    returnFocus();
  };
  // The browsed pile: newest first, but the library top first; you move
  // its cards with their menus and reorder your library by dragging.
  const galleryToggle = () => browse && setBrowse({ ...browse, open: !browse.open });
  const galleryOrder = viewer ? ownedIds(v, viewZone!, viewSeat!) : [];
  const galleryCards = (viewZone === "library" ? galleryOrder : [...galleryOrder].reverse()).map(card);
  const galleryTitle = viewZone ? cut < 0 ? ZONE_LABELS[viewZone] : `${seatName(v, viewSeat!)}, ${ZONE_LABELS[viewZone]}` : "";
  const galleryBar = browse && viewer && <GalleryBar title={galleryTitle} noun={ZONE_LABELS[viewZone!].toLowerCase()}
    count={galleryOrder.length} selected={galleryOrder.filter((id) => selectedIds.includes(id)).length}
    open={browse.open} onToggle={galleryToggle} onClose={() => setBrowse(null)} />;
  const scryToggle = () => scrying && setScry({ ...scrying, hidden: !scrying.hidden });
  const scryAll = scrying && staging ? placeAll(staging.rows, scrying.placement) : null;
  const scryPlace = (placement: LibraryPlacement) => scrying && setScry({ ...scrying, placement, past: scryAll ? placementSteps(scrying.past, scrying.placement, placement) : [] });
  // Esc and Undo take the last step back; with none left, Esc sets the stage aside.
  const scryUndo = scrying?.past.length ? () => setScry({ ...scrying, placement: scrying.past.at(-1)!, past: scrying.past.slice(0, -1) }) : null;
  const scryBar = scrying && staging && (() => {
    const { looked, placement, hidden } = scrying, rows: readonly LibraryRow[] = staging.rows;
    const title = staging.title(looked.length);
    const direct = looked.length === 1 && rows.every((row) => row.put);
    return <TableDecisionBar label={title} layoutKey={title} name={title} busy={busy}
      progress={direct || scrying.verb === "look" ? null : rows.map((row) => `${placement[row.id]?.length ?? 0} ${row.short.toLowerCase()}`).join(" · ")} prompt={null}
      options={<TableAction tone="quiet" onClick={scryToggle}>{hidden ? "Show cards" : "View table"}</TableAction>}
      commits={<>
        <TableAction tone="quiet" onClick={() => { setScry(null); returnFocus(); }}>Cancel</TableAction>
        {scryAll && <TableAction tone="quiet" disabled={busy || !scryUndo} onClick={() => scryUndo?.()}>Undo</TableAction>}
        {scryAll && <TableAction tone="quiet" disabled={busy || !scryAll.next} onClick={() => scryAll.next && scryPlace(scryAll.next)}>{scryAll.label}</TableAction>}
        {direct ? rows.slice().reverse().map((row) => <TableAction key={row.id} tone={row.id === "top" ? "go" : "quiet"} disabled={busy}
          onClick={() => scryDone(Object.fromEntries(rows.map((to) => [to.id, to === row ? looked : []])))}>{row.put}</TableAction>)
          : <TableAction tone="go" disabled={busy} onClick={() => scryDone(placement)}>{scrying.verb === "look" || scrying.verb === "put" ? "Done" : "Confirm"}</TableAction>}
      </>} />;
  })();
  const nameToggle = () => naming && setNameAsked({ ...naming, open: !naming.open });
  const nameIt = () => { if (naming?.name) { setNameAsked(null); naming.give(naming.name); } };
  return (
    <TableAppearance deckId={s.deck_id} own={side === 0}><GameSurface ref={surface} className={styles.page} data-toast-rail="">
      <PlaytestBar view={v} format={format} stackSlot={setStackRoom} faces={deckFace(deck.deck, deck.cards)} deckRevision={s.deck_id < 0 ? listRevision(deck) : deck.deck.revision}
        side={side} effects={model.effects?.length ?? 0} busy={busy} status={c.status} error={c.error} failure={c.failure} landed={c.landed}
        onRetrySave={() => void c.retrySave()} onReload={() => void c.reload()} won={won}
        settings={settings} onSettings={setSettings} toggles={toggles} onToggles={setToggles}
        drawer={drawer} onDrawer={setDrawer} act={act} onDialog={setDialog} rollButton={rollButton} trayOpen={dialog === "roll"} onNewGame={newGame} gameMenuAt={gameMenuAt}
        onDrawSeveral={() => askCount("draw")} onCreateToken={() => openToken(side)}
        onOpponents={play.setOpponents} onDayNight={play.setDayNight} />
      {/* Escape ends picking targets before the table's own Escape (selection, stack list), after an open zone panel or menu. */}
      <div className={styles.area} onKeyDownCapture={(e) => {
        if (!picking || viewer || e.key !== "Escape" || (e.target as HTMLElement).closest('input, textarea, [role="dialog"], [data-play-overlay], [data-play-popup]')) return;
        e.preventDefault();
        endPick();
      }}>
        <PlayTable key={game}
          label="Playtest table"
          turn={`${f.turn}:${f.active}`}
          stackSlot={(button) => stackRoom && createPortal(button, stackRoom)}
          stackAction={f.zones.stack.length ? <TableAction disabled={busy} onClick={() => play.resolve([f.zones.stack.at(-1)!])}>Resolve top</TableAction> : undefined}
          rollNotice={rollNotice}
          revealNotice={revealNotice}
          model={model}
          adapter={play.adapter}
          settings={fixes.size ? { ...settings, cardMarks: true } : settings}
          selected={selected}
          onSelectionChange={setSelection}
          onHoverChange={(id) => { hovered.current = id; }}
          alternate={alternate}
          prompt={scrying || viewer || naming ? null : prompt}
          stage={scrying && staging ? { open: !scrying.hidden, onToggle: !scrying.hidden && scryUndo || scryToggle, bar: scryBar,
            content: <CenterStage key={`${scrying.verb} ${scrying.looked.join(" ")}`} title={staging.title(scrying.looked.length)} card={card} rows={staging.rows}
              placement={scrying.placement} busy={busy} onChange={scryPlace} /> }
            : browse && viewer ? { open: browse.open, onToggle: () => setBrowse(null), origin: viewer, bar: galleryBar,
              content: <Gallery key={`${side} ${viewer}`} title={galleryTitle} cards={galleryCards} zone={viewZone!} ordered={viewZone === "library" && cut < 0} search={viewZone === "library"}
                display={display} onDisplay={setDisplay} onView={() => setBrowse({ ...browse, open: false })} /> }
            : naming ? { open: naming.open, onToggle: nameToggle,
              bar: <TableDecisionBar label="Name a card" layoutKey="name" name={naming.of} busy={busy} progress={null} prompt="Which card was named?"
                options={<TableAction tone="quiet" onClick={nameToggle}>{naming.open ? "View table" : "Show names"}</TableAction>}
                commits={<><TableAction tone="quiet" onClick={() => setNameAsked(null)}>Cancel</TableAction>
                  <TableAction tone="go" keys={["Enter"]} disabled={busy || !naming.name} onClick={nameIt}>Name card</TableAction></>} />,
              content: <NameCards key={naming.row} rule={`Any ${nameRule(naming.filter)}, in this playtest or not`} only={`${naming.of} can only name a ${nameRule(naming.filter)}.`} quick={quickNames.cards} captions={quickNames.captions}
                search={findNames!} picked={naming.name} onPick={(name) => setNameAsked({ ...naming, name })} onConfirm={nameIt} display={display} onDisplay={setDisplay} /> } : null}
          onTableMenu={(x, y) => gameMenuAt.current?.(x, y)}
          focus={boardShown ? focus : null}
          onFocusChange={(id) => setFocus(id === PLAYER_SEAT ? null : id)}
          overlayAnchor={merging ? merging.into : mana ? mana : splitting ? seatId(splitting.seat) : token !== null ? seatId(token) : counting ? "library" : null}
          overlayPlacement={mana || merging ? "card" : token !== null || counting || splitting ? "popover" : "pile"}
          onOverlayDismiss={merging ? () => setMerging(null) : mana ? closeMana : undefined}
          overlay={merging ? <PlayManaChooser key="merge" label={`Merge with ${publicNames(v)(merging.into)}`} choices={[mergeChoice("On top", true), mergeChoice("On the bottom", false)]} />
          : mana && combining ? <PlayManaSplit key={mana} title={`Add ${combining.total} mana`} total={combining.total} colors={COMBINED}
            counts={combining.counts} onCount={(i, n) => setCombining({ ...combining, counts: combining.counts.map((x, at) => at === i ? n : x) })}
            onConfirm={() => { play.recordMana(mana, Object.fromEntries(COMBINED.flatMap((c, i) => combining.counts[i] ? [[c, combining.counts[i]]] : [])), combining.cost); closeMana(); }} />
          : mana ? <PlayManaChooser key={mana} choices={play.manaChoices(mana, closeMana, (total, cost) => setCombining({ total, cost, counts: COMBINED.map(() => 0) }))} /> : splitting ? (
            <CountPrompt stepper key={`attack ${splitting.seat}`} title={splitting.seat ? `Attack ${seatName(v, splitting.seat)}` : "Attack you"} verb="Attack"
              field="Number of attackers" max={splitting.ids.length} value={splitting.value} disabled={busy}
              onChange={(value) => setSplitting({ ...splitting, value })}
              onSubmit={(n) => { setSplitting(null); play.attack(splitting.ids.slice(-n), splitting.seat); }}
              onClose={() => setSplitting(null)} />
          ) : token !== null ? (
            <TokenSearch key={token} label={`Create a token for ${token ? seatName(v, token) : "you"}`}
              onClose={closeToken}
              onCreate={(oracle_id, count) => { closeToken(true); act({ type: "token", oracle_id, ...(count > 1 ? { count } : {}), ...(token ? { for: token } : {}) }); }} />
          ) : counting ? (
            <LibraryPanel verb={draft.verb} value={draft.count} onSubmit={submitCount}
              onVerb={(next) => { setDraft({ ...draft, verb: next }); setVerb(next); }}
              onChange={(next) => { setDraft({ ...draft, count: next }); setCount(next); }}
              disabled={busy || !library.length} actions={play.libraryActions().map((a) => ({
                ...a, onSelect: () => {
                  // The top-revealed toggle keeps the panel open; any other command closes it, focus back on its opener.
                  if (a.id !== "top-revealed") closePanel();
                  a.onSelect();
                },
              }))}
              onClose={(escaped) => { setDialog(null); if (escaped) returnFocus(); else lookOpener.current = null; }} />
          ) : null}
          highlight={drawer === "effects" ? litLine : null}
          drawer={{
            open: drawer !== null,
            title: drawer === "log" ? "Log" : drawer === "effects" ? "Effects" : drawer === "rules" ? "Play on with rules" : "Notes",
            fill: true,
            // The bar's Notes, Log and Effects buttons switch and close it.
            bare: true,
            onClose: closeDrawer,
            content: drawer === "log" ? <PlaytestLog view={v} />
              : drawer === "effects" ? <PlayEffects effects={model.effects ?? []} active={lit} seats={model.opponents}
                onHover={(effect) => setLit(effect?.id ?? null)}
                onShow={(effect) => { const board = effectBoard(model, effect); if (board !== undefined) setFocus(board); }}
                // A player attachment's line ends by detaching its card.
                onRemove={(effect) => act(effect.id === `attached:${effect.source.id}` ? { type: "attach", id: effect.source.id!, host: null }
                  : { type: "effect-remove", ids: [effect.id] })} />
              : drawer === "rules" ? <PlaytestRules key={game} view={v} rules={c.ui.rules} onRules={(rules) => c.editUi({ rules })} busy={busy} act={act} printings={printings} onMarks={setFixes} onShow={showFix} naming={naming?.row} onName={askName} onClose={closeDrawer} />
              : <PlaytestNotes controller={c} deck={deck} objectId={pinned} onDeckReload={onDeckReload} />,
          }}
        />
        {dialog === "roll" && (
          <RollTray anchor={rollButton.current} rolls={throwState === "rolling" ? rolls.slice(1) : rolls} onRoll={(roll) => {
            setRolls((previous) => [roll, ...previous].slice(0, 12));
            // The log records each result as it fell.
            act({ type: "roll", ...mine, roll: roll.kind === "dice" ? { kind: "dice", dice: roll.dice }
              : roll.kind === "coin" ? { kind: "coin", coins: roll.coins.map(({ heads, won }) => ({ heads, ...(won != null ? { won } : {}) })) }
              : { kind: "number", min: roll.min, max: roll.max, value: roll.value } });
            setThrowState(roll.kind === "number" ? null : "rolling");
          }} onClose={() => setDialog(null)} />
        )}
      </div>
      {dialog === "proliferate" && (
        <ProliferateDialog view={v} side={side} onClose={() => setDialog(null)} onApply={(action) => { setDialog(null); act(action); }} />
      )}
      {dialog === "hotkeys" && <HotkeySheet groups={PLAYTEST_HOTKEYS} renderDialog={(title, contents) => (
        <Dialog title={title} width="lg" onClose={() => setDialog(null)}>{contents}</Dialog>
      )} />}
      {(dialog === "effect" || effectFor) && (
        <EffectDialog view={v} side={side} cards={effectFor?.cards ?? selectedIds.filter((id) => f.zones.battlefield.includes(id))}
          seats={effectFor?.seats} onClose={() => { setDialog(null); setEffectFor(null); }}
          onApply={(action) => { setDialog(null); setEffectFor(null); act(action); }} />
      )}
      {deckSeat !== null && (
        <SeatDeckDialog seatName={seatName(v, deckSeat)} current={{ id: s.deck_id, name: s.deck_name }}
          chosen={opponentsOf(v)[deckSeat - 1]?.deck?.id ?? null} busy={busy} onClose={() => setDeckSeat(null)}
          onPlay={(deck_id) => { setDeckSeat(null); act({ type: "seat-deck", seat: deckSeat, deck_id }); }} />
      )}
    </GameSurface></TableAppearance>
  );
}
