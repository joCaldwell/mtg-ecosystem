// A draw's toast and its Undo offer, apart from React so its races can be
// tested: edits queue (usePlaytest's act), so an Undo clicked while another
// edit is in flight runs after it, and a draw can resolve after the table
// has gone.
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";

type Build = (latest: PlaytestView) => PlaytestAction | null;

export interface DrawOfferDeps {
  /** Queues an edit; a builder runs at the front of the queue against the latest table. */
  act: (action: PlaytestAction | Build) => Promise<PlaytestView | null>;
  toast: (message: string, options: { action: { label: string; kbd: string; onAction: () => void }; duration: number }) => number;
  dismiss: (id: number) => void;
  /** The toast's message for the cards drawn. */
  message: (next: PlaytestView, ids: string[]) => string;
  /** The cards a draw brought into the hand. */
  drawn: (ids: string[]) => void;
  /** How long the toast offers Undo. */
  duration: number;
}

const frameKey = (view: PlaytestView) => JSON.stringify(view.session.frame);

export function drawOffer(deps: DrawOfferDeps) {
  // The frame the draw left while its toast offers Undo, and that toast.
  let offered: string | null = null, toastId: number | null = null, live = true;
  const retire = () => {
    offered = null;
    if (toastId !== null) deps.dismiss(toastId);
    toastId = null;
  };
  /** Undoes the draw only if the latest table, with every change queued ahead
   * of the undo, is still exactly what the draw left: an edit is never undone. */
  const undo = (frame: string) => {
    retire();
    return deps.act((latest) => frameKey(latest) === frame ? { type: "undo" } : null);
  };
  return {
    /** Draws, then offers Undo, unless the table has gone meanwhile. */
    async draw(action: PlaytestAction, before: PlaytestView): Promise<PlaytestView | null> {
      const next = await deps.act(action);
      if (!next || !live) return next;
      const had = before.session.frame.zones.hand;
      const ids = next.session.frame.zones.hand.filter((id) => !had.includes(id));
      if (!ids.length) return next;
      deps.drawn(ids);
      retire();
      const frame = offered = frameKey(next);
      toastId = deps.toast(deps.message(next, ids), {
        action: { label: "Undo", kbd: "Z", onAction: () => void undo(frame) },
        duration: deps.duration,
      });
      return next;
    },
    /** Any undo, or the table moving on from the draw's frame, ends the offer. */
    retire,
    seen(view: PlaytestView) {
      if (offered !== null && offered !== frameKey(view)) retire();
    },
    /** The table mounts (again, under React's strict effects). */
    open() { live = true; },
    /** The table goes: its toast goes, and a draw still in flight offers nothing. */
    close() { live = false; retire(); },
  };
}

export type DrawOffer = ReturnType<typeof drawOffer>;
