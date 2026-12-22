import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type HTMLAttributes, type ImgHTMLAttributes, type ReactNode } from 'react';
import { PlayManaText } from './PlayMana.tsx';
import styles from './PlayPanel.module.css';

/** A seat's colour as `--game-panel-seat`, for a run or a name in it. */
export const seatTone = (seat: number) => ({ '--game-panel-seat': `var(--game-seat-${seat})` }) as CSSProperties;

/** A card image that gives way to `fallback` (nothing by default) once its
 * source is refused, never a broken-image box. `onError` hears the refusal;
 * a retrying host keys the image by attempt to ask again. */
export function PlayImg({ src, fallback = null, onError, ...rest }: { src: string | null | undefined; fallback?: ReactNode }
  & Omit<ImgHTMLAttributes<HTMLImageElement>, 'src' | 'children'>) {
  const [refused, setRefused] = useState<string | null>(null);
  if (!src || src === refused) return <>{fallback}</>;
  return <img src={src} {...rest} onError={(e) => { setRefused(src); onError?.(e); }} />;
}

/** A side panel in the table's drawer (the playtester's log, the live
 * table's effects): a scrolling feed of groups over rows pinned below it.
 * Text sits 1rem inside the bare drawer on every side. */
export function PlayPanel({ fit, children }: {
  /** Labels take their own width rather than one fixed column. */
  fit?: boolean | undefined;
  children: ReactNode;
}) {
  return <div className={styles.panel} data-fit={fit || undefined}>{children}</div>;
}

/** The panel's scrolling part. It fades out while more lies below, and with
 * `follow` it opens at the end and keeps to it whenever `follow` changes. */
