// Library operations, opening hands, shuffling, deck dealing, seat decks and new games.
import { checkCopies } from "../deck/quantity.ts";
import { z } from "zod";
import { ServiceError } from "../errors.ts";
import { byVisibility, known, liveOpponent, object, openingOf, owned, topRevealed, vanish } from "./board.ts";
import { randomInt } from "./chance.ts";
import { makeObject, makeOpponent, type Frame, type Opening, type PlaytestSession, type SeatDeck } from "./frame.ts";
import { move } from "./move.ts";
import { ids, opponentSeat, seat, ZONES, type LogDraft, type Mode } from "./object.ts";

const drawAction = z.object({
  type: z.literal("draw"),
  count: z.number().int().min(1).max(1000),
  /** Draw from the bottom of the library instead of the top. */
  bottom: z.boolean().optional(),
  seat: seat.optional(),
});
// CR 701.17a: mill N puts the top N cards into the graveyard.
const millAction = z.object({ type: z.literal("mill"), count: z.number().int().min(1).max(1000), seat: seat.optional() });
// CR 701.20a: reveal shows the top card without moving it.
// `ids`: cards revealed from the hand; without them, the library's top.
const revealAction = z.object({ type: z.literal("reveal"), seat: seat.optional(), ids: ids.optional() });
export const topRevealedAction = z.object({ type: z.literal("top-revealed"), value: z.boolean(), seat: seat.optional() });
const lookIds = z.array(z.string().min(1)).max(1000);
/** The result of looking at the top cards of the library: every looked-at
 * card once, in the order it lands. `top` stays on top in that order; `bottom`
 * goes under the rest, its last card lowest (CR 701.22a scry, 701.25a surveil). */
const arrangeAction = z
  .object({
    type: z.literal("arrange-top"),
    /** The looked-at cards in library order when the look began; a library
     * whose top no longer matches exactly refuses the arrangement. */
    looked: lookIds.min(1),
    top: lookIds,
    bottom: lookIds,
    hand: lookIds,
    graveyard: lookIds,
    exile: lookIds,
    seat: seat.optional(),
  })
  .refine((a) => {
    const all = [...a.top, ...a.bottom, ...a.hand, ...a.graveyard, ...a.exile];
    const looked = new Set(a.looked);
    return all.length === looked.size && new Set(all).size === all.length && all.every((id) => looked.has(id));
  }, "Place each looked-at card once");
const shuffleAction = z.object({ type: z.literal("shuffle"), seat: seat.optional() });
const mulliganAction = z.object({ type: z.literal("mulligan"), seat: seat.optional() });
const keepAction = z.object({ type: z.literal("keep"), seat: seat.optional() });
const modeAction = z.object({
  type: z.literal("mode"),
  mode: z.enum(["commander", "practice"]),
});
const bottomAction = z.object({
  type: z.literal("bottom"),
  ids: z
    .array(z.string())
    .max(1000)
    .refine((a) => new Set(a).size === a.length),
  seat: seat.optional(),
});
/** An opponent plays one of your decks, or, with null, goes back to the
 * board alone. */
const seatDeckAction = z.object({ type: z.literal("seat-deck"), seat: opponentSeat, deck_id: z.number().int().nullable() });
/** Deals the saved deck afresh in the chosen opening mode, as one
 * undo step: undo returns to the game it replaced. It writes no log entry,
 * so clients that predate it still read the log; the frame's `game` marks
 * where the new game begins. */
const newGameAction = z.object({ type: z.literal("new-game") });

export const libraryActions = [
  drawAction, millAction, revealAction, topRevealedAction, arrangeAction,
  shuffleAction, mulliganAction, keepAction, modeAction, bottomAction, seatDeckAction, newGameAction,
] as const;
export type LibraryAction = z.infer<(typeof libraryActions)[number]>;

/** What a new game takes from the account, as a fresh start does: the
 * player's chosen opponent count and the saved deck's revision. */
export interface NextGame { opponents: number; deck_revision: number }

export function shuffle<T>(items: T[]): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = randomInt(i + 1);
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}
/** A player with a library: you, or a live opponent playing a deck. */
export function playing(f: Frame, seat: number): { holder: { top_revealed: boolean }; opening: Opening } {
  if (!seat) return { holder: f.player, opening: f.opening };
  const o = liveOpponent(f, seat);
  if (!o.opening) throw new ServiceError(`${o.name} plays no deck`);
  return { holder: o, opening: o.opening };
}
/** Shuffles one seat's library in place among the others'. */
function shuffleLibrary(f: Frame, seat: number) {
  const order = shuffle(owned(f, "library", seat));
  let next = 0;
  f.zones.library = f.zones.library.map((id) => (f.objects[id]!.owner === seat ? order[next++]! : id));
}
/** A deck's cards for a seat, which owns and controls them: commanders in the
 * command zone, the rest shuffled into the library, seven drawn as the
 * opening hand (CR 103.2, 103.5). */
