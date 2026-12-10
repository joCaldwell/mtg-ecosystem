import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { PlayCoins, coinTossDuration } from './PlayCoins.tsx';
import { DieShape } from './PlayDie.tsx';
import { decodeHandles } from './play-model.ts';
import { coinSummary, type CoinResult } from './coin-result.ts';
import styles from './PlayCoinNotice.module.css';

export interface PlayCoinOutcome {
  readonly id: number;
  readonly seat: string;
  readonly player: string;
  readonly source: { readonly card: string | null; readonly name: string | null; readonly image: string | null };
  readonly coins: readonly CoinResult[];
  /** A die roll instead: each die's sides and the face it landed on. */
  readonly dice?: readonly { readonly sides: number; readonly value: number }[] | undefined;
}

/** "d20: 7", or each die and the total: "d6: 3, d6: 4 (7)". */
function diceSummary(dice: readonly { readonly sides: number; readonly value: number }[]): string {
  const each = dice.map((die) => `d${die.sides}: ${die.value}`).join(', ');
  return dice.length > 1 ? `${each} (${dice.reduce((sum, die) => sum + die.value, 0)})` : each;
}

const SHOW_MS = 4000;
const FADE_MS = 180;
const GAP = 8;

export function PlayCoinNotice({ frame, outcome, anchor, dockSeat, early, announce, onDone }: {
  frame: RefObject<HTMLDivElement | null>;
  outcome: PlayCoinOutcome;
  anchor: string | null;
  dockSeat: string;
  early: boolean;
  announce: (id: number, message: string) => void;
  onDone: (id: number) => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const [pointer, setPointer] = useState(false);
  const [focused, setFocused] = useState(false);
  const [landed, setLanded] = useState(false);
  const [expired, setExpired] = useState(false);
  const held = pointer || focused;
  const fading = landed && !held && expired;
  const { id, coins, dice, source, player } = outcome;
  const count = dice?.length ?? coins.length;
  const message = [source.name, player, dice ? `rolled ${diceSummary(dice)}` : coinSummary(coins).text].filter(Boolean).join(', ');

  useLayoutEffect(() => {
    const parent = frame.current, node = panel.current;
    if (!parent || !node) return;
    const place = () => {
      const bounds = parent.getBoundingClientRect();
      const card = anchor && [...parent.querySelectorAll<HTMLElement>('[data-play-field] [data-play-slot]')]
        .find((element) => decodeHandles(element.dataset.playIds).includes(anchor))
        ?.querySelector(':scope > [data-play-card]')?.getBoundingClientRect();
      const chip = [...parent.querySelectorAll<HTMLElement>('[data-play-seat]')]
        .find((element) => element.dataset.playSeat === dockSeat)?.getBoundingClientRect();
      const strip = parent.querySelector('[data-play-seats]')?.getBoundingClientRect();
      const { width, height } = node.getBoundingClientRect();
      const right = card ? card.right - bounds.left + GAP : 0;
      const left = card ? (right + width + GAP <= bounds.width ? right : card.left - bounds.left - width - GAP)
        : (chip?.left ?? bounds.left) - bounds.left;
      const top = card ? card.top - bounds.top : (strip?.bottom ?? bounds.top) - bounds.top + GAP;
      const next = {
        left: Math.max(GAP, Math.min(left, bounds.width - width - GAP)),
        top: Math.max(GAP, Math.min(top, bounds.height - height - GAP)),
      };
      setPosition((before) => before?.left === next.left && before.top === next.top ? before : next);
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    observer.observe(parent);
    const field = parent.querySelector('[data-play-field]');
    if (field) observer.observe(field);
    parent.addEventListener('scroll', place, true);
    return () => { observer.disconnect(); parent.removeEventListener('scroll', place, true); };
  });

  useEffect(() => {
    const reduce = panel.current?.ownerDocument.defaultView?.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (reduce) { setLanded(true); return; }
    const timer = setTimeout(() => setLanded(true), coinTossDuration(count));
    return () => clearTimeout(timer);
  }, [count]);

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
  useLayoutEffect(() => { done.current = onDone; });
  useEffect(() => {
    if (!fading) return;
    const timer = setTimeout(() => done.current(id), FADE_MS);
    return () => clearTimeout(timer);
  }, [fading, id]);

  return <section ref={panel} className={styles.panel} tabIndex={0} aria-label={dice ? 'Die roll' : 'Coin flip'}
    data-coin-placement={anchor ? 'card' : 'seat'} data-fading={fading || undefined}
    style={position ?? { visibility: 'hidden' }}
    onPointerEnter={() => setPointer(true)} onPointerLeave={() => setPointer(false)}
    onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}>
    <div className={styles.source}>
      {source.image && <img src={source.image} alt="" />}
      <span>{source.name && <><b>{source.name}</b>, </>}{player}</span>
    </div>
    {dice ? <div className={styles.roll}>
      <div className={styles.dice}>{dice.map((die, index) => <span key={index} className={styles.die} data-tumble={!landed || undefined}>
        <DieShape sides={die.sides} value={landed ? die.value : null} blurred={!landed} />
      </span>)}</div>
      <strong data-landing={!landed || undefined}>{dice.length > 1 ? dice.reduce((sum, die) => sum + die.value, 0) : dice[0]?.value}</strong>
    </div> : <PlayCoins coins={coins} animate={!(expired && landed)} landed={landed} compact />}
  </section>;
}
