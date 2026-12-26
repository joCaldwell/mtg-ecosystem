import { ServiceError, type Actor, type ApplicationPorts, type DeckCheck, type FrozenLobby, type FrozenPerson, type LobbyProblem, type LobbyRequests } from "@mtg-ecosystem/deck-builder/application";
import { DEFAULT_FORMAT, playersFit } from "@mtg-ecosystem/deck-builder/formats";
import type { GameAdmission, GameCoordinatorOptions, GameDeck, GameIdentity, GameOpening, GameView, NativeGameAdapter, PassAnswer, PassRequest, SayAnswer, SeatDeck, SeatGrant, SeatMode, StoredGame } from "../shared/contracts.ts";
import { ended, hash, playedDecks, sameIdentity, type createAdmissionChecker } from "./games-admission.ts";
import { interrupt, type createGameSupervisor } from "./games-supervision.ts";
import { leaveMatch } from "./match-score.ts";
import { beginRecords } from "./game-records.ts";
import { precon } from "./bot-decks.ts";
import { gameViews, type Table } from "./game-view.ts";
import { playerOf, playing } from "./seat-players.ts";
import { replacementKey, withLands } from "./playable.ts";
import { AFTER_END_MS, NUDGE_WAIT_MS, parseSignal, type Signals } from "./signals.ts";

