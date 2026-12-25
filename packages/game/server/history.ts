import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import { playerCount } from "../shared/contracts.ts";
import { matchSummary } from "./match-score.ts";
import { seatFacts, gameViews, type Table } from "./game-view.ts";
import type { GameHistoryItem, GameRecap, StoredGame, GameRound, RoundSeat, SharedRecap } from "../shared/contracts.ts";
import { REPLAY_SCHEMA_VERSION } from "../web/src/presentation/replay-format.ts";
import { isNonLossyReplayUpdate, readVerifiedReplay, validateUploadedReplay, type ExistingReplayMeta } from "./replay.ts";

export function gameTitle(value: unknown): string | null {
  if (typeof value !== "string" || value.length > 100) throw new ServiceError("Use up to 100 characters.");
  return value.trim() || null;
}

function invalid(): never { throw new ServiceError("Invalid round summary.", 400); }
function integer(value: unknown, min = 0, max = Number.MAX_SAFE_INTEGER): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= min && value <= max ? value : invalid();
}

/** Rebuild the small public counters only. No observations, names or log text. */
function checked(value: unknown, players: number): GameRound {
  const { round, cursor, seats, final } = (value ?? {}) as GameRound;
  if (final !== undefined && final !== true) invalid();
  if (typeof cursor !== "string" || !/^(0|[1-9]\d{0,19})$/.test(cursor) || !Array.isArray(seats) || !seats.length || seats.length > players) invalid();
  const seen = new Set<number>();
  return { ...(final && { final }), round: integer(round, 0, 10_000), cursor, seats: seats.map((row): RoundSeat => {
    if (!row || typeof row.out !== "boolean" || seen.has(row.seat)) invalid();
    seen.add(row.seat);
    const { seat, life, out, reason, totals } = row;
    if (reason !== undefined && (!out || !["commander_damage", "life", "poison", "failed_draw", "effect", "conceded"].includes(reason))) invalid();
    return { seat: integer(seat, 0, players - 1), life: integer(life, Number.MIN_SAFE_INTEGER), out,
      ...(reason ? { reason } : {}), ...(totals ? { totals: { damage: integer(totals.damage), drawn: integer(totals.drawn), spells: integer(totals.spells), gained: integer(totals.gained) } } : {}) };
  }) };
}

