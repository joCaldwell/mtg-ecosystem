import { useState } from "react";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { faceOf } from "../../domain/table.ts";
import { Button, Checkbox, Dialog } from "../../ui/index.ts";
import { COUNTER_LABELS, PLAYER_COUNTERS, type CounterKind, type PlayerCounterKey } from "./playModel.ts";
import styles from "./PlaytestTable.module.css";

/** CR 701.34a (2026-09-25): choose any permanents and players with counters;
 * each gets one more of each kind it already has. Harmful counters start unchosen. */
export function ProliferateDialog({ view, onApply, onClose }: {
  view: PlaytestView;
  onApply: (action: Extract<PlaytestAction, { type: "proliferate" }>) => void;
  onClose: () => void;
}) {
  const s = view.session, f = s.frame;
  const permanents = f.zones.battlefield.filter((id) => Object.keys(f.objects[id].counters).length);
  const players = PLAYER_COUNTERS.filter(({ key }) => (f.player?.counters[key] ?? 0) > 0);
  const [ids, setIds] = useState(() => new Set(permanents.filter((id) => !f.objects[id].counters.m1m1)));
  const [mine, setMine] = useState(() => new Set<PlayerCounterKey>(players.filter(({ key }) => key === "energy" || key === "experience").map(({ key }) => key)));
  const toggle = <T,>(set: Set<T>, value: T, on: boolean) => {
    const next = new Set(set);
    if (on) next.add(value); else next.delete(value);
    return next;
  };
  const counters = (id: string) => Object.entries(f.objects[id].counters)
    .map(([key, n]) => `${n} ${COUNTER_LABELS[key as CounterKind] ?? key}`).join(", ");
  return (
    <Dialog title="Proliferate" onClose={onClose} footer={
      <Button variant="primary" data-autofocus disabled={!ids.size && !mine.size}
        onClick={() => onApply({ type: "proliferate", ids: [...ids], player: [...mine] })}>Proliferate</Button>
    }>
      <div className={styles.choices}>
        {!permanents.length && !players.length && <p>Nothing on the table has counters.</p>}
        {permanents.map((id) => (
          <Checkbox key={id} checked={ids.has(id)} onChange={(on) => setIds(toggle(ids, id, on))}
            label={<>{faceOf(s.cards[f.objects[id].oracle_id], f.objects[id].face).name} <span className={styles.choiceDetail}>{counters(id)}</span></>} />
        ))}
        {players.map(({ key, label }) => (
          <Checkbox key={key} checked={mine.has(key)} onChange={(on) => setMine(toggle(mine, key, on))}
            label={<>You <span className={styles.choiceDetail}>{f.player!.counters[key]} {label.toLowerCase()}</span></>} />
        ))}
      </div>
    </Dialog>
  );
}
