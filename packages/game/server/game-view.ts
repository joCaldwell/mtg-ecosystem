import { ServiceError, type Actor, type ApplicationPorts, type PublicDeck } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { matchSummary } from "./match-score.ts";
import { precon, preconCover } from "./bot-decks.ts";
import { ended } from "./games-admission.ts";
import { seatOutcome } from "./game-records.ts";
import { playerOf, playing } from "./seat-players.ts";
import type { GameSeatView, GameSignal, GameView, MatchSummary, SeatDeck, SeatGrant, StoredGame } from "../shared/contracts.ts";

/** A report keeps the whole game, every hand included, so only a non-practice
 * game whose other seats never had a person behind them can be reported. */
export const reportable = (game: Pick<StoredGame, "modes" | "practice" | "shared">): boolean =>
  !game.practice && !game.shared && game.modes.slice(1).every(mode => mode !== "person");

type SeatFacts = Pick<GameSeatView, "commanders" | "deck_name" | "art">;
function shownCards(ports: ApplicationPorts, ids: string[]): Pick<SeatFacts, "commanders" | "art"> {
  const display = ports.commanderDisplay(ids);
  return { commanders: ids.flatMap(id => display.get(id)?.art?.name ?? ports.cardName(id) ?? []), art: ids.flatMap(id => display.get(id)?.art ?? []) };
}
/** What stands for a deck at the table: its commanders, or without any what it goes by, if whoever looks may know that. */
export type SeatFace = { commanders: string[]; precon?: number; name?: string; deck_id?: number };
export function faceOf(deck: SeatDeck, named = true): SeatFace {
  const commanders = commandersOf(deck);
  return commanders.length || !named ? { commanders } : "precon" in deck ? { commanders, precon: deck.precon, name: deck.name } : { commanders, deck_id: deck.deck_id };
}
const commandersOf = (deck: Pick<SeatDeck, "cards">) => deck.cards.filter(c => c.role === "commander").map(c => c.oracle_id);
/** A deck's commanders and nothing else of it, as the others in a lobby see them. */
export const commanderFacts = (ports: ApplicationPorts, deck: Pick<SeatDeck, "cards">) => shownCards(ports, commandersOf(deck));
/** Those faces with their pictures, each looked up once; a deck's name and cover card are as they are now. */
export function seatFacts(ports: ApplicationPorts) {
  const known = new Map<string, SeatFacts>();
  return ({ commanders: ids, precon, name, deck_id }: SeatFace): SeatFacts => {
    const key = ids.join(",") || (precon !== undefined ? `precon:${precon}` : `deck:${deck_id}`);
    let facts = known.get(key);
    if (!facts) {
      if (ids.length) facts = { ...shownCards(ports, ids), deck_name: null };
      else if (precon !== undefined) { const cover = preconCover(precon); facts = { commanders: [], deck_name: name ?? null, art: shownCards(ports, cover ? [cover] : []).art }; }
      else { const face = deck_id === undefined ? undefined : ports.deckFace(deck_id); facts = { commanders: [], deck_name: face?.name ?? null, art: face?.art ?? [] }; }
      known.set(key, facts);
    }
    return facts;
  };
}

type Person = Pick<GameSeatView, "away_ms" | "gone" | "waited_ms"> & { seat: number; handle: string; online: boolean; can_pass?: boolean };
/** What a player's browser may know of a game: their own deck, and of the
 * other seats only what the table shows everyone. Every field is named here,
 * so a new field of the record stays private until someone adds it. */
function gameView(game: StoredGame, title: string | null | undefined, grant: SeatGrant, people: Person[], facts: ReturnType<typeof seatFacts>, match?: MatchSummary, signals?: GameSignal[], readable?: boolean): GameView {
  const { limit_stop, completed_at, server, absent_since, practice, pause_seat, outcome } = game;
  const decks = game.others && [game.deck, ...game.others], deck = decks ? decks[grant.seat] : game.deck;
  if (!deck) throw new ServiceError("This game is no longer available.", 404);
  return {
    id: game.id, format: game.format, viewer: grant.seat, owner: grant.owner, ...(grant.left && { left: true as const }), shared: game.shared === true,
    ...(title && { title }),
    ...(grant.owner && server && { server }),
    deck: "precon" in deck ? { precon: deck.precon, name: deck.name } : { deck_id: deck.deck_id, revision: deck.revision },
    seats: game.modes.map((_mode, seat) => {
      const person = people.find(p => p.seat === seat), played = decks?.[seat], { player, changes } = playerOf(game, seat);
      // Without commanders to show, a person's own deck is theirs alone, also when a bot plays the host's.
      const others = person ? seat !== grant.seat : !!played && "deck_id" in played && !grant.owner;
      const { commanders, deck_name, art } = facts(played ? faceOf(played, !others) : { commanders: [] });
      return { seat, handle: person?.handle ?? null, online: person?.online ?? null, ...(person?.waited_ms !== undefined && { waited_ms: person.waited_ms }),
        ...(person?.away_ms !== undefined && { away_ms: person.away_ms }), ...(person?.can_pass && { can_pass: true as const }), ...(person?.gone && { gone: true as const }),
        ...(player !== "person" && { played_by: player }), ...(changes && { changes }), commanders, deck_name, art,
        outcome: seatOutcome(seat, game) };
    }),
    from_board: !decks,
    state: game.state, pause: game.pause, outcome,
    created_at: game.created_at, updated_at: game.updated_at,
    // A guest waits for nobody's server once the game is over.
    consumers_stopped: game.consumers_stopped || !grant.owner && (game.state === "completed" || game.state === "interrupted"),
    ...(pause_seat !== undefined && { pause_seat }),
    ...(completed_at !== undefined && { completed_at }),
    ...(limit_stop && { limit_stop }),
    ...(absent_since != null && { absent_since }),
    ...(practice && { practice }),
    // Never held by its server yet, which is still making room for it: the site keeps trying, so it is opening, not paused.
    starting: game.state === "paused" && game.pause === "native_unavailable" && absent_since != null && game.catalog_sha256 === undefined,
    reportable: reportable(game),
    ...(match && { match }),
    ...(game.shared && game.lobby_id && { lobby_id: game.lobby_id }),
    ...(signals?.length && { signals }),
    ...(readable && { readable: true as const }),
  };
}

