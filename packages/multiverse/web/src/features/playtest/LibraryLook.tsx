import { useEffect, useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import { PlayFaceView, usePlay, type PlayCard } from "@multiverse/game-ui";
import type { PlaytestAction } from "../../api/client.ts";
import { Button, Icon } from "../../ui/index.ts";
import styles from "./LibraryLook.module.css";

type Place = "top" | "bottom" | "hand" | "graveyard" | "exile";
type Arrange = Extract<PlaytestAction, { type: "arrange-top" }>;
const AWAY = ["hand", "graveyard", "exile"] as const;
const PLACES: { place: Place; label: string; key: string; glyph?: "arrowUp" | "arrowDown" }[] = [
  { place: "top", label: "Top", key: "t", glyph: "arrowUp" },
  { place: "bottom", label: "Bottom", key: "b", glyph: "arrowDown" },
  { place: "hand", label: "Hand", key: "h" },
  { place: "graveyard", label: "Graveyard", key: "g" },
  { place: "exile", label: "Exile", key: "e" },
];
const DRAG_TYPE = "application/x-playtest-look";

/** The top cards of the library, placed before anything moves: drag or
 * arrow keys reorder; each card goes to the top or bottom (scry and surveil
 * style), the hand, the graveyard or exile. Done applies every placement as
 * one action; cards left on top keep their new order. */
export function LibraryLook({ looked, card, playing, onDone }: {
  /** The looked-at cards, top first. */
  looked: readonly string[];
  card: (id: string) => PlayCard;
  playing: boolean;
  onDone: (action: Arrange) => void;
}) {
  const play = usePlay();
  const [lists, setLists] = useState<Record<Place, string[]>>(() => fresh(looked));
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<{ place: Place; before: string | null } | null>(null);
  const first = useRef<HTMLLIElement>(null);
  // Keys belong to the look while it is open: focus starts on the top card.
  useEffect(() => { first.current?.focus({ preventScroll: true }); }, []);
  // Looking at a different set of cards starts the placement over.
  const lookedKey = looked.join(" ");
  const shownKey = useRef(lookedKey);
  useEffect(() => {
    if (shownKey.current === lookedKey) return;
    shownKey.current = lookedKey;
    setLists(fresh(looked));
  }, [lookedKey]); // eslint-disable-line react-hooks/exhaustive-deps

  // A card placed from the keyboard keeps focus after it changes rows.
  const body = useRef<HTMLDivElement>(null);
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const id = refocus.current;
    refocus.current = null;
    if (id) body.current?.querySelector<HTMLElement>(`[data-look="${CSS.escape(id)}"]`)?.focus({ preventScroll: false });
  }, [lists]);

  const placeOf = (id: string) => (Object.keys(lists) as Place[]).find((p) => lists[p].includes(id))!;
  function put(id: string, place: Place, before: string | null = null) {
    setLists((prev) => {
      const next = Object.fromEntries((Object.keys(prev) as Place[]).map((p) => [p, prev[p].filter((x) => x !== id)])) as Record<Place, string[]>;
      const at = before ? next[place].indexOf(before) : -1;
      next[place].splice(at < 0 ? next[place].length : at, 0, id);
      return next;
    });
  }
  function shift(id: string, step: number) {
    const place = placeOf(id), list = lists[place], at = list.indexOf(id), to = at + step;
    if (to < 0 || to >= list.length) return;
    put(id, place, step < 0 ? list[to]! : list[to + 1] ?? null);
  }
  function keyDown(e: KeyboardEvent<HTMLLIElement>, id: string) {
    if (e.target !== e.currentTarget || e.ctrlKey || e.metaKey || e.altKey) return;
    const key = e.key.toLowerCase();
    const chosen = PLACES.find((p) => p.key === key);
    const arrow = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (!chosen && !arrow) return;
    refocus.current = id;
    if (chosen) put(id, chosen.place);
    else shift(id, arrow);
    e.preventDefault();
    e.stopPropagation();
  }
  const dragOver = (place: Place, before: string | null) => (e: DragEvent) => {
    if (!dragging || !Array.from(e.dataTransfer.types).includes(DRAG_TYPE)) return;
    e.preventDefault();
    e.stopPropagation();
    e.dataTransfer.dropEffect = "move";
    if (over?.place !== place || over.before !== before) setOver({ place, before });
  };
  const drop = (place: Place, before: string | null) => (e: DragEvent) => {
    if (!dragging) return;
    e.preventDefault();
    e.stopPropagation();
    if (before !== dragging) put(dragging, place, before);
    setDragging(null);
    setOver(null);
  };

  // A render helper, not a component: cells keep their DOM (and focus) as they move.
  function cell(id: string, place: Place, index: number) {
    const shown = card(id);
    const current = placeOf(id);
    return <li key={id} ref={place === "top" && index === 0 ? first : undefined} className={styles.cell} tabIndex={0} data-look={id}
      aria-label={`${shown.face.name}, ${place === "top" ? `top ${index + 1}` : place === "bottom" ? `bottom ${index + 1}` : `to ${place}`}`}
      draggable data-dragging={dragging === id || undefined} data-over={over?.place === place && over.before === id || undefined}
      onKeyDown={(e) => keyDown(e, id)}
      onDragStart={(e) => { e.dataTransfer.setData(DRAG_TYPE, id); e.dataTransfer.effectAllowed = "move"; play.hover(null, null); setDragging(id); }}
      onDragEnd={() => { setDragging(null); setOver(null); }}
      onDragOver={dragOver(place, id)} onDrop={drop(place, id)}>
      <span className={styles.card} onPointerEnter={(e) => play.hover(shown, e.currentTarget)} onPointerLeave={() => play.hover(null, null)}>
        <PlayFaceView face={shown.face} textOnly={play.settings.textCards || !shown.face.image} />
        {(place === "top" || place === "bottom") && <span className={styles.position} aria-hidden="true">{index + 1}</span>}
      </span>
      <span className={styles.places} role="group" aria-label={`Place ${shown.face.name}`}>
        {PLACES.map(({ place: to, label, key, glyph }) => (
          <button key={to} type="button" className={styles.place} title={`${label} (${key.toUpperCase()})`} aria-label={label}
            aria-pressed={current === to} tabIndex={-1} onClick={() => put(id, to)}>
            {glyph ? <Icon name={glyph} /> : key.toUpperCase()}
          </button>
        ))}
      </span>
    </li>;
  }

  const row = (place: Place, compact = false) => (
    <ol className={styles.row} data-place={place} data-compact={compact || undefined} aria-label={place}
      data-over={over?.place === place && over.before === null || undefined}
      onDragOver={dragOver(place, null)} onDrop={drop(place, null)}>
      {lists[place].map((id, index) => cell(id, place, index))}
    </ol>
  );
  const awayCount = AWAY.reduce((n, p) => n + lists[p].length, 0);
  return <>
    <div className={styles.body} ref={body}>
      {row("top")}
      {/* The bottom row is always a drop target, even empty. */}
      <div className={styles.divider} aria-hidden="true"><Icon name="arrowDown" />Bottom</div>
      {row("bottom")}
      {awayCount > 0 && <div className={styles.away}>
        {AWAY.filter((p) => lists[p].length).map((p) => <div key={p} className={styles.awayGroup}>
          <span className={styles.awayLabel}>{PLACES.find((x) => x.place === p)!.label}</span>
          {row(p, true)}
        </div>)}
      </div>}
    </div>
    <footer className={styles.footer}>
      <Button size="sm" variant="ghost" onClick={() => setLists(fresh(looked))}>Reset</Button>
      <Button size="sm" variant="primary" disabled={!playing}
        onClick={() => onDone({ type: "arrange-top", ...lists })}>Done</Button>
    </footer>
  </>;
}

function fresh(looked: readonly string[]): Record<Place, string[]> {
  return { top: [...looked], bottom: [], hand: [], graveyard: [], exile: [] };
}
