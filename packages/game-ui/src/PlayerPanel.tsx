import { useState } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import type { PlayPlayer, PlayZone } from './play-model.ts';
import { PlayBadgeView, PlayCardView } from './PlayCard.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayerPanel.module.css';

/** Life, the player counters that are not zero, active designations, a "+"
 * that opens every counter and designation, and small zones such as the
 * command zone. Controls the host does not offer stay visible, disabled. */
export function PlayerPanel({ player }: { player: PlayPlayer }) {
  const { adapter } = usePlay();
  const [editing, setEditing] = useState(false);
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  const setLife = adapter.setLife;
  const counters = player.counters.filter((badge) => (badge.value ?? 0) !== 0);
  const active = player.designations.filter((d) => d.active);
  return <section className={styles.panel} aria-label={`${player.name}: player`} data-play-keep="">
    <div className={styles.vitals}>
      <span className={styles.name}>{player.name}</span>
      <div className={styles.lifeRow}>
        <button type="button" className={styles.lifeStep} aria-label="Lose one life" disabled={!setLife}
          onClick={() => setLife?.(player.life - 1)}><PlayIcon name="minus" /></button>
        {editing && setLife ? <input className={styles.lifeInput} aria-label="Life total" type="number" defaultValue={player.life}
          ref={(el) => { el?.focus(); el?.select(); }}
          onBlur={(e) => { const n = Number(e.currentTarget.value); if (Number.isInteger(n) && n !== player.life) setLife(n); setEditing(false); }}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter') e.currentTarget.blur();
            if (e.key === 'Escape') { e.preventDefault(); e.currentTarget.value = String(player.life); e.currentTarget.blur(); }
          }} />
          : <button type="button" className={styles.lifeValue} aria-label={`Life ${player.life}. Set life`} disabled={!setLife}
            onClick={() => setEditing(true)}>{player.life}</button>}
        <button type="button" className={styles.lifeStep} aria-label="Gain one life" disabled={!setLife}
          onClick={() => setLife?.(player.life + 1)}><PlayIcon name="plus" /></button>
      </div>
      <div className={styles.chips} role="group" aria-label="Player counters">
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} focusable className={styles.counter}
          onAdjust={adapter.adjustPlayer && ((delta) => adapter.adjustPlayer!(badge.key, delta))} />)}
        {active.map((d) => <button key={d.key} type="button" className={styles.designation} aria-pressed="true" title={d.label}
          disabled={!adapter.toggleDesignation} onClick={() => adapter.toggleDesignation?.(d.key)}>
          {d.icon && <PlayIcon name={d.icon} />}<span>{d.short}</span>
        </button>)}
        <button type="button" className={styles.more} aria-label="Player counters and designations" aria-haspopup="dialog"
          aria-expanded={panel !== null} onClick={(e) => setPanel(panel ? null : e.currentTarget)}>
          <PlayIcon name="plus" />{counters.length || active.length ? null : <span>Counters</span>}
        </button>
      </div>
    </div>
    {player.zones.map((zone) => <ZoneView key={zone.id} zone={zone} />)}
    {panel && <PlayCounterPanel title={`${player.name}: counters`} anchor={panel} rows={player.counters}
      onStep={adapter.adjustPlayer && ((key, delta) => adapter.adjustPlayer!(key, delta))}
      toggles={player.designations.map((d) => ({ key: d.key, label: d.short, icon: d.icon, active: d.active }))}
      onToggle={adapter.toggleDesignation && ((key) => adapter.toggleDesignation!(key))}
      onClose={() => setPanel(null)} />}
  </section>;
}

function ZoneView({ zone }: { zone: PlayZone }) {
  const drop = useDrop({ zone: zone.id }, false);
  return <div ref={drop.ref} className={styles.zone} role="group" aria-label={zone.label} {...drop.state} {...drop.handlers}>
    <div className={styles.zoneCards}>
      {zone.cards.length ? zone.cards.map((card) => <PlayCardView key={card.id} card={card} zone={zone.id} size="mini" />)
        : <span className={styles.zoneEmpty} aria-hidden="true" />}
    </div>
    <span className={styles.zoneLabel} aria-hidden="true">{zone.label}</span>
  </div>;
}