export function dealDeck(f: Frame, cards: SeatDeck["cards"], seat: number) {
  const library: string[] = [];
  for (const { card, role, quantity, printing } of cards) {
    checkCopies(quantity);
    for (let i = 0; i < quantity; i++) {
      const obj = { ...makeObject(card, role), ...(printing && { printing }), owner: seat, controller: seat };
      f.objects[obj.id] = obj;
      if (role === "card") library.push(obj.id);
      else f.zones[role === "commander" ? "command" : "companion"].push(obj.id);
    }
  }
  if (library.length < 7)
    throw new ServiceError("Add at least seven non-commander cards before testing opening hands");
  const shuffled = shuffle(library);
  f.zones.hand.push(...shuffled.splice(0, 7));
  f.zones.library.push(...shuffled);
}
/** A new game's table: the deck dealt to you, board-only opponents. */
export function newGameFrame(mode: Mode, opponents: number, cards: SeatDeck["cards"]): Frame {
  const frame: Frame = {
    step: 0,
    objects: {},
    zones: Object.fromEntries(ZONES.map((z) => [z, [] as string[]])) as Frame["zones"],
    life: 40,
    player: { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} },
    opponents: Array.from({ length: opponents }, (_, i) => makeOpponent(i + 1)),
    day_night: "neither",
    revealed: null,
    stats: { drawn: 0, lands: 0, spells: 0, since_turn: null },
    turn: 0,
    active: 0,
    phase: "main",
    fired: { untap: false, draw: false },
    opening: { stage: "choosing", mode, mulligans: 0, bottom: [] },
  };
  dealDeck(frame, cards, 0);
  return frame;
}

export function drawCards(f: Frame, seat: number, count: number, bottom: boolean | undefined, log: LogDraft[]): void {
  playing(f, seat);
  const lib = owned(f, "library", seat);
  const mine = seat ? { seat } : {};
  const ids = bottom ? lib.slice(Math.max(0, lib.length - count)).reverse() : lib.slice(0, count);
  // Each card is public when it was known at the moment it was drawn:
  // the revealed card, or the top while the top is played revealed. Drawn
  // from the bottom, a card is the top only once it is the last left.
  const left = [...lib], seen = new Set<string>();
  for (const id of ids) {
    if (id === f.revealed || (topRevealed(f, seat) && left[0] === id)) seen.add(id);
    left.splice(left.indexOf(id), 1);
  }
  log.push(...byVisibility(f, ids, (id) => !seen.has(id),
    { kind: "draw", from: "library", to: "hand", position: bottom ? "bottom" : 1, ...mine }));
  move(f, ids, "hand");
}

