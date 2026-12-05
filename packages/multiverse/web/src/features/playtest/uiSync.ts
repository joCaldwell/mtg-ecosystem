import type { PlaytestView } from "../../api/client.ts";

type SavedUi = PlaytestView["session"]["ui"];
/** The table UI the browser keeps and saves: the selection, the pinned card
 * and the observation draft. Which zone viewer is open is view state, local
 * to the page and never saved, so a click on a pile never waits on a save. */
export type TableUi = Omit<SavedUi, "viewer">;

export function tableUi(ui: SavedUi): TableUi {
  const { viewer: _viewer, ...rest } = ui;
  return structuredClone(rest);
}

/** What a reread of the saved table does to the browser's copy. The change
 * stream echoes every save, this browser's own included, and the reread can
 * land after newer local edits or a later save:
 * - `stale`: an older version of the session than the one already held (read
 *   before a later save landed). Ignored whole, or the next save would send an
 *   outdated version.
 * - `keep`: this browser's own save coming back (the same version), or a newer
 *   table while local UI edits wait to be sent. The table is taken; the local
 *   selection, pinned card and draft stay.
 * - `adopt`: a newer table saved elsewhere (another tab), another session, or
 *   the first read. Its saved UI is taken. */
export function rereadUi(
  held: { id: string; version: number } | null,
  read: { id: string; version: number },
  unsent: boolean,
): "stale" | "keep" | "adopt" {
  if (!held || held.id !== read.id) return "adopt";
  if (read.version < held.version) return "stale";
  if (read.version === held.version || unsent) return "keep";
  return "adopt";
}

/** The local UI kept over a newer table: cards that left it leave the selection. */
export function keptUi(local: TableUi, objects: Record<string, unknown>): TableUi {
  return {
    ...local,
    selected: local.selected.filter((id) => !!objects[id]),
    pinned: local.pinned && objects[local.pinned] ? local.pinned : null,
  };
}
