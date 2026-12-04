import { useState } from "react";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { Button, Checkbox, Dialog } from "../../ui/index.ts";
import { PLAYER_COUNTERS, counterLabel, opponentsOf, playerState, publicNames } from "./playModel.ts";
import styles from "./PlaytestTable.module.css";

/** CR 701.34a (2026-09-25): choose any permanents and players with counters;
 * each chosen one gets one more of each kind it already has. Each player
 * still in the game is one choice. Choices with harmful counters start
 * unchosen, and so does every player but the one `side` plays. */
export function ProliferateDialog({ view, side = 0, onApply, onClose }: {
  view: PlaytestView;
  side?: number;
  onApply: (action: Extract<PlaytestAction, { type: "proliferate" }>) => void;
  onClose: () => void;
}) {
  const f = view.session.frame, name = publicNames(view);
  const permanents = f.zones.battlefield.filter((id) => Object.keys(f.objects[id].counters).length);
  const players = [0, ...opponentsOf(view).map((_, i) => i + 1)]
    .map((seat) => ({ seat, state: playerState(view, seat) }))
    .filter(({ state }) => state.defeated_turn === null)
    .map(({ seat, state }) => ({ seat, name: state.name, kinds: PLAYER_COUNTERS.filter(({ key }) => (state.counters[key] ?? 0) > 0), counters: state.counters }))
    .filter(({ kinds }) => kinds.length > 0);
  const [ids, setIds] = useState(() => new Set(permanents.filter((id) => !Object.hasOwn(f.objects[id].counters, "m1m1"))));
  const [chosen, setChosen] = useState(() => new Set(players
    .filter(({ seat, kinds }) => seat === side && kinds.every(({ key }) => key === "energy" || key === "experience")).map(({ seat }) => seat)));
  const toggle = <T,>(set: Set<T>, value: T, on: boolean) => {
    const next = new Set(set);
    if (on) next.add(value); else next.delete(value);
    return next;
  };
  const counters = (id: string) => Object.entries(f.objects[id].counters)
    .map(([key, n]) => `${n} ${counterLabel(key)}`).join(", ");
  return (
    <Dialog title="Proliferate" onClose={onClose} footer={
      <Button variant="primary" data-autofocus disabled={!ids.size && !chosen.size}
        onClick={() => onApply({ type: "proliferate", ids: [...ids], player: chosen.has(0), seats: [...chosen].filter((seat) => seat > 0) })}>Proliferate</Button>
    }>
      <div className={styles.choices}>
        {!permanents.length && !players.length && <p>Nothing on the table has counters.</p>}
        {permanents.map((id) => (
          <Checkbox key={id} checked={ids.has(id)} onChange={(on) => setIds(toggle(ids, id, on))}
            label={<>{name(id)} <span className={styles.choiceDetail}>{counters(id)}</span></>} />
        ))}
        {players.map(({ seat, name: player, kinds, counters }) => (
          <Checkbox key={`player ${seat}`} checked={chosen.has(seat)} onChange={(on) => setChosen(toggle(chosen, seat, on))}
            label={<>{player} <span className={styles.choiceDetail}>
              {kinds.map(({ key, label }) => `${counters[key]} ${label.toLowerCase()}`).join(", ")}</span></>} />
        ))}
      </div>
    </Dialog>
  );
}
