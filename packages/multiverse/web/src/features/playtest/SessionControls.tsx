import { useState } from "react";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { Button, Dot, Icon, IconButton, Menu, Popover, Segmented } from "../../ui/index.ts";
import { ownedIds } from "./playModel.ts";
import styles from "./SessionControls.module.css";

const SEAT_COUNTS = ["0", "1", "2", "3", "4", "5"] as const;

export interface TableSettings {
  textCards: boolean;
  activation: "click" | "double";
}

export function SessionControls({
  view, busy, status, settings, drawer, onAction, onSettings, onDrawSeveral, onCreateToken, onProliferate, onRandomNumber,
  onRestart, onNotes, onLog, onHotkeys, onOpponents, seat = 0, playing,
}: {
  view: PlaytestView;
  /** The seat whose side the table shows: draws, untaps and shuffles are its. */
  seat?: number;
  /** Every deck has kept its opening hand. */
  playing: boolean;
  busy: boolean;
  status: "saved" | "saving" | "failed";
  settings: TableSettings;
  /** Which drawer tab is open, if any. */
  drawer: "notes" | "log" | null;
  onAction: (action: PlaytestAction) => void;
  onSettings: (settings: TableSettings) => void;
  onDrawSeveral: () => void;
  onCreateToken: () => void;
  onProliferate: () => void;
  onRandomNumber: () => void;
  onRestart: () => void;
  onNotes: () => void;
  onLog: () => void;
  onHotkeys: () => void;
  /** Sets how many dummy opponents share the table (0 to 5). */
  onOpponents: (count: number) => void;
}) {
  const [more, setMore] = useState<HTMLButtonElement | null>(null);
  const [seating, setSeating] = useState(false);
  const count = String(view.session.frame.opponents?.length ?? 0) as (typeof SEAT_COUNTS)[number];
  const f = view.session.frame, mine = seat ? { seat } : {};
  const library = ownedIds(view, "library", seat).length;
  const attacking = f.zones.battlefield.some((id) => f.objects[id]?.attacking != null);
  const seated = (f.opponents?.length ?? 0) > 0;
  const saving = busy || status === "saving";
  return (
    <section className={styles.controls} aria-label="Session controls">
      {playing && (
        <div className={styles.group} role="group" aria-label="Turn">
          <Button variant="primary" kbd="D" disabled={busy || !library}
            onClick={() => onAction({ type: "draw", count: 1, ...mine })}>Draw</Button>
          <Button kbd="N" disabled={busy} title="Untap and advance the turn; draw separately"
            onClick={() => onAction({ type: "next-turn" })}>Next turn</Button>
          <Button kbd="U" disabled={busy}
            onClick={() => onAction({ type: "untap-all", ...mine })}>Untap all</Button>
          {/* With opponents at the table, Combat damage keeps its place at
              the end of the group, so nothing moves when attackers appear. */}
          {seated && <span className={styles.combat} data-idle={!attacking || undefined} inert={!attacking}>
            <Button variant="primary" disabled={busy || !attacking} aria-hidden={!attacking || undefined}
              onClick={() => onAction({ type: "combat-damage" })}>Combat damage</Button>
          </span>}
        </div>
      )}
      <div className={styles.group}>
        <IconButton label="Undo (Z)" disabled={busy || !view.computed.can_undo}
          onClick={() => onAction({ type: "undo" })}><Icon name="undo" /></IconButton>
        <IconButton label="Redo (Shift+Z)" disabled={busy || !view.computed.can_redo}
          onClick={() => onAction({ type: "redo" })}><Icon name="redo" /></IconButton>
        <Button variant={drawer === "notes" ? "default" : "ghost"} aria-pressed={drawer === "notes"} onClick={onNotes}>
          <Icon name="memories" />Notes
        </Button>
        <Button variant={drawer === "log" ? "default" : "ghost"} aria-pressed={drawer === "log"} onClick={onLog}>
          <Icon name="log" />Log
        </Button>
        <Menu label="More" variant="ghost" align="end" triggerRef={setMore} items={[
          { id: "opponents", label: "Opponents…", disabled: busy, onSelect: () => setSeating(true) },
          { id: "draw", separated: true, label: "Draw several…", disabled: !playing || busy || !library, onSelect: onDrawSeveral },
          { id: "shuffle", label: "Shuffle library", disabled: !playing || busy, onSelect: () => onAction({ type: "shuffle", ...mine }) },
          { id: "token", label: "Create token…", disabled: !playing || busy, onSelect: onCreateToken },
          { id: "proliferate", label: "Proliferate…", disabled: !playing || busy, onSelect: onProliferate },
          { id: "random", label: "Random number…", onSelect: onRandomNumber },
          { id: "text", label: settings.textCards ? "Show card images" : "Show text cards", separated: true,
            onSelect: () => onSettings({ ...settings, textCards: !settings.textCards }) },
          { id: "activation", label: settings.activation === "click" ? "Tap with a double-click" : "Tap with a single click",
            onSelect: () => onSettings({ ...settings, activation: settings.activation === "click" ? "double" : "click" }) },
          { id: "hotkeys", label: "Keyboard shortcuts", onSelect: onHotkeys },
          { id: "restart", label: "New game…", disabled: busy, separated: true, onSelect: onRestart },
        ]} />
        <Popover anchor={more} open={seating} align="end" onClose={() => setSeating(false)} className={styles.seating}
          aria-label="Opponents">
          <Segmented label="Opponents" className={styles.counts} value={count} disabled={busy}
            options={SEAT_COUNTS.map((n) => ({ value: n, label: n }))} onChange={(n) => onOpponents(Number(n))} />
        </Popover>
      </div>
      <span className={styles.status} role="status" data-state={saving ? "saving" : status}>
        <Dot tone={status === "failed" && !saving ? "cut" : "neutral"} pulse={saving} />
        {saving ? "Saving…" : status === "failed" ? "Save failed" : "Saved"}
      </span>
    </section>
  );
}
