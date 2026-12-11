import { useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode, type RefObject } from "react";
import {
  TableAction, TableBar, TableBarBack, TableBarButton, TableBarIcon, TableBarLabel, TableBarPrimary, TableBarRule, TableMenu, TableSteps,
  useTableMenu, type TableMenuItem,
} from "@multiverse/game-ui";
import type { DeckCard, Mode, PlaytestAction, PlaytestView } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { artCredit, creditedArt } from "../../domain/art.ts";
import { Chevron } from "../../ui/index.ts";
import { STEPS, nextTurn, passed, stepBack, stepForward, stepTo, type TrackToggles } from "./phaseTrack.ts";
import type { DayNight } from "./playAdapter.ts";
import { allKept, openingOf, opponentsOf, ownedIds, seatName } from "./playModel.ts";
import styles from "./PlaytestBar.module.css";

export interface TableSettings {
  textCards: boolean;
  activation: "click" | "double";
  /** Battlefield rows: auto, or always 2 or 3 (PlaySettings.rows). */
  rows: "auto" | 2 | 3;
  /** Card marks such as commander tax show on table cards (PlaySettings.cardMarks). */
  cardMarks: boolean;
  /** Recorded effects show as marks on cards and life (PlaySettings.effectMarks). */
  effectMarks: boolean;
}
export type TableDrawer = "notes" | "log" | "effects";

/** Save state shows only once a save has taken this long. */
const SAVING_AFTER_MS = 600;
const SETTLED_FOR_MS = 6000;
const SEAT_COUNTS = ["0", "1", "2", "3", "4", "5"] as const;

/** The way back: chevron, commander art and deck name are one link to the
 * deck. Partners overlap; a deck without credited art shows its initial. */
export function Identity({ deckId, name, commanders }: { deckId: number; name: string; commanders: readonly DeckCard[] }) {
  const art = creditedArt(commanders).map((a) => ({ key: a.oracle_id, src: a.image_art_crop, title: artCredit(a, false) }));
  return <TableBarBack href={href({ page: "deck", deckId })} label={`Back to ${name}`} name={name} art={art} />;
}

/** The playtest bar: the way back, the turn in the middle with what leads
 * and trails its steps, the table's controls at the end. */
export function BarShell({ identity, lead, center, trail, end, seat }: {
  identity: ReactNode; lead?: ReactNode; center?: ReactNode; trail?: ReactNode; end?: ReactNode; seat?: number;
}) {
  return <TableBar seat={seat} start={identity} lead={lead} center={center} trail={trail} end={end} />;
}

export interface TableBarProps {
  view: PlaytestView;
  /** Set to open the Game menu at a point, as a right-click on the table does. */
  gameMenuAt?: RefObject<((x: number, y: number) => void) | null>;
  commanders: readonly DeckCard[];
  /** The saved deck's revision, against the one the test began with. */
  deckRevision: number;
  /** The seat whose side the table shows. */
  side: number;
  /** Every deck has kept: the table is played. */
  live: boolean;
  busy: boolean;
  status: "saved" | "saving" | "failed";
  error: string | null;
  /** What failed (see `PlaytestSync`): only UI fields can be retried. */
  failure: "ui" | "action" | null;
  /** After a reload settles a failed action: whether it had landed. */
  landed: boolean | null;
  onRetrySave: () => void;
  onReload: () => void;
  won: number | null;
  settings: TableSettings;
  onSettings: (settings: TableSettings) => void;
  toggles: TrackToggles;
  onToggles: (toggles: TrackToggles) => void;
  drawer: TableDrawer | null;
  onDrawer: (drawer: TableDrawer | null) => void;
  act: (action: PlaytestAction) => void;
  rollButton: RefObject<HTMLButtonElement | null>;
  trayOpen: boolean;
  onDialog: (dialog: null | "roll" | "proliferate" | "hotkeys" | "effect") => void;
  /** Deals a new game as one undo step. */
  onNewGame: () => void;
  onDrawSeveral: () => void;
  onCreateToken: () => void;
  onOpponents: (count: number) => void;
  onDayNight: (value: DayNight) => void;
}

