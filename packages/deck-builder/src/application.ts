/** Public in-process application ports. No game runtime/SDK dependency. */
import type { IncomingMessage, ServerResponse } from "node:http";
import type { Duplex } from "node:stream";
import type { Allocation } from "./printings.ts";
import { copyLimit, formatOf, legalityIn, type CheckedCard, type Format } from "./formats.ts";
import { creditedArt } from "./art.ts";
import type { Database } from "./sqlite.ts";
import type { Actor } from "./actor.ts";
import { requireDeckOwner, requireUi } from "./actor.ts";
import { databaseGate } from "./auth-database.ts";
import { deckFaces } from "./deck/cover.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { lobbyPort } from "./lobbies.ts";
import type { DeckCheck, DeckChoice, LobbyDeck, LobbyProblem, PublicDeck, Replacement } from "./together.ts";
import { listServers, recordServerConnection, recordServerDisconnection, requireOwnedServer, serverExists, type GameServerPrincipal, type GameServerRecord } from "./servers.ts";
export { ServiceError } from "./errors.ts";
export type { GameServerPrincipal, GameServerRecord } from "./servers.ts";
/** Self-hosted servers dial this WebSocket path with their host key. */
export const SERVER_RELAY_PATH = "/api/servers/relay";
export type { Actor } from "./actor.ts";
export * from "./together.ts";
export interface DeckCapture {
  /** Private binding data. Never part of a public decklist. */
  deck_looks?: Record<string, (string | null)[]>;
  side_looks?: Record<string, (string | null)[]>;
  deck_id: number;
  revision: number;
  /** For its owner alone. */
  name: string;
  format: string;
  cards: ReadonlyArray<{ oracle_id: string; role: "card" | "commander" | "companion"; quantity: number }>;
  /** Private like the looks: which cards came in for a later game is the player's own. */
  sideboard?: ReadonlyArray<{ oracle_id: string; quantity: number }>;
}
/** A person's seat as they agreed to it. */
export interface FrozenPerson {
  seat: number; user_id: number; handle: string; bot?: undefined;
  deck: DeckChoice;
  /** The basic lands they agreed to. The coordinator puts exactly these into the
   * deck and the host plays that deck or refuses it. If the deck was edited or
   * `tables.deck` asks for other lands by now, the start is refused (`changed`,
   * with the seat). Absent means no replacements, even for a precon. */
  replacements?: readonly Replacement[];
}
/** Nobody is asked about a bot's deck: the host's server fills it as it needs.
 * An own deck is the lobby host's, whoever asks. */
export interface FrozenBot { seat: number; bot: true; deck: DeckChoice }
/** A lobby as everyone in it agreed to it: two to six seats, the host's (0) first,
 * none free. Any but the host's may be a bot's. */
export interface FrozenLobby {
  server_id: string;
  seats: ReadonlyArray<FrozenPerson | FrozenBot>;
}
/** The lobby's side of a start (docs/deck-builder-contract.md §18.9). Every call
 * is synchronous and runs inside the coordinator's own `transaction`. The
 * coordinator checks what only it knows: the server is online, and nobody has
 * another open game. Whoever sits in the lobby is told that something changed. */
export interface LobbyPort {
  /** Who the actor is to a lobby, asked before anything else about a request. */
  caller(actor: Actor, id: string): "host" | "guest" | null;
  /** Throws 404 unless the actor hosts this lobby. Otherwise everything the
   * lobby knows is checked: open, this revision, every seat a person's or a
   * bot's, a deck and Ready for it, each person's `tables.deck` still needing
   * exactly the lands they agreed to, nobody suspended, banned, blocked by another
   * or in another starting lobby. Then it is `starting` and its link is dead. */
  freeze(actor: Actor, id: string, revision: number): FrozenLobby | { problem: LobbyProblem };
  /** With the game's row and people already written: checks again what `freeze`
   * did at that revision, and throws 409, which undoes them, if anything changed. Then `playing`. */
  commit(id: string, revision: number, game_id: string): void;
  /** The start failed: open again at a new revision with a new link, and the
   * problem on the lobby page. `revision` is the one frozen: a late call for an
   * earlier start does nothing, nor does one for a lobby not `starting`.
   * `refused`: the host's server refused the deck of `problem.seat` although the
   * site thought it playable. The lobby keeps it for that person's `mine.check`
   * alone, until they choose a deck again, and never puts it in a problem. */
  release(id: string, revision: number, problem: LobbyProblem, refused?: Extract<DeckCheck, { state: "blocked" }>): void;
  /** A shared game is over, with a result or without. Someone leaving it is not that: the others
   * play on, the lobby stays `playing`, and they keep their place in it for the next game. */
  ended(game_id: string): void;
  /** Which of these accounts sit in a starting lobby, so a solo game waits too. Bots have none. */
  busy(user_ids: readonly number[]): number[];
}
/** Shared connection and its existing reentrant reservation, never a second DB.
 * Consumers reserve SQL only; outbound I/O must occur after reservation release. */
