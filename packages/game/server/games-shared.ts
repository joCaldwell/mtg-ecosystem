import { ServiceError, type Actor, type ApplicationPorts, type FrozenLobby, type FrozenPerson, type LobbyProblem, type LobbyRequests } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import type { GameAdmission, GameCoordinatorOptions, GameIdentity, GameOpening, NativeGameAdapter, PreconDeck, SeatDeck, SeatGrant, StoredGame } from "../shared/contracts.ts";
import { ended, hash, playedDecks, sameIdentity, type createAdmissionChecker } from "./games-admission.ts";
import { interrupt, type createGameSupervisor } from "./games-supervision.ts";
import { precon } from "./bot-decks.ts";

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
  launched: (actor: Actor, requestId: string, inputHash: string) => StoredGame | null;
  newRecord: (format: string, deck: SeatDeck, others: SeatDeck[], identity: GameIdentity, server: string | undefined) => StoredGame;
  insertLaunch: (actor: Actor, requestId: string, inputHash: string, record: StoredGame) => void;
  writeRecord: (record: StoredGame) => boolean;
  dropPrepared: (userId: number) => void;
  admissions: ReturnType<typeof createAdmissionChecker>;
  supervisor: ReturnType<typeof createGameSupervisor>;
}

/** Undoes a start's reservation and says why. */
class Refused extends Error {
  problem: LobbyProblem;
  constructor(problem: LobbyProblem) { super(problem.kind); this.problem = problem; }
}

/** Games with several people: how one starts from its lobby, and how a guest leaves one. */
export function createSharedGames(ctx: SharedContext) {
  const { ports, options, sql, isClosed, adapterFor, browserQualified, owns, seated, occupied, launched, newRecord, insertLaunch, writeRecord, dropPrepared, admissions, supervisor } = ctx;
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
  const refusal = (admission: GameAdmission): LobbyProblem =>
    admission.state === "unsupported" ? { kind: "deck", seat: admission.seat }
      : admission.state === "unavailable" && admission.reason === "server_offline" ? { kind: "server_offline" } : { kind: "failed" };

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
    const { server_id: server } = lobby, seats = lobby.seats.filter((seat): seat is FrozenPerson & { deck: { precon: number } } => !seat.bot && "precon" in seat.deck);
    dropPrepared(actor.user_id);
    let record: StoredGame;
    try {
      if (seats[0]?.user_id !== actor.user_id || seats.length < 2 || seats.length !== lobby.seats.length || seats.some(({ seat }, at) => seat !== at)) throw new Refused({ kind: "failed" });
      const decks = seats.map(({ seat, deck }): PreconDeck => { const found = precon(deck.precon, DEFAULT_FORMAT); if (!found) throw new Refused({ kind: "deck", seat }); return found; });
      // Only now do the lists leave the site.
      const { admission, decks: played } = await admissions.check(DEFAULT_FORMAT, decks, server, true, true);
      if (admission.state !== "supported" || !played) throw new Refused(refusal(admission));
      if (!admission.launch_ready) throw new Refused({ kind: "update_required" });
      const [player, ...others] = playedDecks(decks, played);
      record = await sql(() => transaction(() => {
        if (isClosed() || !sameIdentity(ready(actor, lobby).identity, admission.identity)) throw new Refused({ kind: "failed" });
        const fresh: StoredGame = { ...newRecord(DEFAULT_FORMAT.id, player, others, admission.identity, server), modes: seats.map(() => "person" as const), shared: true };
        insertLaunch(actor, request_id, inputHash, fresh);
        const sit = db.prepare("INSERT INTO game_people(game_id,seat,user_id,handle) VALUES(?,?,?,?)");
        for (const { seat, user_id, handle } of seats) sit.run(fresh.id, seat, user_id, handle);
        lobbies.commit(lobby_id, revision, fresh.id);
        return fresh;
      }));
    } catch (error) {
      const problem: LobbyProblem = error instanceof Refused ? error.problem : error instanceof ServiceError && error.status === 409 ? { kind: "changed" } : { kind: "failed" };
      await sql(() => transaction(() => lobbies.release(lobby_id, revision, problem)));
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
