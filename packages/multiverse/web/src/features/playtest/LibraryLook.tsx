import { useEffect, useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import { PlayFaceView, usePlay, type PlayCard } from "@multiverse/game-ui";
import type { PlaytestAction } from "../../api/client.ts";
import { Button, Icon, IconButton } from "../../ui/index.ts";
import styles from "./LibraryLook.module.css";

type Place = "top" | "bottom" | "hand" | "graveyard" | "exile";
/** Where each looked-at card is placed so far. */
export type LookPlaces = Record<Place, string[]>;
type Arrange = Extract<PlaytestAction, { type: "arrange-top" }>;
const PILES = ["hand", "graveyard", "exile"] as const;
const PLACES: { place: Place; label: string; key: string }[] = [
  { place: "top", label: "Top of library", key: "t" },
  { place: "bottom", label: "Bottom of library", key: "b" },
  { place: "hand", label: "Hand", key: "h" },
  { place: "graveyard", label: "Graveyard", key: "g" },
  { place: "exile", label: "Exile", key: "e" },
];
const PILE_LABELS = { hand: "Hand", graveyard: "Graveyard", exile: "Exile" } as const;
const DRAG_TYPE = "application/x-playtest-look";

/** The top cards of the library in one strip docked above the hand, as wide
 * as its cards, placed before anything moves: Top (the next draw first) and
 * Bottom (the deepest last) take drags and arrow keys; hand, graveyard and
 * exile are a column of drop piles after them.
 * Done applies every placement as one action, sending the looked-at order so
 * the server refuses it if the library changed underneath. The placements are
 * reported through `onStage` and restored from `staged`, so they outlive the
 * strip giving way to another panel. */
export function LibraryLook({ looked, staged, card, playing, height, onStage, onDone, onClose }: {
  /** The looked-at cards, top first. */
  looked: readonly string[];
  /** The strip's height in px, which sizes its cards. */
  height: number;
  /** Placements from before the strip last unmounted, if any. */
  staged: LookPlaces | null;
  card: (id: string) => PlayCard;
  playing: boolean;
  onStage: (places: LookPlaces) => void;
  onDone: (action: Arrange) => void;
  onClose: () => void;
}) {
  const play = usePlay();
  const [lists, setLists] = useState<LookPlaces>(() => staged ?? fresh(looked));
  const stage = useRef(onStage);
  stage.current = onStage;
  useEffect(() => stage.current(lists), [lists]);
  const [chosen, setChosen] = useState<string | null>(looked[0] ?? null);
  const [menu, setMenu] = useState(false);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<{ place: Place; before: string | null } | null>(null);
  const body = useRef<HTMLElement>(null);
  // Keys belong to the look while it is open: focus starts on the top card,
  // after the count prompt that opened it has handed focus back.
  useEffect(() => {
    const focus = () => body.current?.querySelector<HTMLElement>("[data-look]")?.focus({ preventScroll: true });
    focus();
    const frame = requestAnimationFrame(focus);
    return () => cancelAnimationFrame(frame);
  }, []);

  // A card placed from the keyboard keeps focus after it changes places.
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const id = refocus.current;
    refocus.current = null;
    if (id) body.current?.querySelector<HTMLElement>(`[data-look="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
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
  function placeKey(e: KeyboardEvent<HTMLElement>, id: string) {
    if (e.target !== e.currentTarget || e.ctrlKey || e.metaKey || e.altKey) return;
    const target = PLACES.find((p) => p.key === e.key.toLowerCase());
    const arrow = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (!target && !arrow) return;
    refocus.current = id;
    setChosen(id);
    if (target) put(id, target.place);
    else shift(id, arrow);
    e.preventDefault();
    e.stopPropagation();
  }
  // Escape belongs to the innermost thing open: the destination menu, then
  // the look. Keys from outside the panel (a dialog opened over it) are not ours.
  function escape(e: KeyboardEvent<HTMLElement>) {
    if (e.key !== "Escape" || e.defaultPrevented || !e.currentTarget.contains(e.target as Node)) return;
    e.preventDefault();
    e.stopPropagation();
    if (menu) setMenu(false);
    else onClose();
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
    setChosen(dragging);
    setDragging(null);
    setOver(null);
  };
  const dragProps = (id: string) => ({
    draggable: true,
    onDragStart: (e: DragEvent) => {
      e.dataTransfer.setData(DRAG_TYPE, id);
      e.dataTransfer.effectAllowed = "move";
      play.hover(null, null);
      setMenu(false);
      setDragging(id);
    },
    onDragEnd: () => { setDragging(null); setOver(null); },
  });

  // A render helper, not a component: cells keep their DOM (and focus) as they move.
  function cell(id: string, place: "top" | "bottom", index: number, length: number) {
    const shown = card(id);
    const selected = chosen === id;
    const mark = place === "top" && index === 0 ? "Next draw" : place === "bottom" && index === length - 1 ? "Deepest" : null;
    return <li key={id} className={styles.cell} tabIndex={0} data-look={id} data-selected={selected || undefined}
      aria-label={`${shown.face.name}, ${place} ${index + 1}${mark ? `, ${mark.toLowerCase()}` : ""}`}
      data-dragging={dragging === id || undefined} data-over={over?.place === place && over.before === id || undefined}
      onKeyDown={(e) => placeKey(e, id)} onClick={() => { setChosen(id); setMenu(false); }}
      onDragOver={dragOver(place, id)} onDrop={drop(place, id)} {...dragProps(id)}>
      <span className={styles.position} aria-hidden="true">{index + 1}{mark && <span className={styles.mark}>{` · ${mark}`}</span>}</span>
      <span className={styles.card} onPointerEnter={(e) => play.hover(shown, e.currentTarget)} onPointerLeave={() => play.hover(null, null)}>
        <PlayFaceView face={shown.face} textOnly={play.settings.textCards || !shown.face.image} />
      </span>
      {selected && <span className={styles.tools} onClick={(e) => e.stopPropagation()}>
        <button type="button" className={styles.tool} tabIndex={-1} aria-label="Earlier" title="Earlier (←)"
          disabled={index === 0} onClick={() => shift(id, -1)}><Icon name="back" /></button>
        <button type="button" className={styles.tool} tabIndex={-1} aria-label="Later" title="Later (→)"
          disabled={index === length - 1} onClick={() => shift(id, 1)}><Icon name="back" className={styles.flip} /></button>
        <button type="button" className={styles.tool} tabIndex={-1} aria-label="Put on…" title="Put on…"
          aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu(!menu)}><Icon name="more" /></button>
      </span>}
      {/* Beside the card, clear of its rules text. */}
      {selected && menu && <span className={styles.menu} role="menu" aria-label={`Put ${shown.face.name} on`}
        data-side={place === "bottom" || index >= length - 1 ? "start" : undefined} onClick={(e) => e.stopPropagation()}>
        {PLACES.filter((p) => p.place !== place).map((p) => (
          <button key={p.place} type="button" role="menuitem" className={styles.menuItem}
            onClick={() => { put(id, p.place); setMenu(false); refocus.current = id; }}>
            <span>{p.label}</span><kbd>{p.key.toUpperCase()}</kbd>
          </button>
        ))}
      </span>}
    </li>;
  }

  const row = (place: "top" | "bottom") => (
    <div className={styles.group} data-place={place}>
      <span className={styles.label}>{place === "top" ? "Top" : "Bottom"}</span>
      <ol className={styles.row} aria-label={place === "top" ? "Top of library" : "Bottom of library"}
        data-over={over?.place === place && over.before === null || undefined}
        onDragOver={dragOver(place, null)} onDrop={drop(place, null)}>
        {lists[place].map((id, index) => cell(id, place, index, lists[place].length))}
      </ol>
    </div>
  );
  return (
    <section ref={body} className={styles.look} role="dialog" aria-modal="true" aria-label={`Top ${looked.length} of library`}
      onKeyDown={escape}>
      <div className={styles.strip} style={{ ["--n" as string]: looked.length, ["--look-h" as string]: `${height}px` }}>
        {row("top")}
        {row("bottom")}
        <div className={styles.piles}>
          {PILES.map((pile) => (
            <div key={pile} className={styles.pile} data-place={pile}
              data-over={over?.place === pile || undefined}
              onDragOver={dragOver(pile, null)} onDrop={drop(pile, null)}>
              <span className={styles.label}>{PILE_LABELS[pile]}<span className={styles.pileCount}>{lists[pile].length || ""}</span></span>
              <ol className={styles.pileCards} aria-label={PILE_LABELS[pile]}>
                {lists[pile].map((id) => {
                  const shown = card(id);
                  return <li key={id} className={styles.mini} tabIndex={0} data-look={id} title={shown.face.name}
                    aria-label={`${shown.face.name}, to ${PILE_LABELS[pile].toLowerCase()}`}
                    data-dragging={dragging === id || undefined} onKeyDown={(e) => placeKey(e, id)} {...dragProps(id)}
                    onPointerEnter={(e) => play.hover(shown, e.currentTarget)} onPointerLeave={() => play.hover(null, null)}>
                    <PlayFaceView face={shown.face} textOnly={play.settings.textCards || !shown.face.image} />
                  </li>;
                })}
              </ol>
            </div>
          ))}
        </div>
        <div className={styles.actions}>
          <IconButton size="sm" label="Close" onClick={onClose}><Icon name="close" /></IconButton>
          <Button size="sm" variant="ghost" onClick={() => { setLists(fresh(looked)); setChosen(looked[0] ?? null); }}>Reset</Button>
          <Button size="sm" variant="primary" disabled={!playing}
            onClick={() => onDone({ type: "arrange-top", looked: [...looked], ...lists })}>Done</Button>
        </div>
      </div>
    </section>
  );
}

function fresh(looked: readonly string[]): Record<Place, string[]> {
  return { top: [...looked], bottom: [], hand: [], graveyard: [], exile: [] };
}
