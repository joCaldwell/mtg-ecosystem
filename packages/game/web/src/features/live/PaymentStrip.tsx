import { PlayManaChips, PlayCostPip, PlayManaText, spokenMana, type PlayCard, TableAction, TableActions, type PlayManaColor, type PlayManaPool } from '@multiverse/game-ui';
import { costText, costWithTaps, hybridToken, onOwedSymbols, type PayShape, type PaymentProgress, type Production } from '../../decisions/payment.ts';
import type { View } from '../../presentation/live-printings.ts';
import styles from './PaymentStrip.module.css';

/** Core's progress on the staged plan; null until its first answer. */
type Preview = PaymentProgress | null;
interface CostProps {
  shape: PayShape;
  paid: Preview;
  committed: Preview;
  projected: Preview;
  /** Core's staged convoke or improvise taps, each with the symbol core
   * assigned: paid, not a reduction. */
  tapped?: Extract<PayShape['step'], { step: 'produce' }>['tapped'];
}

const due = (p: PaymentProgress) => BigInt(p.remaining.generic);
/** A numeric pip can be partly paid, or paid by several colours; its first
 * `tapped` units are paid by taps. */
function genericPip(amount: bigint, offset: bigint, committed: Preview, projected: Preview, tapped = 0n) {
  if (!amount) return null;
  let start = tapped - offset;
  const fill: { color: PlayManaColor; percent: number }[] = tapped ? [{ color: 'C', percent: Number(tapped * 10000n / amount) / 100 }] : [];
  for (const { color, amount: paid } of committed?.generic ?? []) {
    const end = start + BigInt(paid);
    const covered = (end < amount ? end : amount) - (start > 0n ? start : 0n);
    const percent = Number(covered * 10000n / amount) / 100, same = fill.find(f => f.color === color);
    if (covered > 0n) { if (same) same.percent += percent; else fill.push({ color, percent }); }
    start = end;
  }
  const advised = committed && projected && due(committed) > due(projected) && start < amount && start + due(committed) - due(projected) > 0n;
  return <PlayCostPip symbol={String(amount)} fill={fill} dotted={!!advised} />;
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

/** Tax is already in the host's generic amount, so split it out exactly once. */
export function PaymentCost({ shape, paid, committed, projected, spell, base, printed, tax = 0n, changes = [], tapped = [] }: CostProps & {
  spell?: View['stack'][number] | undefined;
  base?: View['objects'][number]['characteristics'] | undefined;
  printed?: string | null | undefined;
  tax?: bigint;
  changes?: readonly string[];
}) {
  // CR 609.4b: mana of any kind pays; the symbols shown are those still owed.
  const owed = shape.tap_cost ?? shape.cost;
  const onPips = (p: Preview) => p && shape.tap_cost ? onOwedSymbols(shape.cost, shape.tap_cost, p) : p;
  const made = onPips(committed), next = onPips(projected);
  // {C} stays owed under "any color", so only its absence tells "any type".
  const anyKind = shape.tap_cost ? `Any ${owed.colored.includes('C') && !shape.cost.colored.includes('C') ? 'type' : 'color'} can pay` : null;
  const total = BigInt(owed.generic);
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
  // The full cost stays put: what taps paid shows bright in its place.
  const full = costWithTaps(owed, tapped, symbols);
  // Taps pay the generic due, tax included, the base pip first.
  const all = total + full.generic, taxDue = tax < all ? tax : all, generic = all - taxDue, baseTaps = full.generic < generic ? full.generic : generic;
  const tapText = [...full.colored.filter(c => c.at === null).map(c => `{${c.color}}`), full.generic > 0n && `{${full.generic}}`].filter(Boolean).join(', ');
  // Core lists a chosen alternative cost (evoke) as a chosen cost too: it is the route itself unless the mana differs.
  const hasChosenCosts = !!spell?.selected_additional_costs?.length && !(route && generic === BigInt(route.generic) && full.colored.length === route.colored.length);
  const showPrinted = symbols.length > 0 && (!!spell?.hybrid_colors?.length || !route && !!base?.mana_cost_x || changes.length > 0 || hasChosenCosts);
  const remaining = paid && [due(paid) > 0n && (anyKind ? `${due(paid)} mana` : `{${due(paid)}}`), ...paid.remaining.colored.map(c => `{${c}}`), paid.funding && costText(paid.funding)].filter(Boolean).join(', ');
  // Spoken, never the braces: "3 generic, black, −2 generic from Price of Fame, 1 generic, black".
  const description = spokenMana([showPrinted && symbols.map(s => `{${s}}`).join(''), ...changes, costText(owed), anyKind, tax > 0n && `includes ${tax} tax`, tapText && `${tapText} tapped`,
    life && `${life} life`, !paid ? 'checking' : paid.covered ? !committed?.covered ? 'covered by advice' : 'covered' : `${remaining} remaining`].filter(Boolean).join(', '));
  return <span className={styles.cost} role="img" aria-label={description}>
    {showPrinted && symbols.map((symbol, i) => <PlayCostPip key={i} symbol={symbol} />)}
    {changes.map((text, i) => <PlayManaText key={i} text={text} />)}
    {(showPrinted || changes.length > 0) && '→'}
    {genericPip(generic, 0n, made, next, baseTaps)}
    {full.colored.map(({ color, at }, i) => <PlayCostPip key={i} symbol={color}
      fill={at === null || made?.colored[at] ? [{ color, percent: 100 }] : []}
      dotted={at !== null && !made?.colored[at] && !!next?.colored[at]} />)}
    {life && <span className={styles.life}>· {life} life</span>}
    {tax > 0n && <><span className={styles.tax}>+{String(tax)} tax</span>{genericPip(taxDue, generic - baseTaps, made, next, full.generic - baseTaps)}</>}
    {anyKind && <span className={styles.note}>{anyKind}</span>}
  </span>;
}

/** The strip's two zones: the spell on the left, and on the right the same
 * buttons from the first frame on, each disabled until it applies (Undo is
 * an icon, so the name keeps its room). It hugs them as the bar does. */
export function PaymentStrip({ name, prompt, cancelLabel, plan, pool, pay, auto, undo, cancel, busy, alert, insufficient, alternative, proceed, retry, ...cost }: StackCostProps & {
  insufficient: boolean;
  name: string; prompt: string; cancelLabel: string | null | undefined; plan: readonly Production[]; pool: PlayManaPool | undefined;
  pay: (() => void) | null; auto: (() => void) | null; undo: (() => void) | null;
  cancel: () => void; busy: boolean; alert: string | null;
  /** The spell's alternative way to pay, such as Convoke: its own slot for the whole payment. */
  alternative: string | null;
  /** Sends the staged sources first: Continue, or the alternative. */
  proceed: { label: string; onSelect: () => void; disabled?: boolean } | null;
  /** Reads core's judgement again after a failed read. */
  retry: (() => void) | null;
}) {
  const effects = plan.map(p => p.effect).filter(Boolean).join(', ');
  const label = effects ? `Pay · ${effects}` : 'Pay';
  // Without an alternative, Continue and Pay never apply together, so
  // Continue stands in Pay's place; with one, Continue is the alternative's.
  const continues = !alternative && proceed;
  return <TableActions className={styles.strip} label={spokenMana(prompt)} busy={busy} backdrop>
    <div className={styles.info} data-zone="l">
      <b title={spokenMana(prompt)}><PlayManaText text={name} /></b>
      <StackPaymentCost {...cost} />
      {cost.paid?.funding && <span>Needs {costText(cost.paid.funding)}</span>}
      <PlayManaChips pool={pool} owner="You" />
    </div>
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
      <TableAction disabled={busy || !cancelLabel && !plan.length} onClick={cancel}>{cancelLabel ?? 'Clear'}</TableAction>
    </div>
  </TableActions>;
}
