import { useLayoutEffect, useRef, useState } from 'react';
import type { PlayCard } from './play-model.ts';
import { PlayBadgeView, PlayFaceView } from './PlayCard.tsx';
import styles from './PlayPreview.module.css';

/** A large, readable view of the hovered or focused card with its current
 * state. It sits beside the card, never over it, in the top layer. */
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
    if (!element.matches(':popover-open')) element.showPopover();
    const view = element.ownerDocument.defaultView, box = element.getBoundingClientRect();
    const width = view?.innerWidth ?? 1280, height = view?.innerHeight ?? 800, gap = 12;
    const right = anchor.right + gap, left = anchor.left - gap - box.width;
    const x = right + box.width <= width - 8 ? right : left >= 8 ? left : Math.max(8, width - box.width - 8);
    const y = Math.max(8, Math.min(anchor.top + anchor.height / 2 - box.height / 2, height - box.height - 8));
    setPosition({ left: x, top: y });
  }, [anchor, card, alternate]);
  const counters = card.counters ?? [], marks = card.marks ?? [], facts = card.facts ?? [];
  return <div ref={root} popover="manual" className={styles.preview} aria-hidden="true"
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
