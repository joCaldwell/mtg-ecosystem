import { PlayManaPoolView, PlayManaSymbol, TableAction, TableActions, type PlayManaPool } from '@multiverse/game-ui';
import { costText, type PayShape, type preview, type Production } from '../../decisions/payment.ts';
import styles from './PaymentStrip.module.css';

export function PaymentStrip({ name, shape, paid, plan, adjustment, pool, pay, auto, undo, cancel, busy, alert, finish }: {
  name: string; shape: PayShape; paid: ReturnType<typeof preview>; plan: readonly Production[];
  adjustment: string; pool: PlayManaPool | undefined;
  pay: (() => void) | null; auto: (() => void) | null; undo: (() => void) | null;
  cancel: () => void; busy: boolean; alert: string | null; finish: (() => void) | null;
}) {
  const effects = plan.map(p => p.effect).filter(Boolean).join(', ');
  const label = effects ? `Pay · ${effects}` : 'Pay';
  return <TableActions className={styles.strip} label="Pay mana" busy={busy}>
    <div className={styles.info}>
      <b title={name}>{name}</b>
      <span className={styles.cost} role="img" aria-label={`${costText(shape.cost)}, ${paid.covered ? 'covered' : `${paid.due} generic and ${paid.missing.join(' ')} remaining`}`}>
        {BigInt(shape.cost.generic) > 8n ? <span>{BigInt(shape.cost.generic) - paid.due + ''}/{shape.cost.generic}</span> : <>
          {paid.generic.map((color, i) => <PlayManaSymbol key={i} color={color} />)}
          {Array.from({ length: Number(paid.due) }, (_, i) => <i key={i} />)}
        </>}
        {paid.colored.map(({ color, open }, i) => <PlayManaSymbol key={i} color={color} open={open} />)}
      </span>
      {adjustment}
      {paid.funding && <span>Needs {costText(paid.funding)}</span>}
      {pool && <PlayManaPoolView className={styles.pool} label="Available mana" pool={pool} />}
    </div>
    {alert && <span role="alert">{alert}</span>}
    {finish && <TableAction disabled={busy} onClick={finish}>Finish</TableAction>}
    <TableAction tone="go" disabled={busy || !pay} onClick={pay ?? undefined} aria-label={label} title={label}
      keys={pay && !effects ? ['Space'] : undefined}><span>{label}</span></TableAction>
    <TableAction disabled={busy || !auto} onClick={auto ?? undefined}>Auto</TableAction>
    <TableAction disabled={busy || !undo} onClick={undo ?? undefined} aria-keyshortcuts="Control+Z Meta+Z">Undo</TableAction>
    <TableAction disabled={busy} onClick={cancel} aria-keyshortcuts="Escape">Cancel</TableAction>
  </TableActions>;
}
