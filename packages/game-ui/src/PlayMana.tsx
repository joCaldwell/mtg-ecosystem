import { SYMBOL_BASE } from './symbol-base.ts';
import { useState, type CSSProperties } from 'react';
import { PlayArrowText } from './PlayArrow.tsx';
import { amountIsZero, MANA_NAMES, PLAY_MANA, spokenMana, type PlayAmount, type PlayManaColor, type PlayManaPool } from './play-model.ts';
import styles from './PlayMana.module.css';

interface Slot {
  readonly color: PlayManaColor;
  readonly total: PlayAmount;
  readonly kinds: NonNullable<PlayManaPool['kinds']>;
}

function slots(pool: PlayManaPool): Slot[] {
  return PLAY_MANA.map((color) => ({ color, total: pool.mana[color] ?? 0, kinds: (pool.kinds ?? []).filter((kind) => kind.color === color) }));
}

/** "2 Red mana", then what sets some of it apart, a line each. */
function slotTitle(slot: Slot): string {
  return [`${slot.total} ${MANA_NAMES[slot.color]} mana`, ...slot.kinds.map(({ whole }) => spokenMana(whole))].join('\n');
}
const restricted = (slot: Slot) => slot.kinds.some((kind) => kind.restricted) || undefined;

/** How many lines say what sets mana apart; with more, all but the first two wait for the pointer. */
const KIND_LINES = 3;

/** A mana symbol's file name: a cost token without braces or slashes,
 * as `G`, `GW` (from `G/W`), `2W`, `BP`, `X` or `12`. */
export function manaSymbolCode(token: string): string {
  return token.replace(/[{}/]/g, '').toUpperCase();
}

/** One real mana symbol (the vendored set). `state` shows on the symbol:
 * `on` chosen or paid (bright), `owed` still to pay (dim), `no` not
 * payable (greyed). If the file cannot load, a disc in the symbol's first
 * colour stays, with the token written on it unless it is one colour. */
export function PlayManaSymbol({ symbol, state, label }: {
  symbol: string;
  state?: 'on' | 'owed' | 'no' | undefined;
  /** Names the symbol for assistive technology; hidden without it. */
  label?: string | undefined;
}) {
  const code = manaSymbolCode(symbol);
  const [loaded, setLoaded] = useState(false), [failed, setFailed] = useState<string | null>(null);
  const color = PLAY_MANA.find((c) => c === code[0]);
  return <span className={styles.symbol} data-color={color} data-state={state} data-loaded={(loaded && failed !== code) || undefined}
    {...label ? { role: 'img', 'aria-label': label, title: label } : { 'aria-hidden': true }}>
    {failed !== code ? <img key={code} src={`${SYMBOL_BASE}${code}.svg`} alt="" width={16} height={16} decoding="async" draggable={false}
      onLoad={() => setLoaded(true)} onError={() => setFailed(code)} />
      : code.length > 1 || !color ? <span className={styles.number}>{code}</span> : null}
  </span>;
}

/** Text with each `{…}` cost token drawn as its real symbol, as an
 * engine label like `{G}` or `Pay {2}{U}`, and each "→" as `PlayArrow`.
 * Other text stays as written. */
export function PlayManaText({ text }: { text: string }) {
  // A run of symbols ("{3}{U}") is one cost and never wraps inside.
  const parts = text.split(/((?:\{[^{}]+\})+)/g).filter(Boolean);
  if (parts.length === 1 && !parts[0]!.startsWith('{')) return <PlayArrowText text={text} />;
  return <span className={styles.text} aria-label={spokenMana(text)} role="img">
    {parts.map((part, i) => /^(?:\{[^{}]+\})+$/.test(part)
      ? <span key={i} className={styles.run}>{part.match(/\{[^{}]+\}/g)!.map((symbol, j) => <PlayManaSymbol key={j} symbol={symbol} />)}</span>
      : <span key={i} aria-hidden="true"><PlayArrowText text={part} /></span>)}
  </span>;
}

/** The price another one, written before it, stands in for: struck through, symbols and all. */
export function PlayReplacedCost({ cost }: { cost: string }) {
  return <><span className={styles.said}>instead of {spokenMana(cost)}</span><s className={styles.replaced} aria-hidden="true"><PlayManaText text={cost} /></s></>;
}

/** A colour indicator (CR 204.1): a disc per colour, as printed beside the
 * type line. `hidden` when a text face beside it already says so. */
export function PlayColorIndicator({ colors, className, hidden = false }: { colors: readonly PlayManaColor[]; className?: string | undefined; hidden?: boolean }) {
  return <span className={`${styles.indicator} ${className ?? ''}`} style={{ '--game-colors': colors.length } as CSSProperties}
    {...hidden ? { 'aria-hidden': true } : { role: 'img', 'aria-label': `Color indicator: ${colors.map((c) => MANA_NAMES[c]).join(', ')}` }}>
    {colors.map((c) => <i key={c} data-color={c} />)}
  </span>;
}