export function PlaytestBar(p: TableBarProps) {
  const v = p.view, s = v.session, f = s.frame;
  const mine = p.side ? { seat: p.side } : {};
  const library = ownedIds(v, "library", p.side).length;
  const seated = (f.opponents?.length ?? 0) > 0;
  const attacking = f.zones.battlefield.some((id) => f.objects[id]?.attacking != null);
  // The step is the active seat's: an opponent's turn wears its colour and name.
  const active = f.active ?? 0;
  const seat = p.live && p.won === null && active > 0 ? active : 0;

  const track = useTrack({ ...p, seat, attacking: seated ? attacking : null });
  const slots = p.won !== null ? { center: <>
    <span className={styles.won}><TableBarIcon name="trophy" />Won on turn {p.won}</span>
    <TableBarRule />
    <TableBarPrimary keys={["⇧", "N"]} disabled={p.busy} onClick={p.onNewGame}>New game</TableBarPrimary>
  </> } : p.live ? track : { center: <Opening view={v} side={p.side} /> };

  return <BarShell seat={seat} identity={<Identity deckId={s.deck_id} name={s.deck_name} commanders={p.commanders} />}
    {...slots} end={<>
      <SaveState busy={p.busy} status={p.status} error={p.error} failure={p.failure} landed={p.landed}
        onRetry={p.onRetrySave} onReload={p.onReload} />
      <StaleDeck stale={p.deckRevision !== s.deck_revision} revision={p.deckRevision} onNewGame={p.onNewGame} />
      <TableBarButton icon="undo" label="Undo" title="Undo (Z)" disabled={p.busy || !v.computed.can_undo}
        onClick={() => p.act({ type: "undo" })} />
      <TableBarButton icon="redo" label="Redo" title="Redo (Shift+Z)" disabled={p.busy || !v.computed.can_redo}
        onClick={() => p.act({ type: "redo" })} />
      <TableBarRule />
      <TableBarButton icon="dice" label="Roll dice" title="Roll dice or flip coins (R)" aria-expanded={p.trayOpen}
        ref={(el) => { p.rollButton.current = el; }} onClick={() => p.onDialog(p.trayOpen ? null : "roll")} />
      <TableBarButton icon="notes" label="Notes" aria-pressed={p.drawer === "notes"}
        onClick={() => p.onDrawer(p.drawer === "notes" ? null : "notes")} />
      <TableBarButton icon="log" label="Log" aria-pressed={p.drawer === "log"}
        onClick={() => p.onDrawer(p.drawer === "log" ? null : "log")} />
      <TableBarButton icon="sparkle" label={`Effects: ${f.effects?.length ?? 0}`} title="Effects" badge={f.effects?.length || undefined}
        aria-pressed={p.drawer === "effects"} onClick={() => p.onDrawer(p.drawer === "effects" ? null : "effects")} />
      <TableBarRule />
      <Settings {...p} />
      <GameMenu {...p} disabled={!p.live || p.busy} mine={mine} library={library} />
    </>} />;
}

/** The turn: its number before its steps, Next turn after. Right-click
 * holds what stepping does. */