export function applicationPorts(db: Database) {
  // The native host echoes one opaque string (64 bytes at most) to permitted
  // viewers. Pin both image revisions without sending a card's price or finish.
  const printing = db.prepare("SELECT front, back FROM printing_catalog WHERE id=? AND oracle_id=?");
  function cardLook(oracle: string, id: string) {
    const row = printing.get(id, oracle);
    if (!row?.front) return null;
    return [id, row.front, ...(row.back ? [row.back] : [])].join("@");
  }
  const gameAccount = db.prepare("SELECT 1 FROM users WHERE id = ? AND id > 0 AND deleted_at IS NULL AND standing != 'banned'");
  const authorizeHuman = (actor: Actor) => {
    requireUi(actor, "launch or resume games");
    if (!gameAccount.get(actor.user_id)) throw new ServiceError("Account not found", 404);
  };
  return {
    database: db,
    sql: <T>(work: () => T | Promise<T>): Promise<T> => databaseGate(db).run(work),
    transaction: <T>(work: () => T): T => withTransaction(db, work),
    authorizeHuman,
    captureOwnedDeck(actor: Actor, deckId: number, revision: number): DeckCapture | { state: "stale_revision"; current_revision: number } {
      authorizeHuman(actor);
      if (!Number.isSafeInteger(deckId) || deckId < 1 || !Number.isSafeInteger(revision) || revision < 0) throw new ServiceError("Deck and revision must be valid integers");
      const deck = requireDeckOwner(db, actor, deckId);
      if (deck.revision !== revision) return { state: "stale_revision", current_revision: deck.revision };
      const rows = db.prepare("SELECT oracle_id, role, quantity, side, printings, side_printings FROM deck_cards WHERE deck_id=? AND maybe=0 ORDER BY oracle_id")
        .all(deckId) as unknown as (DeckCapture["cards"][number] & { side: number; printings: string; side_printings: string })[];
      const looks = (column: "printings" | "side_printings") => {
        const looks: NonNullable<DeckCapture["deck_looks"]> = {};
        for (const card of rows) if (card[column] !== "[]") {
          const copies = (JSON.parse(card[column]) as Allocation[]).flatMap(p =>
            Array<string | null>(p.quantity).fill(cardLook(card.oracle_id, p.id)));
          if (copies.some(Boolean)) looks[card.oracle_id] = copies;
        }
        return Object.keys(looks).length ? looks : undefined;
      };
      const deck_looks = looks("printings"), side_looks = looks("side_printings");
      const cards = rows.filter((card) => card.quantity).map(({ oracle_id, role, quantity }) => ({ oracle_id, role, quantity }));
      const sideboard = rows.filter((card) => card.side).map(({ oracle_id, side }) => ({ oracle_id, quantity: side }));
      return { deck_id: deckId, revision, name: deck.name, format: deck.format, cards, ...(sideboard.length && { sideboard }), ...(deck_looks && { deck_looks }), ...(side_looks && { side_looks }) };
    },
    cardLook,
    /** Every deck and sideboard card (no maybes) of the actor's own decks, or of one of them,
     * and its status in its deck's format. Callers hold `sql`. */
    ownedDeckCards(actor: Actor, deckId: number | null = null): Array<{ deck_id: number; format: string; oracle_id: string; role: DeckCapture["cards"][number]["role"]; quantity: number } & CheckedCard> {
      authorizeHuman(actor);
      const rows = db.prepare(`SELECT dc.deck_id, d.format, dc.oracle_id, dc.role, dc.quantity, dc.side, c.name, c.type_line, c.oracle_text, c.color_identity, c.legalities FROM deck_cards dc
        JOIN decks d ON d.id = dc.deck_id JOIN cards c ON c.oracle_id = dc.oracle_id WHERE d.user_id = ? AND dc.maybe = 0 AND d.id = coalesce(?, d.id)`).all(actor.user_id, deckId) as never as Array<{ format: string; legalities: string }>;
      return rows.map(({ legalities, ...row }) => ({ ...row, legality: legalityIn(formatOf(row.format), legalities) })) as never;
    },
    /** Format legality and printed copy limits for precons. Callers hold `sql`. */
    cardRules(format: Format, ids: string[]) {
      const rows = db.prepare(`SELECT oracle_id, name, type_line, oracle_text, legalities FROM cards
        WHERE oracle_id IN (SELECT value FROM json_each(?))`).all(JSON.stringify(ids)) as { oracle_id: string; name: string; type_line: string; oracle_text: string; legalities: string }[];
      return new Map(rows.map(row => {
        const legality = legalityIn(format, row.legalities);
        return [row.oracle_id, { name: row.name, legality, limit: copyLimit(row, format, legality) }];
      }));
    },
    /** Shared catalog facts for a set of commanders. Callers hold sql. */
    commanderDisplay(ids: string[]) {
      const rows = db.prepare(`SELECT oracle_id, name, color_identity, image_art_crop, artist FROM cards
        WHERE oracle_id IN (SELECT value FROM json_each(?))`).all(JSON.stringify(ids)) as unknown as
        Array<Parameters<typeof creditedArt>[0] & { color_identity: string }>;
      return new Map(rows.map(row => [row.oracle_id, { colors: row.color_identity, art: creditedArt(row) }]));
    },
    /** What a deck goes by as it is now: its name and the art that stands for it. Callers hold `sql`. */
    deckFace(id: number) {
      const deck = db.prepare("SELECT name FROM decks WHERE id = ?").get(id) as { name: string } | undefined;
      return deck && { name: deck.name, art: deckFaces(db, [id])(id).commander_art };
    },
    /** Accounts' handles, the only name one player learns of another. Callers hold `sql`. */
    handles: (ids: readonly number[]) => new Map((db.prepare("SELECT id, handle FROM users WHERE id IN (SELECT value FROM json_each(?))").all(JSON.stringify(ids)) as { id: number; handle: string }[]).map(row => [row.id, row.handle])),
    lobbies: lobbyPort(db),
    /** A card's printed name, if the local card table has it. Callers hold `sql`. */
    cardName: (oracleId: string): string | undefined => (db.prepare("SELECT name FROM cards WHERE oracle_id=?").get(oracleId) as { name: string } | undefined)?.name,
    /** What a list of cards shows of each. Callers hold `sql`. */
    cardLines: (ids: readonly string[]) => new Map((db.prepare("SELECT oracle_id, name, mana_cost, cmc, type_line, image_normal FROM cards WHERE oracle_id IN (SELECT value FROM json_each(?))")
      .all(JSON.stringify(ids)) as { oracle_id: string; name: string; mana_cost: string | null; cmc: number; type_line: string; image_normal: string | null }[]).map(row => [row.oracle_id, row])),
    /** The picture of each card of the local card table that has one. Callers hold `sql`. */
    cardPictures: (ids: readonly string[]) => new Map((db.prepare("SELECT oracle_id, image_normal FROM cards WHERE image_normal IS NOT NULL AND oracle_id IN (SELECT value FROM json_each(?))")
      .all(JSON.stringify(ids)) as { oracle_id: string; image_normal: string }[]).map(row => [row.oracle_id, row.image_normal])),
    /** Self-hosted server records. Callers hold `sql` around each call. */
    servers: {
      /** Only the owner's UI session may host on a server; others see 404. */
      requireOwned: (actor: Actor, id: unknown): string => requireOwnedServer(db, actor, id).id,
      exists: (id: string): boolean => serverExists(db, id),
      connected: (id: string, version: string): void => recordServerConnection(db, id, version),
      disconnected: (id: string): void => recordServerDisconnection(db, id),
      /** The owner's servers, oldest first. */
      list: (actor: Actor): GameServerRecord[] => listServers(db, actor),
    },
  };
}
export type ApplicationPorts = ReturnType<typeof applicationPorts>;
export interface ApplicationRequest {
  req: IncomingMessage;
  res: ServerResponse;
  url: URL;
  actor: Actor;
  json(status: number, value: unknown): void;
  readJson(req: IncomingMessage): Promise<Record<string, any>>;
  readRequestBody(req: IncomingMessage): Promise<Buffer>;
}
/** A host-key-authenticated WebSocket upgrade on SERVER_RELAY_PATH. The
 * host has checked Host, refused any browser Origin and rate limited it. */
