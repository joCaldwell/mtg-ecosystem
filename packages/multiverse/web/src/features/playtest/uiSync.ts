import type { PlaytestView } from "../../api/client.ts";

type SavedUi = PlaytestView["session"]["ui"];
/** The table UI the browser keeps and saves: the selection, the pinned card
 * and the observation draft. Which zone viewer is open is view state, local
 * to the page and never saved, so a click on a pile never waits on a save. */
export type TableUi = Omit<SavedUi, "viewer">;
export type UiField = keyof TableUi;
export const UI_FIELDS: readonly UiField[] = ["selected", "pinned", "draft"];

export function tableUi(ui: SavedUi): TableUi {
  const { viewer: _viewer, ...rest } = ui;
  return structuredClone(rest);
}

/** A table older than the one held: read before a later save landed. Taking
 * it would send the next write with an outdated version. */
export function isStale(held: { id: string; version: number } | null, read: { id: string; version: number }): boolean {
  return !!held && held.id === read.id && read.version < held.version;
}

/** The UI without cards that left the table. */
export function prunedUi(ui: TableUi, objects: Record<string, unknown>): TableUi {
  const selected = ui.selected.filter((id) => !!objects[id]);
  const pinned = ui.pinned && objects[ui.pinned] ? ui.pinned : null;
  return selected.length === ui.selected.length && pinned === ui.pinned ? ui : { ...ui, selected, pinned };
}

/** A reread of the same session: each field with an unacknowledged local
 * edit keeps it, every other field takes the saved value (another tab's
 * edit, or this browser's own save coming back). */
export function mergeUi(local: TableUi, saved: TableUi, dirty: (field: UiField) => boolean,
  objects: Record<string, unknown>): TableUi {
  return prunedUi({
    selected: dirty("selected") ? local.selected : saved.selected,
    pinned: dirty("pinned") ? local.pinned : saved.pinned,
    draft: dirty("draft") ? local.draft : saved.draft,
  }, objects);
}
