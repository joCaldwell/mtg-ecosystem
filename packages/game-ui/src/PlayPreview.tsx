import { useLayoutEffect, useRef, useState } from 'react';
import type { PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import styles from './PlayPreview.module.css';

/** A large, readable view of the hovered or focused card with its current
 * state. It sits beside the card, never over it, inside the table: it is not
 * a popover, so host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, anchor, alternate, textOnly }: {
  card: PlayCard;
  anchor: DOMRect;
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
    const right = anchor.right + gap, left = anchor.left - gap - box.width;
    const x = right + box.width <= frame.right - edge ? right : left >= frame.left + edge ? left : Math.max(frame.left + edge, frame.right - box.width - edge);
    const y = Math.max(frame.top + edge, Math.min(anchor.top + anchor.height / 2 - box.height / 2, frame.bottom - box.height - edge));
    setPosition({ left: x - frame.left, top: y - frame.top });
  }, [anchor, card, alternate]);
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
