/** Public in-process application ports. No game runtime/SDK dependency. */
import type { IncomingMessage, ServerResponse } from "node:http";
import type { Duplex } from "node:stream";
import type { Allocation } from "./printings.ts";
import { creditedArt } from "./art.ts";
import type { Database } from "./sqlite.ts";
import type { Actor } from "./actor.ts";
import { requireDeckOwner, requireUi } from "./actor.ts";
import { accountInfo } from "./accounts.ts";
import { databaseGate } from "./auth-database.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { listServers, recordServerConnection, recordServerDisconnection, requireOwnedServer, serverExists, type GameServerPrincipal, type GameServerRecord } from "./servers.ts";
export { ServiceError } from "./errors.ts";
export type { GameServerPrincipal, GameServerRecord } from "./servers.ts";
/** Self-hosted servers dial this WebSocket path with their host key. */
export const SERVER_RELAY_PATH = "/api/servers/relay";
export type { Actor } from "./actor.ts";
export interface DeckCapture {
  /** Private binding data. Never part of a public decklist. */
  deck_looks?: Record<string, (string | null)[]>;
  deck_id: number;
  revision: number;
  cards: ReadonlyArray<{ oracle_id: string; role: "card" | "commander" | "companion"; quantity: number }>;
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
  const authorizeHuman = (actor: Actor) => { requireUi(actor, "launch or resume games"); accountInfo(db, actor); };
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
      const rows = db.prepare("SELECT oracle_id, role, quantity, printings FROM deck_cards WHERE deck_id=? AND maybe=0 ORDER BY oracle_id")
        .all(deckId) as unknown as (DeckCapture["cards"][number] & { printings: string })[];
      const looks: NonNullable<DeckCapture["deck_looks"]> = {};
      const cards = rows.map(({ printings, ...card }) => {
        if (printings !== "[]") {
          const copies = (JSON.parse(printings) as Allocation[]).flatMap(p =>
            Array<string | null>(p.quantity).fill(cardLook(card.oracle_id, p.id)));
          if (copies.some(Boolean)) looks[card.oracle_id] = copies;
        }
        return card;
      });
      return { deck_id: deckId, revision, cards, ...(Object.keys(looks).length && { deck_looks: looks }) };
    },
    cardLook,
    /** Every list card (no maybes) of the actor's own decks. Callers hold `sql`. */
    ownedDeckCards(actor: Actor): Array<{ deck_id: number; oracle_id: string; role: DeckCapture["cards"][number]["role"]; quantity: number }> {
      authorizeHuman(actor);
      return db.prepare("SELECT dc.deck_id, dc.oracle_id, dc.role, dc.quantity FROM deck_cards dc JOIN decks d ON d.id = dc.deck_id WHERE d.user_id = ? AND dc.maybe = 0").all(actor.user_id) as never;
    },
    /** Shared catalog facts for a set of commanders. Callers hold sql. */
    commanderDisplay(ids: string[]) {
      const rows = db.prepare(`SELECT oracle_id, name, color_identity, image_art_crop, artist FROM cards
        WHERE oracle_id IN (SELECT value FROM json_each(?))`).all(JSON.stringify(ids)) as unknown as
        Array<Parameters<typeof creditedArt>[0] & { color_identity: string }>;
      return new Map(rows.map(row => [row.oracle_id, { colors: row.color_identity, art: creditedArt(row) }]));
    },
    /** A card's printed name, if the local card table has it. Callers hold `sql`. */
    cardName: (oracleId: string): string | undefined => (db.prepare("SELECT name FROM cards WHERE oracle_id=?").get(oracleId) as { name: string } | undefined)?.name,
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
  /** Fields kept in private records and omitted from the extension's browser JSON. */
  readonly privateFields?: ReadonlySet<string>;
  matches(url: URL): boolean;
  handle(request: ApplicationRequest): Promise<void>;
  upgrade?(request: ApplicationUpgrade): void;
  /** A self-hosted server was removed and its key revoked. */
  revoked?(server_id: string): void;
  start(): void;
  close(): Promise<void>;
}
export type ApplicationFactory = (ports: ApplicationPorts) => ApplicationExtension;
