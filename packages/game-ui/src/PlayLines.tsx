import { useEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';
import type { Box, Point } from './play-arrows.ts';
import { decodeHandles } from './play-groups.ts';
import styles from './PlayLines.module.css';

/** A line over the table, from a stack object to a target or from a blocker
 * to what it blocks: a path in `color` over a dark halo, with a head. */
export interface LineMark {
  /** A new key draws in. */
  readonly key: string;
  readonly color: string;
  readonly path: string;
  readonly head: string;
  readonly ring?: Box | undefined;
  /** Where the line starts, when it is marked. */
  readonly dot?: Point | undefined;
  readonly gone?: boolean | undefined;
  /** Present but no longer legal: dashed, its ring dashed too. */
  readonly illegal?: boolean | undefined;
  /** Another line is pointed at. */
  readonly back?: boolean | undefined;
}

/** Where a card shows on the board: its own card, or the grouped slot it
 * is one of (a slot shows only its first card), never its name in an open
 * list. Null when not in view. */
export function boardBox(layout: ParentNode, id: string): DOMRect | null {
  // An open zone panel's card, while scrolled into its grid's view, before
  // a pile's top card that names it too.
  const inPanel = layout.querySelector<HTMLElement>(`[data-play-overlay] [data-play-id="${CSS.escape(id)}"]`);
  const panel = inPanel?.getBoundingClientRect(), view = inPanel?.closest('ol')?.getBoundingClientRect();
  if (panel && panel.width > 0 && (!view || (panel.bottom > view.top + 8 && panel.top < view.bottom - 8))) return panel;
  return boardCard(layout, id)?.box ?? null;
}

/** The card on the board that shows `id`, and its slot. */
export function boardCard(layout: ParentNode, id: string): { readonly slot: HTMLElement | null; readonly box: DOMRect } | null {
  let element = layout.querySelector<HTMLElement>(`[data-play-id="${CSS.escape(id)}"]:not([data-play-overlay] *, [data-play-popup] *)`);
  if (!element) {
    const slot = [...layout.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]')].find((s) => decodeHandles(s.dataset.playIds).includes(id));
    element = slot?.querySelector<HTMLElement>('[data-play-card]') ?? slot ?? null;
  }
  const box = element?.getBoundingClientRect();
  // A scrolled-out card must not point into a neighbouring mat.
  const mat = element?.closest('[data-play-mat]')?.getBoundingClientRect();
  if (box && mat && (box.right <= mat.left || box.left >= mat.right || box.bottom <= mat.top || box.top >= mat.bottom)) return null;
  return element && box && box.width > 0 ? { slot: element.closest<HTMLElement>('[data-play-slot]'), box } : null;
}

/** How long the lines follow the cards after a change: rows glide a moment. */
const FOLLOW_MS = 400;

/** What `measure` finds in the table, kept with its cards: measured again as
 * `key` changes and, for a moment, after anything on the table moves,
 * scrolls or changes size. Nothing runs while the table is still. */
export function useLineMarks<M>(table: RefObject<HTMLElement | null>, key: string, measure: () => readonly M[], source?: RefObject<HTMLElement | null>): readonly M[] {
  const [marks, setMarks] = useState<readonly M[]>([]);
  const latest = useRef(measure);
  latest.current = measure;
  useEffect(() => {
    const root = table.current;
    if (!root || !key) { setMarks((prev) => prev.length ? [] : prev); return; }
    let frame = 0, until = 0;
    const update = () => setMarks((prev) => {
      const next = latest.current();
      return JSON.stringify(next) === JSON.stringify(prev) ? prev : next;
    });
    const step = () => { update(); frame = performance.now() < until ? requestAnimationFrame(step) : 0; };
    const follow = () => { until = performance.now() + FOLLOW_MS; if (!frame) frame = requestAnimationFrame(step); };
    update();
    follow();
    // The board changes under them (another seat shown, cards refit, a prompt
    // band). The lines' own changes are ignored, and a canvas's: a bar's glow
    // pulses for as long as it is open.
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(follow) : null;
    observer?.observe(root);
    const layout = root.querySelector('[data-play-layout]');
    if (layout) observer?.observe(layout);
    const mutations = typeof MutationObserver === 'function' ? new MutationObserver((changes) => {
      if (!changes.every((change) => (change.target as Element).closest?.('[data-play-arrows], canvas'))) follow();
    }) : null;
    mutations?.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'data-play-ids', 'data-size', 'data-tapped'] });
    const from = source?.current;
    root.addEventListener('scroll', update, true);
    from?.addEventListener('scroll', update, true);
    return () => { cancelAnimationFrame(frame); observer?.disconnect(); mutations?.disconnect(); root.removeEventListener('scroll', update, true); from?.removeEventListener('scroll', update, true); };
  }, [key, table, source]);
  return marks;
}

/** The lines as drawn over the table. They take no press and no reader: the
 * cards' own labels say what they show. `clear`: places they pass behind. */
export function PlayLines({ marks, look, clear = [], children }: { marks: readonly LineMark[]; look?: 'blocks' | 'funds'; clear?: readonly Box[]; children?: ReactNode }) {
  return <div className={`${styles.arrows} ${look ? styles[look] : ''}`} aria-hidden="true" data-play-arrows="">
    <svg>
      {clear.length > 0 && <mask id={`play-lines-${look}`} maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height="100%">
        <rect className={styles.seen} width="100%" height="100%" />
        {clear.map((box, i) => <rect key={i} className={styles.unseen} {...box} rx={Math.min(box.height / 2, 9)} />)}
      </mask>}
      <g mask={clear.length ? `url(#play-lines-${look})` : undefined}>
        {marks.map((mark) => <g key={mark.key} style={{ '--game-line': mark.color } as CSSProperties} data-gone={mark.gone || undefined} data-illegal={mark.illegal || undefined} data-back={mark.back || undefined}>
          {mark.ring && <rect className={`${styles.halo} ${styles.settle}`} {...mark.ring} rx={8} />}
          {mark.ring && <rect className={`${styles.ring} ${styles.settle}`} {...mark.ring} rx={8} />}
          {/* A solid line draws in along its length (pathLength 1); a dashed one keeps its dash in pixels. */}
          <path className={`${styles.halo} ${styles.draw}`} d={mark.path} pathLength={mark.gone || mark.illegal ? undefined : 1} />
          <path className={`${styles.line} ${styles.draw}`} d={mark.path} pathLength={mark.gone || mark.illegal ? undefined : 1} />
          {mark.dot && <circle className={`${styles.dot} ${styles.settle}`} cx={mark.dot.x} cy={mark.dot.y} r={look === 'funds' ? 3 : 4.5} />}
          <path className={`${styles.head} ${styles.settle}`} d={mark.head} />
        </g>)}
      </g>
    </svg>
    {children}
  </div>;
}
