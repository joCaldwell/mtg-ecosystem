import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drag.tsx';
import { candidateSplit, fitLane } from './play-groups.ts';
import { FIT, fitMat, joinRows, type FitResult } from './play-fit.ts';
import type { PlaySeat, PlayTableModel } from './play-model.ts';
import { Battlefield, laneOrder, LaneView } from './PlayTableZones.tsx';
import { TableBarIcon } from './TableBar.tsx';
import { TableMenu, useTableMenu } from './TableMenu.tsx';
import { Playmat } from './TableLook.tsx';
import styles from './PlayTable.module.css';

/** The opponents shown, in order. Once the viewer is out, the last one stands
 * in the lower place, where the viewer's own board was. */
export interface Panorama {
  readonly seats: readonly string[];
  readonly swap: (from: string, to: string) => void;
}

type Rows = PlayTableModel['battlefield'];

/** The same slots, grouping, selection and drop targets at either scale. */
export function Board({ seat, rows, fit, mat = false, across = false }: {
  seat?: PlaySeat | undefined; rows: Rows; fit: Pick<FitResult, 'rows' | 'gaps' | 'attackerGaps' | 'wraps'> & { readonly heights?: readonly number[] } | null; mat?: boolean;
  /** Its rows face the viewer from the other side of the table. */
  across?: boolean;
}) {
  const { adapter, settings } = usePlay();
  const order = rows.flat().map(lane => `${lane.id}=${laneOrder(lane, candidateSplit(adapter))}`).join('|');
  return <Battlefield seat={seat} order={order} mat={mat}>
    {joinRows(rows, fit?.rows ?? (settings.rows === 2 ? 2 : 3)).map((row, r) =>
      <div key={r} className={styles.row} data-play-row={across ? r : ''} style={fit?.heights && { flexGrow: fit.heights[r] }}>
        {row.map((lane, i) => <LaneView key={lane.id} lane={lane} seat={seat?.id} gap={fit?.gaps[r]?.[i]} attackerGap={fit?.attackerGaps[r]?.[i]} wrap={fit?.wraps[r]} />)}
      </div>)}
  </Battlefield>;
}

/** Where the shown opponent at `index` stands, the last one in the lower place when `out`. */
function position(index: number, count: number, out: boolean) {
  if (out && index === count - 1) return count === 1 ? 'Only' : 'Bottom';
  const upper = count - (out ? 1 : 0);
  return upper === 1 ? 'Top' : index === 0 ? 'Left' : index === upper - 1 ? 'Right' : 'Middle';
}

const tone = (seat?: PlaySeat) => ({ '--game-seat': `var(--game-seat-${seat ? seat.tone ?? 1 : 0})` } as CSSProperties);

function OpponentPicker({ seat, opponents, panorama, out }: { seat: PlaySeat; opponents: readonly PlaySeat[]; panorama: Panorama; out: boolean }) {
  const picker = useTableMenu();
  const where = (id: string) => position(panorama.seats.indexOf(id), panorama.seats.length, out);
  const place = where(seat.id), label = `Choose opponent for ${place === 'Only' ? 'the' : place.toLowerCase()} mat`;
  return <>
    <button type="button" className={styles.matLabel} {...picker.trigger} aria-label={`${label}, currently ${seat.name}`} title={seat.name}>
      <span>{seat.name}</span><TableBarIcon name="down" />
    </button>
    <TableMenu {...picker.menu} align="start" label={label} items={opponents.map(other => ({
      kind: 'choice', id: other.id, checked: other.id === seat.id,
      label: <span className={styles.matChoice} style={tone(other)}>{other.name}
        {other.id !== seat.id && panorama.seats.includes(other.id) && <small>{where(other.id)}</small>}</span>,
      onSelect: () => panorama.swap(seat.id, other.id),
    }))} />
  </>;
}

/** Measure the space left by the hand, prompt, notices and any drawer.
 * A crowded neighbour never changes another mat's card size. */
function Mat({ seat, rows, lower = false, out, fronted, opponents, panorama, onHome, dragged }: {
  seat: PlaySeat | undefined; rows: Rows; lower?: boolean; out: boolean; fronted?: boolean | undefined; opponents: readonly PlaySeat[]; panorama: Panorama; onHome: () => void; dragged: string | null;
}) {
  const { adapter, settings } = usePlay();
  const area = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [over, setOver] = useState(false);
  useLayoutEffect(() => {
    const element = area.current!;
    const measure = () => setBox({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  // Cards dropped anywhere on a player's mat go where they would on their
  // panel, such as creatures attacking them; a card the host takes them on,
  // such as a planeswalker, comes first.
  const drop = useDrop({ zone: seat?.id ?? '' }, false, true, !!seat);
  const split = candidateSplit(adapter);
  const fit = fitMat(rows.map(row => row.map(lane => fitLane(lane.cards, split, !!seat))), box.width, box.height, settings.rows, !lower, settings.textCards, fronted);
  const accepts = seat && dragged && dragged !== seat.id;
  return <div ref={drop.ref} className={styles.mat} data-lower-mat={lower || undefined} style={tone(seat)} data-over={!!accepts && over || undefined} {...drop.state}
    onDragOver={e => { if (accepts) { e.preventDefault(); setOver(true); } }}
    onDragLeave={e => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false); }}
    onDrop={e => { if (accepts) { e.preventDefault(); setOver(false); panorama.swap(seat.id, dragged); } }}>
    <div className={styles.felt} data-seat={seat ? '' : undefined} aria-hidden="true"><Playmat seat={seat ? 'opponent' : 'viewer'} /></div>
    {seat ? <OpponentPicker seat={seat} opponents={opponents} panorama={panorama} out={out} />
      : <button type="button" className={styles.matLabel} aria-label="Show your board" onClick={onHome}>You <TableBarIcon name="focus" /></button>}
    <div ref={area} className={styles.matArea} data-opponent-mat={seat?.id}
      data-compact-mat={fit.card < FIT.min || undefined} style={{ '--game-card-w': `${fit.card}px` } as CSSProperties}>
      <Board key={seat?.id} seat={seat} rows={rows} fit={fit} mat across={!lower} />
    </div>
  </div>;
}

export function PlayPanorama({ model, panorama, onHome, dragged }: {
  model: PlayTableModel; panorama: Panorama; onHome: () => void; dragged: string | null;
}) {
  const opponents = (model.opponents ?? []).filter(s => !s.out && s.battlefield);
  const out = !!model.player.out, upper = out ? panorama.seats.slice(0, -1) : panorama.seats;
  const last = out ? opponents.find(s => s.id === panorama.seats.at(-1)) : undefined;
  const props = { opponents, panorama, onHome, dragged, out };
  return <div className={styles.panorama} data-play-field="" style={{ gridTemplateColumns: `repeat(${upper.length || 1}, minmax(0, 1fr))` }}>
    {upper.map((id, i) => {
      const seat = opponents.find(s => s.id === id);
      return seat?.battlefield && <Mat key={i} {...props} seat={seat} rows={seat.battlefield} />;
    })}
    <Mat key="lower" {...props} lower seat={last} rows={last?.battlefield ?? model.battlefield} fronted={last ? undefined : model.fronted} />
  </div>;
}
