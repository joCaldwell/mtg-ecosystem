import { useEffect, useRef, useState, type CSSProperties, type DragEvent, type KeyboardEvent, type ReactNode } from 'react';
import { PlayFaceView } from './PlayCard.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { usePlay } from './play-context.ts';
import type { PlayCard } from './play-model.ts';
import styles from './LibraryView.module.css';

/** A labelled destination in the library panel. Ordered rows number their
 * cards and mark their ends ("Next draw", "Deepest"); a pile row is a
 * compact drop column. `max` caps how many cards it takes: the decision's
 * own count, never a rule. */
export interface LibraryRow {
  readonly id: string;
  readonly label: string;
  /** The move button's word: "Bottom", "Top". */
  readonly short: string;
  /** Its move key, lower case. */
  readonly key: string;
  readonly ordered: boolean;
  readonly first?: string | undefined;
  readonly last?: string | undefined;
  readonly pile?: boolean | undefined;
  readonly max?: number | undefined;
}
/** Each row's cards, in order. */
export type LibraryPlacement = Readonly<Record<string, readonly string[]>>;

const DRAG_TYPE = 'application/x-library-card';

/** Library cards over the table, for partitions and orderings: in labelled
 * rows a click moves a card between (more than two rows: a "Put on…" menu),
 * drag or ←/→ reorders it, and a row's key moves it there. Esc takes back
 * the last move, then goes to `onEscape`. It holds no rules and sends
 * nothing: the host answers from the placement. */
