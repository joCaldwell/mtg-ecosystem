import { useEffect, useRef, useState, type RefObject } from 'react';
import { FloatPanel, float } from './FloatPanel.tsx';
import { usePlay } from './play-context.ts';
import { useDismiss } from './play-dismiss.ts';
import { attachedWords, type PlayAttached } from './play-effect-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayAttached.module.css';

/** The pointer's rest on the mark before its list opens, and its time to cross from one to the other. */
const PEEK_MS = 150, LINGER_MS = 120;

/** The cards attached to a player, each by name and whose it is. Pointing at
 * one, or pressing it, previews and lights it as a card's name does. */
export function PlayAttachedRows({ cards }: { cards: readonly PlayAttached[] }) {
  const { hover, inspect, light } = usePlay();
  const [at, setAt] = useState<string | null>(null);
  useEffect(() => at === null ? undefined : light([at]), [at, light]);
  // A list that closes under the pointer takes its preview with it.
  const asked = useRef(false);
  useEffect(() => () => { if (asked.current) hover(null, null); }, [hover]);
  return <ul className={styles.rows}>
    {cards.map(({ card, by }) => {
      const show = (element: HTMLElement) => { asked.current = true; setAt(card.id); hover(card, element, true); };
      const leave = () => { asked.current = false; setAt(null); hover(null, null); };
      return <li key={card.id}><button type="button" className={float.row} data-play-id={card.id}
        onPointerEnter={(e) => { if (e.pointerType !== 'touch') show(e.currentTarget); }} onPointerLeave={(e) => { if (e.pointerType !== 'touch') leave(); }}
        onFocus={(e) => { if (e.currentTarget.matches(':focus-visible')) show(e.currentTarget); }} onBlur={(e) => { if (!e.currentTarget.matches(':hover')) leave(); }}
        onClick={(e) => { asked.current = true; setAt(card.id); inspect(card, e.currentTarget); }}>
        <span data-card-reference="" className={float.label}>{card.face.name}</span>{' '}<span className={float.detail}>{by}</span>
      </button></li>;
    })}
  </ul>;
}

/** The standing mark on an enchanted player's seat: "3 Curses", or with
 * `bare` the number alone. Pointing at it or focusing it lights its cards and
 * peeks at their list; a press keeps the list until a press elsewhere, the
 * same again or Escape. It holds both its words and its number, the one not
 * shown unseen, so its seat can measure either (PlaySeatTags). */
export function PlayAttachedMark({ name, cards, bare }: { name: string; cards: readonly PlayAttached[]; bare: boolean }) {
  const { light, dragging } = usePlay();
  const mark = useRef<HTMLButtonElement>(null), panel = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState<'peek' | 'kept' | null>(null);
  const [pointed, setPointed] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const wait = (ms: number, act: () => void) => { stop(); timer.current = setTimeout(act, ms); };
  function stop() { if (timer.current) clearTimeout(timer.current); timer.current = null; }
  useEffect(() => stop, []);
  const ids = cards.map(({ card }) => card.id).join('\n'), lit = pointed || open !== null;
  useEffect(() => lit ? light(ids.split('\n')) : undefined, [lit, ids, light]);
  // Focus coming back from the closed list must not open it again.
  const quiet = useRef(false);
  function close() {
    stop();
    if (panel.current?.contains(panel.current.ownerDocument.activeElement)) {
      quiet.current = true;
      mark.current?.focus({ preventScroll: true });
      quiet.current = false;
    }
    setOpen(null);
  }
  const enter = () => {
    setPointed(true);
    if (open) { stop(); return; }
    // Never over another open menu or panel; the card preview is neither.
    wait(PEEK_MS, () => { if (!mark.current?.ownerDocument.querySelector('[popover]:popover-open:not([aria-hidden])')) setOpen('peek'); });
  };
  const leave = () => {
    setPointed(false);
    stop();
    if (open === 'peek') wait(LINGER_MS, () => {
      const focus = mark.current?.ownerDocument.activeElement;
      if (!mark.current?.matches(':focus-visible') && !panel.current?.contains(focus ?? null)) setOpen(null);
    });
  };
  const words = attachedWords(cards), title = `${name}: ${words}`;
  return <>
    <button ref={mark} type="button" className={styles.mark} aria-label={title} aria-haspopup="dialog" aria-expanded={open !== null}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch' && !dragging) enter(); }} onPointerLeave={(e) => { if (e.pointerType !== 'touch') leave(); }}
      onFocus={(e) => { if (!quiet.current && e.currentTarget.matches(':focus-visible')) setOpen((now) => now ?? 'peek'); }}
      onClick={() => { stop(); setOpen(open === 'kept' ? null : 'kept'); }}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
      <PlayIcon name="link" />
      <span data-seat-words="" className={bare ? styles.unseen : undefined}>{words}</span>
      <span data-seat-bare="" className={bare ? undefined : styles.unseen}>{cards.length}</span>
    </button>
    {open && mark.current && <AttachedPanel root={panel} mark={mark.current} title={title} cards={cards} peek={open === 'peek'} onClose={close} onEnter={stop} onLeave={leave} />}
  </>;
}

function AttachedPanel({ root, mark, title, cards, peek, onClose, onEnter, onLeave }: {
  root: RefObject<HTMLDivElement | null>;
  mark: HTMLElement;
  title: string;
  cards: readonly PlayAttached[];
  /** Open only while pointed at or focused: the hosts' shortcuts go on. */
  peek: boolean;
  onClose: () => void;
  onEnter: () => void;
  onLeave: () => void;
}) {
  useDismiss(root, onClose, { toggle: mark, anchor: mark });
  // Escape closes the list first, wherever focus is: a peeked or tapped one
  // holds no focus, and the table's own Escape would act under it.
  const closing = useRef(onClose);
  closing.current = onClose;
  useEffect(() => {
    const page = mark.ownerDocument;
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      closing.current();
    };
    page.addEventListener('keydown', escape, true);
    return () => page.removeEventListener('keydown', escape, true);
  }, [mark]);
  return <FloatPanel panelRef={root} className={styles.panel} data-play-peek={peek ? '' : undefined} source={() => mark.getBoundingClientRect()} prefer="below" role="dialog" aria-label={title} title={title} onDismiss={onClose}
    onPointerEnter={onEnter} onPointerLeave={onLeave} onKeyDown={(e) => e.stopPropagation()}
    onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
    <PlayAttachedRows cards={cards} />
  </FloatPanel>;
}
