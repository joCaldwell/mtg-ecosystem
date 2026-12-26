import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { GameHistoryItem, GameRecap, GameRound, RoundSeat } from "../shared/contracts.ts";
import { matchSummary } from "./match-score.ts";
import { seatFacts } from "./game-view.ts";
import { ownHistory, ownRecord, ownResult, parseRecord, recordView, seatOutcome, type GameRecord } from "./game-records.ts";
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

/** Everybody's own games once their part in them is over, from their own records alone (`game-records.ts`).
 * `reconcile` asks the host of a running game whether it is over; callers hold `sql` until it answers. */
export function gameHistory(ports: ApplicationPorts, options: { rematch: (actor: Actor, id: string) => boolean; reconcile: (id: string) => (() => Promise<unknown>) | undefined; now: () => number }) {
  const db = ports.database;
  const own = (actor: Actor, id: string) => ownRecord(ports, actor, id);
  function views(record: GameRecord, round: number | null, facts = seatFacts(ports)) {
    const { game_id: id, seat: viewer, title, facts: { deck }, match_id } = record;
    const game = recordView(ports, record, facts, match_id === null ? undefined : matchSummary(db, match_id)), { outcome, match } = game;
    const item: GameHistoryItem = { id, viewer, format: game.format, title, round, ...("deck_id" in deck ? { deckId: deck.deck_id } : { preconName: deck.name }), ended: game.updated_at,
      outcome, result: ownResult(record), seats: game.from_board ? [] : game.seats.map(({ handle, commanders, deck_name, art, played_by }) => ({ handle, commanders, deck_name, art, ...(played_by && { played_by }) })), ...(match && { match }) };
    return { game, item };
  }
  /** A match's one line, under its last game. */
  const whole = (last: GameHistoryItem): GameHistoryItem => {
    const { closed, wins } = last.match!, outcome = closed === "decided" ? { kind: "win" as const, winner: wins.indexOf(Math.max(...wins)) } : null;
    return { ...last, outcome, result: seatOutcome(last.viewer, { outcome }) };
  };
  return {
    history: (actor: Actor) => ports.sql(() => {
      ports.authorizeHuman(actor);
      const facts = seatFacts(ports);
      return Array.from(ownHistory(db, actor.user_id), row => views(parseRecord(row), row.round, facts).item).map(line => line.match ? whole(line) : line);
    }),
    recap: (actor: Actor, id: string) => ports.sql((): GameRecap => {
      const record = own(actor, id), { facts, runs } = record;
      const rows = db.prepare("SELECT round,cursor,seats,final FROM game_rounds WHERE user_id=? AND game_id=? ORDER BY round").all(actor.user_id, id) as { round: number; cursor: string; final: number; seats: string }[];
      const replay = record.done_at !== null
        ? db.prepare("SELECT rounds,partial FROM game_replays WHERE user_id=? AND game_id=? AND schema_version=?").get(actor.user_id, id, REPLAY_SCHEMA_VERSION) as { rounds: string; partial: number } | undefined
        : undefined;
      return { ...views(record, rows.at(-1)?.round ?? null), rematch: runs && !facts.shared && options.rematch(actor, id),
        rounds: rows.map(({ final, round, cursor, seats }) => ({ round, cursor, ...(final && { final: true as const }), seats: JSON.parse(seats) })),
        cards: facts.board ? [] : facts.deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role })),
        ...(replay && { replay: { rounds: JSON.parse(replay.rounds) as number[], partial: replay.partial === 1 } }) };
    }),
    renameGame: (actor: Actor, id: string, title: unknown) => ports.sql(() => {
      const { match_id } = own(actor, id), name = gameTitle(title);
      ports.transaction(() => {
        db.prepare("UPDATE game_records SET title=? WHERE user_id=? AND (game_id=? OR game_id IN (SELECT id FROM game_launches WHERE match_id=?))").run(name, actor.user_id, id, match_id);
        if (match_id !== null) db.prepare("UPDATE game_matches SET title=? WHERE id=?").run(name, match_id);
      });
      return { title: name };
    }),
    recordRounds: (actor: Actor, id: string, input: unknown) => ports.sql(() => {
      const players = own(actor, id).facts.seats.length;
      if (!Array.isArray(input) || !input.length || input.length > 32 || Buffer.byteLength(JSON.stringify(input)) > 65536) invalid();
      const rounds = input.map(row => checked(row, players));
      // Native cursors are unsigned decimal strings, potentially beyond JS precision.
      const put = db.prepare(`INSERT INTO game_rounds(user_id,game_id,round,cursor,seats,final) VALUES(?,?,?,?,?,?)
        ON CONFLICT(user_id,game_id,round) DO UPDATE SET cursor=excluded.cursor,seats=excluded.seats,final=excluded.final
        WHERE (length(excluded.cursor),excluded.cursor) > (length(cursor),cursor)`);
      ports.transaction(() => {
        for (const r of rounds) put.run(actor.user_id, id, r.round, r.cursor, JSON.stringify(r.seats), r.final ? 1 : 0);
      });
      return { saved: true };
    }),
    /** Kept during play (as an in-progress checkpoint, hidden from recap/history/export until done),
     * once one's own part is over, and again whenever a later upload holds more of it. */
    saveReplay: async (actor: Actor, id: string, raw: Buffer, compressed: boolean) => {
      let record = await ports.sql(() => own(actor, id));
      let validated;
      try {
        // Validate and re-compress synchronously outside the SQL reservation.
        validated = validateUploadedReplay(raw, compressed, record);
      } catch (error) {
        // The viewer's event stream can see the outcome before the supervision
        // loop polls status; refresh from the native host only when an upload claims an outcome.
        if (!(error instanceof ServiceError && error.status === 409) || record.result || record.fate === "left") throw error;
        const refresh = await ports.sql(() => options.reconcile(id));
        if (!refresh) throw error;
        await refresh().catch(() => {});
        record = await ports.sql(() => own(actor, id));
        validated = validateUploadedReplay(raw, compressed, record);
      }
      return ports.sql(() => {
        const latest = own(actor, id);
        // A checkpoint saved while the game is still running — or without the result of a
        // completed game, unless the viewer gave up their seat — stops before the end, so recap must mark it partial.
        const storedPartial = validated.partial || latest.done_at === null || !validated.finished && (latest.result ? latest.result.outcome !== null && latest.fate !== "left" : latest.fate === "out");
        const existing = db.prepare("SELECT schema_version,rounds,partial,step_count,last_cursor,choices_count,payload FROM game_replays WHERE user_id=? AND game_id=?").get(actor.user_id, id) as ExistingReplayMeta | undefined;
        if (!isNonLossyReplayUpdate(existing, validated, storedPartial)) return { saved: false, kept: true };
        db.prepare(`INSERT INTO game_replays(user_id,game_id,schema_version,rounds,partial,step_count,last_cursor,choices_count,byte_length,payload,updated_at)
          VALUES(?,?,?,?,?,?,?,?,?,?,?)
          ON CONFLICT(user_id,game_id) DO UPDATE SET
            schema_version=excluded.schema_version, rounds=excluded.rounds, partial=excluded.partial,
            step_count=excluded.step_count, last_cursor=excluded.last_cursor, choices_count=excluded.choices_count,
            byte_length=excluded.byte_length, payload=excluded.payload, updated_at=excluded.updated_at`)
          .run(actor.user_id, id, validated.schemaVersion, JSON.stringify(validated.rounds), storedPartial ? 1 : 0,
            validated.stepCount, validated.lastCursor, validated.choicesCount, validated.payload.length, validated.payload, options.now());
        return { saved: true, kept: false };
      });
    },
    getReplay: async (actor: Actor, id: string) => {
      const { record, row } = await ports.sql(() => ({ record: own(actor, id),
        row: db.prepare("SELECT schema_version,payload FROM game_replays WHERE user_id=? AND game_id=?").get(actor.user_id, id) as { schema_version: number; payload: Uint8Array } | undefined }));
      const verified = row ? readVerifiedReplay(row, record) : null;
      if (!verified) throw new ServiceError("This game is no longer available.", 404);
      return verified;
    },
  };
}
