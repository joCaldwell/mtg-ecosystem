import { useState, type CSSProperties } from "react";
import { PlayCardView, type PlayCard } from "@multiverse/game-ui";
import type { Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { Button, Icon, IconButton, TextField } from "../../ui/index.ts";
import type { Destination } from "./playAdapter.ts";
import styles from "./ZoneViewer.module.css";

const TARGETS: { to: Destination; label: string }[] = [
  { to: "hand", label: "Hand" },
  { to: "battlefield", label: "Battlefield" },
  { to: "graveyard", label: "Graveyard" },
  { to: "exile", label: "Exile" },
  { to: "library", label: "Library top" },
  { to: "library-bottom", label: "Library bottom" },
];

/** A zone's cards in a panel beside its pile, sized to them up to a cap.
 * Cards select, drag and open their menu like any table card. The library
 * opens here only to search it; looking at its top cards is LibraryLook. */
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
  const library = zone === "library";
  const needle = query.trim().toLocaleLowerCase();
  const visible = order.filter((id) => !needle || card(id).face.name.toLocaleLowerCase().includes(needle));
  // Graveyard and exile read newest first.
  const shown = library ? visible : [...visible].reverse();
  const chosen = order.filter((id) => selected.includes(id));
  return (
    <section className={styles.viewer} aria-label={`${ZONE_LABELS[zone]} viewer`}
      style={{ "--cols": Math.min(Math.max(shown.length, 1), 5) } as CSSProperties}
      onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); onClose(); } }}>
      <header className={styles.header}>
        <h2>{ZONE_LABELS[zone]} <span className={styles.count}>{order.length}</span></h2>
        <TextField aria-label={`Search ${ZONE_LABELS[zone]}`} placeholder="Find by name" className={styles.search}
          value={query} onChange={(e) => setQuery(e.target.value)} />
        <IconButton label="Close" onClick={onClose}><Icon name="close" /></IconButton>
      </header>
      <ol className={styles.grid}>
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
        {!shown.length && <li className={styles.empty}>{order.length ? "No cards match." : `${ZONE_LABELS[zone]} is empty.`}</li>}
      </ol>
      <footer className={styles.footer}>
        <span className={styles.selected}>{chosen.length} selected</span>
        <Button size="sm" onClick={() => onSelect(shown)} disabled={!shown.length}>Select shown</Button>
        <span className={styles.moveLabel}>Move to</span>
        {TARGETS.filter(({ to }) => to !== zone || library).map(({ to, label }) => (
          <Button key={to} size="sm" disabled={!chosen.length || !playing} onClick={() => onMove(chosen, to)}>{label}</Button>
        ))}
      </footer>
    </section>
  );
}
