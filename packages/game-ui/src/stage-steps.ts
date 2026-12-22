import type { LibraryPlacement, LibraryRow } from './CenterStage.tsx';

/** A look at this many cards moves them all in one step too. */
const ALL_FROM = 5;

/** The step that moves every card into the row that names it (`all`), after
 * those already there; `next` is null once none is left. Null for a smaller
 * look, or one with no such row. */
export function placeAll(rows: readonly LibraryRow[], placement: LibraryPlacement): { readonly label: string; readonly next: LibraryPlacement | null } | null {
  const to = rows.find((row) => row.all), at = (row: LibraryRow) => placement[row.id] ?? [];
  if (!to?.all || rows.reduce((n, row) => n + at(row).length, 0) < ALL_FROM) return null;
  const left = rows.flatMap((row) => row === to ? [] : at(row));
  return { label: to.all, next: left.length ? Object.fromEntries(rows.map((row) => [row.id, row === to ? [...at(to), ...left] : []])) : null };
}

/** The placements to go back through once `now` becomes `next`. Cards put in
 * order one after another, as a drag does, are one step; a drag put back is none. */
export function placementSteps(past: readonly LibraryPlacement[], now: LibraryPlacement, next: LibraryPlacement): readonly LibraryPlacement[] {
  const words = (placement: LibraryPlacement, sorted: boolean) => Object.entries(placement).filter(([, ids]) => ids.length)
    .map(([row, ids]) => `${row}:${(sorted ? [...ids].sort() : ids).join()}`).sort().join('|');
  const last = past.at(-1), ordering = (a: LibraryPlacement, b: LibraryPlacement) => words(a, true) === words(b, true);
  if (last && words(last, false) === words(next, false)) return past.slice(0, -1);
  return last && ordering(last, now) && ordering(now, next) ? past : [...past, now];
}
