// The table's standing offers, apart from React so their coming and going can
// be tested: "Command zone" for commanders that went to a graveyard or exile,
// and "Shuffle" after a library search. Each stays, out of the way, until it is
// taken, closed, no longer applies or the turn moves on; Shuffle after a search that
// took nothing only passes by.
import type { PlaytestAction, PlaytestView, Zone } from "../../api/client.ts";
import { commanderShort } from "@multiverse/game-ui/badges";
import { ownedIds, publicNames, seatName } from "./playModel.ts";

type Build = (latest: PlaytestView) => PlaytestAction | null;

export interface TableOfferDeps {
  /** Queues an edit; a builder reads the table it lands on. */
  act: (action: Build) => void;
  toast: (message: string, options: { standing?: boolean; close?: boolean; duration?: number; action: { label: string; main?: boolean; onAction: () => void } }) => number;
  dismiss: (id: number) => void;
}

/** How long Shuffle is offered after a search that took nothing. */
const QUIET_MS = 10000;
const LOST = ["graveyard", "exile"] as const satisfies readonly Zone[];
const LOST_TO = { graveyard: "the graveyard", exile: "exile" };
const lostTo = ({ session: { frame } }: PlaytestView, id: string) => LOST.find((zone) => frame.zones[zone].includes(id));
/** Every seat's commanders in a graveyard or exile. */
const lostCommanders = (view: PlaytestView) => LOST.flatMap((zone) => view.session.frame.zones[zone]).filter((id) => view.session.frame.objects[id]?.role === "commander");
const turnOf = ({ session: { frame } }: PlaytestView) => `${frame.game?.step ?? 0}:${frame.turn}:${frame.active}`;

export function tableOffers(deps: TableOfferDeps) {
  /** One offer: shown, replaced or taken away. */
  const offer = () => {
    let id: number | null = null;
    const end = () => { if (id !== null) deps.dismiss(id); id = null; };
    return { end, show: (...toast: Parameters<TableOfferDeps["toast"]>) => { end(); id = deps.toast(...toast); } };
  };
  const command = offer(), shuffle = offer();
  const endShuffle = () => { unshuffled = null; shuffle.end(); };
  // What the table last showed, and the commanders on offer.
  let turn: string | null = null, lost: string[] = [], offered: string[] = [];
  // The search now open, and the one whose Shuffle is on offer: whose library, what it held, and the step and turn it began on.
  type Search = { seat: number; library: readonly string[]; step: number; turn: string };
  let searched: Search | null = null, unshuffled: Search | null = null, short = false;
  const shuffledSince = ({ session: { log, frame } }: PlaytestView, { seat, step }: Search) =>
    log.some((e) => e.kind === "shuffle" && e.seat === seat && e.step > step && e.step <= frame.step);

  /** A card the search began with has left the library. */
  const missing = (view: PlaytestView, { seat, library }: Search) => { const left = new Set(ownedIds(view, "library", seat)); return library.some((id) => !left.has(id)); };

  return {
    /** The table changed. The first one seen offers nothing: its commanders were there already. */
    seen(view: PlaytestView) {
      const now = lostCommanders(view), first = turn === null, moved = turn !== turnOf(view);
      const next = first ? [] : now.filter((id) => (!moved && offered.includes(id)) || !lost.includes(id));
      turn = turnOf(view);
      lost = now;
      if (next.join() !== offered.join()) {
        offered = next;
        if (!next.length) command.end();
        else {
          const name = publicNames(view), zones = LOST.filter((zone) => next.some((id) => lostTo(view, id) === zone));
          command.show(`${commanderShort(next.map(name).join(" & "))} went to ${zones.map((zone) => LOST_TO[zone]).join(" and ")}.`, { standing: true, close: true, action: { label: "Command zone",
            onAction: () => deps.act((latest) => {
              const ids = next.filter((id) => lostTo(latest, id));
              return ids.length ? { type: "move", ids, zone: "command" } : null;
            }) } });
        }
      }
      // Undone, the search took nothing after all.
      if (unshuffled && (moved || shuffledSince(view, unshuffled) || (short && !missing(view, unshuffled)))) endShuffle();
    },
    /** The library search now open, by whose library it is, or null once none is. */
    searching(seat: number | null, view: PlaytestView) {
      const was = searched;
      if ((was?.seat ?? null) === seat) return;
      searched = seat === null ? null : { seat, library: ownedIds(view, "library", seat), step: view.session.frame.step, turn: turnOf(view) };
      if (seat !== null) endShuffle();
      // A library shuffled while it was open, or of a game or turn gone by, needs no shuffle now.
      if (!was || was.turn !== turnOf(view) || shuffledSince(view, was)) return;
      if (ownedIds(view, "library", was.seat).length < 2) return;
      const taken = short = missing(view, was);
      unshuffled = was;
      shuffle.show(`Searched ${was.seat ? `${seatName(view, was.seat)}'s` : "your"} library.`, { ...(taken ? { standing: true, close: true } : { duration: QUIET_MS }), action: { label: "Shuffle", main: taken,
        onAction: () => deps.act(() => ({ type: "shuffle", ...(was.seat ? { seat: was.seat } : {}) })) } });
    },
    /** The table goes, and its offers with it. */
    close() { command.end(); endShuffle(); turn = null; offered = []; searched = null; },
  };
}
