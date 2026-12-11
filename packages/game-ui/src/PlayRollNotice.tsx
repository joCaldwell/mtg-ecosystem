import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { TableThrow } from './TableThrow.tsx';
import type { ThrowResult } from './table-throw.ts';
import { decodeHandles } from './play-model.ts';
import { coinSummary } from './coin-result.ts';
import styles from './PlayRollNotice.module.css';

export interface PlayRollOutcome extends ThrowResult {
  readonly seat?: string;
  readonly player?: string;
  readonly source?: { readonly card: string | null; readonly name: string | null; readonly image: string | null };
}

const SHOW_MS = 4000;
const FADE_MS = 180;
const GAP = 8;

export function PlayRollNotice({
  frame,
  outcome,
  anchor,
  dockSeat,
  early,
  announce,
  diceLanded,
  onLand,
  onDone,
}: {
  frame: RefObject<HTMLDivElement | null>;
  outcome: PlayRollOutcome;
  anchor: string | null;
  dockSeat: string | undefined;
  early: boolean;
  announce: (id: number, message: string) => void;
  diceLanded: boolean;
  onLand: ((id: number) => void) | undefined;
  onDone: (id: number) => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const [pointer, setPointer] = useState(false);
  const [focused, setFocused] = useState(false);
  const [flipped, setFlipped] = useState(false);
  const landed = outcome.dice ? diceLanded : flipped;
  const [expired, setExpired] = useState(false);
  const held = pointer || focused;
  const fading = landed && !held && expired;
  const { id, coins, dice, source, player } = outcome;
  const summary = coinSummary(coins);
  const total = dice?.reduce((sum, die) => sum + die.value, 0);
  // Keep publication order, grouping consecutive dice so a large pool fits.
  const faces = dice?.map((die, i) =>
    die.sides === dice[i - 1]?.sides ? String(die.value) : `d${die.sides}: ${die.value}`
  ).join(', ');
  const result = dice ? `rolled ${faces}${dice.length > 1 ? ` (${total})` : ''}` : summary.text;
  const message = [source?.name, player, result].filter(Boolean).join(', ');

  useLayoutEffect(() => {
    const parent = frame.current,
      node = panel.current;
    if (!source || !parent || !node) return;
    const place = () => {
      const bounds = parent.getBoundingClientRect();
      const card =
        anchor &&
        [...parent.querySelectorAll<HTMLElement>('[data-play-field] [data-play-slot]')]
          .find((element) => decodeHandles(element.dataset.playIds).includes(anchor))
          ?.querySelector(':scope > [data-play-card]')
          ?.getBoundingClientRect();
      const chip = [...parent.querySelectorAll<HTMLElement>('[data-play-seat]')]
        .find((element) => element.dataset.playSeat === dockSeat)
        ?.getBoundingClientRect();
      const strip = parent.querySelector('[data-play-seats]')?.getBoundingClientRect();
      const { width, height } = node.getBoundingClientRect();
      const right = card ? card.right - bounds.left + GAP : 0;
      const left = card
        ? right + width + GAP <= bounds.width
          ? right
          : card.left - bounds.left - width - GAP
        : (chip?.left ?? bounds.left) - bounds.left;
      const top = card ? card.top - bounds.top : (strip?.bottom ?? bounds.top) - bounds.top + GAP;
      const next = {
        left: Math.max(GAP, Math.min(left, bounds.width - width - GAP)),
        top: Math.max(GAP, Math.min(top, bounds.height - height - GAP)),
      };
      setPosition((before) => (before?.left === next.left && before.top === next.top ? before : next));
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    observer.observe(parent);
    const field = parent.querySelector('[data-play-field]');
    if (field) observer.observe(field);
    parent.addEventListener('scroll', place, true);
    return () => {
      observer.disconnect();
      parent.removeEventListener('scroll', place, true);
    };
  });

  useEffect(() => {
    if (early) setExpired(true);
  }, [early]);

  useEffect(() => {
    if (!landed) return;
    announce(id, message);
  }, [announce, id, landed, message]);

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

  return (
    <>
      {!dice && <TableThrow
        result={outcome}
        onFinish={() => {
          setFlipped(true);
          onLand?.(id);
        }}
        fading={fading}
      />}
      <section
        ref={panel}
        className={styles.panel}
        tabIndex={source ? 0 : undefined}
        aria-label={dice ? 'Die roll' : 'Coin flip'}
        data-roll-placement={!source ? 'table' : anchor ? 'card' : 'seat'}
        data-fading={fading || undefined}
        style={source ? (position ?? { visibility: 'hidden' }) : undefined}
        onPointerEnter={() => setPointer(true)}
        onPointerLeave={() => setPointer(false)}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
      >
        {source && (
          <div className={styles.source}>
            {source.image && <img src={source.image} alt="" />}
            <span>
              {source.name && (
                <>
                  <b>{source.name}</b>,{' '}
                </>
              )}
              {player}
            </span>
          </div>
        )}
        {!landed ? (
          <span>{dice ? 'Rolling…' : 'Flipping…'}</span>
        ) : dice ? (
          <>
            <strong>{dice.length === 1 ? faces : `Total ${total}`}</strong>
            {dice.length > 1 && <div className={styles.details}>{faces}</div>}
          </>
        ) : (
          <>
            <strong>{summary.face}</strong>
            <div className={styles.details}>
              {summary.call && <span>{summary.call}</span>}
              {summary.tags.map((tag) => (
                <b key={tag.text} data-won={tag.won}>
                  {tag.text}
                </b>
              ))}
              {coins.length > 1 &&
                coins.some(c => c.call && !summary.call || c.won != null && !c.call) &&
                coins.map((c, i) => (
                  <span key={i}>
                    {c.heads ? 'Heads' : 'Tails'}
                    {c.call && `, called ${c.call}`}
                    {c.won != null && <b data-won={c.won}>{c.won ? ' Won' : ' Lost'}</b>}
                  </span>
                ))}
            </div>
          </>
        )}
      </section>
    </>
  );
}
