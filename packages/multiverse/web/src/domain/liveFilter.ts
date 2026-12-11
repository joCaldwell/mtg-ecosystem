/** Cards live games play now ("playable") or not yet ("unplayable"), by the published list. */
export type LiveFilter = "all" | "playable" | "unplayable";

export const LIVE_FILTER_LABEL: Record<LiveFilter, string> = { all: "All cards", playable: "Playable now", unplayable: "Not playable yet" };

/** The deck filter for a choice; none for "all" or while the list is unknown. */
export function liveFilterKeep(filter: LiveFilter, playable: ReadonlySet<string> | null): ((oracleId: string) => boolean) | undefined {
  return filter === "all" || !playable ? undefined : id => playable.has(id) === (filter === "playable");
}
