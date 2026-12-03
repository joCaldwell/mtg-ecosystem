import { useState } from "react";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { faceOf } from "../../domain/table.ts";
import { Button, Checkbox, Dialog } from "../../ui/index.ts";
import { PLAYER_COUNTERS, counterLabel } from "./playModel.ts";
import styles from "./PlaytestTable.module.css";

/** CR 701.34a (2026-09-25): choose any permanents and players with counters;
 * each chosen one gets one more of each kind it already has. The player is
 * one choice. Choices with harmful counters start unchosen. */
export function ProliferateDialog({ view, onApply, onClose }: {
  view: PlaytestView;
  onApply: (action: Extract<PlaytestAction, { type: "proliferate" }>) => void;
  onClose: () => void;
}) {
  const s = view.session, f = s.frame;
  const permanents = f.zones.battlefield.filter((id) => Object.keys(f.objects[id].counters).length);
  const kinds = PLAYER_COUNTERS.filter(({ key }) => (f.player?.counters[key] ?? 0) > 0);
  const [ids, setIds] = useState(() => new Set(permanents.filter((id) => !Object.hasOwn(f.objects[id].counters, "m1m1"))));
  const [mine, setMine] = useState(() => kinds.length > 0 && kinds.every(({ key }) => key === "energy" || key === "experience"));
  const toggle = <T,>(set: Set<T>, value: T, on: boolean) => {
    const next = new Set(set);
    if (on) next.add(value); else next.delete(value);
    return next;
  };
  const counters = (id: string) => Object.entries(f.objects[id].counters)
    .map(([key, n]) => `${n} ${counterLabel(key)}`).join(", ");
  return (
    <Dialog title="Proliferate" onClose={onClose} footer={
      <Button variant="primary" data-autofocus disabled={!ids.size && !mine}
        onClick={() => onApply({ type: "proliferate", ids: [...ids], player: mine })}>Proliferate</Button>
    }>
      <div className={styles.choices}>
        {!permanents.length && !kinds.length && <p>Nothing on the table has counters.</p>}
        {permanents.map((id) => (
          <Checkbox key={id} checked={ids.has(id)} onChange={(on) => setIds(toggle(ids, id, on))}
            label={<>{faceOf(s.cards[f.objects[id].oracle_id], f.objects[id].face).name} <span className={styles.choiceDetail}>{counters(id)}</span></>} />
        ))}
        {kinds.length > 0 && (
          <Checkbox checked={mine} onChange={setMine} label={<>You <span className={styles.choiceDetail}>
            {kinds.map(({ key, label }) => `${f.player!.counters[key]} ${label.toLowerCase()}`).join(", ")}</span></>} />
        )}
      </div>
    </Dialog>
  );
}
