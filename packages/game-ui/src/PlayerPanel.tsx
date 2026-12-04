import { useState, type CSSProperties } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import { amountIsZero, type PlayPlayer, type PlayZone } from './play-model.ts';
import { PlayBadgeView, PlayCardView } from './PlayCard.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayerPanel.module.css';

/** Life, the player counters that are not zero, active designations, a "+"
 * that opens every counter and designation, and small zones such as the
 * command zone. Controls the host does not offer stay visible, disabled.
 * With `seat`, it is that seat's panel while its board is shown: edits name
 * the seat, and the panel takes its colour. */
export function PlayerPanel({ player, seat, tone }: { player: PlayPlayer; seat?: string | undefined; tone?: number | undefined }) {
  const { adapter } = usePlay();
  const [editing, setEditing] = useState(false);
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  // An exact string total is shown as given and never stepped.
  const setLife = typeof player.life === 'number' ? adapter.setLife : undefined;
  // Commander damage taken sits with the counters, stepped the same way.
  const rows = player.damage?.length ? [...player.counters, ...player.damage] : player.counters;
  const counters = rows.filter((badge) => !amountIsZero(badge.value));
  const active = player.designations.filter((d) => d.active);
  const incoming = player.incoming;
  const outcome = incoming && 'life' in incoming ? incoming : null, refused = incoming && 'refused' in incoming ? incoming.refused : null;
  const who = seat ? `${player.name} ` : '';
  // A shown seat, or the player the viewer plays as, takes its colour.
  const shade = seat ? tone ?? 1 : player.tone;
  // The host's offer of this player for its current choice, such as a target.
  const handle = seat ?? player.id;
  const candidate = handle ? adapter.candidate?.(handle) ?? null : null;
  return <section className={styles.panel} aria-label={`${player.name}: player`} data-play-keep="" data-seat={shade !== undefined ? '' : undefined}
    data-candidate={candidate ? '' : undefined}
    aria-current={player.active || undefined}
    style={shade !== undefined ? { '--game-seat': `var(--game-seat-${shade})` } as CSSProperties : undefined}>
    <div className={styles.vitals}>
      <span className={styles.name} data-active={player.active || undefined}>{player.name}</span>
      {candidate && handle && <button type="button" className={styles.choose} aria-pressed={candidate.picked ?? false}
        aria-label={`${candidate.label}: ${player.name}`} onClick={() => adapter.choose?.(handle)}>{candidate.label}</button>}
      <div className={styles.lifeRow}>
        <button type="button" className={styles.lifeStep} aria-label={seat ? `${who}loses one life` : 'Lose one life'} disabled={!setLife}
          onClick={() => setLife?.(Number(player.life) - 1, seat)}><PlayIcon name="minus" /></button>
        {editing && setLife ? <input className={styles.lifeInput} aria-label={`${who}Life total`} type="number" defaultValue={player.life}
          ref={(el) => { el?.focus(); el?.select(); }}
          onBlur={(e) => { const n = Number(e.currentTarget.value); if (Number.isInteger(n) && n !== player.life) setLife(n, seat); setEditing(false); }}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter') e.currentTarget.blur();
            if (e.key === 'Escape') { e.preventDefault(); e.currentTarget.value = String(player.life); e.currentTarget.blur(); }
          }} />
          : <button type="button" className={styles.lifeValue} aria-label={`${who}Life ${player.life}. Set life`} disabled={!setLife}
            onClick={() => setEditing(true)}>{player.life}</button>}
        <button type="button" className={styles.lifeStep} aria-label={seat ? `${who}gains one life` : 'Gain one life'} disabled={!setLife}
          onClick={() => setLife?.(Number(player.life) + 1, seat)}><PlayIcon name="plus" /></button>
      </div>
      {outcome && <span className={styles.after}>
        <span className={styles.outcome} title={`Combat damage: ${outcome.damage} to ${player.name}, leaving ${outcome.life} life`}>
          <span aria-hidden="true">→</span> {outcome.life} · {outcome.damage} damage
        </span>
        {outcome.commander.map((badge) => <span key={badge.key} className={styles.pending} title={badge.label}>
          +{badge.value} {badge.short}
        </span>)}
      </span>}
      {refused && <span className={styles.outcome} data-refused="" title={refused}>{refused}</span>}
      <div className={styles.chips} role="group" aria-label={`${who}Player counters`}>
        {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} focusable className={styles.counter}
          onAdjust={adapter.adjustPlayer && ((delta) => adapter.adjustPlayer!(badge.key, delta, seat))} />)}
        {active.map((d) => <button key={d.key} type="button" className={styles.designation} aria-pressed="true" title={d.label}
          disabled={!adapter.toggleDesignation} onClick={() => adapter.toggleDesignation?.(d.key, seat)}>
          {d.icon && <PlayIcon name={d.icon} />}<span>{d.short}</span>
        </button>)}
        <button type="button" className={styles.more} aria-label={`${who}Player counters and designations`} aria-haspopup="dialog"
          aria-expanded={panel !== null} onClick={(e) => setPanel(panel ? null : e.currentTarget)}>
          <PlayIcon name="plus" /><span>Counters</span>
        </button>
      </div>
    </div>
    {player.zones.map((zone) => <ZoneView key={zone.id} zone={zone} />)}
    {panel && <PlayCounterPanel title={`${player.name}: counters`} anchor={panel} rows={rows}
      onStep={adapter.adjustPlayer && ((key, delta) => adapter.adjustPlayer!(key, delta, seat))}
      toggles={player.designations.map((d) => ({ key: d.key, label: d.short, icon: d.icon, active: d.active }))}
      onToggle={adapter.toggleDesignation && ((key) => adapter.toggleDesignation!(key, seat))}
      onClose={() => setPanel(null)} />}
  </section>;
}

function ZoneView({ zone }: { zone: PlayZone }) {
  const drop = useDrop({ zone: zone.id }, false);
  const empty = zone.cards.length === 0;
  return <div ref={drop.ref} className={styles.zone} role="group" aria-label={zone.label} data-empty={empty || undefined}
    {...drop.state} {...drop.handlers}>
    {!empty && <div className={styles.zoneCards}>
      {zone.cards.map((card) => <PlayCardView key={card.id} card={card} zone={zone.id} size="mini" />)}
    </div>}
    <span className={styles.zoneLabel} aria-hidden="true">{zone.label}</span>
  </div>;
}
