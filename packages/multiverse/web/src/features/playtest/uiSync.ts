import { currentRules } from "@mtg-ecosystem/deck-builder/playtest";
import type { PlaytestView } from "../../api/client.ts";

type Frame = PlaytestView["session"]["frame"];
type SavedUi = PlaytestView["session"]["ui"];
/** The table UI the browser keeps and saves: the selection, the pinned card,
 * the observation draft and what was settled for a rules game. Which zone viewer is open is view state, local
 * to the page and never saved, so a click on a pile never waits on a save. */
export type TableUi = Omit<SavedUi, "viewer">;
export type UiField = keyof TableUi;
export const UI_FIELDS: readonly UiField[] = ["selected", "pinned", "draft", "rules"];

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
export function prunedUi(ui: TableUi, frame: Frame): TableUi {
  const { objects } = frame, rules = currentRules(ui.rules, frame);
  const selected = ui.selected.filter((id) => !!objects[id]);
  const pinned = ui.pinned && objects[ui.pinned] ? ui.pinned : null;
  return selected.length === ui.selected.length && pinned === ui.pinned && JSON.stringify(rules) === JSON.stringify(ui.rules) ? ui : { ...ui, selected, pinned, rules };
}

/** A reread of the same session: each field with an unacknowledged local
 * edit keeps it, every other field takes the saved value (another tab's
 * edit, or this browser's own save coming back). */
export function mergeUi(local: TableUi, saved: TableUi, dirty: (field: UiField) => boolean,
  frame: Frame): TableUi {
  return prunedUi({
    selected: dirty("selected") ? local.selected : saved.selected,
    pinned: dirty("pinned") ? local.pinned : saved.pinned,
    draft: dirty("draft") ? local.draft : saved.draft,
    rules: dirty("rules") ? local.rules : saved.rules,
  }, frame);
}