function useTrack(p: TableBarProps & { seat: number; attacking: boolean | null }) {
  const f = p.view.session.frame, phase = f.phase ?? "main";
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const point = useRef<HTMLSpanElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const enter = useRef<"first" | "last" | null>(null);
  const t = p.toggles;
  function openMenu(e: MouseEvent) {
    e.preventDefault();
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    // A keyboard context menu (Shift+F10, the menu key) enters the menu.
    enter.current = e.button === 0 && e.detail === 0 ? "first" : null;
    setAt({ x: e.clientX, y: e.clientY });
  }
  const step = (to: typeof phase) => { const action = stepTo(phase, to, t); if (action) p.act(action); };
  const items: TableMenuItem[] = [
    { kind: "action", id: "next", label: "Next step", keys: ["Space"], disabled: p.busy, onSelect: () => p.act(stepForward(phase, t)) },
    { kind: "action", id: "previous", label: "Previous step", keys: ["⇧", "Space"], disabled: p.busy || !stepBack(phase, t),
      onSelect: () => { const back = stepBack(phase, t); if (back) p.act(back); } },
    { kind: "separator", id: "rule" },
    { kind: "check", id: "untap", label: "Untap all on Untap", checked: t.untap, onToggle: () => p.onToggles({ ...t, untap: !t.untap }) },
    { kind: "check", id: "draw", label: "Draw on Draw", checked: t.draw, onToggle: () => p.onToggles({ ...t, draw: !t.draw }) },
    { kind: "check", id: "skip", label: "Skip Upkeep and End", checked: t.skip, onToggle: () => p.onToggles({ ...t, skip: !t.skip }) },
  ];
  return {
    lead: <div className={styles.turnRow} onContextMenu={openMenu}>
      {p.seat > 0 && <><span className={styles.who}>{seatName(p.view, p.seat)}</span><TableBarRule className={styles.narrowHidden} /></>}
      <DayNightMark value={(f.day_night ?? "neither") as DayNight} />
      <TableBarLabel>Turn <b>{f.turn}</b></TableBarLabel>
    </div>,
    center: <div className={styles.turnRow} onContextMenu={openMenu}>
      <TableSteps label="Steps of the turn" onStep={(id) => step(id as typeof phase)} steps={STEPS.map((x) => ({
        id: x.id, label: x.label, key: x.key, current: x.id === phase, passed: passed(x.id, phase),
        skipped: t.skip && (x.id === "upkeep" || x.id === "end"), disabled: p.busy && x.id !== phase,
      }))} />
    </div>,
    trail: <div className={styles.turnRow} onContextMenu={openMenu}>
      <TableBarRule className={styles.narrowHidden} />
      <TableBarPrimary keys={["N"]} disabled={p.busy} onClick={() => p.act(nextTurn(t))}>Next turn</TableBarPrimary>
      {/* With opponents at the table, Combat damage keeps its place after
          Next turn, so nothing moves when attackers appear. */}
      {p.attacking !== null && <span className={styles.combat} data-idle={!p.attacking || undefined} inert={!p.attacking}>
        <button type="button" className={styles.chip} disabled={p.busy || !p.attacking} aria-hidden={!p.attacking || undefined}
          onClick={() => p.act({ type: "combat-damage" })}>Combat damage</button>
      </span>}
      <span ref={point} className={styles.point} style={at ? { left: at.x, top: at.y } : undefined} />
      <TableMenu label="Steps" items={items} open={at !== null} anchor={at ? point.current : null} enter={enter} align="start"
        onClose={() => setAt(null)} restore={() => opener.current} />
    </div>,
  };
}

/** The game's day or night (CR 732.1), named beside the turn once set. */
function DayNightMark({ value }: { value: DayNight }) {
  if (value === "neither") return null;
  return <span className={styles.dayNight} data-state={value}><TableBarIcon name={value === "day" ? "sun" : "moon"} />{value === "day" ? "Day" : "Night"}</span>;
}

/** Before the table is played: the shown side's opening hand, or how many
 * seats are still choosing. */
function Opening({ view, side }: { view: PlaytestView; side: number }) {
  const opening = openingOf(view, side);
  if (opening?.stage === "playing" && !allKept(view)) {
    const seats = [0, ...opponentsOf(view).map((_, i) => i + 1)].filter((seat) => openingOf(view, seat));
    const kept = seats.filter((seat) => openingOf(view, seat)?.stage === "playing").length;
    return <div className={styles.opening}>
      <TableBarLabel><b>Opening hands</b></TableBarLabel><TableBarRule />
      <TableBarLabel><b>{kept}</b> of {seats.length} kept</TableBarLabel>
    </div>;
  }
  // The mulligans and any bottom choice sit under the hand.
  return <div className={styles.opening}>
    {side > 0 && <span className={styles.who} style={{ "--seat": `var(--game-seat-${side})` } as CSSProperties}>{seatName(view, side)}</span>}
    <TableBarLabel><b>Opening hand</b></TableBarLabel>
  </div>;
}

/** Silent while saved. "Saving…" only once a save is slow; a failed save is a
 * chip whose menu reloads, and retries only UI fields: a table action may
 * have landed, so the reload says whether it did. */
