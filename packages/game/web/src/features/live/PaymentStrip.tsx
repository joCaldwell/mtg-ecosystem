import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { decodeHandles, PlayArrow, PlayManaChips, PlayManaReserve, PlayManaSymbol, PlayManaText, spokenMana, usePlay, type PlayCard, TableAction, TableActions, type PlayManaPool } from '@multiverse/game-ui';
import { anyManaText, costText, hybridToken, partSymbol, type CostPart, type PayShape } from '../../decisions/payment.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { LivePayment } from './use-live-payment.ts';
import styles from './PaymentStrip.module.css';

interface CostProps {
  shape: PayShape;
  payment: Pick<LivePayment, 'symbols' | 'links' | 'handed' | 'reserveMana' | 'takeReserve'>;
  pool: PlayManaPool | undefined;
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

/** The cost as the player pays it: only the symbols still owed, the one paid
 * next ringed, and each a button that makes it the next. The reserve and a
 * source waiting on its own cost follow. */
export function PaymentCost({ shape, payment, pool, spell, base, printed, tax = 0n, changes = [] }: CostProps & {
  spell?: View['stack'][number] | undefined;
  base?: View['objects'][number]['characteristics'] | undefined;
  printed?: string | null | undefined;
  tax?: bigint;
  changes?: readonly string[];
}) {
  const { symbols: { owed, remaining, paid, tapped, funding, next, chosen, choose, status, byHand }, links, handed, reserveMana, takeReserve } = payment;
  // CR 609.4b: mana of any kind pays; the symbols shown are those still owed.
  const anyKind = anyManaText(shape), left = remaining ?? shape.cost, total = owed ?? shape.cost;
  // The life this payment will still take, as core counts it (CR 119.4).
  const life = shape.life && shape.life !== '0' ? shape.life : null;
  // CR 118.9d: the route replaces all printed symbols, including X and hybrid.
  const route = spell?.base_cost;
  const manaText = route ? costText(route) : printed;
  const symbols = manaText?.match(/[^{}]+(?=})/g) ?? (!route && base ? [
    ...Array.from({ length: base.mana_cost_x ?? 0 }, () => 'X'),
    ...(base.mana_cost.generic === '0' ? [] : [base.mana_cost.generic]),
    ...base.mana_cost.colored, ...(base.hybrid_mana ?? []).map(hybridToken),
  ] : []);
  // The whole cost, taps' share (CR 702.51a, 702.126a) included. Tax is already in its generic amount.
  const generic = BigInt(total.generic) + BigInt(tapped.filter(({ pay }) => pay?.symbol === 'generic').length);
  const colored = total.colored.length + tapped.filter(({ pay }) => pay && pay.symbol !== 'generic').length;
  // A chosen alternative cost (evoke) is the route itself.
  const hasChosenCosts = !!spell?.declared?.some(({ instead }) => !instead);
  const reasons = tax > 0n ? [...changes, `+${tax} tax`] : changes;
  // The last reasons in words alone run on into the arrow, as one text.
  const words = reasons.findLastIndex((text) => text.includes('{')) + 1;
  const showPrinted = symbols.length > 0 && (!!spell?.hybrid_colors?.length || !route && !!base?.mana_cost_x || reasons.length > 0 || hasChosenCosts);
  const parts: { part: CostPart; at: number; symbol: string }[] = [...left.generic === '0' && left.colored.length ? [] : [{ part: 'generic' as const, at: 0, symbol: left.generic }],
    ...left.colored.map((color, i) => ({ part: { color }, at: left.colored.slice(0, i).filter((c) => c === color).length, symbol: color }))];
  const shown = paid ? [] : parts, lit = usePartners(links, shown.map(({ part }) => partSymbol(part, 'generic')));
  const owes = spokenMana(costText(left));
  // Spoken, never the braces: "3 generic, black, −2 generic from Price of Fame, 1 generic, black".
  const description = spokenMana([showPrinted && symbols.map(s => `{${s}}`).join(''), ...reasons, costText(total), anyKind,
    life && `${life} life`, status ?? `${owes} remaining`].filter(Boolean).join(', '));
  return <>
    <span className={styles.cost} ref={lit.root} role="group" aria-label={description}>
      {showPrinted && symbols.map((symbol, i) => <PlayManaSymbol key={i} symbol={symbol} />)}
      {reasons.slice(0, words).map((text, i) => <PlayManaText key={i} text={text} />)}
      {(showPrinted || reasons.length > 0) && <span>{reasons.slice(words).join('')}<PlayArrow /></span>}
      {/* The whole cost keeps its room, so nothing beside it moves as it is paid. */}
      <span className={styles.owed} style={{ '--symbols': colored + (generic > 0n || !colored ? 1 : 0) } as CSSProperties}>
        {shown.map(({ part, at, symbol }) => {
          const key = partSymbol(part, 'generic'), words = part === 'generic' ? `${symbol} generic` : spokenMana(`{${symbol}}`), pick = choose(part, at);
          const now = !!next && partSymbol(next.part, 'generic') === key && next.at === at;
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
    </span>
    <span role="status" className={styles.hidden}>{byHand && (paid ? 'Paid' : status !== 'checking' && `${owes} left to pay`)}</span>
    {handed ? <PlayManaReserve mana={reserveMana.map((mana) => ({ ...mana, lit: lit.reserve(mana.key) }))} label="Your mana reserve" onUse={takeReserve} />
      : <PlayManaChips pool={pool} owner="You" />}
    {funding && <span className={styles.funding} data-next=""><PlayManaText text={`Needs ${funding}`} /></span>}
  </>;
}

/** The strip's two zones: the spell on the left, and on the right the same
 * buttons from the first frame on, each disabled until it applies (Undo is
 * an icon, so the name keeps its room). It hugs them as the bar does. */
export function PaymentStrip({ name, prompt, cancelLabel, label, clearable, pay, auto, undo, cancel, busy, alert, insufficient, waterbend, alternative, proceed, retry, ...cost }: StackCostProps & {
  insufficient: boolean;
  /** CR 701.67b: how much of a waterbend cost taps can still pay. */
  waterbend: number | null;
  name: string; prompt: string; cancelLabel: string | null | undefined; clearable: boolean;
  /** Pay and what it does besides: side effects, creatures tapped. */
  label: string;
  pay: (() => void) | null; auto: (() => void) | null; undo: (() => void) | null;
  cancel: () => void; busy: boolean; alert: string | null;
  /** The spell's alternative way to pay, such as Convoke: its own slot for the whole payment. */
  alternative: string | null;
  /** Sends the staged sources first: Continue, or the alternative. */
  proceed: { label: string; onSelect: () => void; disabled?: boolean } | null;
  /** Reads core's judgement again after a failed read. */
  retry: (() => void) | null;
}) {
  // Without an alternative, Continue and Pay never apply together, so
  // Continue stands in Pay's place; with one, Continue is the alternative's.
  const continues = !alternative && proceed;
  return <TableActions className={styles.strip} label={spokenMana(prompt)} busy={busy} backdrop>
    <div className={styles.info} data-zone="l">
      <b title={spokenMana(prompt)}><PlayManaText text={name} /></b>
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
      <TableAction disabled={busy || !cancelLabel && !clearable} onClick={cancel}>{cancelLabel ?? 'Clear'}</TableAction>
    </div>
  </TableActions>;
}
