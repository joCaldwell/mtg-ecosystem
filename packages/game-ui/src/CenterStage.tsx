import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent as KeyEvent, type PointerEvent } from 'react';
import type { LibraryPlacement, LibraryRow } from './LibraryView.tsx';
import { PlayFaceView } from './PlayCard.tsx';
import { usePlay } from './play-context.ts';
import type { PlayCard } from './play-model.ts';
import styles from './CenterStage.module.css';

/** Px a press travels before it drags rather than inspects. */
const DRAG_FROM = 5;

interface Drag {
  readonly id: string;
  readonly row: string;
  readonly pointer: number;
  readonly x: number;
  readonly y: number;
  readonly box: DOMRect;
  /** The placement when the press began, restored on cancel. */
  readonly start: LibraryPlacement;
  /** Set once the press has travelled: the row's slot centres, and where the ghost is. */
  readonly moved?: { readonly slots: readonly number[]; readonly dx: number; readonly dy: number };
}

/** A decision's cards centred over the table (PlayTable's `stage`), in
 * the rows the host gives (the decision's own destinations, counts and
 * order). One card shows large with its source; several show each with
 * its place ("Next draw", "Bottom 2") and a pick of row. A card in an
 * ordered row reorders within it by drag or, focused, by ←/→, and a
 * row's key moves it there; each move is announced. A click inspects the
 * card in the table's preview. It holds no rules and sends nothing: the
 * host answers from the placement. */
