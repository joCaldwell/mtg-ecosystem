import { PlayManaChips, PlayManaSymbol, TableAction, TableActions, type PlayManaPool } from '@multiverse/game-ui';
import { costText, type PayShape, type preview, type Production } from '../../decisions/payment.ts';
import styles from './PaymentStrip.module.css';

export function PaymentStrip({ name, shape, paid, committed, plan, adjustment, pool, pay, auto, undo, cancel, busy, alert, verb }: {
  name: string; shape: PayShape; paid: ReturnType<typeof preview>; committed: ReturnType<typeof preview> | null; plan: readonly Production[];
  adjustment: string; pool: PlayManaPool | undefined;
  pay: (() => void) | null; auto: (() => void) | null; undo: (() => void) | null;
  cancel: () => void; busy: boolean; alert: string | null; verb: 'Pay' | 'Activate' | 'Finish';
}) {
  const effects = plan.map(p => p.effect).filter(Boolean).join(', ');
  const remaining = [paid.due > 0n && `${paid.due} generic`, ...paid.missing, paid.funding && costText(paid.funding)].filter(Boolean).join(', ');
  const label = effects ? `${verb} · ${effects}` : verb;
  return <TableActions className={styles.strip} label="Pay mana" busy={busy}>
    <div className={styles.info}>
      <b title={name}>{name}</b>
      <span className={styles.cost} role="img" aria-label={`${costText(shape.cost)}, ${paid.covered ? committed ? 'covered by advice' : 'covered' : `${remaining} remaining`}`}>
        {BigInt(shape.cost.generic) > 8n ? <span>{BigInt(shape.cost.generic) - (committed ?? paid).due + ''}/{shape.cost.generic}</span> : <>
          {paid.generic.map((color, i) => <PlayManaSymbol key={i} color={color} open={!!committed && i >= committed.generic.length} />)}
          {Array.from({ length: Number(paid.due) }, (_, i) => <i key={i} />)}
        </>}
        {paid.colored.map(({ color, open }, i) => <PlayManaSymbol key={i} color={color} open={committed?.colored[i]?.open ?? open} />)}
      </span>
      {adjustment}
      {paid.funding && <span>Needs {costText(paid.funding)}</span>}
      <PlayManaChips pool={pool} owner="You" />
    </div>
    {alert && <span role="alert">{alert}</span>}
    <TableAction tone="go" disabled={busy || !pay} onClick={pay ?? undefined} aria-label={label} title={label}
      keys={pay && paid.covered ? ['Space'] : undefined}><span>{label}</span></TableAction>
    <TableAction disabled={busy || !auto} onClick={auto ?? undefined}>Auto</TableAction>
    <TableAction disabled={busy || !undo} onClick={undo ?? undefined} aria-keyshortcuts="Control+Z Meta+Z">Undo</TableAction>
    <TableAction disabled={busy} onClick={cancel} aria-keyshortcuts="Escape">Cancel</TableAction>
  </TableActions>;
}
