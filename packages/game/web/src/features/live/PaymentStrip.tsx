import { useEffect, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { decodeHandles, PlayArrow, PlayManaChips, PlayManaReserve, PlayManaSymbol, PlayManaText, spokenMana, usePlay, type PlayCard, TableAction, TableActions, type PlayManaPool } from '@multiverse/game-ui';
import { anyManaText, hybridToken, openSymbols, type PayShape } from '../../decisions/payment.ts';
import { costSymbols, costText, partKey, partSymbol } from '../../mana/cost.ts';
import { partWords } from '../../presentation/live-mana.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { LivePayment, PayStep } from './use-live-payment.ts';
import styles from './PaymentStrip.module.css';

interface CostProps {
  shape: PayShape;
  payment: Pick<LivePayment, 'symbols' | 'links' | 'handed' | 'reserveMana' | 'takeReserve'>;
  pool: PlayManaPool | undefined;
  /** What the cost still takes once its mana is paid, in core's words: "Sacrifice an artifact". */
  then?: string | null | undefined;
}

/** Pointing at a symbol lights the cards and reserve mana that pay it;
 * pointing at a card lights its symbol, or the source whose cost it pays. */
function usePartners(links: LivePayment['links'], shown: readonly string[]) {
  const { light } = usePlay();
  const root = useRef<HTMLSpanElement>(null);
  const [at, setAt] = useState<string | null>(null), [slot, setSlot] = useState('');
  useEffect(() => {
    const owner = root.current!.ownerDocument;
    const point = (e: Event) => setSlot((e.target as Element | null)?.closest?.<HTMLElement>('[data-play-slot]')?.dataset.playIds ?? '');
    owner.addEventListener('pointerover', point);
    owner.addEventListener('focusin', point);
    return () => { owner.removeEventListener('pointerover', point); owner.removeEventListener('focusin', point); };
  }, []);
  // A symbol paid while it was pointed at is gone, and lights nothing.
  const pointed = at !== null && shown.includes(at) ? at : null, ids = decodeHandles(slot);
  const paying = links.filter((link) => pointed !== null ? link.part === pointed : ids.includes(link.card ?? ''));
  const cards = pointed !== null ? paying.flatMap((link) => link.card ?? [])
    : links.flatMap((link) => link.card && link.source && (ids.includes(link.card) || ids.includes(link.source)) ? [link.card, link.source] : []);
  const lights = JSON.stringify([...new Set(cards)]);
  useEffect(() => lights === '[]' ? undefined : light(JSON.parse(lights) as string[]), [lights, light]);
  return { root, setAt, part: (part: string) => pointed === null && paying.some((link) => link.part === part),
    reserve: (key: string) => pointed !== null && paying.some((link) => link.reserve === key) };
}

interface StackCostProps extends CostProps {
  entry: View['stack'][number] | undefined;
  view: View;
  cardAt: (id: string) => PlayCard | undefined;
  makers: ReadonlyMap<string, string> | undefined;
}

/** CR 601.2f, 602.2b: a locked change keeps its full amount even when
 * the final cost hits a floor. Only spells have printed mana symbols. */
function StackPaymentCost({ entry, view, cardAt, makers, ...cost }: StackCostProps) {
  const changes = entry?.cost_changes?.map(({ source, gone, label }) => {
    const name = source ? makers?.get(source) ?? (gone ? undefined : cardAt(source)?.face.name) : undefined;
    return `${label} from ${name ?? (gone ? 'former source' : 'source')}`;
  }) ?? [];
  const spell = entry?.spell ? entry : undefined;
  return <PaymentCost {...cost} spell={spell} changes={changes} tax={BigInt(entry?.tax ?? 0)}
    base={spell && view.objects.find(o => o.handle === spell.spell)?.characteristics}
    printed={entry?.spell ? cardAt(entry.spell)?.face.manaCost : null} />;
}

/** A source's own cost, in the place of the payment's: what is owed for it, and what it then adds. */
function StepCost({ step: { name, cost, makes, asks }, root }: { step: PayStep; root: RefObject<HTMLSpanElement | null> }) {
  const owed = asks ? [] : costSymbols(cost), many = makes.length > 3 && makes.every((color) => color === makes[0]), adds = makes.map((color) => `{${color}}`).join('');
  return <>
    <span className={styles.cost} ref={root} role="group" aria-label={spokenMana(asks ? adds ? `Adds ${adds}` : name : `${name} costs ${costText(cost)}${adds && `, adds ${adds}`}`)}>
      {!asks && <span className={styles.owed}>{owed.map(({ part, at, symbol }, i) => <span key={`${partKey(part)}${at}`} className={styles.symbol} data-next={!i || undefined}><PlayManaSymbol symbol={symbol} /></span>)}</span>}
      {adds && <><PlayArrow />{(many ? makes.slice(0, 1) : makes).map((color, i) => <PlayManaSymbol key={i} symbol={color} />)}{many && <span>×{makes.length}</span>}</>}
    </span>
    <span role="status" className={styles.hidden}>{asks ?? spokenMana(`${costText(cost)} left to pay for ${name}`)}</span>
  </>;
}

/** The cost as the player pays it: only the symbols still owed, the one paid
 * next ringed, and each a button that makes it the next. The reserve follows.
 * A source that waits for its own cost asks for that here instead. */
function PaymentCost({ shape, payment, pool, then, spell, base, printed, tax = 0n, changes = [] }: CostProps & {
  spell?: View['stack'][number] | undefined;
  base?: View['objects'][number]['characteristics'] | undefined;
  printed?: string | null | undefined;
  tax?: bigint;
  changes?: readonly string[];
}) {
  const { symbols: { owed, remaining, open, paid, tapped, step, next, chosen, choose, status, byHand }, links, handed, reserveMana, takeReserve } = payment;
  const lit = usePartners(links, paid || step ? [] : costSymbols(remaining ?? shape.cost).map(({ part }) => partKey(part)));
  const reserve = handed ? <PlayManaReserve mana={reserveMana.map((mana) => ({ ...mana, lit: lit.reserve(mana.key) }))} label="Your mana reserve" onUse={takeReserve} />
    : <PlayManaChips pool={pool} owner="You" />;
  if (step) return <><StepCost step={step} root={lit.root} />{reserve}</>;
  // CR 609.4b: mana of any kind pays; the symbols shown are those still owed.
  const anyKind = anyManaText(shape), left = remaining ?? shape.cost, total = owed ?? shape.cost;
  // The life this payment will still take, as core counts it (CR 119.4).
  const life = shape.life && shape.life !== '0' ? shape.life : null;
  // CR 118.9d: the route replaces all printed symbols, including X and hybrid.
  const route = spell?.base_cost;
  const manaText = route ? costText(route) : printed;
  const symbols = manaText?.match(/[^{}]+(?=})/g) ?? (!route && base ? [
    ...Array.from({ length: base.mana_cost_x ?? 0 }, () => 'X'),
    ...costSymbols(base.mana_cost).map(({ symbol }) => symbol).filter((symbol) => symbol !== '0'), ...(base.hybrid_mana ?? []).map(hybridToken),
  ] : []);
  // The whole cost, taps' share (CR 702.51a, 702.126a) included. Tax is already in its generic amount.
  const taps = BigInt(tapped.filter(({ pay }) => pay?.symbol === 'generic').length), whole = openSymbols(total, open);
  const generic = BigInt(whole.find(({ part, at }) => part === 'generic' && !at)?.symbol ?? 0) + taps;
  const colors = [...whole.filter(({ part, at }) => part !== 'generic' || at).map(({ symbol }) => symbol),
    ...tapped.flatMap(({ pay }) => pay && pay.symbol !== 'generic' ? [partSymbol(pay.symbol, '1')] : [])], colored = colors.length;
  // A chosen alternative cost (evoke) is the route itself.
  const hasChosenCosts = !!spell?.declared?.some(({ instead }) => !instead);
  const reasons = tax > 0n ? [...changes, `+${tax} tax`] : changes;
  // The last reasons in words alone run on into the arrow, as one text.
  const words = reasons.findLastIndex((text) => text.includes('{')) + 1;
  // Nothing changed the price: one price, no arrow.
  const same = !reasons.length && [...symbols].sort().join() === [...generic > 0n || !colored ? [String(generic)] : [], ...colors].sort().join();
  const showPrinted = symbols.length > 0 && !same && (!!spell?.hybrid_colors?.length && !open.length || !route && !!base?.mana_cost_x || reasons.length > 0 || hasChosenCosts);
  const shown = paid ? [] : openSymbols(left, open), textOf = (symbols: typeof shown) => symbols.map(({ symbol }) => `{${symbol}}`).join('');
  const owes = spokenMana(textOf(openSymbols(left, open)));
  // Spoken, never the braces: "3 generic, black, −2 generic from Price of Fame, 1 generic, black".
  const after = then && `then ${then[0]!.toLowerCase()}${then.slice(1)}`;
  const description = spokenMana([showPrinted && symbols.map(s => `{${s}}`).join(''), ...reasons, textOf(whole), anyKind,
    life && `${life} life`, after, status ?? `${owes} remaining`].filter(Boolean).join(', '));
  return <>
    <span className={styles.cost} ref={lit.root} role="group" aria-label={description}>
      {showPrinted && symbols.map((symbol, i) => <PlayManaSymbol key={i} symbol={symbol} />)}
      {reasons.slice(0, words).map((text, i) => <PlayManaText key={i} text={text} />)}
      {(showPrinted || reasons.length > 0) && <span>{reasons.slice(words).join('')}<PlayArrow /></span>}
      {/* The whole cost keeps its room, so nothing beside it moves as it is paid. */}
      <span className={styles.owed} style={{ '--symbols': colored + (generic > 0n || !colored ? 1 : 0) } as CSSProperties}>
        {shown.map(({ part, at, symbol }) => {
          const key = partKey(part), words = symbol.includes('/') ? spokenMana(`{${symbol}}`) : partWords(part, symbol), pick = choose(part, at);
          const now = !!next && partKey(next.part) === key && next.at === at;
          const point = { onPointerEnter: () => lit.setAt(key), onPointerLeave: () => lit.setAt(null) };
          const state = { 'data-next': now || undefined, 'data-lit': lit.part(key) || undefined };
          return handed ? <button key={`${key}${at}`} type="button" className={styles.symbol} {...state} {...point} onFocus={() => lit.setAt(key)} onBlur={() => lit.setAt(null)}
            aria-label={`Pay ${words} next`} title={`Pay ${words} next`} aria-current={now ? 'step' : undefined} aria-pressed={now && chosen} aria-disabled={!pick || undefined}
            onMouseDown={(e) => e.preventDefault()} onClick={() => pick?.()}><PlayManaSymbol symbol={symbol} /></button>
            : <span key={`${key}${at}`} className={styles.symbol} {...state} {...point}><PlayManaSymbol symbol={symbol} /></span>;
        })}
        {paid && <span className={styles.paid} aria-hidden="true">Paid</span>}
      </span>
      {life && <span className={styles.life}>· {life} life</span>}
      {anyKind && <span className={styles.note}><PlayManaText text={anyKind} /></span>}
      {after && <span className={styles.note}><PlayManaText text={after} /></span>}
    </span>
    <span role="status" className={styles.hidden}>{byHand && (paid ? 'Paid' : status !== 'checking' && `${owes} left to pay`)}</span>
    {reserve}
  </>;
}

