import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { GameCards, GameIdentity, GameOutcome, GameSeatView, GameView, MatchSummary, OwnResult, SeatDeck, StoredGame } from "../shared/contracts.ts";
import { ended } from "./games-admission.ts";
import { faceOf, seatFacts, type SeatFace } from "./game-view.ts";
import { playerOf } from "./seat-players.ts";

type Db = ApplicationPorts["database"];
/** What a person's record says of a game from its start on: their own deck, and
 * of every other seat only what their recap shows. */
export interface GameFacts {
  format: string;
  created_at: number;
  shared?: true;
  /** Began from a board, whose seats have no decks. */
  board?: true;
  lobby_id?: string;
  /** For the host only. */
  server?: string;
  identity: Pick<GameIdentity, "profile" | "engine_build_id" | "server_build_id">;
  deck: ({ deck_id: number; revision: number } | { precon: number; name: string }) & { cards: GameCards };
  /** `person` is whose seat it is, to look their handle up by; null once their account is gone, absent for a bot's. It never leaves the site. */
  seats: (SeatFace & { person?: number | null })[];
}
/** How a game ended, for everyone in it. */
export interface GameResult {
  state: "completed" | "interrupted";
  pause: StoredGame["pause"];
  outcome: GameOutcome | null;
  /** Seats that had lost before the end. */
  out: number[];
  /** People's seats that a bot played at the end. */
  bots: number[];
}
export interface GameRecord {
  user_id: number; game_id: string; seat: number; title: string | null; facts: GameFacts;
  /** How this person's own part ended before the game did. */
  fate: "out" | "left" | null;
  /** When their part ended, with the game at the latest: from then on it is in their history and may keep a replay. */
  done_at: number | null;
  /** Null while the game runs, of which the record then says nothing. */
  result: GameResult | null;
  /** They own the game, which is still there. */
  runs: boolean;
  match_id: string | null;
}

/** Every person's record of a game that begins. Callers hold `sql`. */
export function beginRecords(db: Db, game: StoredGame, people: readonly { seat: number; user_id: number }[], title: string | null = null): void {
  const decks = game.others && [game.deck, ...game.others], { profile, engine_build_id, server_build_id } = game.identity;
  const put = db.prepare("INSERT INTO game_records(user_id,game_id,seat,title,facts) VALUES(?,?,?,?,?)");
  for (const { seat: mine, user_id } of people) {
    const deck: SeatDeck = decks ? decks[mine]! : game.deck, host = mine === 0;
    const facts: GameFacts = {
      format: game.format, created_at: game.created_at, ...(game.shared && { shared: true }), ...(!decks && { board: true }), ...(game.lobby_id && { lobby_id: game.lobby_id }),
      ...(host && game.server && { server: game.server }), identity: { profile, engine_build_id, server_build_id },
      deck: "precon" in deck ? { precon: deck.precon, name: deck.name, cards: deck.cards } : { deck_id: deck.deck_id, revision: deck.revision, cards: deck.cards },
      seats: game.modes.map((_mode, seat) => {
        const played = decks?.[seat], person = people.find(row => row.seat === seat);
        // Without commanders to show, a person's own deck is theirs alone.
        return { ...(person && { person: person.user_id }), ...(played ? faceOf(played, person ? seat === mine : host || "precon" in played) : { commanders: [] }) };
      }),
    };
    put.run(user_id, game.id, mine, host ? title : null, JSON.stringify(facts));
  }
}

/** Tells the people's records what became of the game: who is out of a shared one, and its end. Callers hold `sql`. */
export function followGame(db: Db, game: StoredGame, now: number): void {
  const bot = (seat: number) => playerOf(game, seat).player === "bot", over = ended(game);
  if (over || game.shared) for (const seat of game.out ?? [])
    db.prepare("UPDATE game_records SET fate=?,done_at=coalesce(done_at,?) WHERE game_id=? AND seat=? AND fate IS NULL").run(bot(seat) ? "left" : "out", now, game.id, seat);
  if (!over) return;
  const { state, pause, outcome, out = [] } = game;
  const result = JSON.stringify({ state, pause, outcome, out, bots: game.modes.flatMap((mode, seat) => mode === "person" && bot(seat) ? [seat] : []) });
  db.prepare("UPDATE game_records SET result=?,done_at=coalesce(done_at,?) WHERE game_id=? AND result IS NOT ?").run(result, game.completed_at ?? now, game.id, result);
}