export function performLibrary(session: PlaytestSession, action: LibraryAction, log: LogDraft[], deck?: SeatDeck, next?: NextGame): void {
  const f = session.frame;
  const named = (ids: readonly string[]) => ids.map((id) => object(f, id).oracle_id);
  const unknown = (id: string) => !known(f, id);
  const seat = "seat" in action && action.type !== "seat-deck" ? action.seat ?? 0 : 0;
  const mine = seat ? { seat } : {};
  if (["mode", "mulligan", "bottom", "keep"].includes(action.type) && openingOf(f, seat)?.stage === "playing")
    throw new ServiceError("This opening hand has already been kept");
  // The player's library: refused for a seat without one.
  const library = () => (playing(f, seat), owned(f, "library", seat));
  switch (action.type) {
    case "draw":
      drawCards(f, seat, action.count, action.bottom, log);
      break;
    case "mill": {
      const ids = library().slice(0, action.count);
      if (ids.length) log.push({ kind: "mill", cards: named(ids), count: ids.length, from: "library", to: "graveyard", ...mine });
      move(f, ids, "graveyard");
      break;
    }
    case "reveal": {
      if (action.ids) {
        const hand = owned(f, "hand", seat);
        if (action.ids.some((id) => !hand.includes(id))) throw new ServiceError("Reveal cards from your hand");
        log.push({ kind: "reveal", cards: named(action.ids), count: action.ids.length, from: "hand", ...mine });
        f.revealed = null;
        break;
      }
      const top = library()[0];
      if (!top) throw new ServiceError("The library is empty");
      log.push({ kind: "reveal", cards: named([top]), count: 1, from: "library", ...mine });
      f.revealed = top;
      break;
    }
    case "top-revealed":
      playing(f, seat).holder.top_revealed = action.value;
      log.push({ kind: "top-revealed", on: action.value, ...mine });
      break;
    case "arrange-top": {
      // The exact top cards in the order the look showed them.
      const n = action.looked.length, lib = library();
      if (lib.length < n || action.looked.some((id, i) => lib[i] !== id))
        throw new ServiceError("The top of the library changed; look again");
      log.push({ kind: "look", count: n, from: "library", ...mine });
      log.push(...byVisibility(f, action.bottom, unknown, { kind: "move", from: "library", to: "library", position: "bottom", ...mine }));
      for (const zone of ["hand", "graveyard", "exile"] as const)
        log.push(...byVisibility(f, action[zone], (id) => zone === "hand" && unknown(id), { kind: "move", from: "library", to: zone, ...mine }));
      // The kept cards go back on top of this player's library, the bottom
      // ones under everything.
      const looked = new Set(action.looked), rest = f.zones.library.filter((id) => !looked.has(id));
      const top = rest.findIndex((id) => f.objects[id]!.owner === seat);
      rest.splice(top < 0 ? rest.length : top, 0, ...action.top);
      f.zones.library = [...rest, ...action.bottom];
      for (const zone of ["hand", "graveyard", "exile"] as const) f.zones[zone].push(...action[zone]);
      break;
    }
    case "shuffle":
      library();
      shuffleLibrary(f, seat);
      log.push({ kind: "shuffle", ...mine });
      break;
    case "bottom": {
      const { opening } = playing(f, seat), hand = owned(f, "hand", seat);
      if (action.ids.some((id) => !hand.includes(id))) throw new ServiceError("Choose cards from this hand");
      opening.bottom = action.ids;
      break;
    }
    case "keep": {
      const { opening } = playing(f, seat);
      log.push({ kind: "keep", value: owned(f, "hand", seat).length - opening.bottom.length, ...mine,
        ...(opening.bottom.length ? { cards: named(opening.bottom), count: opening.bottom.length, private: true } : {}) });
      move(f, opening.bottom, "library");
      opening.bottom = [];
      opening.stage = "playing";
      if (!seat && f.turn === 0) f.turn = 1;
      break;
    }
    case "mode":
      f.opening.mode = action.mode;
      break;
    case "mulligan": {
      const { opening } = playing(f, seat);
      move(f, owned(f, "hand", seat), "library");
      shuffleLibrary(f, seat);
      opening.mulligans++;
      opening.bottom = [];
      move(f, owned(f, "library", seat).slice(0, 7), "hand");
      log.push({ kind: "mulligan", value: opening.mulligans, ...mine });
      break;
    }
    case "seat-deck": {
      const o = liveOpponent(f, action.seat);
      if (action.deck_id !== null && deck?.id !== action.deck_id) throw new ServiceError("Choose one of your decks");
      // The cards the seat owns leave with its deck (CR 400.3); tokens
      // created for it stay.
      vanish(f, Object.values(f.objects).filter((obj) => obj.owner === action.seat && !obj.token).map((obj) => obj.id));
      Object.assign(o, { deck: null, opening: null, top_revealed: false });
      if (deck) {
        for (const { card } of deck.cards) session.cards[card.oracle_id] = card;
        dealDeck(f, deck.cards, action.seat);
        // A player starts at 40 life in Commander (CR 903.7).
        Object.assign(o, { deck: { id: deck.id, name: deck.name }, life: 40, opening: { stage: "choosing", mulligans: 0, bottom: [] } });
      }
      log.push({ kind: "deck", target: action.seat, on: !!deck, ...(deck ? { name: deck.name.slice(0, 60) } : {}) });
      break;
    }
    case "new-game": {
      if (deck?.id !== session.deck_id || !next) throw new ServiceError("A new game deals this table's own deck");
      // The session keeps one card map, so a card refreshed since then shows
      // its new facts in the games undo returns to as well.
      for (const { card } of deck.cards) session.cards[card.oracle_id] = card;
      // Seated as a fresh start seats them: the chosen count, board-only.
      session.frame = newGameFrame(f.opening.mode, next.opponents, deck.cards);
      session.frame.game = { step: f.step + 1, deck_revision: next.deck_revision };
      break;
    }
  }
}
