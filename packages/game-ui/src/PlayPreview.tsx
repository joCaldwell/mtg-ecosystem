import { useLayoutEffect, useRef, useState } from 'react';
import type { PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import styles from './PlayPreview.module.css';

/** A large, readable view of the hovered or focused card with its current
 * state. It sits clear of the card's lane where it can (beside, then above or
 * below), inside the table: it is not a popover, so host shortcuts keep
 * working on the hovered card. */
export function PlayPreview({ card, anchor, avoid, alternate, textOnly }: {
  card: PlayCard;
  anchor: DOMRect;
  /** The area to keep clear, such as the hovered card's lane. */
  avoid?: DOMRect | null;
  /** Show the other face (Shift held). */
  alternate: boolean;
  textOnly: boolean;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const face = alternate && card.otherFace ? card.otherFace : card.face;
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const frame = (element.offsetParent ?? element.parentElement)?.getBoundingClientRect();
    if (!frame) return;
    const box = element.getBoundingClientRect(), gap = 12, edge = 8;
    const clampX = (x: number) => Math.max(frame.left + edge, Math.min(x, frame.right - box.width - edge));
    const clampY = (y: number) => Math.max(frame.top + edge, Math.min(y, frame.bottom - box.height - edge));
    const midX = anchor.left + anchor.width / 2 - box.width / 2, midY = anchor.top + anchor.height / 2 - box.height / 2;
    const fitsX = (x: number) => x >= frame.left + edge && x + box.width <= frame.right - edge;
    const fitsY = (y: number) => y >= frame.top + edge && y + box.height <= frame.bottom - edge;
    const place = (area: DOMRect) => {
      const right = area.right + gap, left = area.left - gap - box.width, above = area.top - gap - box.height, below = area.bottom + gap;
      if (fitsX(right)) return { x: right, y: clampY(midY) };
      if (fitsX(left)) return { x: left, y: clampY(midY) };
      if (fitsY(above)) return { x: clampX(midX), y: above };
      if (fitsY(below)) return { x: clampX(midX), y: below };
      return null;
    };
    const at = (avoid && place(avoid)) ?? place(anchor) ?? { x: clampX(anchor.right + gap), y: clampY(midY) };
    setPosition({ left: at.x - frame.left, top: at.y - frame.top });
  }, [anchor, avoid, card, alternate]);
  const counters = card.counters ?? [], marks = card.marks ?? [], facts = card.facts ?? [];
  return <div ref={root} className={styles.preview} aria-hidden="true"
    style={position ? { left: position.left, top: position.top } : { visibility: 'hidden' }}>
    <div className={styles.card} data-tapped={card.tapped || undefined}>
      <PlayFaceView face={face} textOnly={textOnly || !face.image} className={styles.face} />
    </div>
    {(counters.length > 0 || marks.length > 0 || facts.length > 0 || card.tapped || card.manualStats || card.otherFace) && <div className={styles.state}>
      {(counters.length > 0 || marks.length > 0 || card.manualStats) && <div className={styles.badges}>
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        {card.manualStats && <span className={styles.stats}>{card.manualStats}</span>}
      </div>}
      {(card.tapped || facts.length > 0) && <ul className={styles.facts}>
        {card.tapped && <li>Tapped</li>}
        {facts.map((fact) => <li key={fact}>{fact}</li>)}
      </ul>}
      {card.otherFace && <p className={styles.hint}>{alternate ? `Showing ${face.name}` : `Shift: ${card.otherFace.name}`}</p>}
    </div>}
  </div>;
}
