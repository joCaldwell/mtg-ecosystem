import { useEffect, useRef, useState } from "react";
import { LibraryView, type LibraryRow, type PlayCard } from "@multiverse/game-ui";
import type { PlaytestAction } from "../../api/client.ts";
import { Button, Icon, IconButton } from "../../ui/index.ts";
import styles from "./LibraryLook.module.css";

type Place = "top" | "bottom" | "hand" | "graveyard" | "exile";
/** Where each looked-at card is placed so far. */
export type LookPlaces = Record<Place, string[]>;
type Arrange = Extract<PlaytestAction, { type: "arrange-top" }>;
const ROWS: readonly LibraryRow[] = [
  { id: "top", label: "Top of library", short: "Top", key: "t", ordered: true, first: "Next draw" },
  { id: "bottom", label: "Bottom of library", short: "Bottom", key: "b", ordered: true, last: "Deepest" },
  { id: "hand", label: "Hand", short: "Hand", key: "h", ordered: false, pile: true },
  { id: "graveyard", label: "Graveyard", short: "Graveyard", key: "g", ordered: false, pile: true },
  { id: "exile", label: "Exile", short: "Exile", key: "e", ordered: false, pile: true },
];

/** The top cards of the library in the shared library panel, docked above
 * the hand, placed before anything moves. Done applies every placement as
 * one action, sending the looked-at order so the server refuses it if the
 * library changed underneath. The placements are reported through `onStage`
 * and restored from `staged`, so they outlive the panel giving way to
 * another. It owns the keyboard while open, as a modal. */
export function LibraryLook({ looked, staged, card, height, onStage, onDone, onClose }: {
  /** The looked-at cards, top first. */
  looked: readonly string[];
  /** The panel's height in px, which sizes its cards. */
  height: number;
  /** Placements from before the panel last unmounted, if any. */
  staged: LookPlaces | null;
  card: (id: string) => PlayCard;
  onStage: (places: LookPlaces) => void;
  onDone: (action: Arrange) => void;
  onClose: () => void;
}) {
  const [lists, setLists] = useState<LookPlaces>(() => staged ?? fresh(looked));
  const stage = useRef(onStage);
  stage.current = onStage;
  useEffect(() => stage.current(lists), [lists]);
  return (
    <div className={styles.look} role="dialog" aria-modal="true" aria-label={`Top ${looked.length} of library`}>
      <LibraryView label={`Top ${looked.length} of library`} card={card} height={height} rows={ROWS} placement={lists}
        onChange={(next) => setLists(next as LookPlaces)} onEscape={onClose}
        actions={<>
          <IconButton size="sm" label="Close" onClick={onClose}><Icon name="close" /></IconButton>
          <Button size="sm" variant="ghost" onClick={() => setLists(fresh(looked))}>Reset</Button>
          <Button size="sm" variant="primary" onClick={() => onDone({ type: "arrange-top", looked: [...looked], ...lists })}>Done</Button>
        </>} />
    </div>
  );
}

function fresh(looked: readonly string[]): LookPlaces {
  return { top: [...looked], bottom: [], hand: [], graveyard: [], exile: [] };
}