const COLUMNS = `r.*, g.id IS NOT NULL AS runs, g.match_id FROM game_records r LEFT JOIN game_launches g ON g.id=r.game_id AND g.user_id=r.user_id WHERE r.user_id=?`;
export type RecordRow = Omit<GameRecord, "facts" | "result" | "runs"> & { facts: string; result: string | null; runs: number };
export const parseRecord = (row: RecordRow): GameRecord => ({ ...row, facts: JSON.parse(row.facts), result: row.result === null ? null : JSON.parse(row.result), runs: row.runs === 1 });
/** One's own record of a game; anybody else's looks as if there were none. Callers hold `sql`. */
export function ownRecord(ports: ApplicationPorts, actor: Actor, id: string): GameRecord {
  ports.authorizeHuman(actor);
  const row = ports.database.prepare(`SELECT ${COLUMNS} AND r.game_id=?`).get(actor.user_id, id) as RecordRow | undefined;
  if (!row) throw new ServiceError("This game is no longer available.", 404);
  return parseRecord(row);
}
/** One's history, newest first: a match is one line, its last game, once it is closed. Callers hold `sql`. */
export const ownHistory = (db: Db, user: number) => db.prepare(`SELECT (SELECT max(round) FROM game_rounds WHERE user_id=r.user_id AND game_id=r.game_id) AS round, ${COLUMNS} AND r.done_at IS NOT NULL
  AND (g.match_id IS NULL OR g.match_number=(SELECT max(match_number) FROM game_launches WHERE match_id=g.match_id) AND (SELECT closed_reason FROM game_matches WHERE id=g.match_id) IS NOT NULL) ORDER BY r.rowid DESC`)
  .iterate(user) as Iterable<RecordRow & { round: number | null }>;

/** What the result means for a seat. Whoever was out before a draw had lost. */
export const seatOutcome = (seat: number, { outcome, out }: Pick<GameResult, "outcome"> & { out?: readonly number[] }): OwnResult =>
  outcome?.kind === "win" ? outcome.winner === seat ? "won" : "lost" : out?.includes(seat) ? "lost" : outcome ? "draw" : null;
/** What it means for the person: nothing for whoever left, or for whom a bot played at the end. */
export const ownResult = ({ seat, fate, result }: Pick<GameRecord, "seat" | "fate" | "result">): OwnResult =>
  fate === "out" ? "lost" : fate === "left" || !result || result.bots.includes(seat) ? null : seatOutcome(seat, result);

/** A game as one of its players' own record has it, whether or not the game is still there. */
export function recordView(ports: ApplicationPorts, record: GameRecord, facts = seatFacts(ports), match?: MatchSummary): GameView {
  const { game_id: id, seat: viewer, title, facts: of, result, runs, done_at } = record, { deck } = of;
  const handles = ports.handles(of.seats.flatMap(({ person }) => person ?? []));
  return {
    id, format: of.format, viewer, owner: runs, shared: of.shared === true, ...(title && { title }), ...(of.server && runs && { server: of.server }),
    deck: "precon" in deck ? { precon: deck.precon, name: deck.name } : { deck_id: deck.deck_id, revision: deck.revision },
    seats: of.seats.map(({ person, ...face }, seat): GameSeatView => ({
      seat, handle: person === undefined ? null : handles.get(person!) ?? "deleted_account", online: null, ...facts(face),
      ...(result?.bots.includes(seat) && { played_by: "bot" as const }), ...(seat === viewer && record.fate === "left" && { gone: true as const }),
      outcome: result ? seatOutcome(seat, result) : seat === viewer && record.fate === "out" ? "lost" : null,
    })),
    from_board: of.board === true, state: result?.state ?? "active", pause: result?.pause ?? null, outcome: result?.outcome ?? null,
    created_at: of.created_at, updated_at: done_at ?? of.created_at, consumers_stopped: result !== null, starting: false,
    reportable: runs && !of.shared, ...(match && { match }), ...(of.lobby_id && { lobby_id: of.lobby_id }),
  };
}