/** An account's right to a seat, or to run a game they have left: that stays with the game's owner. Callers hold `sql`. */
export function seatGrant(ports: ApplicationPorts, actor: Actor, id: string): SeatGrant {
  ports.authorizeHuman(actor);
  const row = ports.database.prepare("SELECT game_id,user_id,seat,owner FROM game_grants WHERE game_id=? AND user_id=?").get(id, actor.user_id) as { game_id: string; user_id: number; seat: number; owner: number } | undefined;
  if (row) return { ...row, owner: row.owner === 1 };
  if (!ports.database.prepare("SELECT 1 FROM game_launches WHERE id=? AND user_id=? AND shared").get(id, actor.user_id)) throw new ServiceError("This game is no longer available.", 404);
  return { game_id: id, user_id: actor.user_id, seat: 0, owner: true, left: true };
}

/** What the coordinator knows of the people at a table. */
export interface Table {
  /** How long their browser has been gone, in ms; undefined while it is there (`presence.ts`). */
  away(game: StoredGame, seat: number): number | undefined;
  /** They play their own seat and have been away long enough to be passed for. */
  passable(game: StoredGame, seat: number): boolean;
  /** How long their open decision has waited, in ms. */
  waited(game: StoredGame, seat: number): number | undefined;
  /** Transient phrases and nudges visible to `seat`, in memory only. */
  signals?(game: StoredGame, seat: number, gone: readonly number[]): GameSignal[];
  /** Whether a finished game's host still answers reads. */
  readable(game: StoredGame): boolean;
}
/** Views of an account's games, for one answer. Callers hold `sql`. */
export function gameViews(ports: ApplicationPorts, actor: Actor, table: Table) {
  const facts = seatFacts(ports);
  const own = () => ports.handles([actor.user_id]).get(actor.user_id) ?? "";
  const seated = ports.database.prepare("SELECT seat,handle,(revoked_at IS NOT NULL OR user_id IS NULL) AS gone FROM game_people WHERE game_id=? ORDER BY seat");
  // A title is its reader's alone, so it is looked up for them and never taken from the game.
  const titles = ports.database.prepare("SELECT title FROM game_records WHERE game_id=? AND user_id=?");
  return (game: StoredGame, grant = seatGrant(ports, actor, game.id)): GameView => {
    const rows = game.shared ? seated.all(game.id) as { seat: number; handle: string; gone: number }[] : [];
    const gone = rows.flatMap(row => row.gone ? [row.seat] : []), plays = !ended(game) && playing(game, gone).includes(grant.seat);
    const people = game.shared ? rows.map(({ seat, handle }): Person => {
      if (gone.includes(seat)) return { seat, handle, online: false, gone: true };
      // Whoever asks is there.
      const away_ms = seat === grant.seat || ended(game) ? undefined : table.away(game, seat);
      return { seat, handle, online: away_ms === undefined, away_ms, waited_ms: table.waited(game, seat), can_pass: plays && seat !== grant.seat && table.passable(game, seat) };
    }) : [{ seat: 0, handle: own(), online: true }];
    const signals = game.shared && !grant.left && !gone.includes(grant.seat) ? table.signals?.(game, grant.seat, gone) : undefined;
    return gameView(game, (titles.get(game.id, actor.user_id) as { title: string | null } | undefined)?.title, grant, people, facts, game.match && matchSummary(ports.database, game.match.id), signals, !grant.left && table.readable(game));
  };
}

/** One saved game as this account may know it. Callers hold `sql`. */
export function savedGameView(ports: ApplicationPorts, actor: Actor, id: string, table: Table): GameView {
  const view = gameViews(ports, actor, table);
  const row = ports.database.prepare("SELECT record_json FROM game_launches WHERE id=?").get(id) as { record_json: string } | undefined;
  if (!row) throw new ServiceError("This game is no longer available.", 404);
  return view(JSON.parse(row.record_json));
}
/** A precon with its whole list, as everyone in a lobby sees it. Callers hold `sql`. */
export function openPrecon(ports: ApplicationPorts, id: number): PublicDeck | undefined {
  const deck = precon(id, DEFAULT_FORMAT);
  if (!deck) return undefined;
  const { commanders, art } = seatFacts(ports)(faceOf(deck));
  return { kind: "precon", precon: id, name: deck.name, commanders, art,
    cards: deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role: role === "commander" ? "commander" : "card" })) };
}
