import { Fragment, type MouseEvent, type ReactNode } from "react";
import type { CardInfo } from "./CardInfo.ts";
import { cardImageUrl } from "./cardImage.ts";
import { useCardHover } from "./CardHover.tsx";
import { ManaCost } from "./ManaCost.tsx";
import { ManaSymbol } from "./ManaSymbol.tsx";
import styles from "./CardResult.module.css";

/** The rules text as one line: abilities joined with a slash, symbols drawn. */
function oneLine(text: string): ReactNode[] {
  return text
    .replace(/\n/g, " / ")
    .split(/(\{[^}]+\})/)
    .map((piece, i) =>
      piece.startsWith("{") && piece.endsWith("}") ? (
        <ManaSymbol key={i} symbol={piece.slice(1, -1)} />
      ) : (
        <Fragment key={i}>{piece}</Fragment>
      ),
    );
}

export interface CardResultProps {
  card: CardInfo;
  id: string;
  highlighted: boolean;
  onPick: (shift: boolean) => void;
  onHighlight: () => void;
  /** After the type, such as the price. */
  end?: ReactNode;
  /** Marks on the right, such as deck membership. */
  flags?: ReactNode;
  /** In place of the rules text, such as the owner's reason; `cut` colours it. */
  note?: { text: ReactNode; tone?: "cut" };
  /** One line with the art in front; only the highlighted row shows its rules text. */
  compact?: boolean;
}

/** One card search result as a listbox option: name, cost, type and its rules
 * on one line, the highlighted row growing to two. Hovering shows the card. */
export function CardResult({ card, id, highlighted, onPick, onHighlight, end, flags, note, compact = false }: CardResultProps) {
  const hover = useCardHover();
  const print = compact && cardImageUrl(card);
  const text = note ? note.text : oneLine(card.oracle_text);
  return (
    <div
      id={id}
      role="option"
      aria-selected={highlighted}
      className={`${styles.result} ${highlighted ? styles.highlighted : ""}`}
      data-compact={compact || undefined}
      onClick={(e: MouseEvent) => onPick(e.shiftKey)}
      onMouseMove={highlighted ? undefined : onHighlight}
      {...hover(card)}
    >
      {compact && <span className={styles.art} aria-hidden="true">
        {print && <img src={print} alt="" loading="lazy" decoding="async"
          // Fades in once loaded; a cached image can finish before React attaches onLoad.
          ref={(img) => { if (img?.complete && img.naturalWidth > 0) img.dataset.loaded = ""; }}
          onLoad={(e) => { e.currentTarget.dataset.loaded = ""; }} />}
      </span>}
      <span className={styles.head}>
        <span className={styles.name}>{card.name}</span>
        <ManaCost cost={card.mana_cost} />
        <span className={styles.type}>{card.type_line}</span>
        {end}
      </span>
      {flags && <span className={styles.flags}>{flags}</span>}
      {/* A compact row keeps room for its text, shown only while highlighted,
          so highlighting never moves the rows below. */}
      {(compact || text) && <span className={note?.tone === "cut" ? styles.said : styles.text}>{text}</span>}
    </div>
  );
}
