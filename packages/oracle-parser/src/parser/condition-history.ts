// "If you searched your library this way": what an earlier instruction did.
import type { Condition } from "../ast.ts";
import type { ConditionGrammar } from "./conditions.ts";
import type { Cursor } from "./cursor.ts";

export function parseSearchHistory(c: Cursor, g: ConditionGrammar): Condition | null {
  return c.attempt(c => {
    const who = g.parsePlayerRef(c);
    if (!who || c.word("search", "searched", "searches") === null) return null;
    const zone = g.parseZoneRef(c);
    if (!zone || zone.position || !c.words("this", "way")) return null;
    if (["hand", "library", "graveyard"].includes(zone.zone) && zone.owner === undefined) return null;
    return { condition: "searched-zone", who, zone, scope: "this-way" };
  });
}
