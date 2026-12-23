import { ServiceError, type Actor, type ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { GameHistoryItem, GameRecap, GameRecord, GameRound, RoundSeat } from "../shared/contracts.ts";

function invalid(): never { throw new ServiceError("Invalid round summary.", 400); }
function integer(value: unknown, min = 0, max = Number.MAX_SAFE_INTEGER): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= min && value <= max ? value : invalid();
}

/** Rebuild the small public counters only. No observations, names or log text. */
function checked(value: unknown): GameRound {
  const { round, cursor, seats, final } = (value ?? {}) as GameRound;
  if (final !== undefined && final !== true) invalid();
  if (typeof cursor !== "string" || !/^(0|[1-9]\d{0,19})$/.test(cursor) || !Array.isArray(seats) || !seats.length || seats.length > 4) invalid();
  const seen = new Set<number>();
  return { ...(final && { final }), round: integer(round, 0, 10_000), cursor, seats: seats.map((row): RoundSeat => {
    if (!row || typeof row.out !== "boolean" || seen.has(row.seat)) invalid();
    seen.add(row.seat);
    const { seat, life, out, reason, totals } = row;
    if (reason !== undefined && (!out || !["commander_damage", "life", "poison", "failed_draw", "effect", "conceded"].includes(reason))) invalid();
    return { seat: integer(seat, 0, 3), life: integer(life, Number.MIN_SAFE_INTEGER), out,
      ...(reason ? { reason } : {}), ...(totals ? { totals: { damage: integer(totals.damage), drawn: integer(totals.drawn), spells: integer(totals.spells), gained: integer(totals.gained) } } : {}) };
  }) };
}

export function gameHistory(ports: ApplicationPorts, read: (actor: Actor, id: string) => GameRecord) {
  const db = ports.database;
  function item(game: GameRecord, title: string | null, round: number | null, known = new Map<string, GameHistoryItem["seats"][number]>()): GameHistoryItem {
    const decks = game.bots ? [game.deck, ...game.bots] : [];
    const seats = decks.map(deck => {
      const ids = deck.cards.filter(c => c.role === "commander").map(c => c.oracle_id);
      const key = ids.join(",");
      let facts = known.get(key);
      if (!facts) {
        const display = ports.commanderDisplay(ids);
        facts = {
          commanders: ids.flatMap(id => display.get(id)?.art?.name ?? ports.cardName(id) ?? []),
          art: ids.flatMap(id => display.get(id)?.art ?? []),
        };
        known.set(key, facts);
      }
      return "deck_id" in deck ? { ...facts, deckId: deck.deck_id } : facts;
    });
    return { id: game.id, title, round, deckId: game.deck.deck_id, ended: game.completed_at ?? game.updated_at,
      outcome: game.state === "completed" ? game.outcome : null, seats };
  }
  return {
    history: (actor: Actor) => ports.sql(() => {
      ports.authorizeHuman(actor);
      const known = new Map<string, GameHistoryItem["seats"][number]>();
      const rows = db.prepare(`SELECT record_json, title, (SELECT max(round) FROM game_rounds WHERE game_id=g.id) AS round
        FROM game_launches g WHERE user_id=? AND json_extract(record_json,'$.state') IN ('completed','interrupted') ORDER BY rowid DESC`)
        .iterate(actor.user_id) as Iterable<{ record_json: string; title: string | null; round: number | null }>;
      return Array.from(rows, r => item(JSON.parse(r.record_json), r.title, r.round, known));
    }),
    recap: (actor: Actor, id: string) => ports.sql((): GameRecap => {
      const game = read(actor, id);
      const { title } = db.prepare("SELECT title FROM game_launches WHERE id=?").get(id) as { title: string | null };
      const rows = db.prepare("SELECT round,cursor,seats,final FROM game_rounds WHERE game_id=? ORDER BY round").all(id) as { round: number; cursor: string; final: number; seats: string }[];
      return { game, item: item(game, title, rows.at(-1)?.round ?? null), rounds: rows.map(({ final, round, cursor, seats }) => ({ round, cursor, ...(final && { final: true as const }), seats: JSON.parse(seats) })),
        cards: game.bots ? game.deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role })) : [] };
    }),
    renameGame: (actor: Actor, id: string, title: unknown) => ports.sql(() => {
      read(actor, id);
      if (typeof title !== "string" || title.length > 100) throw new ServiceError("Use up to 100 characters.");
      db.prepare("UPDATE game_launches SET title=? WHERE id=?").run(title.trim() || null, id);
      return { title: title.trim() || null };
    }),
    recordRounds: (actor: Actor, id: string, input: unknown) => ports.sql(() => {
      read(actor, id);
      if (!Array.isArray(input) || !input.length || input.length > 32 || Buffer.byteLength(JSON.stringify(input)) > 65536) invalid();
      const rounds = input.map(checked);
      // Native cursors are unsigned decimal strings, potentially beyond JS precision.
      const put = db.prepare(`INSERT INTO game_rounds(game_id,round,cursor,seats,final) VALUES(?,?,?,?,?)
        ON CONFLICT(game_id,round) DO UPDATE SET cursor=excluded.cursor,seats=excluded.seats,final=excluded.final
        WHERE (length(excluded.cursor),excluded.cursor) > (length(cursor),cursor)`);
      ports.transaction(() => {
        for (const r of rounds) put.run(id, r.round, r.cursor, JSON.stringify(r.seats), r.final ? 1 : 0);
      });
      return { saved: true };
    }),
  };
}