function SaveState({ busy, status, error, failure, landed, onRetry, onReload }: {
  busy: boolean; status: TableBarProps["status"]; error: string | null; failure: TableBarProps["failure"];
  landed: boolean | null; onRetry: () => void; onReload: () => void;
}) {
  const saving = busy || status === "saving";
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!saving) { setSlow(false); return; }
    const timer = setTimeout(() => setSlow(true), SAVING_AFTER_MS);
    return () => clearTimeout(timer);
  }, [saving]);
  // A landed action needs no follow-up, so its line fades; a lost one stays
  // until the next action so the player knows to repeat it.
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    setSettled(false);
    if (landed !== true) return;
    const timer = setTimeout(() => setSettled(true), SETTLED_FOR_MS);
    return () => clearTimeout(timer);
  }, [landed]);
  const failed = !saving && (status === "failed" || !!error);
  const m = useTableMenu();
  const line = saving ? (slow ? "Saving…" : "")
    : failed || landed === null || settled ? "" : landed ? "Last action saved" : "Last action not saved";
  return <>
    <span className={styles.saving} role="status">{line}</span>
    {failed && <>
      <button type="button" className={styles.fail} {...m.trigger}>Not saved<Chevron /></button>
      <TableMenu label="Not saved" {...m.menu} note={error ?? undefined} items={[
        ...(failure === "ui" ? [{ kind: "action" as const, id: "retry", label: "Retry save", onSelect: onRetry }] : []),
        { kind: "action", id: "reload", label: "Reload saved table", onSelect: onReload },
      ]} />
    </>}
  </>;
}

/** The saved deck changed after this test began: continue, or start over with it. */
function StaleDeck({ stale, revision, onNewGame }: { stale: boolean; revision: number; onNewGame: () => void }) {
  const [continued, setContinued] = useState<number | null>(null);
  const m = useTableMenu();
  if (!stale || continued === revision) return null;
  return <>
    <button type="button" className={styles.stale} {...m.trigger}>Deck changed<Chevron /></button>
    <TableMenu label="Deck changed" {...m.menu} items={[
      { kind: "action", id: "continue", label: "Continue this test", onSelect: () => setContinued(revision) },
      { kind: "action", id: "restart", label: "New game with the saved deck", onSelect: onNewGame },
    ]} />
  </>;
}

const DAY_NIGHT: { value: DayNight; label: ReactNode }[] = [
  { value: "neither", label: "Neither" },
  { value: "day", label: <><TableBarIcon name="sun" />Day</> },
  { value: "night", label: <><TableBarIcon name="moon" />Night</> },
];

const RULES: readonly { value: Mode; label: string }[] = [{ value: "commander", label: "Commander" }, { value: "practice", label: "Practice" }];
/** The table's mulligan rule, changeable until your hand is kept: Settings
 * and the opening row set it the same way. A change redeals every hand still
 * choosing, so the rule already in force does nothing; a pending save
 * ignores presses rather than disabling the option, which would drop the
 * menu's focus. */
function chooseRule(view: PlaytestView, busy: boolean, act: (action: PlaytestAction) => void, value: string) {
  const next: Mode = value === "practice" ? "practice" : "commander";
  if (!busy && next !== view.session.frame.opening.mode) act({ type: "mode", mode: next });
}

/** The mulligan rule at the start of the opening row: the rule in force, and
 * a menu of the two. */
export function RuleMenu({ view, busy, act, className }: {
  view: PlaytestView; busy: boolean; act: (action: PlaytestAction) => void; className: string;
}) {
  const m = useTableMenu();
  const mode = view.session.frame.opening.mode;
  const label = RULES.find((r) => r.value === mode)?.label ?? "Commander";
  return <>
    <TableAction tone="plain" className={className} aria-label={`Mulligans: ${label}`} {...m.trigger}>{label}<Chevron /></TableAction>
    <TableMenu label="Mulligans" {...m.menu} align="start" placement="above" narrow
      items={RULES.map((r) => ({ kind: "choice", id: r.value, label: r.label, checked: r.value === mode,
        onSelect: () => chooseRule(view, busy, act, r.value) }))} />
  </>;
}