export function CenterStage({ title, source, card, rows, placement, onChange, busy }: {
  readonly title: string;
  /** What is asking, such as the trigger's card. */
  readonly source?: string | null | undefined;
  readonly card: (id: string) => PlayCard;
  readonly rows: readonly LibraryRow[];
  readonly placement: LibraryPlacement;
  readonly onChange: (next: LibraryPlacement) => void;
  readonly busy?: boolean | undefined;
}) {
  const play = usePlay();
  const listed = rows.map((row) => [row, placement[row.id] ?? []] as const);
  const single = listed.reduce((n, [, ids]) => n + ids.length, 0) === 1;
  const box = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef(drag);
  dragRef.current = drag;
  const [said, setSaid] = useState('');
  const refocus = useRef<string | null>(null);

  // Opening puts focus on the first card, so the keys work at once.
  useEffect(() => { box.current?.querySelector<HTMLElement>('[data-face]')?.focus({ preventScroll: true }); }, []);
  // Each card slides from where it was (FLIP), except the one in hand.
  const was = useRef(new Map<string, number>());
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const now = new Map<string, number>();
    for (const item of el.querySelectorAll<HTMLElement>('[data-stage-card]')) {
      const id = item.dataset.stageCard!, x = item.offsetLeft, from = was.current.get(id);
      now.set(id, x);
      if (from !== undefined && from !== x && !still && dragRef.current?.id !== id && typeof item.animate === 'function')
        item.animate([{ transform: `translateX(${from - x}px)` }, { transform: 'none' }], { duration: 170, easing: 'ease-out' });
    }
    was.current = now;
    const id = refocus.current;
    refocus.current = null;
    if (id) el.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(id)}"] [data-face]`)?.focus({ preventScroll: true });
  });

  const rowOf = (id: string) => rows.find((row) => placement[row.id]?.includes(id))!;
  const room = (row: LibraryRow, id: string) => row.max === undefined || rowOf(id) === row || (placement[row.id]?.length ?? 0) < row.max;
  const place = (row: LibraryRow, index: number) => !row.ordered ? row.short : index === 0 && row.first ? row.first : `${row.short} ${index + 1}`;
  function announce(next: LibraryPlacement, id: string) {
    const row = rows.find((r) => next[r.id]?.includes(id))!, list = next[row.id]!;
    setSaid(`${card(id).face.name}, ${row.ordered ? `${row.short} ${list.indexOf(id) + 1} of ${list.length}` : row.short}`);
  }
  function put(id: string, row: LibraryRow, at?: number) {
    if (busy || !room(row, id)) return;
    const next: Record<string, string[]> = Object.fromEntries(rows.map((r) => [r.id, (placement[r.id] ?? []).filter((x) => x !== id)]));
    const list = next[row.id]!;
    list.splice(at ?? list.length, 0, id);
    refocus.current = id;
    onChange(next);
    announce(next, id);
  }

  function key(e: KeyEvent<HTMLElement>, id: string) {
    if (single || e.ctrlKey || e.metaKey || e.altKey) return;
    const row = rowOf(id), list = placement[row.id]!, at = list.indexOf(id);
    const step = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
    const to = rows.find((r) => r.key === e.key.toLowerCase());
    if (step && row.ordered) { if (at + step >= 0 && at + step < list.length) put(id, row, at + step); }
    else if (to && !step) { if (to !== row) put(id, to); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  // A drag's release clicks the card too: that click does not inspect it.
  const dragged = useRef(false);
  function down(e: PointerEvent<HTMLElement>, id: string) {
    const row = rowOf(id);
    if (e.button !== 0 || single || busy || drag || !row.ordered || (placement[row.id]?.length ?? 0) < 2) return;
    dragged.current = false;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setDrag({ id, row: row.id, pointer: e.pointerId, x: e.clientX, y: e.clientY, box: e.currentTarget.getBoundingClientRect(), start: placement });
  }
  function travel(e: PointerEvent<HTMLElement>) {
    const d = drag;
    if (!d || e.pointerId !== d.pointer) return;
    const dx = e.clientX - d.x, dy = e.clientY - d.y, list = placement[d.row] ?? [];
    let slots = d.moved?.slots;
    if (!slots) {
      if (Math.hypot(dx, dy) < DRAG_FROM) return;
      play.hover(null, null);
      slots = list.map((id) => {
        const at = box.current!.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(id)}"]`)!.getBoundingClientRect();
        return at.left + at.width / 2;
      });
    }
    setDrag({ ...d, moved: { slots, dx, dy } });
    const to = slots.reduce((best, x, j) => Math.abs(x - e.clientX) < Math.abs(slots[best]! - e.clientX) ? j : best, 0);
    if (list.indexOf(d.id) !== to) {
      const next = list.filter((x) => x !== d.id);
      next.splice(to, 0, d.id);
      onChange({ ...placement, [d.row]: next });
    }
  }
  function up(e: PointerEvent<HTMLElement>) {
    const d = drag;
    if (!d || e.pointerId !== d.pointer) return;
    dragged.current = !!d.moved;
    setDrag(null);
    if (d.moved) announce(placement, d.id);
  }
  function cancel() {
    const d = dragRef.current;
    if (!d) return;
    setDrag(null);
    if (d.moved) onChange(d.start);
  }
  // Esc puts a drag back where it began, before the table's Esc sees it.
  const moving = !!drag?.moved;
  useEffect(() => {
    if (!moving) return;
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); cancel(); } };
    addEventListener('keydown', esc, true);
    return () => removeEventListener('keydown', esc, true);
  }, [moving]); // eslint-disable-line react-hooks/exhaustive-deps

  const item = (id: string, row: LibraryRow, index: number, lower: boolean, split: boolean) => {
    const shown = card(id), ordered = row.ordered && !single;
    return <div key={id} className={styles.item} data-stage-card={id} data-lower={lower || undefined} data-split={split || undefined}
      data-dragging={drag?.moved && drag.id === id || undefined}>
      {!single && <span className={styles.place}>{place(row, index)}</span>}
      <button type="button" className={styles.card} data-face="" aria-label={single ? shown.face.name : `${shown.face.name}, ${place(row, index)}`}
        aria-roledescription={ordered ? 'reorderable card' : undefined}
        aria-keyshortcuts={single ? undefined : [...ordered ? ['ArrowLeft', 'ArrowRight'] : [], ...rows.map((r) => r.key.toUpperCase())].join(' ')}
        onPointerEnter={(e) => { if (!drag) play.hover(shown, e.currentTarget); }} onPointerLeave={() => play.hover(null, null)}
        onPointerDown={(e) => down(e, id)} onPointerMove={travel} onPointerUp={up} onPointerCancel={cancel}
        onClick={(e) => { if (!dragged.current && !drag?.moved) play.inspect(shown, e.currentTarget); dragged.current = false; }} onKeyDown={(e) => key(e, id)}>
        <PlayFaceView face={shown.face} textOnly={play.settings.textCards || !shown.face.image} priority="high" />
      </button>
      {!single && <span className={styles.pick} role="group" aria-label={`${shown.face.name}: put on`}>
        {rows.map((to) => <button key={to.id} type="button" aria-pressed={to === row} disabled={busy || !room(to, id)}
          onClick={() => { if (to !== row) put(id, to); }}>{to.short}</button>)}
      </span>}
    </div>;
  };

  const ghost = drag?.moved ? { face: card(drag.id).face, at: drag.moved } : null;
  return <div ref={box} className={styles.stage} data-single={single || undefined} aria-busy={busy || undefined}>
    <h2 className={styles.title}><b>{title}</b>{source && <span>{source}</span>}</h2>
    <div className={styles.row} role="group" aria-label={title}>
      {listed.flatMap(([row, ids], r) => ids.map((id, i) => item(id, row, i, r > 0, r > 0 && i === 0 && listed.slice(0, r).some(([, before]) => before.length > 0))))}
    </div>
    <span className={styles.said} role="status" aria-live="polite">{said}</span>
    {ghost && drag && <span className={`${styles.card} ${styles.ghost}`} aria-hidden="true"
      style={{ left: drag.box.left + ghost.at.dx, top: drag.box.top + ghost.at.dy, inlineSize: drag.box.width } as CSSProperties}>
      <PlayFaceView face={ghost.face} textOnly={play.settings.textCards || !ghost.face.image} />
    </span>}
  </div>;
}
