import type { ImportChoices, ImportDiff } from "../api/client.ts";

/** The name a new deck takes when the owner types none. */
export function importName(diff: ImportDiff): string {
  return diff.commanders.map(id => diff.commander_options.find(card => card.oracle_id === id)!.name).join(" + ") || "Imported deck";
}
function hasImportChanges(diff: ImportDiff): boolean {
  return !!diff.printings || diff.add_count + diff.cut_count + diff.role_changes.length + diff.set_aside.length > 0;
}
/** Whether nothing in the list still has to be fixed or left out. */
export function canApply(diff: ImportDiff): boolean {
  return hasImportChanges(diff) && diff.miscounted.every(line => line.left_out);
}
/** Everything the shown result settled, proposals included, so applying it guesses nothing. */
export function shownChoices(diff: ImportDiff): ImportChoices {
  return {
    fixes: Object.fromEntries([...diff.unresolved, ...diff.ambiguous].map(line => [line.name, line.used?.oracle_id ?? null])),
    left_out: diff.miscounted.filter(line => line.left_out).map(line => line.line_no),
    commanders: diff.commanders,
  };
}