type Read = (actor: Actor, id: string) => StoredGame;
/** `read` is for a game's owner, `solo` refuses every shared game, `seated` is for whoever sits in it or owns it, `sitting` for no owner who left. */
export function gameHistory(ports: ApplicationPorts, { read, solo, seated, sitting }: { read: Read; solo: Read; seated: Read; sitting: (actor: Actor, id: string) => unknown }, options: { table: Table; rematch?: (actor: Actor, game: StoredGame) => boolean; reconcile?: (game: StoredGame) => Promise<StoredGame>; now?: () => number }) {
  const db = ports.database;
  const now = options.now ?? Date.now;
  function item(game: StoredGame, title: string | null, round: number | null, facts = seatFacts(ports)): GameHistoryItem {
    const seats = game.others ? [game.deck, ...game.others].map(facts) : [];
    const player = "deck_id" in game.deck ? { deckId: game.deck.deck_id } : { preconName: game.deck.name };
    return { id: game.id, format: game.format, title, round, ...player, ended: game.completed_at ?? game.updated_at,
      outcome: game.state === "completed" ? game.outcome : null, seats, ...(game.match && { match: matchSummary(db, game.match.id) }) };
  }
  /** A match's one line, under its last game. */
  const whole = (last: GameHistoryItem): GameHistoryItem => {
    const { closed, wins } = last.match!;
    return { ...last, outcome: closed === "decided" ? { kind: "win", winner: wins.indexOf(Math.max(...wins)) } : null };
  };
  /** Only original games may be archived or reopened. */
  function replayGame(actor: Actor, id: string) {
    const game = solo(actor, id);
    if (game.practice) throw new ServiceError("Replay is not available for this game.", 404);
    return game;
  }
  return {
    history: (actor: Actor) => ports.sql(() => {
      ports.authorizeHuman(actor);
      const facts = seatFacts(ports);
      const rows = db.prepare(`SELECT record_json, title, (SELECT max(round) FROM game_rounds WHERE game_id=g.id) AS round
        FROM game_launches g WHERE user_id=? AND NOT shared AND json_extract(record_json,'$.state') IN ('completed','interrupted') AND json_extract(record_json,'$.practice') IS NULL
        AND (match_id IS NULL OR match_number=(SELECT max(match_number) FROM game_launches WHERE match_id=g.match_id) AND (SELECT closed_reason FROM game_matches WHERE id=g.match_id) IS NOT NULL) ORDER BY rowid DESC`)
        .iterate(actor.user_id) as Iterable<{ record_json: string; title: string | null; round: number | null }>;
      return Array.from(rows, r => item(JSON.parse(r.record_json), r.title, r.round, facts)).map(line => line.match ? whole(line) : line);
    }),
    recap: (actor: Actor, id: string) => ports.sql((): GameRecap | SharedRecap => {
      const game = seated(actor, id);
      const view = gameViews(ports, actor, options.table)(game);
      if (game.shared) return { shared: true, id, seats: view.seats.map(({ seat, handle, commanders, deck_name, outcome }) => ({ seat, handle, commanders, deck_name, outcome })) };
      if (game.practice) throw new ServiceError("Practice games don't have a recap.", 404);
      const { title } = db.prepare("SELECT title FROM game_launches WHERE id=?").get(id) as { title: string | null };
      const rows = db.prepare("SELECT round,cursor,seats,final FROM game_rounds WHERE game_id=? ORDER BY round").all(id) as { round: number; cursor: string; final: number; seats: string }[];
      const replayRow = game.state === "completed"
        ? db.prepare("SELECT schema_version,rounds,partial FROM game_replays WHERE game_id=?").get(id) as { schema_version: number; rounds: string; partial: number } | undefined
        : undefined;
      const replay = replayRow?.schema_version === REPLAY_SCHEMA_VERSION
        ? { rounds: JSON.parse(replayRow.rounds) as number[], partial: replayRow.partial === 1 }
        : undefined;
      return { game: view, rematch: options.rematch?.(actor, game) ?? false, item: item(game, title, rows.at(-1)?.round ?? null), rounds: rows.map(({ final, round, cursor, seats }) => ({ round, cursor, ...(final && { final: true as const }), seats: JSON.parse(seats) })),
        cards: game.others ? game.deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role })) : [],
        ...(replay ? { replay } : {}) };
    }),
    renameGame: (actor: Actor, id: string, title: unknown) => ports.sql(() => {
      const game = read(actor, id);
      sitting(actor, id);
      if (game.practice) throw new ServiceError("Practice games can't be renamed.", 409);
      const name = gameTitle(title);
      ports.transaction(() => {
        db.prepare("UPDATE game_launches SET title=? WHERE id=? OR match_id=?").run(name, id, game.match?.id ?? null);
        if (game.match) db.prepare("UPDATE game_matches SET title=? WHERE id=?").run(name, game.match.id);
      });
      return { title: name };
    }),
    recordRounds: (actor: Actor, id: string, input: unknown) => ports.sql(() => {
      const game = solo(actor, id);
      if (game.practice) throw new ServiceError("Practice games don't save round history.", 409);
      if (!Array.isArray(input) || !input.length || input.length > 32 || Buffer.byteLength(JSON.stringify(input)) > 65536) invalid();
      const players = playerCount(game);
      const rounds = input.map(row => checked(row, players));
      // Native cursors are unsigned decimal strings, potentially beyond JS precision.
      const put = db.prepare(`INSERT INTO game_rounds(game_id,round,cursor,seats,final) VALUES(?,?,?,?,?)
        ON CONFLICT(game_id,round) DO UPDATE SET cursor=excluded.cursor,seats=excluded.seats,final=excluded.final
        WHERE (length(excluded.cursor),excluded.cursor) > (length(cursor),cursor)`);
      ports.transaction(() => {
        for (const r of rounds) put.run(id, r.round, r.cursor, JSON.stringify(r.seats), r.final ? 1 : 0);
      });
      return { saved: true };
    }),
    saveReplay: async (actor: Actor, id: string, raw: Buffer, compressed: boolean) => {
      let game = await ports.sql(() => replayGame(actor, id));
      // The viewer's event stream can see the outcome before the supervision
      // loop polls status; refresh from the native host rather than trusting the upload.
      if (game.state === "active" && options.reconcile) {
        await options.reconcile(game).catch(() => {});
        game = await ports.sql(() => replayGame(actor, id));
      }
      if (game.state !== "completed" || !game.outcome) throw new ServiceError("Only finished games can save a replay.", 409);
      // Validate and re-compress outside the SQL reservation.
      const validated = validateUploadedReplay(raw, compressed, game);
      return ports.sql(() => {
        const current = replayGame(actor, id);
        if (current.state !== "completed" || !current.outcome) throw new ServiceError("Only finished games can save a replay.", 409);
        const existing = db.prepare("SELECT schema_version,partial,step_count,last_cursor,choices_count FROM game_replays WHERE game_id=?").get(id) as ExistingReplayMeta | undefined;
        if (!isNonLossyReplayUpdate(existing, validated)) return { saved: false, kept: true };
        db.prepare(`INSERT INTO game_replays(game_id,schema_version,rounds,partial,step_count,last_cursor,choices_count,byte_length,payload,updated_at)
          VALUES(?,?,?,?,?,?,?,?,?,?)
          ON CONFLICT(game_id) DO UPDATE SET
            schema_version=excluded.schema_version, rounds=excluded.rounds, partial=excluded.partial,
            step_count=excluded.step_count, last_cursor=excluded.last_cursor, choices_count=excluded.choices_count,
            byte_length=excluded.byte_length, payload=excluded.payload, updated_at=excluded.updated_at`)
          .run(id, validated.schemaVersion, JSON.stringify(validated.rounds), validated.partial ? 1 : 0,
            validated.stepCount, validated.lastCursor, validated.choicesCount, validated.payload.length, validated.payload, now());
        return { saved: true, kept: false };
      });
    },
    getReplay: async (actor: Actor, id: string) => {
      const { game, row } = await ports.sql(() => {
        const game = replayGame(actor, id);
        if (game.state !== "completed" || !game.outcome) throw new ServiceError("Replay is not available for this game.", 404);
        const row = db.prepare("SELECT schema_version,payload FROM game_replays WHERE game_id=?").get(id) as { schema_version: number; payload: Uint8Array } | undefined;
        return { game, row };
      });
      const verified = row ? readVerifiedReplay(row, game) : null;
      if (!verified) throw new ServiceError("Replay is not available for this game.", 404);
      return verified;
    },
  };
}
