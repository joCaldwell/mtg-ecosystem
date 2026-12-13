import { useId, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from 'react';
import styles from './PlayHorizon.module.css';

// The band's uneven lower edge (Josh's approved horizon study,
// agent-state/seat-mocks/horizon-players.html), stretched to the band's width.
// Its highest point (y 6) is the band's straight bottom; the band's black
// fills down to the wave, so the wave alone divides band from felt.
const W = 720;
const WAVE = 'M0 6 Q75 9 139 6 T276 7 T430 6 T580 8 T720 6';

/** Where the turn's pulse sits: on the edge under a seat in the band's last
 * row (its centre and reach in edge units), or as a line under a seat in a
 * row above (px within the edge's box). */
type Pulse = { edge: true; x: number; r: number } | { edge: false; left: number; top: number; width: number };

/** The seat band's amber lower edge, one continuous wave across the table,
 * with a soft pulse under the seat whose turn it is (its `aria-current`).
 * The pulse holds still under reduced motion, and stops while the band is
 * off screen or the page is hidden. `layoutKey` changes whenever the seats
 * move: their order, widths or the turn. It never takes the pointer. */
export function PlayHorizon({ band, layoutKey }: { band: RefObject<HTMLElement | null>; layoutKey: string }) {
  const root = useRef<HTMLDivElement>(null);
  const id = useId();
  const [pulse, setPulse] = useState<Pulse | null>(null);
  const [seen, setSeen] = useState(true);
  useLayoutEffect(() => {
    const host = root.current, seats = band.current;
    if (!host || !seats) return;
    const measure = () => {
      const seat = seats.querySelector<HTMLElement>('[data-play-seat][aria-current]');
      if (!seat) { setPulse(null); return; }
      const box = host.getBoundingClientRect(), at = seat.getBoundingClientRect();
      const last = Math.max(...Array.from(seats.querySelectorAll<HTMLElement>('[data-play-seat]'), (el) => el.getBoundingClientRect().bottom));
      const scale = W / (box.width || 1);
      setPulse(at.bottom < last - 1
        ? { edge: false, left: at.left - box.left, top: at.bottom - box.top, width: at.width }
        : { edge: true, x: (at.left + at.width / 2 - box.left) * scale, r: at.width * .64 * scale });
    };
    measure();
    const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    resize?.observe(seats);
    seats.addEventListener('scroll', measure, { passive: true });
    return () => { resize?.disconnect(); seats.removeEventListener('scroll', measure); };
  }, [band, layoutKey]);
  // Off screen or in a hidden page the pulse pauses.
  useLayoutEffect(() => {
    const host = root.current;
    if (!host) return;
    const page = host.ownerDocument;
    let onScreen = true;
    const update = () => setSeen(onScreen && page.visibilityState !== 'hidden');
    const view = typeof IntersectionObserver === 'undefined' ? null
      : new IntersectionObserver((entries) => { onScreen = entries.at(-1)?.isIntersecting ?? true; update(); });
    view?.observe(host);
    page.addEventListener('visibilitychange', update);
    return () => { view?.disconnect(); page.removeEventListener('visibilitychange', update); };
  }, []);
  const still = seen ? undefined : '';
  return <div ref={root} className={styles.horizon} aria-hidden="true" data-play-horizon="">
    <svg className={styles.fill} viewBox={`0 0 ${W} 14`} preserveAspectRatio="none"><path d={`${WAVE}Z`} /></svg>
    <svg className={styles.rim} viewBox={`0 0 ${W} 14`} preserveAspectRatio="none">
      <defs>
        <linearGradient id={`${id}rim`}><stop stopColor="#895b36" /><stop offset=".5" stopColor="#d19355" /><stop offset="1" stopColor="#895b36" /></linearGradient>
      </defs>
      <path className={styles.wave} d={WAVE} stroke={`url(#${id}rim)`} />
    </svg>
    {pulse?.edge && <svg className={styles.hot} viewBox={`0 0 ${W} 14`} preserveAspectRatio="none" data-still={still}>
      <defs>
        <linearGradient id={`${id}hot`} gradientUnits="userSpaceOnUse" x1={pulse.x - pulse.r} x2={pulse.x + pulse.r}>
          <stop stopColor="#ff6b00" stopOpacity="0" /><stop offset=".2" stopColor="#ff952b" /><stop offset=".5" stopColor="#fff6cd" />
          <stop offset=".8" stopColor="#ff952b" /><stop offset="1" stopColor="#ff6b00" stopOpacity="0" />
        </linearGradient>
      </defs>
      <path className={styles.wave} d={WAVE} stroke={`url(#${id}hot)`} strokeWidth="2.4" />
    </svg>}
    {pulse && !pulse.edge && <span className={styles.line} data-still={still}
      style={{ insetInlineStart: pulse.left, insetBlockStart: pulse.top, inlineSize: pulse.width } as CSSProperties} />}
  </div>;
}
