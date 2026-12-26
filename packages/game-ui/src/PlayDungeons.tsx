import { useState } from 'react';
import { PlayPanelGroup, seatTone } from './PlayPanel.tsx';
import styles from './PlayDungeons.module.css';

interface Offer {
  readonly selected: boolean;
  readonly disabled: boolean;
  readonly choose: () => void;
}

interface Plan {
  readonly name: string;
  readonly rooms: readonly {
    readonly name: string;
    readonly text: string;
    readonly exits: readonly number[];
    readonly offer?: Offer | undefined;
  }[];
  /** Widths in sixths of the plan. A tall room bridges two rows. */
  readonly widths: readonly number[];
  readonly tall?: number | undefined;
}

export interface PlayDungeonPanel {
  readonly choosing: boolean;
  readonly offers: readonly { plan: Plan; offer: Offer }[];
  readonly players: readonly {
    readonly id: number;
    readonly name: string;
    readonly tone: number;
    readonly current: { plan: Plan; room: number; choosing: boolean } | null;
    readonly completed: readonly { name: string; count: number }[];
  }[];
}

/** Arrows determine the shading. Only the host's offers make rooms buttons. */
function RoomPlan({ plan, at }: { plan: Plan; at?: number }) {
  const ahead = new Set(at === undefined ? [] : [at]);
  for (const i of ahead) for (const exit of plan.rooms[i]!.exits) ahead.add(exit);
  return <div className={styles.plan}>
    {plan.rooms.map(({ name, text, offer }, i) => {
      const style = { gridColumn: `span ${plan.widths[i]}`, ...(i === plan.tall && { gridArea: '2 / 4 / span 2 / span 3' }) };
      const content = <><strong>{name}</strong> {text}</>;
      return offer
        ? <button key={name} type="button" className={styles.room} style={style} aria-pressed={offer.selected} disabled={offer.disabled} onClick={offer.choose}>{content}</button>
        : <div key={name} className={styles.room} style={style} aria-current={i === at ? 'step' : undefined} data-dim={at !== undefined && !ahead.has(i) || undefined}>{content}</div>;
    })}
  </div>;
}

/** All seats, including those whose battlefield isn't currently in view. */
export function PlayDungeons({ panel }: { panel: PlayDungeonPanel }) {
  const [folded, setFolded] = useState(false);
  const [expanded, setExpanded] = useState<number | null>(null);
  return <PlayPanelGroup label="Dungeons" aria-label="Dungeons" open={panel.choosing || !folded} onToggle={() => { if (!panel.choosing) setFolded(!folded); }}>
    {panel.offers.length > 0 && <div className={styles.offers} role="group" aria-label="Choose a dungeon">
      {panel.offers.map(({ plan, offer }) => <div key={plan.name}>
        <button className={styles.choice} type="button" aria-pressed={offer.selected} disabled={offer.disabled} onClick={offer.choose}>{plan.name}</button>
        {offer.selected && <RoomPlan plan={plan} />}
      </div>)}
    </div>}
    <div className={styles.players}>{panel.players.map(({ id, name, tone, current, completed }) => {
      const open = current?.choosing || expanded === id;
      const total = completed.reduce((n, d) => n + d.count, 0);
      const heading = <span className={styles.heading}>{current ? <strong>{current.plan.name}</strong> : `${total} completed`}<span>{name}</span></span>;
      return <div key={id} style={seatTone(tone)}>
        {current && !current.choosing ? <button className={styles.row} type="button" aria-expanded={open}
          onClick={() => setExpanded(open ? null : id)}>{heading}<span className={styles.sub}>{current.plan.rooms[current.room]?.name}</span></button> : heading}
        {current && open && <RoomPlan plan={current.plan} at={current.room} />}
        {total > 0 && <span className={styles.sub}>{current && '✓ Completed '}{completed.map((d) => d.count > 1 ? `${d.name} ×${d.count}` : d.name).join(', ')}</span>}
      </div>;
    })}</div>
  </PlayPanelGroup>;
}
