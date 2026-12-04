import { Fragment, useState, type CSSProperties } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import type { PlayCard, PlaySeat } from './play-model.ts';
import { PlayBadgeView, PlayCardView } from './PlayCard.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlaySeat.module.css';

/** Another player's seat: a strip with name, life, counters, commander
 * damage and designations, and, expanded, one lane of the permanents they
 * control. The whole seat is a drop target, `{ zone: seat.id }`; what a drop
 * means (an attack) is the host's. */
export function PlaySeatView({ seat, open, onToggle, groups, card, gap }: {
  seat: PlaySeat;
  open: boolean;
  onToggle: () => void;
  /** The seat's cards grouped into slots, as the table groups lanes. */
  groups: readonly { card: PlayCard; ids: string[] }[];
  /** The fitted card width and slot gap of the seat's lane. */
  card?: number | undefined;
  gap?: number | undefined;
}) {
  const { adapter } = usePlay();
  const drop = useDrop({ zone: seat.id }, false);
  const [editing, setEditing] = useState(false);
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  const out = Boolean(seat.out);
  const setLife = out ? undefined : adapter.setLife;
  const shown = [...seat.counters, ...seat.damage].filter((badge) => (badge.value ?? 0) !== 0);
  const active = seat.designations.filter((d) => d.active);
  const shift = gap === undefined ? 0 : Math.min(0, gap - 8);
  const lane = {
    ...(card ? { '--game-card-w': `${card}px`, '--game-peek': `max(1.5rem, ${card * 1.396 * .13}px)` } : {}),
    ...(shift < 0 ? { '--game-lane-shift': `${shift}px` } : {}),
  } as CSSProperties;
  return <section ref={drop.ref} className={styles.seat} aria-label={seat.name} data-play-seat={seat.id} data-play-keep=""
    data-open={open || undefined} data-out={out || undefined} {...drop.state} {...drop.handlers}>
    <header className={styles.head}>
      <div className={styles.line}>
        <button type="button" className={styles.toggle} aria-expanded={open} aria-label={`${open ? 'Collapse' : 'Expand'} ${seat.name}`}
          title={open ? 'Collapse' : 'Expand'} onClick={onToggle}><PlayIcon name="chevron" /></button>
        <span className={styles.name}>{seat.name}</span>
        {out && <span className={styles.out}>{seat.out}</span>}
        {(seat.attackers ?? 0) > 0 && <span className={styles.attackers} title={`${seat.attackers} attacking`}>
          <PlayIcon name="attack" />{seat.attackers}<span className={styles.hidden}> attacking</span>
        </span>}
        {groups.length > 0 && !open && <span className={styles.count} title={`${seat.cards.length} permanents`}>{seat.cards.length}</span>}
      </div>
      <div className={styles.line}>
        <div className={styles.life}>
          <button type="button" className={styles.step} aria-label={`${seat.name} loses one life`} disabled={!setLife}
            onClick={() => setLife?.(seat.life - 1, seat.id)}><PlayIcon name="minus" /></button>
          {editing && setLife ? <input className={styles.lifeInput} aria-label={`${seat.name} life total`} type="number" defaultValue={seat.life}
            ref={(el) => { el?.focus(); el?.select(); }}
            onBlur={(e) => { const n = Number(e.currentTarget.value); if (Number.isInteger(n) && n !== seat.life) setLife(n, seat.id); setEditing(false); }}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === 'Enter') e.currentTarget.blur();
              if (e.key === 'Escape') { e.preventDefault(); e.currentTarget.value = String(seat.life); e.currentTarget.blur(); }
            }} />
            : <button type="button" className={styles.lifeValue} aria-label={`${seat.name} life ${seat.life}. Set life`} disabled={!setLife}
              onClick={() => setEditing(true)}>{seat.life}</button>}
          <button type="button" className={styles.step} aria-label={`${seat.name} gains one life`} disabled={!setLife}
            onClick={() => setLife?.(seat.life + 1, seat.id)}><PlayIcon name="plus" /></button>
        </div>
        <div className={styles.chips} role="group" aria-label={`${seat.name}: counters`}>
          {shown.map((badge) => <PlayBadgeView key={badge.key} badge={badge} className={styles.chip} />)}
          {active.map((d) => <span key={d.key} className={styles.designation} title={d.label}>
            {d.icon && <PlayIcon name={d.icon} />}<span className={styles.hidden}>{d.label}</span>
          </span>)}
        </div>
        {!out && <button type="button" className={styles.more} aria-label={`${seat.name}: counters, commander damage and designations`}
          title="Counters" aria-haspopup="dialog" aria-expanded={panel !== null}
          onClick={(e) => setPanel(panel ? null : e.currentTarget)}><PlayIcon name="plus" /></button>}
      </div>
    </header>
    {open && <div className={styles.lane} role="group" aria-label={`${seat.name}: battlefield`} data-play-row=""
      data-overlap={shift < 0 || undefined} style={lane}>
      {groups.map(({ card: top, ids }) => <Fragment key={ids[0]}>
        <PlayCardView card={top} zone="battlefield" group={ids} />
      </Fragment>)}
    </div>}
    {panel && <PlayCounterPanel title={`${seat.name}: counters`} anchor={panel} rows={[...seat.counters, ...seat.damage]}
      onStep={adapter.adjustPlayer && ((key, delta) => adapter.adjustPlayer!(key, delta, seat.id))}
      toggles={seat.designations.map((d) => ({ key: d.key, label: d.short, icon: d.icon, active: d.active }))}
      onToggle={adapter.toggleDesignation && ((key) => adapter.toggleDesignation!(key, seat.id))}
      onClose={() => setPanel(null)} />}
  </section>;
}
