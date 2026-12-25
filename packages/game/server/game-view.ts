import { ServiceError, type Actor, type ApplicationPorts, type PublicDeck } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { matchSummary } from "./match-score.ts";
import { precon, preconCover } from "./bot-decks.ts";
import type { GameSeatView, GameView, MatchSummary, SeatDeck, SeatGrant, StoredGame } from "../shared/contracts.ts";

/** A report keeps the whole game, every hand included, so only a non-practice
 * game whose other seats never had a person behind them can be reported. */
export const reportable = (game: Pick<StoredGame, "modes" | "practice" | "shared">): boolean =>
  !game.practice && !game.shared && game.modes.slice(1).every(mode => mode !== "person");

type SeatFacts = Pick<GameSeatView, "commanders" | "deck_name" | "art">;
function shownCards(ports: ApplicationPorts, ids: string[]): Pick<SeatFacts, "commanders" | "art"> {
  const display = ports.commanderDisplay(ids);
  return { commanders: ids.flatMap(id => display.get(id)?.art?.name ?? ports.cardName(id) ?? []), art: ids.flatMap(id => display.get(id)?.art ?? []) };
}
const commandersOf = (deck: Pick<SeatDeck, "cards">) => deck.cards.filter(c => c.role === "commander").map(c => c.oracle_id);
/** A deck's commanders and nothing else of it, as the others in a lobby see them. */
export const commanderFacts = (ports: ApplicationPorts, deck: Pick<SeatDeck, "cards">) => shownCards(ports, commandersOf(deck));
/** What stands for a deck at the table, each deck looked up once: its
 * commanders, or without any its name and cover card as they are now. */
export function seatFacts(ports: ApplicationPorts) {
  const known = new Map<string, SeatFacts>();
  return (deck: SeatDeck): SeatFacts => {
    const ids = commandersOf(deck);
    const key = ids.join(",") || ("precon" in deck ? `precon:${deck.precon}` : `deck:${deck.deck_id}`);
    let facts = known.get(key);
    if (!facts) {
      if (ids.length) facts = { ...shownCards(ports, ids), deck_name: null };
      else if ("precon" in deck) { const cover = preconCover(deck.precon); facts = { commanders: [], deck_name: deck.name, art: shownCards(ports, cover ? [cover] : []).art }; }
      else { const face = ports.deckFace(deck.deck_id); facts = { commanders: [], deck_name: face?.name ?? null, art: face?.art ?? [] }; }
      known.set(key, facts);
    }
    return facts;
  };
}

type Person = { seat: number; handle: string; online: boolean; waited_ms?: number };
/** What a player's browser may know of a game: their own deck, and of the
 * other seats only what the table shows everyone. Every field is named here,
 * so a new field of the record stays private until someone adds it. */
function gameView(game: StoredGame, grant: SeatGrant, people: Person[], facts: ReturnType<typeof seatFacts>, match?: MatchSummary): GameView {
  const { limit_stop, completed_at, server, absent_since, practice, title, pause_seat, outcome } = game;
  const decks = game.others && [game.deck, ...game.others], deck = decks ? decks[grant.seat] : game.deck;
  if (!deck) throw new ServiceError("This game is no longer available.", 404);
  return {
    id: game.id, format: game.format, viewer: grant.seat, owner: grant.owner, shared: game.shared === true,
    ...(grant.owner && title && { title }),
    ...(grant.owner && server && { server }),
    deck: "precon" in deck ? { precon: deck.precon, name: deck.name } : { deck_id: deck.deck_id, revision: deck.revision },
    seats: game.modes.map((_mode, seat) => {
      const person = people.find(p => p.seat === seat), played = decks?.[seat];
      // Without commanders to show, a person's own deck is theirs alone, also when a bot plays the host's.
      const others = person ? seat !== grant.seat : !!played && "deck_id" in played && !grant.owner;
      const hidden = !played || others && !played.cards.some(c => c.role === "commander");
      const { commanders, deck_name, art } = hidden ? { commanders: [], deck_name: null, art: [] } : facts(played);
      return { seat, handle: person?.handle ?? null, online: person?.online ?? null, ...(person?.waited_ms !== undefined && { waited_ms: person.waited_ms }), commanders, deck_name, art,
        // Whoever was out before a draw had lost.
        outcome: outcome?.kind === "win" ? outcome.winner === seat ? "won" : "lost" : game.out?.includes(seat) ? "lost" : outcome ? "draw" : null };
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
  };
}

/** An account's right to a seat. Callers hold `sql`. */
export function seatGrant(ports: ApplicationPorts, actor: Actor, id: string): SeatGrant {
  ports.authorizeHuman(actor);
  const row = ports.database.prepare("SELECT game_id,user_id,seat,owner FROM game_grants WHERE game_id=? AND user_id=?").get(id, actor.user_id) as { game_id: string; user_id: number; seat: number; owner: number } | undefined;
  if (!row) throw new ServiceError("This game is no longer available.", 404);
  return { ...row, owner: row.owner === 1 };
}

/** What the coordinator knows of the people at a table. */
export interface Table {
  /** Whether their browser is there (`presence.ts`). */
  online(game: StoredGame, seat: number): boolean;
  /** How long their open decision has waited, in ms. */
  waited(game: StoredGame, seat: number): number | undefined;
}
/** Views of an account's games, for one answer. Callers hold `sql`. */
export function gameViews(ports: ApplicationPorts, actor: Actor, table: Table) {
  const facts = seatFacts(ports);
  const own = () => ports.handles([actor.user_id]).get(actor.user_id) ?? "";
  const seated = ports.database.prepare("SELECT seat,handle FROM game_people WHERE game_id=? ORDER BY seat");
  return (game: StoredGame): GameView => {
    const grant = seatGrant(ports, actor, game.id);
    // Whoever asks is there.
    const people = game.shared ? (seated.all(game.id) as Pick<Person, "seat" | "handle">[]).map(p => ({ ...p, online: p.seat === grant.seat || table.online(game, p.seat), waited_ms: table.waited(game, p.seat) })) : [{ seat: 0, handle: own(), online: true }];
    return gameView(game, grant, people, facts, game.match && matchSummary(ports.database, game.match.id));
  };
}

/** One saved game as this account may know it. Callers hold `sql`. */
export function savedGameView(ports: ApplicationPorts, actor: Actor, id: string, table: Table): GameView {
  const view = gameViews(ports, actor, table);
  const row = ports.database.prepare("SELECT record_json,title FROM game_launches WHERE id=?").get(id) as { record_json: string; title: string | null } | undefined;
  if (!row) throw new ServiceError("This game is no longer available.", 404);
  return view({ ...JSON.parse(row.record_json), title: row.title });
}
/** A precon with its whole list, as everyone in a lobby sees it. Callers hold `sql`. */
export function openPrecon(ports: ApplicationPorts, id: number): PublicDeck | undefined {
  const deck = precon(id, DEFAULT_FORMAT);
  if (!deck) return undefined;
  const { commanders, art } = seatFacts(ports)(deck);
  return { kind: "precon", precon: id, name: deck.name, commanders, art,
    cards: deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role: role === "commander" ? "commander" : "card" })) };
}
