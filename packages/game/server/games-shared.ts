import { ServiceError, type Actor, type ApplicationPorts, type DeckCheck, type FrozenLobby, type FrozenPerson, type LobbyProblem, type LobbyRequests } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT, playersFit } from "@mtg-ecosystem/deck-builder/formats";
import type { GameAdmission, GameCoordinatorOptions, GameDeck, GameIdentity, GameOpening, NativeGameAdapter, SeatDeck, SeatGrant, StoredGame } from "../shared/contracts.ts";
import { ended, hash, playedDecks, sameIdentity, type createAdmissionChecker } from "./games-admission.ts";
import { interrupt, type createGameSupervisor } from "./games-supervision.ts";
import { leaveMatch } from "./match-score.ts";
import { precon } from "./bot-decks.ts";
import { replacementKey, withLands } from "./playable.ts";

export type SharedLaunch = { problem: LobbyProblem } | { game: StoredGame; opening?: GameOpening };
export interface SharedContext {
  ports: ApplicationPorts;
  options: GameCoordinatorOptions;
  sql: <T>(work: () => T) => Promise<T>;
  isClosed: () => boolean;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  owns: (actor: Actor, server: string | undefined) => void;
  seated: (actor: Actor, id: string) => { grant: SeatGrant; game: StoredGame };
  occupied: (userId: number) => boolean;
  /** One of that account's Commander decks at that revision; null once it has moved on. */
  ownDeck: (user_id: number, deck_id: number, revision: number) => GameDeck | null;
  launched: (actor: Actor, requestId: string, inputHash: string) => StoredGame | null;
  newRecord: (format: string, deck: SeatDeck, others: SeatDeck[], identity: GameIdentity, server: string | undefined) => StoredGame;
  insertLaunch: (actor: Actor, requestId: string, inputHash: string, record: StoredGame) => void;
  writeRecord: (record: StoredGame) => boolean;
  dropPrepared: (userId: number) => void;
  admissions: ReturnType<typeof createAdmissionChecker>;
  supervisor: ReturnType<typeof createGameSupervisor>;
}

type Blocked = Extract<DeckCheck, { state: "blocked" }>;
/** A seat's deck as it goes to the host, and whether the host fills it. */
interface Dealt { deck: SeatDeck; fill: boolean }
/** Undoes a start's reservation and says why. */
class Refused extends Error {
  problem: LobbyProblem;
  /** What the host said of that seat's deck, for its owner alone. */
  deck?: Blocked;
  constructor(problem: LobbyProblem, deck?: Blocked) { super(problem.kind); this.problem = problem; if (deck) this.deck = deck; }
}

