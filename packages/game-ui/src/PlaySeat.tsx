import { Fragment, useRef, useState, type CSSProperties } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import type { PlayCard, PlayMenuItem, PlaySeat } from './play-model.ts';
import { PlayBadgeView, PlayCardView } from './PlayCard.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import styles from './PlaySeat.module.css';

/** Another player's seat: a strip with name, life, counters, commander
 * damage and designations, and, expanded, one lane of the permanents they
 * control. The whole seat is a drop target, `{ zone: seat.id }`, taking a
 * dragged stack whole; what a drop means (an attack) is the host's. A seat
 * that left the game is a small pill that opens its final totals. */
export function PlaySeatView({ seat, open, onToggle, groups, card, gap, width, lit = false }: {
  seat: PlaySeat;
  open: boolean;
  onToggle: () => void;
  /** The seat's cards grouped into slots, as the table groups lanes. */
  groups: readonly { card: PlayCard; ids: string[] }[];
  /** The fitted card width and slot gap of the seat's lane. */
  card?: number | undefined;
  gap?: number | undefined;
  /** The seat's fitted width; the band shares out an overflowing row. */
  width?: number | undefined;
  /** A card attacking this seat is pointed at or focused. */
  lit?: boolean;
}) {
  const { adapter } = usePlay();
  const drop = useDrop({ zone: seat.id }, false, true);
  const [editing, setEditing] = useState(false);
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; element: HTMLElement } | null>(null);
  const opened = useRef<HTMLButtonElement>(null);
  const tone = { '--game-seat': `var(--game-seat-${seat.tone ?? 1})`, ...(width ? { inlineSize: `${width}px`, flex: 'none' } : {}) } as CSSProperties;
  if (seat.out) return <section className={styles.out} style={tone} aria-label={seat.out.label} data-play-seat={seat.id} data-out="">
    <button ref={opened} type="button" className={styles.pill} title={seat.out.label} aria-haspopup="dialog" aria-expanded={panel !== null}
      onClick={(e) => setPanel(panel ? null : e.currentTarget)}>{seat.out.short}</button>
    {panel && <PlayCounterPanel title={seat.out.label} anchor={panel} readOnly
      rows={[{ key: 'life', label: 'Life', short: 'Life', value: seat.life }, ...seat.counters, ...seat.damage]}
      onClose={() => setPanel(null)} />}
  </section>;
  const setLife = adapter.setLife;
  const shown = [...seat.counters, ...seat.damage].filter((badge) => (badge.value ?? 0) !== 0);
  const active = seat.designations.filter((d) => d.active);
  const shift = gap === undefined ? 0 : Math.min(0, gap - 8);
  const lane = {
    ...(card ? { '--game-card-w': `${card}px`, '--game-peek': `max(1.5rem, ${card * 1.396 * .13}px)` } : {}),
    ...(shift < 0 ? { '--game-lane-shift': `${shift}px` } : {}),
  } as CSSProperties;
  const attackers = seat.attackers ?? 0, incoming = seat.incoming;
  const outcome = incoming && 'life' in incoming ? incoming : null, refused = incoming && 'refused' in incoming ? incoming.refused : null;
  const add = adapter.addToSeat && (() => adapter.addToSeat!(seat.id));
  const menuItems: PlayMenuItem[] = [
    ...(adapter.seatMenu?.(seat.id) ?? []),
    { id: 'seat-counters', label: 'Counters and designations…', separated: Boolean(adapter.seatMenu?.(seat.id).length),
      onSelect: () => { if (opened.current) setPanel(opened.current); } },
  ];
  function openMenu(element: HTMLElement, x: number, y: number) { setPanel(null); setMenu({ x, y, element }); }
  return <section ref={drop.ref} className={styles.seat} style={tone} aria-label={seat.name} data-play-seat={seat.id} data-play-keep=""
    data-open={open || undefined} data-lit={lit || undefined} data-attacked={attackers > 0 || undefined} {...drop.state} {...drop.handlers}
    onContextMenu={(e) => {
      if ((e.target as HTMLElement).closest('[data-play-card]')) return;
      e.preventDefault();
      openMenu(e.currentTarget, e.clientX, e.clientY);
    }}>
    <header className={styles.head}>
      <div className={styles.top}>
        <button type="button" className={styles.toggle} aria-expanded={open} aria-label={`${open ? 'Collapse' : 'Expand'} ${seat.name}`}
          title={open ? 'Collapse' : 'Expand'} onClick={onToggle}><PlayIcon name="chevron" /></button>
        <span className={styles.name}>{seat.name}</span>
        {attackers > 0 && <span className={styles.hidden}>{attackers} attacking</span>}
        {groups.length > 0 && !open && <span className={styles.count} title={`${seat.cards.length} permanents`}>{seat.cards.length}</span>}
        {add && <button type="button" className={styles.add} aria-label={`Add a card or token for ${seat.name}`}
          title="Add a card or token" onClick={add}><PlayIcon name="token" /></button>}
      </div>
      <div className={styles.vitals}>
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
        {outcome && <span className={styles.after}>
          <span className={styles.outcome} title={`Combat damage: ${outcome.damage} to ${seat.name}, leaving ${outcome.life} life`}>
            <span aria-hidden="true">→</span> {outcome.life} · {outcome.damage} damage
          </span>
          {outcome.commander.map((badge) => <span key={badge.key} className={styles.pending} title={badge.label}>
            +{badge.value} {badge.short}
          </span>)}
        </span>}
        {refused && <span className={styles.after} data-refused=""><span className={styles.outcome} title={refused}>{refused}</span></span>}
        <div className={styles.chips} role="group" aria-label={`${seat.name}: counters`}>
          {shown.map((badge) => <PlayBadgeView key={badge.key} badge={badge} className={styles.chip} />)}
          {active.map((d) => <span key={d.key} className={styles.designation} title={d.label}>
            {d.icon && <PlayIcon name={d.icon} />}<span className={styles.hidden}>{d.label}</span>
          </span>)}
        </div>
        <button ref={opened} type="button" className={styles.more} aria-label={`${seat.name}: actions, counters and designations`}
          title="Actions" aria-haspopup="menu" aria-expanded={menu !== null || panel !== null}
          onClick={(e) => { if (panel || menu) { setPanel(null); setMenu(null); return; }
            const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.bottom + 4); }}>
          <PlayIcon name="more" />
        </button>
      </div>
    </header>
    {open && <div className={styles.lane} role="group" aria-label={`${seat.name}: battlefield`} data-play-row=""
      data-overlap={shift < 0 || undefined} style={lane}>
      {groups.map(({ card: top, ids }) => <Fragment key={ids[0]}>
        <PlayCardView card={top} zone="battlefield" group={ids} caption />
      </Fragment>)}
    </div>}
    {menu && <PlayMenu label={seat.name} items={menuItems} x={menu.x} y={menu.y} returnFocus={menu.element}
      onClose={() => setMenu(null)} />}
    {panel && <PlayCounterPanel title={`${seat.name}: counters`} anchor={panel} rows={[...seat.counters, ...seat.damage]}
      onStep={adapter.adjustPlayer && ((key, delta) => adapter.adjustPlayer!(key, delta, seat.id))}
      toggles={seat.designations.map((d) => ({ key: d.key, label: d.short, icon: d.icon, active: d.active }))}
      onToggle={adapter.toggleDesignation && ((key) => adapter.toggleDesignation!(key, seat.id))}
      onClose={() => setPanel(null)} />}
  </section>;
}
