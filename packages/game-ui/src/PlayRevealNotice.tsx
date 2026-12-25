import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { PlayImg } from './PlayPanel.tsx';
import { usePlay } from './play-context.ts';
import type { PlayLogCard } from './PlayLog.tsx';
import { useNoticePlacement } from './notice-place.ts';
import roll from './PlayRollNotice.module.css';
import styles from './PlayRevealNotice.module.css';

/** A player's cards revealed or looked at, shown to each seat the host sent
 * them to: "Seat 2 revealed from hand", or the viewer's own look, "You
 * looked at Seat 2's hand". */
export interface PlayReveal {
  readonly id: number;
  /** The player's seat id; the notice sits under its chip. */
  readonly seat: string;
  readonly player: string;
  /** The viewer looked at the player's cards; otherwise the player revealed them. */
  readonly looked?: boolean | undefined;
  /** The zone's label, e.g. "Hand". */
  readonly zone: string;
  /** The source's name, when one was sent. */
  readonly source?: string | null | undefined;
  readonly cards: readonly PlayLogCard[];
  /** A vote's ballots, told in place of who revealed what. */
  readonly votes?: readonly string[] | undefined;
  /** `brief`: another waits, or its turn is over. `stay`: an open question needs it. */
  readonly pace?: 'brief' | 'stay' | undefined;
}

const SHOW_MS = 5000, BRIEF_MS = 700;
const FADE_MS = 180;

/** A reveal's beat beside its revealer: held while pointed at or focused,
 * each card inspectable, then gone. It overlays the table; the board makes
 * room under it rather than lie beneath it. */
export function PlayRevealNotice({ frame, reveal, announce, onDone, onRoom }: {
  frame: RefObject<HTMLDivElement | null>;
  reveal: PlayReveal;
  announce: (key: string, message: string) => void;
  onDone: (id: number) => void;
  /** The px the board leaves free at its top, so the notice covers none of its cards. */
  onRoom: (px: number) => void;
}) {
  const play = usePlay();
  const panel = useRef<HTMLElement>(null);
  const [pointer, setPointer] = useState(false);
  const [focused, setFocused] = useState(false);
  const [expired, setExpired] = useState(false);
  const { id, seat, player, looked, zone, source, cards, votes, pace } = reveal;
  const fading = expired && !pointer && !focused;
  const position = useNoticePlacement(frame, panel, null, seat, true, onRoom);
  const who = looked ? 'You' : player;
  const what = looked ? `looked at ${player === 'You' ? 'your' : `${player}'s`} ${zone.toLowerCase()}` : `revealed from ${zone.toLowerCase()}`;
  const from = `${what}${source ? ` · ${source}` : ''}`;
  const heading = votes ? `Votes${source ? ` · ${source}` : ''}` : `${who} ${from}`;
  const message = votes ? `${heading}: ${votes.join(', ')}` : `${who} ${what}: ${cards.map((card) => card.name).join(', ')}${source ? ` · ${source}` : ''}`;

  useEffect(() => announce(`reveal:${id}`, message), [announce, id, message]);
  const [since] = useState(() => performance.now());
  useEffect(() => {
    if (pace === 'stay') return;
    const timer = setTimeout(() => setExpired(true), since + (pace ? BRIEF_MS : SHOW_MS) - performance.now());
    return () => clearTimeout(timer);
  }, [pace, since]);
  const done = useRef(onDone);
  useLayoutEffect(() => {
    done.current = onDone;
  });
  useEffect(() => {
    if (!fading) return;
    const timer = setTimeout(() => done.current(id), FADE_MS);
    return () => clearTimeout(timer);
  }, [fading, id]);

  return (
    <section ref={panel} className={`${roll.panel} ${styles.panel}`} aria-label={heading} data-play-reveal=""
      data-fading={fading || undefined} style={position ?? { visibility: 'hidden' }}
      onPointerEnter={() => setPointer(true)} onPointerLeave={() => { setPointer(false); play.hover(null, null); }}
      onFocus={() => setFocused(true)}
      // A click's focus is dropped (TableActions), but the pointer still rests on the card.
      onBlur={() => { setFocused(false); if (!pointer) play.hover(null, null); }}>
      <div className={roll.source}>{votes ? <span>{heading}{votes.map((line, i) => <b key={i} className={styles.vote}>{line}</b>)}</span> : <span><b>{who}</b> {from}</span>}</div>
      <div className={styles.cards}>
        {cards.map((card, i) => {
          // The preview's id on its element keeps the preview through table updates.
          const preview = card.preview?.() ?? null;
          const show = (element: HTMLElement) => play.hover(preview, element, true);
          return <button key={`${card.key}-${i}`} type="button" className={styles.card} aria-label={card.name} title={card.name}
            data-play-id={preview?.id} onPointerEnter={(e) => { if (e.pointerType !== 'touch') show(e.currentTarget); }}
            onClick={(e) => show(e.currentTarget)} onFocus={(e) => show(e.currentTarget)}>
            <PlayImg src={card.image} alt="" decoding="async" fallback={<span data-card-reference={preview ? '' : undefined}>{card.name}</span>} />
          </button>;
        })}
      </div>
    </section>
  );
}