function SlotBody({ slot }: { slot: Slot }) {
  return <><PlayManaSymbol symbol={slot.color} /><span className={styles.count}>{slot.total}</span></>;
}

/** A player's whole pool in six fixed slots, W U B R G then C: zeros dim
 * and nothing moves as amounts change. Under them a line for each kind of
 * mana that differs, while there is some. With `onAdjust` (a pool kept by
 * hand) a click adds one, Shift-click or right-click removes one, and Empty
 * clears it. */
export function PlayManaPoolView({ pool, label, onAdjust, className, style }: {
  pool: PlayManaPool;
  label: string;
  onAdjust?: ((delta: Partial<Record<PlayManaColor, number>>) => void) | undefined;
  className?: string | undefined;
  style?: CSSProperties | undefined;
}) {
  const all = slots(pool), kinds = pool.kinds ?? [];
  const more = kinds.length > KIND_LINES ? kinds.length - KIND_LINES + 1 : 0;
  const held = all.filter((slot) => !amountIsZero(slot.total));
  return <div className={[styles.pool, className].filter(Boolean).join(' ')} style={style} role="group" aria-label={label} data-play-pool="">
    {onAdjust && <div className={styles.head}>
      <button type="button" className={styles.empty} disabled={!held.length} title="Empty the mana pool"
        onClick={() => onAdjust(Object.fromEntries(held.map((slot) => [slot.color, -Number(slot.total)])))}>Empty</button>
    </div>}
    <div className={styles.grid}>
      {all.map((slot) => {
        const state = { 'data-zero': amountIsZero(slot.total) || undefined };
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
    {kinds.length > 0 && <ul className={styles.kinds} aria-hidden="true">
      {kinds.map(({ color, text, whole }, i) => <li key={i} title={spokenMana(whole)} data-rest={(more > 0 && i >= kinds.length - more) || undefined}><PlayManaSymbol symbol={color} /><span><PlayManaText text={text} /></span></li>)}
      {more > 0 && <li className={styles.more}>+{more} more</li>}
    </ul>}
  </div>;
}

/** Only the colours a player holds, for a seat's chip; nothing when the
 * pool is empty. */
export function PlayManaChips({ pool, owner }: { pool: PlayManaPool | undefined; owner: string }) {
  const held = pool ? slots(pool).filter((slot) => !amountIsZero(slot.total)) : [];
  if (!held.length) return null;
  return <span className={styles.chips} role="group" aria-label={`${owner}: mana pool`} data-play-pool="">
    {held.map((slot) => <span key={slot.color} className={styles.chip} data-restricted={restricted(slot)}
      title={slotTitle(slot)} role="img" aria-label={slotTitle(slot)}><SlotBody slot={slot} /></span>)}
  </span>;
}

/** One kind of mana in the viewer's reserve while they pay by hand. */
export interface PlayReserveMana {
  readonly key: string;
  readonly color: PlayManaColor;
  readonly amount: PlayAmount;
  /** What sets it apart from its colour's other mana: a word beside it ("Snow"), and in full. */
  readonly word?: string | undefined;
  readonly note?: string | undefined;
  /** What one click pays with it, in words; null when it can pay nothing now. */
  readonly pays: string | null;
  /** Why it can pay nothing now. */
  readonly idle?: string | undefined;
  /** It pays the part of the cost being pointed at. */
  readonly lit?: boolean;
}

/** The viewer's reserve while paying: a click pays with one mana. A used-up
 * color stays in its place at 0, and keeps the keyboard's focus. The mouse
 * takes no focus, so Space still pays. */
export function PlayManaReserve({ mana, label, onUse }: { mana: readonly PlayReserveMana[]; label: string; onUse: (key: string) => void }) {
  if (!mana.length) return null;
  return <span className={styles.chips} role="group" aria-label={label} data-play-pool="">
    {mana.map(({ key, color, amount, word, note, pays, idle, lit }) => {
      const title = [`${MANA_NAMES[color]} mana, ${amount} in reserve`, note && spokenMana(note), pays ? `pays ${pays}` : !amountIsZero(amount) && idle].filter(Boolean).join(', ');
      return <button key={key} type="button" className={`${styles.chip} ${styles.reserve}`} data-zero={amountIsZero(amount) || undefined}
        data-lit={lit || undefined} title={title} aria-label={title} aria-disabled={!pays || undefined} onMouseDown={(e) => e.preventDefault()} onClick={() => { if (pays) onUse(key); }}>
        <PlayManaSymbol symbol={color} /><span className={styles.count}>{amount}</span>{word && <span className={styles.word}><PlayManaText text={word} /></span>}
      </button>;
    })}
  </span>;
}

/** What a pool holds, in words: "2 Red mana, 1 Green mana". */
export function poolWords(pool: PlayManaPool): string {
  return slots(pool).filter((slot) => !amountIsZero(slot.total)).map(slotTitle).join(', ');
}

/** Whether a pool holds any mana. */
export function poolHeld(pool: PlayManaPool | undefined): boolean {
  return !!pool && slots(pool).some((slot) => !amountIsZero(slot.total));
}
