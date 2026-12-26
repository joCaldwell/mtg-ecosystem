import { randomBytes, randomInt } from "node:crypto";
import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { formatOf, sizeFits, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { GameAdmission, GameCards, GameCoordinatorOptions, GameDeck, GameIdentity, GameLaunchResult, MatchGameRequest, MatchView, NativeGameAdapter, SeatDeck, Sideboard, StoredGame } from "../shared/contracts.ts";
import { hash, playedDecks, publicIdentity, sameIdentity, unavailable, type createAdmissionChecker } from "./games-admission.ts";
import type { createGameSupervisor } from "./games-supervision.ts";
import { faceOf, seatFacts } from "./game-view.ts";
import { OWNED_LIMIT } from "./playable.ts";
import { closeMatch, isMatch, leaveMatch, matchSummary } from "./match-score.ts";

type Result = GameLaunchResult<GameAdmission, StoredGame>;
type Stale = Extract<GameAdmission, { state: "stale_revision" }>;
type Row = { id: string; user_id: number; input_hash: string; format: string; server: string | null; registered: string; first_chooser: number; title: string | null };
export interface MatchContext {
  ports: ApplicationPorts;
  options: GameCoordinatorOptions;
  sql: <T>(work: () => T) => Promise<T>;
  now: () => number;
  adapterFor: (game: { server?: string }) => NativeGameAdapter | undefined;
  browserQualified: (game: { server?: string }, adapter: NativeGameAdapter) => boolean;
  owns: (actor: Actor, server: string | undefined) => void;
  requireNoOpenGame: (actor: Actor) => void;
  launched: (actor: Actor, requestId: string, inputHash: string) => StoredGame | null;
  newRecord: (format: string, deck: SeatDeck, others: SeatDeck[], identity: GameIdentity, server: string | undefined) => StoredGame;
  insertLaunch: (actor: Actor, requestId: string, inputHash: string, record: StoredGame, title?: string | null) => void;
  dropPrepared: (userId: number) => void;
  resume: (actor: Actor, id: string) => Promise<Result>;
  endGame: (actor: Actor, id: string) => Promise<StoredGame>;
  ownRefusal: (admission: GameAdmission) => GameAdmission;
  admissions: ReturnType<typeof createAdmissionChecker>;
  supervisor: ReturnType<typeof createGameSupervisor>;
}
/** A match to begin: `capture` reads each seat's deck, again before anything is saved. */
export interface MatchStart {
  format: Format;
  length: number;
  requestId: string;
  inputHash: string;
  server: string | undefined;
  title: string | null;
  /** Precons are raw lists, whose unplayable cards the host replaces. */
  fill: boolean;
  capture: () => SeatDeck[] | Stale;
}

const total = (cards: Sideboard) => cards.reduce((n, card) => n + card.quantity, 0);
const counts = (...piles: Sideboard[]) => {
  const copies = new Map<string, number>();
  for (const { oracle_id, quantity } of piles.flat()) copies.set(oracle_id, (copies.get(oracle_id) ?? 0) + quantity);
  return copies;
};

/** The registered deck with its cards split anew. A copy that moves takes its
 * look from the end of one pile to the end of the other. */
function split(format: Format, registered: SeatDeck, deck: Sideboard, sideboard: Sideboard): SeatDeck {
  const had = counts(registered.cards, registered.sideboard ?? []), has = counts(deck, sideboard);
  if (has.size !== had.size || [...had].some(([id, n]) => has.get(id) !== n)) throw new ServiceError("Deck and sideboard must hold exactly the cards you began the match with.", 409);
  if (!sizeFits(format, total(deck)) || total(deck) > OWNED_LIMIT || total(sideboard) > format.sideboard) throw new ServiceError(`Your deck needs ${format.deck.min} to ${format.deck.max ?? OWNED_LIMIT} cards, your sideboard ${format.sideboard} or fewer.`, 409);
  const cards: GameCards = deck.map(({ oracle_id, quantity }) => ({ oracle_id, role: registered.cards.find(c => c.oracle_id === oracle_id)?.role ?? "card", quantity }));
  if ("precon" in registered) return { ...registered, cards, sideboard, sha256: hash(cards) };
  const { deck_looks = {}, side_looks = {}, sha256: _, ...own } = registered as GameDeck;
  const before = counts(registered.cards), looks: NonNullable<GameDeck["deck_looks"]> = {};
  for (const { oracle_id: id, quantity } of cards) {
    const kept = before.get(id) ?? 0, beside = had.get(id)! - kept;
    const main = deck_looks[id] ?? Array<null>(kept).fill(null), side = side_looks[id] ?? Array<null>(beside).fill(null);
    const copies = quantity <= kept ? main.slice(0, quantity) : [...main, ...side.slice(beside - (quantity - kept))];
    if (copies.some(Boolean)) looks[id] = copies;
  }
  const played = { deck_id: own.deck_id, revision: own.revision, cards, ...(Object.keys(looks).length && { deck_looks: looks }) };
  return { ...played, sideboard, sha256: hash(played) };
}

/** Matches of several games. The host never learns of one: each game is a game
 * of its own, whose decks and first player the site names. */
export function createMatches(ctx: MatchContext) {
  const { ports, options, sql, now, adapterFor, browserQualified, owns, requireNoOpenGame, launched, newRecord, insertLaunch, dropPrepared, resume, endGame, ownRefusal, admissions, supervisor } = ctx;
  const { database: db, transaction } = ports;
  const draw = options.draw ?? ((seats: number) => randomInt(seats));

  /** Callers hold `sql`. */
  function own(actor: Actor, id: string): Row {
    ports.authorizeHuman(actor);
    const row = db.prepare("SELECT * FROM game_matches WHERE id=? AND user_id=?").get(id, actor.user_id) as Row | undefined;
    if (!row) throw new ServiceError("This match is no longer available.", 404);
    return row;
  }
  const last = (id: string): StoredGame | undefined => {
    const row = db.prepare("SELECT record_json FROM game_launches WHERE match_id=? ORDER BY match_number DESC LIMIT 1").get(id) as { record_json: string } | undefined;
    return row && JSON.parse(row.record_json) as StoredGame;
  };
  /** CR 103.1: the loser of the last game chooses, after a draw whoever chose for it. */
  const chooserAfter = (row: Row, game: StoredGame | undefined): number =>
    !game ? row.first_chooser : game.outcome?.kind === "win" ? game.modes.findIndex((_mode, seat) => seat !== (game.outcome as { winner: number }).winner) : game.match!.chooser;

  function view(row: Row): MatchView {
    const summary = matchSummary(db, row.id), game = last(row.id), registered = JSON.parse(row.registered) as SeatDeck[];
    const waits = !summary.closed && (!game || game.state === "completed");
    const facts = seatFacts(ports), mine = registered[0]!, now = counts(game?.deck.cards ?? mine.cards), copies = counts(mine.cards, mine.sideboard ?? []);
    const lines = waits && game ? ports.cardLines([...copies.keys()]) : null;
    return { ...summary, format: row.format, title: row.title, ...(row.server && { server: row.server }), seats: registered.map(deck => facts(faceOf(deck))),
      next: !waits ? null : { number: (game?.match?.number ?? 0) + 1, after: game?.id ?? null, choose: chooserAfter(row, game) === 0,
        pool: lines && Array.from(copies, ([oracle_id, count]) => {
          const deck = now.get(oracle_id) ?? 0, line = lines.get(oracle_id);
          return { name: oracle_id, mana_cost: null, cmc: 0, type_line: "", image_normal: null, ...line, oracle_id, deck, sideboard: count - deck };
        }) } };
  }
  /** Whether the host that admitted the decks is still the one to play on. */
  const hostStands = (server: string | undefined, identity: GameIdentity) => {
    const host = adapterFor({ server });
    return !!host && browserQualified({ server }, host) && sameIdentity(identity, host.identity);
  };
  const recordOf = (row: Row, decks: SeatDeck[], identity: GameIdentity, number: number, chooser: number, starting_player: number): StoredGame => {
    const [player, ...others] = decks as [SeatDeck, ...SeatDeck[]];
    return { ...newRecord(row.format, player, others, identity, row.server ?? undefined), match: { id: row.id, number, chooser }, starting_player };
  };
  const begun = (actor: Actor, requestId: string, inputHash: string): Row | null => {
    ports.authorizeHuman(actor);
    const row = db.prepare("SELECT * FROM game_matches WHERE user_id=? AND request_id=?").get(actor.user_id, requestId) as Row | undefined;
    if (row && row.input_hash !== inputHash) throw new ServiceError("This start request was already used for another deck. Reload the page and try again.", 409);
    return row ?? null;
  };
  /** A match as a start found or made it: its first game, or the choice it waits for. */
  async function opened(actor: Actor, row: Row): Promise<Result> {
    const { match, first } = await sql(() => { const match = view(own(actor, row.id)); return { match, first: match.games[0] }; });
    if (first) return resume(actor, first.id);
    const native = adapterFor({ server: row.server ?? undefined });
    return { admission: native ? { state: "supported", identity: publicIdentity(native.identity), launch_ready: true } : unavailable(row.server ? "server_offline" : "native_unconfigured"), match };
  }

  async function start(actor: Actor, { format, length, requestId, inputHash, server, title, fill, capture }: MatchStart): Promise<Result> {
    const previous = await sql(() => begun(actor, requestId, inputHash));
    dropPrepared(actor.user_id);
    if (previous) return opened(actor, previous);
    const read = () => {
      owns(actor, server);
      const decks = capture();
      if (!("state" in decks) && (!isMatch(format, length) || decks.length !== format.players.min)) throw new ServiceError(`${format.name} has no best of ${length}.`);
      return decks;
    };
    const decks = await sql(() => transaction(read));
    if ("state" in decks) return { admission: decks };
    const { admission, decks: played } = await admissions.check(format, decks, server, fill, true);
    if (admission.state !== "supported" || !admission.launch_ready || !played) return { admission };
    const saved = await sql(() => transaction((): Stale | { row: Row; record?: StoredGame } | null => {
      const latest = read();
      if ("state" in latest) return latest;
      const existing = begun(actor, requestId, inputHash);
      if (existing) return { row: existing };
      if (!hostStands(server, admission.identity)) return null;
      requireNoOpenGame(actor);
      leaveMatch(db, actor.user_id);
      const registered = playedDecks(latest, played), chooser = draw(registered.length), id = randomBytes(16).toString("hex");
      db.prepare("INSERT INTO game_matches(id,user_id,request_id,input_hash,format,length,server,registered,first_chooser,title,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .run(id, actor.user_id, requestId, inputHash, format.id, length, server ?? null, JSON.stringify(registered), chooser, title, now());
      const row = own(actor, id);
      if (chooser === 0) return { row };
      // A bot always goes first when it may choose.
      const record = recordOf(row, registered, admission.identity, 1, chooser, chooser);
      insertLaunch(actor, requestId, inputHash, record, title);
      return { row, record };
    }));
    // A check that finished meanwhile may have prepared another one.
    dropPrepared(actor.user_id);
    if (!saved) return { admission: { ...admission, launch_ready: false } };
    if ("state" in saved) return { admission: saved };
    return saved.record ? { admission, ...await supervisor.runOpened(actor, saved.record) } : opened(actor, saved.row);
  }

  /** What the next game is to be, or why the request can't have it. Callers hold `sql`. */
  function plan(actor: Actor, id: string, { after, deck, sideboard, first }: MatchGameRequest) {
    const row = own(actor, id), { closed } = matchSummary(db, id), game = last(id), registered = JSON.parse(row.registered) as SeatDeck[];
    if (closed) throw new ServiceError("This match is over.", 409);
    if ((game?.id ?? null) !== after) throw new ServiceError("This match has moved on. Reload the page.", 409);
    if (game && game.state !== "completed") throw new ServiceError("Finish the game you're in first.", 409);
    const chooser = chooserAfter(row, game);
    if (chooser === 0 && first === undefined) throw new ServiceError("Choose whether to go first or second.");
    if (chooser !== 0 && first !== undefined) throw new ServiceError("Your opponent chooses who goes first.", 409);
    if (!game === !!(deck || sideboard)) throw new ServiceError(game ? "Send your deck and your sideboard." : "Cards can move between the deck and the sideboard after the first game.");
    const decks = game ? [split(formatOf(row.format), registered[0]!, deck ?? [], sideboard ?? []), ...registered.slice(1)] : registered;
    return { row, decks, number: (game?.match?.number ?? 0) + 1, chooser, starter: first === false ? 1 : chooser };
  }

  /** The next game of a match. The same request finds the same game; once it has begun, any other is refused. */
  async function next(actor: Actor, id: string, request: MatchGameRequest): Promise<Result> {
    const inputHash = hash(["match", id, request.after, request.deck ?? null, request.sideboard ?? null, request.first ?? null]);
    const previous = await sql(() => launched(actor, request.request_id, inputHash));
    dropPrepared(actor.user_id);
    if (previous) return resume(actor, previous.id);
    const { row, decks } = await sql(() => plan(actor, id, request));
    const server = row.server ?? undefined;
    await sql(() => owns(actor, server));
    const { admission } = await admissions.check(formatOf(row.format), decks, server, false, true);
    if (admission.state === "unsupported" && admission.code === "deck" && !admission.deck_issues?.includes("outside_with_sideboard")) {
      // The match began with these very cards, so the rules or the release have changed since.
      // Another request may have started the game meanwhile, which `plan` refuses.
      await sql(() => transaction(() => { plan(actor, id, request); closeMatch(db, id, "refused"); }));
      return { admission: ownRefusal(admission) };
    }
    if (admission.state !== "supported" || !admission.launch_ready) return { admission: ownRefusal(admission) };
    const saved = await sql(() => transaction(() => {
      const existing = launched(actor, request.request_id, inputHash);
      if (existing) return { existing };
      const { row, decks, number, chooser, starter } = plan(actor, id, request);
      owns(actor, server);
      if (!hostStands(server, admission.identity)) return null;
      requireNoOpenGame(actor);
      const record = recordOf(row, decks, admission.identity, number, chooser, starter);
      insertLaunch(actor, request.request_id, inputHash, record, row.title);
      return { record };
    }));
    dropPrepared(actor.user_id);
    if (!saved) return { admission: { ...admission, launch_ready: false } };
    if (saved.existing) return resume(actor, saved.existing.id);
    return { admission, ...await supervisor.runOpened(actor, saved.record) };
  }

  return {
    start, next,
    get: (actor: Actor, id: string) => sql(() => view(own(actor, id))),
    open: (actor: Actor) => sql(() => {
      ports.authorizeHuman(actor);
      const row = db.prepare("SELECT * FROM game_matches WHERE user_id=? AND closed_reason IS NULL").get(actor.user_id) as Row | undefined;
      return row ? view(row) : null;
    }),
    /** Its owner gives the match up, and the game it is in with it. */
    async end(actor: Actor, id: string): Promise<MatchView> {
      const { closed, next, games } = await sql(() => view(own(actor, id)));
      if (closed) throw new ServiceError("This match is already over.", 409);
      if (next) await sql(() => transaction(() => {
        if (!view(own(actor, id)).next) throw new ServiceError("This match has moved on. Reload the page.", 409);
        closeMatch(db, id, "owner_ended");
      }));
      else await endGame(actor, games.at(-1)!.id);
      return sql(() => view(own(actor, id)));
    },
    /** A finished match once more, from the decks it was registered with. */
    again: (actor: Actor, id: string, requestId: string, inputHash: string): Promise<Result> => sql(() => {
      const row = own(actor, id), { length, closed } = matchSummary(db, id);
      if (!closed) throw new ServiceError("Finish this match first.", 409);
      return { row, length };
    }).then(({ row, length }) => start(actor, { format: formatOf(row.format), length, requestId, inputHash, server: row.server ?? undefined, title: null, fill: false, capture: () => JSON.parse(row.registered) as SeatDeck[] }))
      .then(result => ({ ...result, admission: ownRefusal(result.admission) })),
  };
}
