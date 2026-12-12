import type { DeckLayout, DeckSummary } from "../api/client.ts";
import { DECK_CATEGORY_OPTIONS } from "./deckCategory.ts";

export type Folder = DeckLayout["folders"][number];
export type DeckRow = { deck: DeckSummary; fork: boolean };
export type Group = { folder?: Folder; category?: DeckSummary["category"]; rows: DeckRow[] };

/** Manual positions win. New decks retain the roster's family order until moved. */
export function groupDecks(layout: DeckLayout, rows: DeckRow[]): Group[] {
  const remaining = new Map(rows.map(row => [row.deck.id, row]));
  const take = (ids: number[]) => ids.flatMap(id => {
    const row = remaining.get(id);
    remaining.delete(id);
    return row ? [row] : [];
  });
  return [
    ...layout.folders.map(folder => ({ folder, rows: take(folder.decks) })),
    { rows: [...take(layout.loose), ...remaining.values()] },
  ];
}

/** Move a set once, preserving the relative order of all other decks. */
export function moveDecks(layout: DeckLayout, ids: number[], target: string, before?: number) {
  const moving = new Set(ids);
  const insert = (source: number[], here: boolean) => {
    const rest = source.filter(id => !moving.has(id));
    if (here) {
      const at = before === undefined ? -1 : rest.indexOf(before);
      rest.splice(at < 0 ? rest.length : at, 0, ...ids);
    }
    return rest;
  };
  return {
    ...layout, loose: insert(layout.loose, !target),
    folders: layout.folders.map(f => ({
      ...f, decks: insert(f.decks, f.id === target), collapsed: f.id === target ? false : f.collapsed,
    })),
  };
}

/** Keep manual placement independent of the current library view. */
export function displayGroups(layout: DeckLayout, rows: DeckRow[], folders: Group[]): Group[] {
  if (layout.grouping === "folders") return folders;
  if (layout.grouping === "none") return [{ rows }];
  return DECK_CATEGORY_OPTIONS.map(({ value }) => ({
    category: value, rows: rows.filter(({ deck }) => deck.category === value),
  })).filter(group => group.rows.length);
}
