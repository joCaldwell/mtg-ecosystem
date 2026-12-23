import type { Database } from "./sqlite.ts";

/** Every "Report a problem", newest first: when, the game, the answer to replay
 * to, the build that can read it, where it ran and what the player wrote. */
export function gameReports(db: Database): string[] {
  const rows = db.prepare(`SELECT game_id,answer,note,sent_at,target_json FROM game_reports WHERE sent_at IS NOT NULL ORDER BY sent_at DESC`)
    .all() as { game_id: string; answer: number; note: string | null; sent_at: number; target_json: string }[];
  return rows.map(row => {
    const { identity, server } = JSON.parse(row.target_json) as { identity: { engine_build_id: string; server_build_id: string }; server?: string };
    return [new Date(row.sent_at).toISOString(), `game ${row.game_id}`, `answer ${row.answer}`,
      `engine ${identity.engine_build_id}`, `server ${identity.server_build_id}`, server ? `on self-hosted ${server}` : "on the site",
      JSON.stringify(row.note ?? "")].join("  ");
  });
}
