import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { PlayImg } from './PlayPanel.tsx';
import { TableThrow } from './TableThrow.tsx';
import type { ThrowResult } from './table-throw.ts';
import { useNoticePlacement } from './notice-place.ts';
import { coinSummary } from './coin-result.ts';
import { focusBoardChoice } from './PlayTableZones.tsx';
import styles from './PlayRollNotice.module.css';

export interface PlayRollOutcome extends ThrowResult {
  readonly instant?: boolean;
  readonly seat?: string;
  readonly player?: string;
  readonly source?: { readonly card: string | null; readonly name: string | null; readonly image: string | null };
}

const SHOW_MS = 4000;
const FADE_MS = 180;
// A toss lasts 1.5 s (table-throw's frames at its HZ); the result shows by
// then even when no frame is drawn, as in a background tab.
const LAND_MS = 2000;

export function PlayRollNotice({
  frame,
  outcome,
  anchor,
  dockSeat,
  early,
  clear = false,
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
  /** A decision on the board is open: the notice goes at once. */
  clear?: boolean | undefined;
  announce: (id: number, message: string) => void;
  diceLanded: boolean;
  onLand: ((id: number) => void) | undefined;
  onDone: (id: number) => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const [focused, setFocused] = useState(false);
  const [flipped, setFlipped] = useState(false);
  const [late, setLate] = useState(false);
  const landed = (outcome.dice ? diceLanded : flipped) || late || clear;
  const [expired, setExpired] = useState(false);
  const fading = landed && (clear || expired && !focused);
  const { id, coins, dice, source, player } = outcome;
  const summary = coinSummary(coins);
  const total = dice?.reduce((sum, die) => sum + die.value, 0);
  // Keep publication order, grouping consecutive dice so a large pool fits.
  const faces = dice?.map((die, i) =>
    die.sides === dice[i - 1]?.sides ? String(die.value) : `d${die.sides}: ${die.value}`
  ).join(', ');
  const result = dice ? `rolled ${faces}${dice.length > 1 ? ` (${total})` : ''}` : summary.text;
  const message = [source?.name, player, result].filter(Boolean).join(', ');

  const position = useNoticePlacement(frame, panel, anchor, dockSeat, !!source);

  useEffect(() => {
    if (early) setExpired(true);
  }, [early]);

  // Release dependent effects only once this result is on screen, including
  // when the notice clears for a choice or the canvas misses its last frame.
  useLayoutEffect(() => {
    if (landed) onLand?.(id);
  }, [landed, id]);

  useEffect(() => {
    if (!landed) return;
    announce(id, message);
  }, [announce, id, landed, message]);

  useEffect(() => {
    const timers = [setTimeout(() => setLate(true), LAND_MS), setTimeout(() => setExpired(true), SHOW_MS)];
    return () => timers.forEach(clearTimeout);
  }, []);

  // Cleared for a board decision while it holds focus: hand focus to that decision.
  useEffect(() => {
    const el = panel.current;
    if (!clear || !el?.matches(':focus-within')) return;
    const table = el.closest<HTMLElement>('[data-play-table]');
    requestAnimationFrame(() => focusBoardChoice(table));
  }, [clear]);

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
        result={outcome} instant={!!outcome.instant}
        onFinish={() => setFlipped(true)}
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
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
      >
        {source && (
          <div className={styles.source}>
            <PlayImg src={source.image} alt="" />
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