function Settings(p: TableBarProps) {
  const m = useTableMenu();
  const day = (p.view.session.frame.day_night ?? "neither") as DayNight;
  const started = p.view.session.frame.opening.stage === "playing";
  const mode = p.view.session.frame.opening.mode;
  return <>
    <TableBarButton icon="gear" label="Settings" {...m.trigger} />
    <TableMenu label="Settings" {...m.menu} variant="settings" items={[
      { kind: "radio", id: "mulligans", label: "Mulligans", value: mode, disabled: started, options: RULES,
        onChange: (value) => chooseRule(p.view, p.busy, p.act, value) },
      { kind: "separator", id: "rule-mulligans" },
      { kind: "radio", id: "cards", label: "Cards", value: p.settings.textCards ? "text" : "images",
        options: [{ value: "images", label: "Images" }, { value: "text", label: "Text" }],
        onChange: (value) => p.onSettings({ ...p.settings, textCards: value === "text" }) },
      { kind: "radio", id: "tap", label: "Tap with", value: p.settings.activation,
        options: [{ value: "click", label: "Click" }, { value: "double", label: "Double-click" }],
        onChange: (value) => p.onSettings({ ...p.settings, activation: value === "double" ? "double" : "click" }) },
      { kind: "radio", id: "rows", label: "Rows", value: String(p.settings.rows),
        options: [{ value: "auto", label: "Auto" }, { value: "2", label: "2" }, { value: "3", label: "3" }],
        onChange: (value) => p.onSettings({ ...p.settings, rows: value === "2" ? 2 : value === "3" ? 3 : "auto" }) },
      { kind: "switch", id: "card-marks", label: "Card marks", checked: p.settings.cardMarks,
        onToggle: () => p.onSettings({ ...p.settings, cardMarks: !p.settings.cardMarks }) },
      { kind: "switch", id: "marks", label: "Effect marks on cards and life", checked: p.settings.effectMarks,
        onToggle: () => p.onSettings({ ...p.settings, effectMarks: !p.settings.effectMarks }) },
      // Day and night are the game's, not a player's (CR 732.1). Like the
      // rule above, a pending save ignores presses rather than dropping focus.
      { kind: "radio", id: "day", label: "Day / night", value: day, options: DAY_NIGHT, disabled: !started,
        onChange: (value) => { if (!p.busy) p.onDayNight(value as DayNight); } },
      { kind: "separator", id: "rule" },
      { kind: "action", id: "hotkeys", label: "Keyboard shortcuts", keys: ["?"], onSelect: () => p.onDialog("hotkeys") },
    ]} />
  </>;
}

function GameMenu(p: TableBarProps & { disabled: boolean; mine: { seat?: number }; library: number }) {
  const m = useTableMenu();
  const count = String(p.view.session.frame.opponents?.length ?? 0);
  const { gameMenuAt } = p, { openAt } = m;
  useEffect(() => {
    if (!gameMenuAt) return;
    gameMenuAt.current = (x, y) => openAt(x, y, document.activeElement instanceof HTMLElement ? document.activeElement : null);
    return () => { gameMenuAt.current = null; };
  }, [gameMenuAt, openAt]);
  return <>
    <TableBarButton icon="more" label="Game" {...m.trigger} />
    {m.point}
    <TableMenu label="Game" {...m.menu} items={[
      { kind: "action", id: "restart", label: "New game", keys: ["⇧", "N"], disabled: p.busy, onSelect: p.onNewGame },
      { kind: "radio", id: "opponents", label: "Opponents", value: count, disabled: p.busy,
        options: SEAT_COUNTS.map((n) => ({ value: n, label: n })), onChange: (n) => p.onOpponents(Number(n)) },
      { kind: "separator", id: "rule" },
      { kind: "action", id: "token", label: "Create token…", disabled: p.disabled, onSelect: p.onCreateToken },
      { kind: "action", id: "proliferate", label: "Proliferate…", disabled: p.disabled, onSelect: () => p.onDialog("proliferate") },
      { kind: "action", id: "effect", label: "Add effect…", disabled: p.disabled, onSelect: () => p.onDialog("effect") },
      { kind: "action", id: "clear-effects", label: "Clear this turn's effects", disabled: p.disabled || !p.view.session.frame.effects?.some((e) => e.ends === "turn"),
        onSelect: () => p.act({ type: "effect-clear" }) },
      { kind: "action", id: "clear-damage", label: "Clear damage", disabled: p.disabled || !p.view.session.frame.zones.battlefield.some((id) => p.view.session.frame.objects[id]!.damage),
        onSelect: () => p.act({ type: "clear-damage" }) },
      { kind: "action", id: "draw", label: "Draw several…", keys: ["⇧", "D"], disabled: p.disabled || !p.library, onSelect: p.onDrawSeveral },
      { kind: "action", id: "shuffle", label: "Shuffle library", keys: ["Ctrl", "S"], disabled: p.disabled,
        onSelect: () => p.act({ type: "shuffle", ...p.mine }) },
    ]} />
  </>;
}
