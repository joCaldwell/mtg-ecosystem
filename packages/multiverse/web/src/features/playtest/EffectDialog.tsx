import { useState } from "react";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { Button, Checkbox, Dialog, Field, Segmented, Select, TextField } from "../../ui/index.ts";
import { opponentsOf, playerState, publicNames } from "./playModel.ts";
import styles from "./PlaytestTable.module.css";

type EffectAdd = Extract<PlaytestAction, { type: "effect-add" }>;

/** Records an effect by hand on the given permanents and any players still
 * in the game. Its source may be a card on the stack or battlefield; the top
 * of the stack is chosen first. */
export function EffectDialog({ view, cards, seats = [], side = 0, onApply, onClose }: {
  view: PlaytestView;
  cards: readonly string[];
  seats?: readonly number[];
  side?: number;
  onApply: (action: EffectAdd) => void;
  onClose: () => void;
}) {
  const f = view.session.frame, name = publicNames(view);
  const players = [0, ...opponentsOf(view).map((_, i) => i + 1)].filter((seat) => playerState(view, seat).defeated_turn === null);
  const sources = [...[...f.zones.stack].reverse(), ...f.zones.battlefield];
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState(() => new Set(seats));
  const [source, setSource] = useState(f.zones.stack.at(-1) ?? "");
  const [ends, setEnds] = useState<EffectAdd["ends"]>("turn");
  const [tone, setTone] = useState<EffectAdd["tone"]>("good");
  const apply = () => text.trim() && onApply({ type: "effect-add", text: text.trim(), source: source || null, cards: [...cards],
    seats: [...chosen], ends, tone, ...(side ? { seat: side } : {}) });
  return (
    <Dialog title="Add effect" onClose={onClose} footer={
      <Button variant="primary" disabled={!text.trim()} onClick={apply}>Add</Button>
    }>
      <form className={styles.choices} onSubmit={(e) => { e.preventDefault(); apply(); }}>
        <Field label="Effect">
          <TextField data-autofocus value={text} maxLength={60} placeholder="+3/+3" onChange={(e) => setText(e.target.value)} />
        </Field>
        {cards.length > 0 && <p>{cards.map(name).join(", ")}</p>}
        {players.map((seat) => (
          <Checkbox key={seat} checked={chosen.has(seat)} label={playerState(view, seat).name}
            onChange={(on) => setChosen((set) => { const next = new Set(set); if (on) next.add(seat); else next.delete(seat); return next; })} />
        ))}
        <Field label="From">
          <Select aria-label="From" value={source} onChange={setSource}
            options={[{ value: "", label: "No card" }, ...sources.map((id) => ({ value: id, label: name(id) }))]} />
        </Field>
        <Segmented label="Lasts" value={ends} onChange={setEnds}
          options={[{ value: "turn", label: "This turn" }, { value: "ongoing", label: "Ongoing" }]} />
        <Segmented label="Mark" value={tone} onChange={setTone}
          options={[{ value: "good", label: "Helps" }, { value: "bad", label: "Hinders" }, { value: "neutral", label: "Neither" }]} />
      </form>
    </Dialog>
  );
}
