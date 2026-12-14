import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayLogCard } from './PlayLog.tsx';
import { useNoticePlacement } from './notice-place.ts';
import roll from './PlayRollNotice.module.css';
import styles from './PlayRevealNotice.module.css';

/** Cards a player revealed, shown to every seat the host says saw them. */
export interface PlayReveal {
  readonly id: number;
  /** The revealer's seat id; the notice sits under its chip. */
  readonly seat: string;
  readonly player: string;
  readonly from: 'hand' | 'library';
  readonly cards: readonly PlayLogCard[];
}

const SHOW_MS = 5000;
const FADE_MS = 180;

/** A reveal's beat beside its revealer: held while pointed at or focused,
 * each card inspectable, then gone. It overlays the table and moves nothing. */
export function PlayRevealNotice({ frame, reveal, announce, onDone }: {
  frame: RefObject<HTMLDivElement | null>;
  reveal: PlayReveal;
  announce: (key: string, message: string) => void;
  onDone: (id: number) => void;
}) {
  const play = usePlay();
  const panel = useRef<HTMLElement>(null);
  const [pointer, setPointer] = useState(false);
  const [focused, setFocused] = useState(false);
  const [expired, setExpired] = useState(false);
  const fading = expired && !pointer && !focused;
  const { id, seat, player, from, cards } = reveal;
  const position = useNoticePlacement(frame, panel, null, seat, true);
  const heading = `${player} revealed${from === 'library' ? ' from the library' : ''}`;
  const message = `${player} revealed ${cards.map((card) => card.name).join(', ')}${from === 'library' ? ' from the library' : ''}`;

  useEffect(() => announce(`reveal:${id}`, message), [announce, id, message]);
  useEffect(() => {
    const timer = setTimeout(() => setExpired(true), SHOW_MS);
    return () => clearTimeout(timer);
  }, []);
  const done = useRef(onDone);
  useLayoutEffect(() => {
    done.current = onDone;
  });
  useEffect(() => {
    if (!fading) return;
    const timer = setTimeout(() => done.current(id), FADE_MS);
    return () => clearTimeout(timer);
  }, [fading, id]);

  const show = (card: PlayLogCard, element: HTMLElement) => play.hover(card.preview?.() ?? null, element, true);
  return (
    <section ref={panel} className={`${roll.panel} ${styles.panel}`} aria-label={heading} data-play-reveal=""
      data-fading={fading || undefined} style={position ?? { visibility: 'hidden' }}
      onPointerEnter={() => setPointer(true)} onPointerLeave={() => { setPointer(false); play.hover(null, null); }}
      onFocus={() => setFocused(true)} onBlur={() => { setFocused(false); play.hover(null, null); }}>
      <div className={roll.source}><span><b>{player}</b> revealed{from === 'library' ? ' from the library' : ''}</span></div>
      <div className={styles.cards}>
        {cards.map((card, i) => (
          <button key={`${card.key}-${i}`} type="button" className={styles.card} aria-label={card.name} title={card.name}
            onPointerEnter={(e) => { if (e.pointerType !== 'touch') show(card, e.currentTarget); }}
            onClick={(e) => show(card, e.currentTarget)} onFocus={(e) => show(card, e.currentTarget)}>
            {card.image ? <img src={card.image} alt="" decoding="async" /> : <span>{card.name}</span>}
          </button>
        ))}
      </div>
    </section>
  );
}
