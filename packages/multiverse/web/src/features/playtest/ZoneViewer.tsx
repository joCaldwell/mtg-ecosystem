import { useEffect, useState, type CSSProperties } from "react";
import { PlayCardView, type PlayCard } from "@multiverse/game-ui";
import type { PlaytestAction, Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { Button, Icon, IconButton, Segmented, TextField, useLocalStorage } from "../../ui/index.ts";
import { LibraryLook } from "./LibraryLook.tsx";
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
 * Cards select, drag and open their menu like any table card. During play the
 * library opens on a look at its top cards, placed together with Done. */
export function ZoneViewer({ zone, order, card, selected, playing, initialKind = "top", onSelect, onMove, onArrange, onClose }: {
  zone: Zone;
  order: readonly string[];
  card: (id: string) => PlayCard;
  selected: readonly string[];
  playing: boolean;
  initialKind?: "top" | "all";
  onSelect: (ids: string[]) => void;
  onMove: (ids: string[], to: Destination, index?: number) => void;
  onArrange: (action: Extract<PlaytestAction, { type: "arrange-top" }>) => void;
  onClose: () => void;
}) {
  // How many top cards to show is remembered between looks.
  const [top, setTop] = useLocalStorage("playtest.top", (raw) => raw ?? "7", (value) => value);
  const [query, setQuery] = useState(""),
    [kind, setKind] = useState<"top" | "all">(initialKind);
  const library = zone === "library";
  // The look owns the keyboard (aria-modal stops the table's hotkeys), so
  // Escape discards it wherever focus is.
  const look = library && kind === "top" && playing;
  useEffect(() => {
    if (!look) return;
    const escape = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      onClose();
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [look, onClose]);
  const count = Math.max(1, Math.min(1000, Number(top) || 1));
  const needle = query.trim().toLocaleLowerCase();
  // "Top N" searches within those N cards.
  const visible = (library && kind === "top" ? order.slice(0, count) : order)
    .filter((id) => look || !needle || card(id).face.name.toLocaleLowerCase().includes(needle));
  // Graveyard and exile read newest first.
  const shown = library ? visible : [...visible].reverse();
  const chosen = order.filter((id) => selected.includes(id));
  return (
    <section className={styles.viewer} aria-label={`${ZONE_LABELS[zone]} viewer`}
      role={look ? "dialog" : undefined} aria-modal={look || undefined}
      style={{ "--cols": Math.min(Math.max(shown.length, 1), 5) } as CSSProperties}
      onKeyDown={(e) => { if (!look && e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); onClose(); } }}>
      <header className={styles.header}>
        <h2>{ZONE_LABELS[zone]} <span className={styles.count}>{order.length}</span></h2>
        {library && (
          <Segmented label="Library view" value={kind} onChange={(value) => setKind(value)}
            options={[{ value: "top", label: playing ? "Look at top" : "Top cards" }, { value: "all", label: "Whole library" }]} />
        )}
        {library && kind === "top" && (
          <TextField type="number" min={1} max={1000} aria-label="Top cards to show" className={styles.number}
            value={top} onChange={(e) => setTop(e.target.value)} />
        )}
        {!look && <TextField aria-label={`Search ${ZONE_LABELS[zone]}`} placeholder="Find by name" className={styles.search}
          value={query} onChange={(e) => setQuery(e.target.value)} />}
        <IconButton label="Close" onClick={onClose}><Icon name="close" /></IconButton>
      </header>
      {look ? (shown.length ? <LibraryLook looked={shown} card={card} playing={playing} onDone={onArrange} />
        : <p className={styles.lookEmpty}>Library is empty.</p>) : <>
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
      </>}
    </section>
  );
}
