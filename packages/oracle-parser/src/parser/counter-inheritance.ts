// "Put its counters on target creature you control." CR 122.2: the counters of
// an object that left the battlefield ceased to exist, so the instruction puts
// new counters of the same kinds and numbers (608.2h) rather than moving any.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Effect, ObjectRef, PlayerRef } from "../ast.ts";
import { Cursor } from "./cursor.ts";

type Inherited = Extract<Effect, { effect: "put-counters-of" }>;

/** Your imperative "put", or a printed actor ("they put …", "you may put
 * …"), recorded as `who`. "The same number and kind(s) of counters" repeats
 * the placement of the triggering event (CR 122.1, 603.2). */
export function parseInheritedCounters(c: Cursor, g: {
  parseObjectRef: (c: Cursor) => ObjectRef | null;
  parsePlayerRef: (c: Cursor) => PlayerRef | null;
}, impliedActor?: PlayerRef): Inherited | null {
  return c.attempt((c): Inherited | null => {
    const explicit = impliedActor ? null : c.attempt(g.parsePlayerRef);
    const who = explicit ?? impliedActor;
    if (c.word(explicit && explicit.player !== "you" ? "puts" : "put") === null && c.word("put") === null) return null;
    const counters: Inherited["counters"] | null = c.words("its", "counters") ? { of: { ref: "it" } }
      : c.words("those", "counters") ? { ref: "those-counters", scope: "contextual" }
      : c.words("the", "same", "number", "and") && c.word("kind", "kinds") !== null && c.words("of", "counters")
        ? { ref: "same-number-and-kind", scope: "trigger-event" } : null;
    if (!counters || c.word("on") === null) return null;
    // A printed actor other than you only has the event-relative reading.
    if (who && !("ref" in counters && counters.ref === "same-number-and-kind")) return null;
    const on = g.parseObjectRef(c);
    return on && { effect: "put-counters-of", counters, on, ...(who ? { who } : {}) };
  });
}
