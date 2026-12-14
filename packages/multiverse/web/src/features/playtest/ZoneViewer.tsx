import { PlayZoneView, type PlayCard } from "@multiverse/game-ui";
import type { Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { Button, Menu } from "../../ui/index.ts";
import type { Destination } from "./playAdapter.ts";
import styles from "./ZoneViewer.module.css";

const TARGETS: { to: Destination; label: string }[] = [
  { to: "hand", label: "Hand" },
  { to: "battlefield", label: "Battlefield" },
  { to: "graveyard", label: "Graveyard" },
  { to: "exile", label: "Exile" },
];
/** A zone's cards in the shared zone view, with the library's positions and
 * the selection's moves. The library opens here only to search it; looking
 * at its top cards is LibraryLook. */
export function ZoneViewer({ zone, pile = zone, seat, order, card, selected, onSelect, onMove, onClose }: {
  zone: Zone;
  /** The rail pile it opened from, when not the shown side's own `zone`. */
  pile?: string;
  /** The seat whose pile it is, when not the shown side's. */
  seat?: string;
  order: readonly string[];
  card: (id: string) => PlayCard;
  selected: readonly string[];
  onSelect: (ids: string[]) => void;
  onMove: (ids: string[], to: Destination, index?: number) => void;
  onClose: () => void;
}) {
  const library = zone === "library";
  // Graveyard and exile read newest first.
  const cards = (library ? order : [...order].reverse()).map(card);
  const chosen = order.filter((id) => selected.includes(id));
  const moving = !chosen.length;
  return (
    <PlayZoneView label={seat ? `${seat}, ${ZONE_LABELS[zone]}` : ZONE_LABELS[zone]} cards={cards} zone={zone} pile={pile} search={library || undefined}
      caption={library ? (shown) => {
        const position = order.indexOf(shown.id);
        return <span className={styles.caption}>
          <span className={styles.position}>{position + 1}</span>
          <button type="button" className={styles.reorder} aria-label={`Move ${shown.face.name} up`}
            disabled={position === 0} onClick={() => onMove([shown.id], "library", position - 1)}>↑</button>
          <button type="button" className={styles.reorder} aria-label={`Move ${shown.face.name} down`}
            disabled={position === order.length - 1} onClick={() => onMove([shown.id], "library", position + 1)}>↓</button>
        </span>;
      } : undefined}
      footer={cards.length ? (shown) => {
        const ids = shown.map((c) => c.id);
        const allShown = ids.length > 0 && ids.every((id) => selected.includes(id));
        return <>
          <Button size="sm" variant="ghost" onClick={() => onSelect(allShown ? [] : ids)}
            disabled={!ids.length}>{allShown ? "Select none" : "Select all"}</Button>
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
        </>;
      } : undefined}
      onClose={onClose} />
  );
}
