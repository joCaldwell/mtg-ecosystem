import { useState } from 'react';
import { carriesPlay, readDrag, usePlay } from './play-context.ts';
import type { PlayPlayer } from './play-model.ts';
import { PlayBadgeView, PlayCardView } from './PlayCard.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayerPanel.module.css';

/** Life, always-visible player counters and designations, and the compact
 * command zone. */
export function PlayerPanel({ player }: { player: PlayPlayer }) {
  const { adapter, dragging } = usePlay();
  const accepts = (zone: string, ids: readonly string[]) => adapter.canDrop?.(ids, { zone }) ?? true;
  const [editing, setEditing] = useState(false);
  const [target, setTarget] = useState<string | null>(null);
  const setLife = adapter.setLife;
  return <section className={styles.panel} aria-label={`${player.name}: player`} data-play-keep="">
    <div className={styles.vitals}>
      <div className={styles.life}>
        <span className={styles.name}>{player.name}</span>
        <div className={styles.lifeRow}>
          {setLife && <button type="button" className={styles.lifeStep} aria-label="Lose one life" onClick={() => setLife(player.life - 1)}><PlayIcon name="minus" /></button>}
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
          {setLife && <button type="button" className={styles.lifeStep} aria-label="Gain one life" onClick={() => setLife(player.life + 1)}><PlayIcon name="plus" /></button>}
        </div>
      </div>
      <div className={styles.counters} role="group" aria-label="Player counters">
        {player.counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} focusable className={styles.counter}
          onAdjust={adapter.adjustPlayer && ((delta) => adapter.adjustPlayer!(badge.key, delta))} />)}
      </div>
      <div className={styles.designations}>
        {player.designations.map((d) => <button key={d.key} type="button" className={styles.designation} aria-pressed={d.active}
          disabled={!adapter.toggleDesignation} onClick={() => adapter.toggleDesignation?.(d.key)} title={d.label}>
          {d.icon && <PlayIcon name={d.icon} />}<span>{d.short}</span>
        </button>)}
      </div>
    </div>
    {player.zones.map((zone) => <div key={zone.id} className={styles.zone} role="group" aria-label={zone.label}
      data-target={target === zone.id || undefined}
      onDragOver={(e) => { if (carriesPlay(e.dataTransfer) && (!dragging || accepts(zone.id, dragging))) { e.preventDefault(); setTarget(zone.id); } }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setTarget(null); }}
      onDrop={(e) => { setTarget(null); const ids = readDrag(e.dataTransfer); if (ids.length && accepts(zone.id, ids)) { e.preventDefault(); adapter.move(ids, { zone: zone.id }); } }}>
      <span className={styles.zoneLabel}>{zone.label}</span>
      <div className={styles.zoneCards}>
        {zone.cards.length ? zone.cards.map((card) => <PlayCardView key={card.id} card={card} zone={zone.id} size="mini" />)
          : <span className={styles.zoneEmpty} aria-hidden="true" />}
      </div>
    </div>)}
  </section>;
}