export function LibraryView(props: {
  readonly label: string;
  readonly card: (id: string) => PlayCard;
  /** The panel's height in px, which sizes its cards. */
  readonly height: number;
  readonly busy?: boolean | undefined;
  /** The host's controls, after the rows. */
  readonly actions?: ReactNode;
  /** Shows the table under the panel (the eye button). */
  readonly onHide?: (() => void) | undefined;
  readonly onEscape: () => void;
  readonly rows: readonly LibraryRow[];
  readonly placement: LibraryPlacement;
  readonly onChange: (next: LibraryPlacement) => void;
}) {
  const { label, card, height, busy, actions, onHide, onEscape } = props;
  const play = usePlay();
  const arrange = props;
  // Moves to take back, latest last.
  const history = useRef<LibraryPlacement[]>([]);
  const [chosenCell, setChosenCell] = useState<string | null>(null);
  const [menu, setMenu] = useState(false);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<{ row: string; before: string | null } | null>(null);
  const body = useRef<HTMLElement>(null);
  useEffect(() => {
    const focus = () => body.current?.querySelector<HTMLElement>('[data-library-card]')?.focus({ preventScroll: true });
    focus();
    const frame = requestAnimationFrame(focus);
    return () => cancelAnimationFrame(frame);
  }, []);
  // A moved card keeps focus in its new place, so keys still reach the panel.
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const id = refocus.current;
    refocus.current = null;
    if (id) body.current?.querySelector<HTMLElement>(`[data-library-card="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
  });

  function change(next: LibraryPlacement) {
    if (busy) return;
    history.current.push(arrange.placement);
    arrange.onChange(next);
  }
  const rowOf = (id: string) => arrange.rows.find((row) => arrange.placement[row.id]?.includes(id));
  const room = (row: LibraryRow, id: string) => row.max === undefined || rowOf(id) === row || (arrange.placement[row.id]?.length ?? 0) < row.max;
  function put(id: string, row: LibraryRow, before: string | null = null) {
    if (!room(row, id)) return;
    const next: Record<string, string[]> = Object.fromEntries(arrange.rows.map((r) => [r.id, (arrange.placement[r.id] ?? []).filter((x) => x !== id)]));
    const list = next[row.id]!, at = before ? list.indexOf(before) : -1;
    list.splice(at < 0 ? list.length : at, 0, id);
    refocus.current = id;
    change(next);
  }
  function shift(id: string, step: number) {
    const row = rowOf(id);
    if (!row) return;
    const list = arrange!.placement[row.id]!, to = list.indexOf(id) + step;
    if (to < 0 || to >= list.length) return;
    put(id, row, step < 0 ? list[to]! : list[to + 1] ?? null);
  }
  // The other row of two takes a click; with more, the menu picks one.
  const other = (row: LibraryRow) => arrange.rows.length === 2 ? arrange.rows.find((r) => r !== row)! : null;
  function cardKey(e: KeyboardEvent<HTMLElement>, id: string) {
    if (e.target !== e.currentTarget || e.ctrlKey || e.metaKey || e.altKey) return;
    const target = arrange.rows.find((row) => row.key === e.key.toLowerCase());
    const arrow = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
    const enter = e.key === 'Enter';
    if (!target && !arrow && !enter) return;
    setChosenCell(id);
    if (target) put(id, target);
    else if (arrow) shift(id, arrow);
    else { const to = other(rowOf(id)!); if (to) put(id, to); else setMenu(true); }
    e.preventDefault();
    e.stopPropagation();
  }
  function keys(e: KeyboardEvent<HTMLElement>) {
    if (e.defaultPrevented || !e.currentTarget.contains(e.target as Node)) return;
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (menu) { setMenu(false); return; }
    const last = history.current.pop();
    refocus.current = (e.target as HTMLElement).closest<HTMLElement>('[data-library-card]')?.dataset.libraryCard ?? null;
    if (!last) onEscape();
    else arrange.onChange(last);
  }
  const dragOver = (row: LibraryRow, before: string | null) => (e: DragEvent) => {
    if (!dragging || !Array.from(e.dataTransfer.types).includes(DRAG_TYPE) || !room(row, dragging)) return;
    e.preventDefault();
    e.stopPropagation();
    e.dataTransfer.dropEffect = 'move';
    if (over?.row !== row.id || over.before !== before) setOver({ row: row.id, before });
  };
  const drop = (row: LibraryRow, before: string | null) => (e: DragEvent) => {
    if (!dragging) return;
    e.preventDefault();
    e.stopPropagation();
    if (before !== dragging) put(dragging, row, before);
    setChosenCell(dragging);
    setDragging(null);
    setOver(null);
  };
  const dragProps = (id: string) => busy ? {} : {
    draggable: true,
    onDragStart: (e: DragEvent) => {
      e.dataTransfer.setData(DRAG_TYPE, id);
      e.dataTransfer.effectAllowed = 'move';
      play.hover(null, null);
      setMenu(false);
      setDragging(id);
    },
    onDragEnd: () => { setDragging(null); setOver(null); },
  };
  const face = (shown: PlayCard) => <span className={styles.card} onPointerEnter={(e) => play.hover(shown, e.currentTarget)} onPointerLeave={() => play.hover(null, null)}>
    <PlayFaceView face={shown.face} textOnly={play.settings.textCards || !shown.face.image} />
  </span>;

  // A render helper, not a component: cells keep their DOM (and focus) as they move.
  function cell(id: string, row: LibraryRow, index: number, length: number) {
    const shown = card(id), selected = chosenCell === id, to = other(row);
    const mark = index === 0 && row.first ? row.first : index === length - 1 && row.last ? row.last : null;
    return <li key={id} className={styles.cell} tabIndex={0} data-library-card={id} data-selected={selected || undefined}
      aria-label={`${shown.face.name}, ${row.label}${row.ordered ? ` ${index + 1}` : ''}${mark ? `, ${mark.toLowerCase()}` : ''}`}
      data-dragging={dragging === id || undefined} data-over={over?.row === row.id && over.before === id || undefined}
      onKeyDown={(e) => cardKey(e, id)} onFocus={() => setChosenCell(id)}
      onClick={() => { setChosenCell(id); setMenu(false); if (to) put(id, to); }}
      onDragOver={dragOver(row, id)} onDrop={drop(row, id)} {...dragProps(id)}>
      <span className={styles.position} aria-hidden="true">{row.ordered ? index + 1 : ''}{mark && <span className={styles.mark}>{mark}</span>}</span>
      {face(shown)}
      <span className={styles.tools} onClick={(e) => e.stopPropagation()}>
        {row.ordered && selected && <>
          <button type="button" className={styles.tool} tabIndex={-1} aria-label="Earlier" title="Earlier (←)"
            disabled={busy || index === 0} onClick={() => shift(id, -1)}><PlayIcon name="up" className={styles.left} /></button>
          <button type="button" className={styles.tool} tabIndex={-1} aria-label="Later" title="Later (→)"
            disabled={busy || index === length - 1} onClick={() => shift(id, 1)}><PlayIcon name="up" className={styles.right} /></button>
        </>}
        {to ? <button type="button" className={styles.tool} tabIndex={-1} disabled={busy || !room(to, id)} onClick={() => put(id, to)}>
          {to.short}<kbd>{to.key.toUpperCase()}</kbd></button>
          : selected && <button type="button" className={styles.tool} tabIndex={-1} aria-label="Put on…" title="Put on…"
            aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu(!menu)}><PlayIcon name="more" /></button>}
      </span>
      {selected && menu && !to && <span className={styles.menu} role="menu" aria-label={`Put ${shown.face.name} on`}
        data-side={index >= length - 1 ? 'start' : undefined} onClick={(e) => e.stopPropagation()}>
        {arrange.rows.filter((r) => r !== row).map((r) => <button key={r.id} type="button" role="menuitem" className={styles.menuItem}
          disabled={!room(r, id)} onClick={() => { put(id, r); setMenu(false); }}>
          <span>{r.label}</span><kbd>{r.key.toUpperCase()}</kbd></button>)}
      </span>}
    </li>;
  }
  const rowView = (row: LibraryRow) => {
    const ids = arrange.placement[row.id] ?? [];
    const count = <span className={styles.count}>{row.max !== undefined ? `${ids.length} of ${row.max}` : ids.length}</span>;
    if (row.pile) return <div key={row.id} className={styles.pile} data-over={over?.row === row.id || undefined}
      onDragOver={dragOver(row, null)} onDrop={drop(row, null)}>
      <span className={styles.label}>{row.label}{ids.length > 0 && count}</span>
      <ol className={styles.minis} aria-label={row.label}>
        {ids.map((id) => {
          const shown = card(id);
          return <li key={id} className={styles.mini} tabIndex={0} data-library-card={id} title={shown.face.name}
            aria-label={`${shown.face.name}, ${row.label}`} data-dragging={dragging === id || undefined}
            onKeyDown={(e) => cardKey(e, id)} {...dragProps(id)}>{face(shown)}</li>;
        })}
      </ol>
    </div>;
    return <div key={row.id} className={styles.group}>
      <span className={styles.label}>{row.label}{count}</span>
      <ol className={styles.row} aria-label={row.label} data-over={over?.row === row.id && over.before === null || undefined}
        onDragOver={dragOver(row, null)} onDrop={drop(row, null)}>
        {ids.map((id, index) => cell(id, row, index, ids.length))}
        {!ids.length && <li className={styles.slot} aria-hidden="true">{row.label}</li>}
      </ol>
    </div>;
  };

  return <section ref={body} className={styles.panel} aria-label={label} aria-busy={busy || undefined} onKeyDown={keys}
    style={{ '--game-library-h': `${height}px` } as CSSProperties}>
    <header className={styles.head}>
      <h2 className={styles.title}>{label}</h2>
      <span className={styles.spacer} />
      {onHide && <button type="button" className={styles.hide} aria-label="Show the table" title="Show the table" onClick={onHide}><PlayIcon name="eye" /></button>}
    </header>
    <div className={styles.strip}>{arrange.rows.filter((r) => !r.pile).map(rowView)}
      {arrange.rows.some((r) => r.pile) && <div className={styles.piles}>{arrange.rows.filter((r) => r.pile).map(rowView)}</div>}
      {actions && <div className={styles.actions}>{actions}</div>}
    </div>
  </section>;
}
