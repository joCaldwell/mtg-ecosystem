import { SYMBOL_BASE } from './symbol-base.ts';
import { useState } from 'react';
import { amountIsZero, PLAY_MANA, type PlayAmount, type PlayManaColor, type PlayManaPool } from './play-model.ts';
import styles from './PlayMana.module.css';

const NAMES: Record<PlayManaColor, string> = { W: 'White', U: 'Blue', B: 'Black', R: 'Red', G: 'Green', C: 'Colorless' };

interface Slot {
  readonly color: PlayManaColor;
  readonly total: PlayAmount;
  readonly restricted: readonly { readonly amount: PlayAmount; readonly label: string }[];
}

/** Exact amounts add exactly: a host's string quantities as big integers. */
function add(a: PlayAmount, b: PlayAmount): PlayAmount {
  if (typeof a === 'number' && typeof b === 'number') return a + b;
  try { return String(BigInt(a) + BigInt(b)); } catch { return `${a} + ${b}`; }
}

function slots(pool: PlayManaPool): Slot[] {
  return PLAY_MANA.map((color) => {
    const restricted = (pool.restricted ?? []).filter((unit) => unit.color === color && !amountIsZero(unit.amount));
    return { color, restricted, total: restricted.reduce((sum, unit) => add(sum, unit.amount), pool.mana[color] ?? 0) };
  });
}

/** "2 Red mana", then each restricted part on its own line with its use. */
function slotTitle(slot: Slot): string {
  return [`${slot.total} ${NAMES[slot.color]} mana`, ...slot.restricted.map((unit) => `${unit.amount} restricted: ${unit.label}`)].join('\n');
}

/** The coloured disc stays visible if the symbol cannot load. */
export function PlayManaSymbol({ color }: { color: PlayManaColor }) {
  const [loaded, setLoaded] = useState(false), [failed, setFailed] = useState(false);
  return <span className={styles.symbol} data-color={color} data-loaded={loaded || undefined} aria-hidden="true">
    {!failed && <img src={`${SYMBOL_BASE}${color}.svg`} alt="" width={16} height={16} decoding="async" draggable={false}
      onLoad={() => setLoaded(true)} onError={() => setFailed(true)} />}
  </span>;
}

/** A cost keeps its own symbol as contributions fill the disc. */
export function PlayCostPip({ symbol, fill, dotted }: {
  symbol: string;
  fill?: readonly { color: PlayManaColor; percent: number }[];
  dotted?: boolean;
}) {
  const color = PLAY_MANA.find(c => c === symbol);
  return <span className={styles.pip} data-suggested={dotted || undefined}
    data-unpaid={fill?.length === 0 || undefined} aria-hidden="true">
    {color ? <PlayManaSymbol color={color} /> : <>
      {!!fill?.length && <span className={styles.fill}>
        {fill.map(({ color, percent }) => <i key={color} data-color={color} style={{ width: `${percent}%` }} />)}
      </span>}
      <span className={styles.number}>{symbol}</span>
    </>}
  </span>;
}

function SlotBody({ slot }: { slot: Slot }) {
  return <><PlayManaSymbol color={slot.color} /><span className={styles.count}>{slot.total}</span></>;
}

/** A player's whole pool in six fixed slots, W U B R G then C: zeros dim
 * and nothing moves as amounts change. Restricted mana (CR 106.6) carries
 * a mark, its use in the slot's title. With `onAdjust` (a pool kept by
 * hand) a click adds one, Shift-click or right-click removes one, and Empty
 * clears it. */
export function PlayManaPoolView({ pool, label, onAdjust, className }: {
  pool: PlayManaPool;
  label: string;
  onAdjust?: ((delta: Partial<Record<PlayManaColor, number>>) => void) | undefined;
  className?: string | undefined;
}) {
  const all = slots(pool);
  const held = all.filter((slot) => !amountIsZero(slot.total));
  return <div className={[styles.pool, className].filter(Boolean).join(' ')} role="group" aria-label={label} data-play-pool="">
    {onAdjust && <div className={styles.head}>
      <button type="button" className={styles.empty} disabled={!held.length} title="Empty the mana pool"
        onClick={() => onAdjust(Object.fromEntries(held.map((slot) => [slot.color, -Number(slot.total)])))}>Empty</button>
    </div>}
    <div className={styles.grid}>
      {all.map((slot) => {
        const state = { 'data-zero': amountIsZero(slot.total) || undefined, 'data-restricted': slot.restricted.length > 0 || undefined };
        const title = slotTitle(slot);
        return onAdjust
          ? <button key={slot.color} type="button" className={styles.slot} {...state} title={`${title}\nClick adds one; Shift-click or right-click removes one`}
            aria-label={`${title}. Add one; Shift to remove one`}
            onClick={(e) => onAdjust({ [slot.color]: e.shiftKey ? -1 : 1 })}
            onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onAdjust({ [slot.color]: -1 }); }}>
            <SlotBody slot={slot} />
          </button>
          : <span key={slot.color} className={styles.slot} {...state} title={title} role="img" aria-label={title}><SlotBody slot={slot} /></span>;
      })}
    </div>
  </div>;
}

/** Only the colours a player holds, for a seat's chip; nothing when the
 * pool is empty. */
export function PlayManaChips({ pool, owner }: { pool: PlayManaPool | undefined; owner: string }) {
  const held = pool ? slots(pool).filter((slot) => !amountIsZero(slot.total)) : [];
  if (!held.length) return null;
  return <span className={styles.chips} role="group" aria-label={`${owner}: mana pool`} data-play-pool="">
    {held.map((slot) => <span key={slot.color} className={styles.chip} data-restricted={slot.restricted.length > 0 || undefined}
      title={slotTitle(slot)} role="img" aria-label={slotTitle(slot)}><SlotBody slot={slot} /></span>)}
  </span>;
}

/** Whether a pool holds any mana. */
export function poolHeld(pool: PlayManaPool | undefined): boolean {
  return !!pool && slots(pool).some((slot) => !amountIsZero(slot.total));
}
