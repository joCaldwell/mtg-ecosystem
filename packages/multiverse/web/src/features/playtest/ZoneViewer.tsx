import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { PlayCardView, type PlayCard } from "@multiverse/game-ui";
import type { Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { Button, Icon, IconButton, Menu } from "../../ui/index.ts";
import type { Destination } from "./playAdapter.ts";
import styles from "./ZoneViewer.module.css";

const TARGETS: { to: Destination; label: string }[] = [
  { to: "hand", label: "Hand" },
  { to: "battlefield", label: "Battlefield" },
  { to: "graveyard", label: "Graveyard" },
  { to: "exile", label: "Exile" },
];
/** Zones short enough to read at a glance get no search. */
const SEARCH_FROM = 8;

/** A zone's cards in a panel beside its pile, sized to them up to a cap.
 * Cards select, drag and open their menu like any table card. The library
 * opens here only to search it; looking at its top cards is LibraryLook.
 * It takes focus when it opens and hands it back to its pile when it closes
 * with focus inside; PlayTable closes it on an outside press or Escape. */
export function ZoneViewer({ zone, order, card, selected, playing, onSelect, onMove, onClose }: {
  zone: Zone;
  order: readonly string[];
  card: (id: string) => PlayCard;
  selected: readonly string[];
  playing: boolean;
  onSelect: (ids: string[]) => void;
  onMove: (ids: string[], to: Destination, index?: number) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const root = useRef<HTMLElement>(null);
  const library = zone === "library";
  const label = ZONE_LABELS[zone];
  useLayoutEffect(() => {
    const element = root.current!;
    element.focus({ preventScroll: true });
    return () => {
      const doc = element.ownerDocument;
      if (!element.contains(doc.activeElement)) return;
      // After the panel unmounts, focus it held goes back to its pile, unless
      // the press that closed it put focus somewhere else.
      requestAnimationFrame(() => {
        if (doc.activeElement && doc.activeElement !== doc.body) return;
        doc.querySelector<HTMLElement>(`[data-play-pile="${zone}"] button`)?.focus({ preventScroll: true });
      });
    };
  }, [zone]);
  const searchable = library || order.length >= SEARCH_FROM || query !== "";
  const needle = query.trim().toLocaleLowerCase();
  const visible = order.filter((id) => !needle || card(id).face.name.toLocaleLowerCase().includes(needle));
  // Graveyard and exile read newest first.
  const shown = library ? visible : [...visible].reverse();
  const chosen = order.filter((id) => selected.includes(id));
  const allShown = shown.length > 0 && shown.every((id) => selected.includes(id));
  const moving = !chosen.length || !playing;
  return (
    <section ref={root} tabIndex={-1} className={styles.viewer} aria-label={`${label}, ${order.length} ${order.length === 1 ? "card" : "cards"}`}
      data-empty={order.length === 0 || undefined}
      style={{ "--cols": Math.min(Math.max(shown.length, 1), 5) } as CSSProperties}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        e.preventDefault();
        // Escape in the search clears it first.
        if (e.target instanceof HTMLInputElement && query) setQuery("");
        else onClose();
      }}>
      <header className={styles.header}>
        <h2 className={styles.title}>{label}<span className={styles.count}>{order.length}</span></h2>
        {searchable && <label className={styles.search}>
          <Icon name="search" />
          <input type="search" aria-label={`Search ${label}`} placeholder="Find by name" value={query}
            onChange={(e) => setQuery(e.target.value)} />
        </label>}
        <IconButton label={`Close ${label}`} size="sm" className={styles.close} onClick={onClose}><Icon name="close" /></IconButton>
      </header>
      {shown.length > 0 ? <ol className={styles.grid}>
        {shown.map((id) => {
          const position = order.indexOf(id);
          return <li key={id} className={styles.cell}>
            <PlayCardView card={card(id)} zone={zone} size="grid" />
            {library && <span className={styles.caption}>
              <span className={styles.position}>{position + 1}</span>
              {playing && <>
                <button type="button" className={styles.reorder} aria-label={`Move ${card(id).face.name} up`}
                  disabled={position === 0} onClick={() => onMove([id], "library", position - 1)}>↑</button>
                <button type="button" className={styles.reorder} aria-label={`Move ${card(id).face.name} down`}
                  disabled={position === order.length - 1} onClick={() => onMove([id], "library", position + 1)}>↓</button>
              </>}
            </span>}
          </li>;
        })}
      </ol> : <p className={styles.empty}>{order.length ? "No cards match" : "Empty"}</p>}
      {order.length > 0 && <footer className={styles.footer}>
        <Button size="sm" variant="ghost" onClick={() => onSelect(allShown ? [] : shown)}
          disabled={!shown.length}>{allShown ? "Select none" : "Select all"}</Button>
        <span className={styles.selected} aria-live="polite">{chosen.length ? `${chosen.length} selected` : ""}</span>
        <div className={styles.moves} role="group" aria-label={chosen.length ? `Move ${chosen.length} selected to` : "Move selected to"}>
          {TARGETS.filter(({ to }) => to !== zone).map(({ to, label: name }) => (
            <Button key={to} size="sm" disabled={moving} onClick={() => onMove(chosen, to)}>{name}</Button>
          ))}
          {moving ? <Button size="sm" disabled>Library</Button>
            : <Menu label="Library" size="sm" align="end" items={[
              { id: "top", label: "Top", onSelect: () => onMove(chosen, "library") },
              { id: "bottom", label: "Bottom", onSelect: () => onMove(chosen, "library-bottom") },
            ]} />}
        </div>
      </footer>}
    </section>
  );
}