/** Games with several people: how one starts from its lobby, and how a guest leaves one. */
export function createSharedGames(ctx: SharedContext) {
  const { ports, options, sql, isClosed, adapterFor, browserQualified, owns, seated, occupied, ownDeck, launched, newRecord, insertLaunch, writeRecord, dropPrepared, admissions, supervisor } = ctx;
  const { lobbies, transaction, database: db } = ports;
  const starting = new Map<string, Promise<SharedLaunch>>();

  /** What only the coordinator knows: the host's server is here on a build this
   * site runs, and nobody in the lobby has another game open. */
  function ready(actor: Actor, { server_id: server, seats }: FrozenLobby): NativeGameAdapter {
    owns(actor, server);
    const status = options.servers?.status(server).status ?? "offline", native = adapterFor({ server });
    if (status === "update_required") throw new Refused({ kind: "update_required" });
    if (status !== "online" || !native) throw new Refused({ kind: "server_offline" });
    if (!native.lifecycle_qualified || !browserQualified({ server }, native)) throw new Refused({ kind: "update_required" });
    const busy = seats.find(seat => !seat.bot && occupied(seat.user_id));
    if (busy) throw new Refused({ kind: "busy", seat: busy.seat });
    return native;
  }
  function refusal(admission: GameAdmission): Refused {
    if (admission.state !== "unsupported") return new Refused({ kind: admission.state === "unavailable" && admission.reason === "server_offline" ? "server_offline" : "failed" });
    const cards = (admission.unplayable ?? []).map(({ oracle_id, name }) => ({ oracle_id, name: name ?? oracle_id }));
    return new Refused({ kind: "deck", seat: admission.seat }, { state: "blocked", reason: cards.length ? "cards" : "refused", cards });
  }
  /** What a person agreed to play, read as theirs and never by the host's right:
   * their own deck at its revision, with exactly the lands they agreed to in it. */
  function dealt({ seat, user_id, deck: choice, replacements }: FrozenPerson): Dealt {
    const found = "precon" in choice ? precon(choice.precon, DEFAULT_FORMAT) : ownDeck(user_id, choice.deck_id, choice.revision);
    if (!found) throw new Refused({ kind: "precon" in choice ? "deck" : "changed", seat });
    // Until every lobby asks, the host fills a precon as it does a bot's.
    if ("precon" in choice && !replacements) return { deck: found, fill: true };
    const check = options.lobbyDeck?.(user_id, choice)?.check;
    if (!check || check.state === "checking") throw new Refused({ kind: "failed" });
    if (check.state === "blocked") throw new Refused({ kind: "deck", seat });
    if (check.state === "changed" || (check.state === "lands" ? check.key : replacementKey([])) !== replacementKey(replacements ?? [])) throw new Refused({ kind: "changed", seat });
    if (!replacements?.length) return { deck: found, fill: false };
    const deck = withLands(found, replacements);
    return { deck: { ...deck, sha256: hash(deck.cards) }, fill: false };
  }
  /** A bot's own deck is the host's, read by nobody else's right. */
  const deals = (host: Actor, seats: FrozenLobby["seats"]): Dealt[] => seats.map(seat => {
    if (!seat.bot) return dealt(seat);
    const own = "deck_id" in seat.deck, deck = "deck_id" in seat.deck ? ownDeck(host.user_id, seat.deck.deck_id, seat.deck.revision) : precon(seat.deck.precon, DEFAULT_FORMAT);
    if (!deck) throw new Refused({ kind: own ? "changed" : "deck", seat: seat.seat });
    return { deck, fill: true };
  });

  async function begin(actor: Actor, { lobby_id, revision, request_id }: LobbyRequests["start"]): Promise<SharedLaunch> {
    const inputHash = hash(["shared", lobby_id, revision]);
    const previous = await sql(() => launched(actor, request_id, inputHash));
    if (previous) {
      // Asking again gets a start going that its server lost, but is no Resume: any other pause stays.
      if (ended(previous) || previous.state === "paused" && (previous.pause !== "native_unavailable" || previous.absent_since == null)) return { game: previous };
      return supervisor.runOpened(actor, previous);
    }
    const lobby = await sql(() => transaction(() => {
      const frozen = lobbies.freeze(actor, lobby_id, revision);
      if ("problem" in frozen) return frozen;
      try { ready(actor, frozen); return frozen; }
      catch (error) {
        if (!(error instanceof Refused)) throw error;
        lobbies.release(lobby_id, revision, error.problem);
        return { problem: error.problem };
      }
    }));
    if ("problem" in lobby) return lobby;
    const { server_id: server, seats } = lobby;
    dropPrepared(actor.user_id);
    let record: StoredGame;
    try {
      const first = seats[0];
      if (!first || first.bot || first.user_id !== actor.user_id || !playersFit(DEFAULT_FORMAT, seats.length) || seats.some(({ seat }, at) => seat !== at)) throw new Refused({ kind: "failed" });
      const sent = await sql(() => deals(actor, seats)), decks = sent.map(({ deck }) => deck);
      // Only now do the lists leave the site.
      const { admission, decks: played } = await admissions.check(DEFAULT_FORMAT, decks, server, sent.map(({ fill }) => fill), true);
      if (admission.state !== "supported" || !played) throw refusal(admission);
      if (!admission.launch_ready) throw new Refused({ kind: "update_required" });
      const [player, ...others] = playedDecks(decks, played, sent.map(({ fill }) => fill));
      record = await sql(() => transaction(() => {
        if (isClosed() || !sameIdentity(ready(actor, lobby).identity, admission.identity)) throw new Refused({ kind: "failed" });
        // Whoever changed their deck while the host looked at it agreed to another one.
        const latest = deals(actor, seats), moved = latest.findIndex(({ deck }, seat) => deck.sha256 !== decks[seat]!.sha256);
        if (moved >= 0) throw new Refused({ kind: "changed", seat: moved });
        const fresh: StoredGame = { ...newRecord(DEFAULT_FORMAT.id, player, others, admission.identity, server), modes: seats.map(({ bot }) => bot ? "bot" as const : "person" as const), shared: true, lobby_id };
        insertLaunch(actor, request_id, inputHash, fresh);
        const sit = db.prepare("INSERT INTO game_people(game_id,seat,user_id,handle) VALUES(?,?,?,?)");
        for (const seat of seats) if (!seat.bot) { sit.run(fresh.id, seat.seat, seat.user_id, seat.handle); leaveMatch(db, seat.user_id); }
        lobbies.commit(lobby_id, revision, fresh.id);
        return fresh;
      }));
    } catch (error) {
      const problem: LobbyProblem = error instanceof Refused ? error.problem : error instanceof ServiceError && error.status === 409 ? { kind: "changed" } : { kind: "failed" };
      await sql(() => transaction(() => lobbies.release(lobby_id, revision, problem, error instanceof Refused && problem.seat !== undefined && !seats[problem.seat]?.bot ? error.deck : undefined)));
      return { problem };
    }
    // A check that finished meanwhile may have prepared another one.
    dropPrepared(actor.user_id);
    return supervisor.runOpened(actor, record);
  }

  return {
    /** The host starts their lobby's game. The same request again finds the same game. */
    start(actor: Actor, request: LobbyRequests["start"]): Promise<SharedLaunch> {
      if (isClosed()) throw new ServiceError("Games are unavailable right now. Try again in a minute.", 503);
      const key = JSON.stringify([actor.user_id, request.lobby_id, request.revision, request.request_id]);
      const running = starting.get(key) ?? begin(actor, request).finally(() => { starting.delete(key); });
      starting.set(key, running);
      return running;
    },
    /** A guest gives up a game that stands still, which ends it without a result. */
    async leave(actor: Actor, id: string): Promise<StoredGame> {
      const guest = () => {
        const seat = seated(actor, id);
        if (!seat.game.shared || seat.grant.owner) throw new ServiceError("This game is no longer available.", 404);
        return seat;
      };
      return supervisor.exclusive(id, (await sql(guest)).game, async () => {
        const record = await sql(() => transaction(() => {
          const { game, grant } = guest();
          if (ended(game)) throw new ServiceError("This game has already ended.", 409);
          if (game.out?.includes(grant.seat)) throw new ServiceError("You are already out of this game.", 409);
          if (game.state !== "paused") throw new ServiceError("The game is running. Concede to get out of it.", 409);
          interrupt(game, "person_gone", grant.seat);
          writeRecord(game);
          return game;
        }));
        await supervisor.stopEnded(record, "person_gone");
        return record;
      });
    },
  };
}