export interface ApplicationUpgrade {
  req: IncomingMessage;
  socket: Duplex;
  head: Buffer;
  principal: GameServerPrincipal;
}
/** Requests are authenticated and Origin/rate checked by the existing host,
 * then dispatched outside its handler-wide SQL reservation. */
export interface ApplicationExtension {
  matches(url: URL): boolean;
  handle(request: ApplicationRequest): Promise<void>;
  upgrade?(request: ApplicationUpgrade): void;
  /** A self-hosted server was removed and its key revoked. */
  revoked?(server_id: string): void;
  /** What only the game side knows and a lobby shows. Callers hold `sql`. */
  tables?: {
    serverStatus(server_id: string): "online" | "offline" | "update_required";
    /** The current host build and playable list, for binding Ready only. */
    rules(server_id: string): string | null;
    /** Undefined for a precon nobody can play. */
    precon(id: number): PublicDeck | undefined;
    /** What `user_id` chose for a lobby on that server. Undefined when it is not a
     * Commander deck of theirs or a precon. Callers hold `sql`. */
    deck(user_id: number, server_id: string, choice: DeckChoice): LobbyDeck | undefined;
    /** A game as this account's browser is told of it. */
    game(actor: Actor, id: string): unknown;
  };
  start(): void;
  close(): Promise<void>;
}
export type ApplicationFactory = (ports: ApplicationPorts) => ApplicationExtension;
