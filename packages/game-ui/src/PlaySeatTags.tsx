import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import styles from './PlaySeatTags.module.css';

export interface PlaySeatTag {
  readonly key: string;
  /** What it is, for the count of those with no room. */
  readonly label: string;
  /** `bare` asks for its number alone; only a tag with both forms uses it. */
  readonly view: (bare: boolean) => ReactNode;
}

/** A seat's line of tags, the first of which always shows. As many as fit
 * follow it whole, in order; the rest are one "+N", which names them and
 * opens the seat's panel. A tag with words and a number (`data-seat-words`,
 * `data-seat-bare`) gives up its words before its place. Tags with no room
 * stay laid out unseen, so the line can tell when they fit again. */
export function PlaySeatTags({ name, tags, expanded, onMore }: {
  name: string;
  tags: readonly PlaySeatTag[];
  /** The seat's panel is open. */
  expanded: boolean;
  onMore: (element: HTMLElement) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState({ shown: tags.length, bare: false });
  const measure = useCallback(() => {
    const line = root.current;
    if (!line) return;
    const size = (el: Element | null) => el?.getBoundingClientRect().width ?? 0;
    const gap = parseFloat(getComputedStyle(line).columnGap) || 0, room = line.clientWidth + .5;
    const items = Array.from(line.querySelectorAll<HTMLElement>(':scope > [data-seat-tag]'));
    const more = size(line.querySelector(':scope > button')) + gap;
    // A pointed-at counter's steps open over the line, never part of its size.
    const full = items.map((el) => size(el) - Array.from(el.querySelectorAll('[data-hover] > button')).reduce((sum, step) => sum + size(step), 0));
    const forms = items.map((el) => [size(el.querySelector('[data-seat-words]')), size(el.querySelector('[data-seat-bare]'))] as const);
    const two = items.findIndex((el) => el.querySelector('[data-seat-words]'));
    const count = (bare: boolean) => {
      let used = -gap, shown = 0;
      const ends = items.map((el, i) => {
        const [words, number] = forms[i]!, now = el.querySelector<HTMLElement>('[data-seat-words]');
        return used += gap + full[i]! + (now ? (bare ? number : words) - (getComputedStyle(now).position === 'absolute' ? number : words) : 0);
      });
      ends.forEach((end, i) => { if (end + (i < items.length - 1 ? more : 0) <= room) shown = i + 1; });
      return Math.max(1, shown);
    };
    const worded = count(false), bare = two >= 0 && worded <= two;
    const next = { shown: bare ? count(true) : worded, bare };
    setFit((was) => was.shown === next.shown && was.bare === next.bare ? was : next);
  }, []);
  useLayoutEffect(measure);
  useEffect(() => {
    const line = root.current;
    if (!line) return;
    const observer = new ResizeObserver(measure);
    observer.observe(line);
    void line.ownerDocument.fonts?.ready.then(measure);
    return () => observer.disconnect();
  }, [measure]);
  const folded = tags.slice(fit.shown), rest = folded.map((tag) => tag.label).join(', ');
  return <div ref={root} className={styles.tags} role="group" aria-label={`${name}: counters`}>
    {tags.map((tag, i) => <span key={tag.key} data-seat-tag="" className={i < fit.shown ? styles.tag : styles.unseen}>{tag.view(fit.bare)}</span>)}
    <button type="button" className={`${styles.more} ${folded.length ? '' : styles.unseen}`} {...folded.length ? { title: rest, 'aria-label': `${name}: ${folded.length} more: ${rest}` } : {}}
      aria-haspopup="dialog" aria-expanded={expanded} onClick={(e) => onMore(e.currentTarget)}>+{folded.length || 1}</button>
  </div>;
}
