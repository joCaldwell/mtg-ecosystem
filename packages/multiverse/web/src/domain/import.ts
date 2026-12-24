import type { ImportChoices, ImportDiff } from "../api/client.ts";

/** The name a new deck takes when the owner types none. */
export function importName(diff: ImportDiff): string {
  return diff.commanders.map(id => diff.commander_options.find(card => card.oracle_id === id)!.name).join(" + ") || "Imported deck";
}
export function hasImportChanges(diff: ImportDiff): boolean {
  return diff.add_count + diff.cut_count + diff.role_changes.length + diff.set_aside.length > 0;
}
/** Everything the shown result settled, proposals included, so applying it guesses nothing. */
export function shownChoices(diff: ImportDiff): ImportChoices {
  return {
    fixes: Object.fromEntries([...diff.unresolved, ...diff.ambiguous].map(line => [line.name, line.used?.oracle_id ?? null])),
    commanders: diff.commanders,
  };
}
