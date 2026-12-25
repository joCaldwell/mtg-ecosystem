import type { ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { MatchClosed, MatchSummary, StoredGame } from "../shared/contracts.ts";
import { formatOf, type Format } from "@mtg-ecosystem/deck-builder/formats";

type Db = ApplicationPorts["database"];
/** Every format with matches has two seats. */
export const isMatch = (format: Format, length: number) => length > 1 && format.matches.includes(length);

/** A match and its score, counted from its games: a draw is nobody's (CR 100.6a). Callers hold `sql`. */
export function matchSummary(db: Db, id: string): MatchSummary {
  const { length, closed_reason, format } = db.prepare("SELECT length,closed_reason,format FROM game_matches WHERE id=?").get(id) as { length: number; closed_reason: MatchClosed | null; format: string };
  const rows = db.prepare(`SELECT id, match_number AS number, json_extract(record_json,'$.state') AS state, json_extract(record_json,'$.outcome') AS outcome
    FROM game_launches WHERE match_id=? ORDER BY match_number`).all(id) as { id: string; number: number; state: StoredGame["state"]; outcome: string | null }[];
  const games = rows.map(({ outcome, ...game }) => ({ ...game, outcome: outcome === null ? null : JSON.parse(outcome) as StoredGame["outcome"] }));
  const wins = Array<number>(formatOf(format).players.min).fill(0);
  for (const { outcome } of games) if (outcome?.kind === "win") wins[outcome.winner]!++;
  return { id, length, closed: closed_reason, wins, games };
}

export const closeMatch = (db: Db, id: string, reason: MatchClosed) =>
  void db.prepare("UPDATE game_matches SET closed_reason=? WHERE id=? AND closed_reason IS NULL").run(reason, id);
/** Whoever starts something else has left their open match. */
export const leaveMatch = (db: Db, user: number) =>
  void db.prepare("UPDATE game_matches SET closed_reason='replaced' WHERE user_id=? AND closed_reason IS NULL").run(user);
/** What a game that is over, or that a rules error stopped for good, means for its match, once its record is saved. */
export function settleMatch(db: Db, { match, state, pause }: StoredGame): void {
  if (!match) return;
  if (state !== "completed") return closeMatch(db, match.id, pause ?? "owner_ended");
  const { wins, length } = matchSummary(db, match.id);
  if (Math.max(...wins) > length / 2) closeMatch(db, match.id, "decided");
}