export type SharedLaunch = { problem: LobbyProblem } | { game: StoredGame; opening?: GameOpening };
export interface SharedContext {
  ports: ApplicationPorts;
  options: GameCoordinatorOptions;
  sql: <T>(work: () => T) => Promise<T>;
  isClosed: () => boolean;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  owns: (actor: Actor, server: string | undefined) => void;
  now: () => number;
  table: Table;
  sitting: (actor: Actor, id: string) => { grant: SeatGrant; game: StoredGame };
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
  signals: Signals;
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

/** Games with several people: how one starts from its lobby, and how somebody leaves one, is passed for and comes back. */
export function createSharedGames(ctx: SharedContext) {
  const { ports, options, sql, isClosed, adapterFor, browserQualified, owns, now, table, sitting, occupied, ownDeck, launched, newRecord, insertLaunch, writeRecord, dropPrepared, admissions, supervisor, signals } = ctx;
  const { lobbies, transaction, database: db } = ports;
  const starting = new Map<string, Promise<SharedLaunch>>();
  /** A seat in a game with other people, to whoever has not left it. Callers hold `sql`. */
  const shares = (actor: Actor, id: string) => {
    const found = sitting(actor, id);
    if (!found.game.shared) throw new ServiceError("This game is no longer available.", 404);
    return found;
  };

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
  /** Recheck a personal deck even when its owner has given it to a bot. */
  function checked(user: number, choice: FrozenPerson["deck"], seat: number) {
    const check = options.lobbyDeck?.(user, choice)?.check;
    if (!check || check.state === "checking") throw new Refused({ kind: "failed" });
    if (check.state === "blocked") throw new Refused({ kind: "deck", seat });
    if (check.state === "changed") throw new Refused({ kind: "changed", seat });
    return check;
  }
  /** What a person agreed to play, read as theirs and never by the host's right:
   * their own deck at its revision, with exactly the lands they agreed to in it. */
  function dealt({ seat, user_id, deck: choice, replacements }: FrozenPerson): Dealt {
    const found = "precon" in choice ? precon(choice.precon, DEFAULT_FORMAT) : ownDeck(user_id, choice.deck_id, choice.revision);
    if (!found) throw new Refused({ kind: "precon" in choice ? "deck" : "changed", seat });
    const check = checked(user_id, choice, seat);
    if ((check.state === "lands" ? check.key : replacementKey([])) !== replacementKey(replacements ?? [])) throw new Refused({ kind: "changed", seat });
    if (!replacements?.length) return { deck: found, fill: false };
    const deck = withLands(found, replacements);
    return { deck: { ...deck, sha256: hash(deck.cards) }, fill: false };
  }
  /** A bot's own deck is the host's, read by nobody else's right. */
  const deals = (host: Actor, seats: FrozenLobby["seats"]): Dealt[] => seats.map(seat => {
    if (!seat.bot) return dealt(seat);
    const own = "deck_id" in seat.deck, deck = "deck_id" in seat.deck ? ownDeck(host.user_id, seat.deck.deck_id, seat.deck.revision) : precon(seat.deck.precon, DEFAULT_FORMAT);
    if (!deck) throw new Refused({ kind: own ? "changed" : "deck", seat: seat.seat });
    if (own) checked(host.user_id, seat.deck, seat.seat);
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
        beginRecords(db, fresh, seats.flatMap(seat => seat.bot ? [] : [seat]));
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
    /** Somebody gives up their seat for good. A bot plays on, or the game ends if no other person plays.
     * The answer is the last view a guest gets. */
    async leave(actor: Actor, id: string): Promise<GameView> {
      return supervisor.exclusive(id, (await sql(() => shares(actor, id))).game, async () => {
        const { game, grant } = await sql(() => transaction(() => {
          const { game, grant } = shares(actor, id);
          if (ended(game)) throw new ServiceError("This game has already ended.", 409);
          if (game.out?.includes(grant.seat)) throw new ServiceError("You are already out of this game.", 409);
          db.prepare("UPDATE game_people SET revoked_at=? WHERE game_id=? AND seat=?").run(now(), id, grant.seat);
          const last = game.state === "paused" ? supervisor.lastGone(game) : undefined;
          if (last !== undefined) { interrupt(game, "person_gone", last); writeRecord(game); }
          supervisor.goneSeats(game);
          return { game, grant };
        }));
        if (ended(game)) await supervisor.stopEnded(game, "person_gone");
        // The host may already have a result; otherwise the bot sits down now, not at the next sweep.
        else if (game.state !== "paused") await supervisor.reconcile(game);
        return sql(() => gameViews(ports, actor, table)(game, { ...grant, ...(grant.owner && { left: true as const }) }));
      });
    },
    /** Somebody asks the table to pass for a person who is away. */
    async pass(actor: Actor, id: string, { seat, changes }: PassRequest): Promise<PassAnswer> {
      return supervisor.exclusive(id, (await sql(() => shares(actor, id))).game, async () => {
        const seen = () => sql(() => { const { game, grant } = shares(actor, id); return { game, grant, gone: supervisor.goneSeats(game) }; });
        let { game, grant, gone } = await seen();
        const native = adapterFor(game);
        if (game.modes[seat] !== "person") throw new ServiceError("Nobody can be passed for there.");
        if (!ended(game) && !playing(game, gone).includes(grant.seat)) throw new ServiceError("You aren't playing in this game any more.", 409);
        const may = () => playing(game, gone).includes(grant.seat) && !isClosed() && !!native?.lifecycle_qualified && browserQualified(game, native) && seat !== grant.seat && !gone.includes(seat) && playerOf(game, seat).changes === changes && table.passable(game, seat);
        const known = () => game.waits.find(wait => wait.seat === seat)?.host_since ?? null;
        try {
          // The decision the site last read may have gone by without them, so a stale one is read once more.
          for (let left = 2, again = true; again && left && may(); left--) {
            again = (await supervisor.changePlayer(native!, game, seat, { to: "passive", waiting_since: known() })).state === "stale";
            if (!again) break;
            await supervisor.reconcile(game);
            // Whoever asked may be out or gone by now.
            ({ grant, gone } = await seen());
          }
        } catch (error) { if (error instanceof ServiceError) throw error; throw new ServiceError("The game isn't answering right now. Try again in a minute.", 503); }
        finally { if (!ended(game)) await supervisor.save(game); }
        return { passed: !ended(game) && playerOf(game, seat).player === "passive", game: await sql(() => gameViews(ports, actor, table)(game)) };
      });
    },
    /** Gives a person their seat back from whoever played it meanwhile, and says who did. */
    async back(actor: Actor, id: string): Promise<Exclude<SeatMode, "person"> | undefined> {
      const { game: before, grant } = await sql(() => shares(actor, id));
      if (playerOf(before, grant.seat).player === "person") return undefined;
      return supervisor.exclusive(id, before, async () => {
        const { game } = await sql(() => shares(actor, id)), native = adapterFor(game), { player } = playerOf(game, grant.seat);
        if (player === "person" || isClosed() || game.state !== "active" || !native || !browserQualified(game, native)) return undefined;
        const give = () => supervisor.changePlayer(native, game, grant.seat, { to: "person", waiting_since: null });
        let answer = await give();
        if (answer.state === "stale" && answer.player !== "person") answer = await give();
        await supervisor.save(game);
        return answer.player === "person" ? player : undefined;
      });
    },
    /** A fixed phrase or a nudge, in memory on the site only. Seat comes from
     * `shares`, never from the body; every nudge refusal is `{ sent: false }`. */
    say(actor: Actor, id: string, raw: unknown): Promise<SayAnswer> {
      return sql(() => {
        const { game, grant } = shares(actor, id);
        const kind = parseSignal(raw);
        if (kind === "nudge") {
          const gone = supervisor.goneSeats(game);
          if (game.state !== "active" || game.out?.includes(grant.seat) || playerOf(game, grant.seat).player !== "person" || game.waits.some(wait => wait.seat === grant.seat)) return { sent: false };
          const targets = game.modes.flatMap((mode, seat) =>
            mode === "person" && seat !== grant.seat && !gone.includes(seat) && !game.out?.includes(seat)
            && playerOf(game, seat).player === "person" && (table.waited(game, seat) ?? 0) >= NUDGE_WAIT_MS ? [seat] : []);
          return { sent: signals.nudge(id, grant.seat, targets) };
        }
        if (ended(game) && now() - (game.completed_at ?? game.updated_at) > AFTER_END_MS) return { sent: false };
        return { sent: signals.phrase(id, grant.seat, kind) };
      });
    },
  };
}
