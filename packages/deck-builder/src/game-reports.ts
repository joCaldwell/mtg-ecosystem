import type { Database } from "./sqlite.ts";

/** Every "Report a problem", newest first, with what `mtg-server case` needs:
 * the match folder and where it is, the build that can read it and the answer to
 * go back to. That command counts from 1, a form opened before any answer from 0. */
export function gameReports(db: Database): string[] {
  const rows = db.prepare(`SELECT game_id,answer,note,sent_at,target_json FROM game_reports WHERE sent_at IS NOT NULL ORDER BY sent_at DESC`)
    .all() as { game_id: string; answer: number; note: string | null; sent_at: number; target_json: string }[];
  return rows.map(row => {
    const { identity, server } = JSON.parse(row.target_json) as { identity: { engine_build_id: string; server_build_id: string }; server?: string };
    return [new Date(row.sent_at).toISOString(),
      server ? `folder games/${row.game_id} in the data folder of self-hosted ${server}` : `folder ${row.game_id} in the site's MULTIVERSE_NATIVE_LIFECYCLE_DIRECTORY`,
      `--before ${Math.max(1, row.answer)}`, `engine build ${identity.engine_build_id}`, `server build ${identity.server_build_id}`,
      JSON.stringify(row.note ?? "")].join("  ");
  });
}