/** The strip's two zones: the spell on the left, and on the right the same
 * buttons from the first frame on, each disabled until it applies (Undo is
 * an icon, so the name keeps its room). It hugs them as the bar does. */
export function PaymentStrip({ name, prompt, cancelLabel, label, clearable, pay, auto, undo, cancel, busy, alert, insufficient, waterbend, alternative, proceed, redeclare, retry, ...cost }: StackCostProps & {
  insufficient: boolean;
  /** CR 701.67b: how much of a waterbend cost taps can still pay. */
  waterbend: number | null;
  name: string; prompt: string; cancelLabel: string | null | undefined; clearable: boolean;
  /** Pay and what it does besides: side effects, creatures tapped. */
  label: string;
  pay: (() => void) | null; auto: (() => void) | null; undo: (() => void) | null;
  cancel: () => void; busy: boolean; alert: string | null;
  /** The spell's alternative way to pay, such as Waterbend: its own slot for the whole payment. */
  alternative: string | null;
  /** Sends the staged sources first: Continue, or the alternative. */
  proceed: { label: string; onSelect: () => void; disabled?: boolean } | null;
  /** An attack or block core counts no mana for yet: goes back to choosing it. */
  redeclare: { label: string; onSelect: () => void } | null;
  /** Reads core's judgement again after a failed read. */
  retry: (() => void) | null;
}) {
  // Without an alternative, Continue and Pay never apply together, so
  // Continue stands in Pay's place; with one, Continue is the alternative's.
  const continues = !alternative && proceed;
  const { step } = cost.payment.symbols, spell = cost.entry?.spell && cost.cardAt(cost.entry.spell)?.face.name;
  const asked = step?.asks ?? `Pay for ${step?.name}`;
  return <TableActions className={styles.strip} label={step ? asked : spokenMana(prompt)} busy={busy} backdrop>
    <div className={styles.info} data-zone="l">
      {step ? <span className={styles.step} key={`${step.source}${step.asks ?? ''}`}><small>{step.outer || spell ? `For ${step.outer ?? spell}` : name}</small><b>{asked}</b></span>
        : <b title={spokenMana(prompt)}><PlayManaText text={name} /></b>}
      <StackPaymentCost {...cost} />
    </div>
    {waterbend !== null && <span><PlayManaText text={`Tap for up to {${waterbend}}`} /></span>}
    {insufficient && <span role="status">Insufficient mana</span>}
    {alert && <span role="alert">{alert}</span>}
    {retry && <TableAction tone="quiet" disabled={busy} onClick={retry} title="Payment check failed">Retry</TableAction>}
    <div className={styles.actions} data-zone="r">
      {alternative && proceed && <TableAction disabled={busy || proceed.disabled} onClick={proceed.onSelect}>{proceed.label}</TableAction>}
      {continues ? <TableAction disabled={busy || continues.disabled} onClick={continues.onSelect} className={styles.next}>{continues.label}</TableAction>
        : <TableAction tone="go" disabled={busy || !pay} onClick={pay ?? undefined} aria-label={label} title={label}
          keys={['Space']} keysIdle={!pay}><span>{label}</span></TableAction>}
      <TableAction disabled={busy || !auto} onClick={auto ?? undefined}>Auto</TableAction>
      <TableAction className={styles.icon} disabled={busy || !undo} onClick={undo ?? undefined} aria-label="Undo" title="Undo · Esc" aria-keyshortcuts="Escape Control+Z Meta+Z">
        <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M9 14 4 9l5-5" /><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11" /></svg>
      </TableAction>
      {redeclare && <TableAction disabled={busy} onClick={redeclare.onSelect}>{redeclare.label}</TableAction>}
      <TableAction disabled={busy || !cancelLabel && !clearable} onClick={cancel}>{cancelLabel ?? 'Clear'}</TableAction>
    </div>
  </TableActions>;
}