export function PlayPanelFeed({ label, follow, children, ...rest }: {
  label: string;
  follow?: unknown;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLDivElement>, 'children' | 'className'>) {
  const feed = useRef<HTMLDivElement>(null);
  const following = follow !== undefined;
  useLayoutEffect(() => {
    const el = feed.current;
    if (el && following) el.scrollTop = el.scrollHeight;
  }, [follow, following]);
  const [below, setBelow] = useState(false);
  const measure = () => {
    const el = feed.current;
    if (el) setBelow(el.scrollTop + el.clientHeight < el.scrollHeight - 1);
  };
  useLayoutEffect(measure);
  useEffect(() => {
    const el = feed.current;
    if (!el) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return <div ref={feed} className={styles.feed} aria-label={label} data-more={below || undefined} onScroll={measure} {...rest}>{children}</div>;
}

/** A group: one fixed-height row (its label, a quiet summary, then a chevron
 * that folds it) over its lines. Open, it sits on a raised tile under a
 * heading that sticks while its lines scroll. Lines are `<ol>`s of `<li>`s
 * and `PlayPanelRun`s. */
export function PlayPanelGroup({ label, summary, open, onToggle, children, ...rest }: {
  label: ReactNode;
  summary: ReactNode;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLElement>, 'children' | 'className'>) {
  const id = useId();
  return (
    <section className={styles.group} data-open={open || undefined} {...rest}>
      <h3 className={styles.head}>
        <button type="button" className={styles.row} aria-expanded={open} aria-controls={id} onClick={onToggle}>
          <span className={styles.label}>{label}</span>
          {summary}
          <PanelChevron />
        </button>
      </h3>
      <div id={id} className={styles.lines} hidden={!open}>{children}</div>
    </section>
  );
}

/** A line in a group. With `details` the whole line is a button, its chevron
 * at the end, that opens them one step in under it. */
export function PlayPanelLine({ details, open = false, onToggle, children, ...rest }: {
  /** What the line opens to, rendered while it is open. */
  details?: (() => ReactNode) | undefined;
  open?: boolean;
  onToggle?: (() => void) | undefined;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLLIElement>, 'children' | 'className'>) {
  const id = useId();
  if (!details) return <li {...rest}>{children}</li>;
  return <li className={styles.parent} {...rest}>
    <button type="button" className={styles.line} aria-expanded={open} aria-controls={id} onClick={onToggle}>{children}<PanelChevron /></button>
    <ol id={id} className={styles.details} hidden={!open}>{open && details()}</ol>
  </li>;
}
/** A line's outcome in a few faint words after it, after a `PlayPanelDigestMark`. */
export function PlayPanelDigest({ children }: { children: ReactNode }) {
  return <span className={styles.digest}>{' '}{children}</span>;
}
/** The faint "·" before a digest. The line keeps it with its last word or
 * chip, so a wrapped line never starts with "·". */
export function PlayPanelDigestMark() {
  return <span className={styles.digest}>{'\u00a0·'}</span>;
}

/** A row pinned under the feed, such as totals: a label column and a summary. */
export function PlayPanelRow({ label, children, ...rest }: { label: ReactNode; children: ReactNode }
  & Omit<HTMLAttributes<HTMLDivElement>, 'children' | 'className'>) {
  return <div className={styles.row} role="group" {...rest}>
    <span className={styles.label} aria-hidden="true">{label}</span>
    {children}
  </div>;
}

/** A row's summary as quiet text, cut with an ellipsis. */
export function PlayPanelSummary({ children }: { children: ReactNode }) {
  return <span className={styles.summary}>{children}</span>;
}

/** A row's summary as counts: each number bright over a quiet word. */
export function PlayPanelCounts({ children, ...rest }: { children: ReactNode } & Omit<HTMLAttributes<HTMLSpanElement>, 'children' | 'className'>) {
  return <span className={styles.counts} {...rest}>{children}</span>;
}
export function PlayPanelCount({ count, word }: { count: ReactNode; word: ReactNode }) {
  return <span><b>{count}</b> {word}</span>;
}

/** Another player's lines in a group: a faint tile in their colour, named once. */
export function PlayPanelRun({ seat, name, children }: { seat: number; name: string; children: ReactNode }) {
  return <div className={styles.run} style={seatTone(seat)} role="group" aria-label={name}>
    <p className={styles.by} aria-hidden="true">{name}</p>
    {children}
  </div>;
}

/** A player's name in their seat's colour. */
export function PlayPanelSeat({ seat, children }: { seat: number; children: ReactNode }) {
  return <span className={styles.who} style={seatTone(seat)}>{children}</span>;
}

/** Players' names to colour in a line's text, longest first, whole words only. */
export interface PlayPanelNames { readonly pattern: RegExp; readonly seats: ReadonlyMap<string, number> }
export function panelNames(named: readonly (readonly [name: string, seat: number])[]): PlayPanelNames | null {
  const known = named.filter(([name]) => name);
  if (!known.length) return null;
  const escape = (name: string) => name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const alternatives = known.map(([name]) => escape(name)).sort((a, b) => b.length - a.length).join('|');
  return { pattern: new RegExp(`(?<![\\p{L}\\p{N}])(${alternatives})(?![\\p{L}\\p{N}])`, 'u'), seats: new Map(known) };
}

/** Text with each named player in their seat's colour. */
export function PlayPanelWords({ text, names }: { text: string; names: PlayPanelNames | null }) {
  if (!names) return <PlayManaText text={text} />;
  return <>{text.split(names.pattern).map((piece, i) => (i % 2
    ? <PlayPanelSeat key={i} seat={names.seats.get(piece)!}>{piece}</PlayPanelSeat>
    : <PlayManaText key={i} text={piece} />))}</>;
}

/** A card in a line: a chip with its art that fits the line's rhythm. */
export function PlayPanelCard({ name, image, art, ...rest }: {
  name: string;
  /** The full card print. */
  image?: string | null | undefined;
  /** Art drawn some other way, in place of `image`, sized by the host. */
  art?: ReactNode;
} & Omit<HTMLAttributes<HTMLSpanElement>, 'children' | 'className'>) {
  return <span className={styles.chip} {...rest}>
    {art ?? <PlayImg src={image} alt="" decoding="async" loading="lazy" />}
    <span className={styles.chipName}>{name}</span>
  </span>;
}

function PanelChevron() {
  return <svg className={styles.chevron} width={16} height={16} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={1.4}
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false"><path d="M4 6l4 4 4-4" /></svg>;
}
