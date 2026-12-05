import { useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import type { DeckCard, Mode, PlaytestAction, PlaytestView } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { artCredit, creditedArt } from "../../domain/art.ts";
import { Chevron } from "../../ui/index.ts";
import { BarMenu, Keys, useBarMenu, type BarItem } from "./BarMenu.tsx";
import { STEPS, nextTurn, passed, stepBack, stepForward, stepTo, type TrackToggles } from "./phaseTrack.ts";
import type { DayNight } from "./playAdapter.ts";
import { allKept, openingOf, opponentsOf, ownedIds, seatName } from "./playModel.ts";
import styles from "./PlaytestBar.module.css";

export interface TableSettings {
  textCards: boolean;
  activation: "click" | "double";
}

/** Save state shows only once a save has taken this long. */
const SAVING_AFTER_MS = 600;
const SETTLED_FOR_MS = 6000;
const SEAT_COUNTS = ["0", "1", "2", "3", "4", "5"] as const;

const ICONS = {
  left: <path d="M9.5 4 5.5 8l4 4" />,
  undo: <path d="M5.5 4 2.5 7l3 3M2.5 7h7a3.25 3.25 0 0 1 0 6.5H7" />,
  redo: <path d="M10.5 4l3 3-3 3M13.5 7h-7a3.25 3.25 0 0 0 0 6.5H9" />,
  dice: <><rect x="2.5" y="2.5" width="11" height="11" rx="2.5" />{[[5.6, 5.6], [10.4, 5.6], [8, 8], [5.6, 10.4], [10.4, 10.4]]
    .map(([cx, cy]) => <circle key={`${cx} ${cy}`} cx={cx} cy={cy} r=".95" fill="currentColor" />)}</>,
  notes: <path d="M4.5 2.5h7v11L8 11l-3.5 2.5z" />,
  log: <><path d="M6 4.5h7.5M6 8h7.5M6 11.5h7.5" />{[4.5, 8, 11.5].map((cy) => <circle key={cy} cx="3" cy={cy} r=".8" fill="currentColor" />)}</>,
  more: <>{[3.5, 8, 12.5].map((cx) => <circle key={cx} cx={cx} cy="8" r=".9" fill="currentColor" />)}</>,
  gear: <><circle cx="8" cy="8" r="2.2" /><path d="M8 1.8v1.7M8 12.5v1.7M14.2 8h-1.7M3.5 8H1.8M12.4 3.6l-1.2 1.2M4.8 11.2l-1.2 1.2M12.4 12.4l-1.2-1.2M4.8 4.8 3.6 3.6" /><circle cx="8" cy="8" r="4.6" /></>,
  sun: <><circle cx="8" cy="8" r="2.7" /><path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1" /></>,
  moon: <path d="M12.9 9.7A5.2 5.2 0 1 1 6.3 3.1a4.1 4.1 0 0 0 6.6 6.6z" />,
  trophy: <path d="M5 2.5h6v3.5a3 3 0 0 1-6 0zM5 4H2.8a2 2 0 0 0 2.4 2.6M11 4h2.2a2 2 0 0 1-2.4 2.6M8 9v2.5M5.5 13.5h5" />,
};
type BarIconName = keyof typeof ICONS;

function BarIcon({ name, className }: { name: BarIconName; className?: string }) {
  return <svg className={`${styles.icon} ${className ?? ""}`} viewBox="0 0 16 16" aria-hidden="true">{ICONS[name]}</svg>;
}

/** The way back: chevron, commander art and deck name are one link to the
 * deck. Partners overlap; a deck without credited art shows its initial. */
export function Identity({ deckId, name, commanders }: { deckId: number; name: string; commanders: readonly DeckCard[] }) {
  const art = creditedArt(commanders);
  const [failed, setFailed] = useState<string[]>([]);
  const shown = art.filter((a) => !failed.includes(a.oracle_id));
  return (
    <a className={styles.identity} href={href({ page: "deck", deckId })} aria-label={`Back to ${name}`}>
      <BarIcon name="left" className={styles.back} />
      <span className={styles.avatars}>
        {shown.length ? shown.map((a) => (
          <span key={a.oracle_id} className={styles.avatar} title={artCredit(a, false)}>
            <img src={a.image_art_crop} alt="" decoding="async" width="626" height="457"
              onError={() => setFailed((f) => [...f, a.oracle_id])} />
          </span>
        )) : <span className={styles.avatar} data-empty="">{[...name.trim()][0]?.toUpperCase() ?? ""}</span>}
      </span>
      <span className={styles.title}>{name}</span>
    </a>
  );
}

/** The playtest bar: the way back, the turn in the middle, the table's
 * controls at the end. */
export function BarShell({ identity, center, end, seat }: { identity: ReactNode; center?: ReactNode; end?: ReactNode; seat?: number }) {
  return (
    <header className={styles.bar} data-seat={seat || undefined}
      style={seat ? { "--seat": `var(--game-seat-${seat})` } as CSSProperties : undefined}>
      <div className={styles.start}>{identity}</div>
      <div className={styles.center}>{center}</div>
      <div className={styles.end}>{end}</div>
    </header>
  );
}

export interface TableBarProps {
  view: PlaytestView;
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
  drawer: "notes" | "log" | null;
  onDrawer: (drawer: "notes" | "log" | null) => void;
  act: (action: PlaytestAction) => void;
  onDialog: (dialog: "roll" | "proliferate" | "hotkeys") => void;
  /** Deals a new game as one undo step. */
  onNewGame: () => void;
  onDrawSeveral: () => void;
  onCreateToken: () => void;
  onOpponents: (count: number) => void;
  onDayNight: (value: DayNight) => void;
}

export function TableBar(p: TableBarProps) {
  const v = p.view, s = v.session, f = s.frame;
  const mine = p.side ? { seat: p.side } : {};
  const library = ownedIds(v, "library", p.side).length;
  const seated = (f.opponents?.length ?? 0) > 0;
  const attacking = f.zones.battlefield.some((id) => f.objects[id]?.attacking != null);
  // The step is the active seat's: an opponent's turn wears its colour and name.
  const active = f.active ?? 0;
  const seat = p.live && p.won === null && active > 0 ? active : 0;

  const center = p.won !== null ? <>
    <span className={styles.won}><BarIcon name="trophy" />Won on turn {p.won}</span>
    <span className={styles.rule} />
    <button type="button" className={styles.go} disabled={p.busy} onClick={p.onNewGame}>New game<Keys keys={["⇧", "N"]} /></button>
  </> : p.live ? <Track {...p} seat={seat} attacking={seated ? attacking : null} />
    : <Opening view={v} side={p.side} />;

  return <BarShell seat={seat} identity={<Identity deckId={s.deck_id} name={s.deck_name} commanders={p.commanders} />}
    center={center} end={<>
      <SaveState busy={p.busy} status={p.status} error={p.error} failure={p.failure} landed={p.landed}
        onRetry={p.onRetrySave} onReload={p.onReload} />
      <StaleDeck stale={p.deckRevision !== s.deck_revision} revision={p.deckRevision} onNewGame={p.onNewGame} />
      <button type="button" className={styles.icon32} aria-label="Undo" title="Undo (Z)" disabled={p.busy || !v.computed.can_undo}
        onClick={() => p.act({ type: "undo" })}><BarIcon name="undo" /></button>
      <button type="button" className={styles.icon32} aria-label="Redo" title="Redo (Shift+Z)" disabled={p.busy || !v.computed.can_redo}
        onClick={() => p.act({ type: "redo" })}><BarIcon name="redo" /></button>
      <span className={styles.rule} />
      <button type="button" className={styles.icon32} aria-label="Roll dice" title="Roll dice (R)" onClick={() => p.onDialog("roll")}>
        <BarIcon name="dice" /></button>
      <button type="button" className={styles.icon32} aria-label="Notes" title="Notes" aria-pressed={p.drawer === "notes"}
        onClick={() => p.onDrawer(p.drawer === "notes" ? null : "notes")}><BarIcon name="notes" /></button>
      <button type="button" className={styles.icon32} aria-label="Log" title="Log" aria-pressed={p.drawer === "log"}
        onClick={() => p.onDrawer(p.drawer === "log" ? null : "log")}><BarIcon name="log" /></button>
      <span className={styles.rule} />
      <Settings {...p} />
      <GameMenu {...p} disabled={!p.live || p.busy} mine={mine} library={library} />
    </>} />;
}

/** The turn: its number, its steps and Next turn. Right-click holds what
 * stepping does. */
function Track(p: TableBarProps & { seat: number; attacking: boolean | null }) {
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
  const items: BarItem[] = [
    { kind: "action", id: "next", label: "Next step", keys: ["Space"], disabled: p.busy, onSelect: () => p.act(stepForward(phase, t)) },
    { kind: "action", id: "previous", label: "Previous step", keys: ["⇧", "Space"], disabled: p.busy || !stepBack(phase, t),
      onSelect: () => { const back = stepBack(phase, t); if (back) p.act(back); } },
    { kind: "separator", id: "rule" },
    { kind: "check", id: "untap", label: "Untap all on Untap", checked: t.untap, onToggle: () => p.onToggles({ ...t, untap: !t.untap }) },
    { kind: "check", id: "draw", label: "Draw on Draw", checked: t.draw, onToggle: () => p.onToggles({ ...t, draw: !t.draw }) },
    { kind: "check", id: "skip", label: "Skip Upkeep and End", checked: t.skip, onToggle: () => p.onToggles({ ...t, skip: !t.skip }) },
  ];
  return (
    <div className={styles.turnRow} onContextMenu={openMenu}>
      {p.seat > 0 && <><span className={styles.who}>{seatName(p.view, p.seat)}</span><span className={styles.rule} /></>}
      <span className={styles.turn}>Turn <b>{f.turn}</b></span>
      <DayNightMark value={(f.day_night ?? "neither") as DayNight} />
      <div className={styles.track} role="group" aria-label="Steps of the turn">
        {STEPS.map((x) => (
          <button key={x.id} type="button" className={styles.step} disabled={p.busy && x.id !== phase}
            aria-current={x.id === phase ? "step" : undefined} data-passed={passed(x.id, phase) || undefined}
            data-skipped={(t.skip && (x.id === "upkeep" || x.id === "end")) || undefined}
            onClick={() => step(x.id)}>
            {x.label}{x.key && <Keys keys={[x.key]} />}
          </button>
        ))}
      </div>
      <span className={styles.rule} />
      <button type="button" className={styles.go} disabled={p.busy} onClick={() => p.act(nextTurn(t))}>
        Next turn<Keys keys={["N"]} />
      </button>
      {/* With opponents at the table, Combat damage keeps its place after
          Next turn, so nothing moves when attackers appear. */}
      {p.attacking !== null && <span className={styles.combat} data-idle={!p.attacking || undefined} inert={!p.attacking}>
        <button type="button" className={styles.chip} disabled={p.busy || !p.attacking} aria-hidden={!p.attacking || undefined}
          onClick={() => p.act({ type: "combat-damage" })}>Combat damage</button>
      </span>}
      <span ref={point} className={styles.point} style={at ? { left: at.x, top: at.y } : undefined} />
      <BarMenu label="Steps" items={items} open={at !== null} anchor={at ? point.current : null} enter={enter} align="start"
        onClose={() => setAt(null)} restore={() => opener.current} />
    </div>
  );
}

/** The game's day or night (CR 731.1), named beside the turn once set. */
function DayNightMark({ value }: { value: DayNight }) {
  if (value === "neither") return null;
  return <span className={styles.dayNight} data-state={value}><BarIcon name={value === "day" ? "sun" : "moon"} />{value === "day" ? "Day" : "Night"}</span>;
}

/** Before the table is played: the shown side's opening hand, or how many
 * seats are still choosing. */
function Opening({ view, side }: { view: PlaytestView; side: number }) {
  const opening = openingOf(view, side);
  if (opening?.stage === "playing" && !allKept(view)) {
    const seats = [0, ...opponentsOf(view).map((_, i) => i + 1)].filter((seat) => openingOf(view, seat));
    const kept = seats.filter((seat) => openingOf(view, seat)?.stage === "playing").length;
    return <div className={styles.opening}>
      <span className={styles.turn}><b>Opening hands</b></span><span className={styles.rule} />
      <span className={styles.turn}><b>{kept}</b> of {seats.length} kept</span>
    </div>;
  }
  // The mulligans and any bottom choice sit under the hand.
  return <div className={styles.opening}>
    {side > 0 && <span className={styles.who} style={{ "--seat": `var(--game-seat-${side})` } as CSSProperties}>{seatName(view, side)}</span>}
    <span className={styles.turn}><b>Opening hand</b></span>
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
  const m = useBarMenu();
  const line = saving ? (slow ? "Saving…" : "")
    : failed || landed === null || settled ? "" : landed ? "Last action saved" : "Last action not saved";
  return <>
    <span className={styles.saving} role="status">{line}</span>
    {failed && <>
      <button type="button" className={styles.fail} {...m.trigger}>Not saved<Chevron /></button>
      <BarMenu label="Not saved" {...m.menu} note={error ?? undefined} items={[
        ...(failure === "ui" ? [{ kind: "action" as const, id: "retry", label: "Retry save", onSelect: onRetry }] : []),
        { kind: "action", id: "reload", label: "Reload saved table", onSelect: onReload },
      ]} />
    </>}
  </>;
}

/** The saved deck changed after this test began: continue, or start over with it. */
function StaleDeck({ stale, revision, onNewGame }: { stale: boolean; revision: number; onNewGame: () => void }) {
  const [continued, setContinued] = useState<number | null>(null);
  const m = useBarMenu();
  if (!stale || continued === revision) return null;
  return <>
    <button type="button" className={styles.stale} {...m.trigger}>Deck changed<Chevron /></button>
    <BarMenu label="Deck changed" {...m.menu} items={[
      { kind: "action", id: "continue", label: "Continue this test", onSelect: () => setContinued(revision) },
      { kind: "action", id: "restart", label: "New game with the saved deck", onSelect: onNewGame },
    ]} />
  </>;
}

const DAY_NIGHT: { value: DayNight; label: ReactNode }[] = [
  { value: "neither", label: "Neither" },
  { value: "day", label: <><BarIcon name="sun" />Day</> },
  { value: "night", label: <><BarIcon name="moon" />Night</> },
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
  const m = useBarMenu();
  const mode = view.session.frame.opening.mode;
  const label = RULES.find((r) => r.value === mode)?.label ?? "Commander";
  return <>
    <button type="button" className={className} aria-label={`Mulligans: ${label}`} {...m.trigger}>{label}<Chevron /></button>
    <BarMenu label="Mulligans" {...m.menu} align="start" placement="above" className={styles.menuNarrow}
      items={RULES.map((r) => ({ kind: "choice", id: r.value, label: r.label, checked: r.value === mode,
        onSelect: () => chooseRule(view, busy, act, r.value) }))} />
  </>;
}

function Settings(p: TableBarProps) {
  const m = useBarMenu();
  const day = (p.view.session.frame.day_night ?? "neither") as DayNight;
  const started = p.view.session.frame.opening.stage === "playing";
  const mode = p.view.session.frame.opening.mode;
  return <>
    <button type="button" className={styles.icon32} aria-label="Settings" title="Settings" {...m.trigger}><BarIcon name="gear" /></button>
    <BarMenu label="Settings" {...m.menu} items={[
      { kind: "radio", id: "mulligans", label: "Mulligans", value: mode, disabled: started, options: RULES,
        onChange: (value) => chooseRule(p.view, p.busy, p.act, value) },
      { kind: "separator", id: "rule-mulligans" },
      { kind: "radio", id: "cards", label: "Cards", value: p.settings.textCards ? "text" : "images",
        options: [{ value: "images", label: "Images" }, { value: "text", label: "Text" }],
        onChange: (value) => p.onSettings({ ...p.settings, textCards: value === "text" }) },
      { kind: "radio", id: "tap", label: "Tap with", value: p.settings.activation,
        options: [{ value: "click", label: "Click" }, { value: "double", label: "Double-click" }],
        onChange: (value) => p.onSettings({ ...p.settings, activation: value === "double" ? "double" : "click" }) },
      // Day and night are the game's, not a player's (CR 731.1). Like the
      // rule above, a pending save ignores presses rather than dropping focus.
      { kind: "radio", id: "day", label: "Day / night", value: day, options: DAY_NIGHT, disabled: !started,
        onChange: (value) => { if (!p.busy) p.onDayNight(value as DayNight); } },
      { kind: "separator", id: "rule" },
      { kind: "action", id: "hotkeys", label: "Keyboard shortcuts", keys: ["?"], onSelect: () => p.onDialog("hotkeys") },
    ]} />
  </>;
}

function GameMenu(p: TableBarProps & { disabled: boolean; mine: { seat?: number }; library: number }) {
  const m = useBarMenu();
  const count = String(p.view.session.frame.opponents?.length ?? 0);
  return <>
    <button type="button" className={styles.icon32} aria-label="Game" title="Game" {...m.trigger}><BarIcon name="more" /></button>
    <BarMenu label="Game" {...m.menu} items={[
      { kind: "action", id: "restart", label: "New game", keys: ["⇧", "N"], disabled: p.busy, onSelect: p.onNewGame },
      { kind: "radio", id: "opponents", label: "Opponents", value: count, disabled: p.busy,
        options: SEAT_COUNTS.map((n) => ({ value: n, label: n })), onChange: (n) => p.onOpponents(Number(n)) },
      { kind: "separator", id: "rule" },
      { kind: "action", id: "token", label: "Create token…", disabled: p.disabled, onSelect: p.onCreateToken },
      { kind: "action", id: "proliferate", label: "Proliferate…", disabled: p.disabled, onSelect: () => p.onDialog("proliferate") },
      { kind: "action", id: "draw", label: "Draw several…", keys: ["⇧", "D"], disabled: p.disabled || !p.library, onSelect: p.onDrawSeveral },
      { kind: "action", id: "shuffle", label: "Shuffle library", keys: ["Ctrl", "S"], disabled: p.disabled,
        onSelect: () => p.act({ type: "shuffle", ...p.mine }) },
    ]} />
  </>;
}
