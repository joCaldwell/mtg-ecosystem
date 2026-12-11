type Pairable = { name: string; type_line: string; oracle_text: string };
const front = (c: Pairable) => c.type_line.split(" // ")[0];
const legendary = (c: Pairable, type: string) => new RegExp(`\\bLegendary\\b.*\\b${type}\\b`).test(front(c).split(" — ")[0]);
const subtypes = (c: Pairable) => front(c).split(" — ")[1]?.trim() ?? "";
/** A legendary Background enchantment (CR 702.124k), commander only as a pair. */
export const isBackground = (c: Pairable) => legendary(c, "Enchantment") && /\bBackground\b/.test(subtypes(c));
// Partner abilities stand alone on their own line, reminder text dropped.
const abilities = (c: Pairable) => c.oracle_text.replaceAll("’", "'").split("\n").map(l => l.replace(/ \(.*\)$/, "").trim())
  .filter(l => /^(Partner(?:$|—| with )|Choose a Background$|Doctor's companion$)/.test(l));

/** The pairing ability that lets two commanders share a deck (CR 702.124),
 * as the engine's admission reads it: plain Partner and Partner—[text] pair
 * with the same ability, Partner with names each other, Choose a Background
 * takes a Background, and Doctor's companion takes a legendary Time Lord
 * Doctor. Abilities never combine (702.124f). */
export function commanderPair(a: Pairable, b: Pairable): "partner" | "partner_with" | "background" | "doctors_companion" | null {
  const directed = (x: Pairable, y: Pairable) => {
    for (const line of abilities(x)) {
      if (line === "Partner" || line.startsWith("Partner—")) { if (abilities(y).includes(line)) return "partner"; }
      else if (line.startsWith("Partner with ")) { if (line.slice(13) === y.name && abilities(y).includes(`Partner with ${x.name}`)) return "partner_with"; }
      else if (line === "Choose a Background") { if (isBackground(y)) return "background"; }
      else if (legendary(x, "Creature") && legendary(y, "Creature") && /^(Time Lord Doctor|Doctor Time Lord)$/.test(subtypes(y))) return "doctors_companion";
    }
    return null;
  };
  return directed(a, b) ?? directed(b, a);
}

/** Panel choices and checks share the ingested commander classification:
 * front-face legendary creature, Vehicle, or Spacecraft with power/toughness
 * (CR 903.3), a creature card off the battlefield, or explicit “can be your
 * commander” text.
 * Companion here recognizes the printed keyword, not its deck condition.
 * These facts never gate membership writes (§5.1, §9). */
export function roleEligibility(card: { is_commander: number; oracle_text: string }) {
  return {
    can_be_commander: Boolean(card.is_commander),
    can_be_companion: /^Companion —/m.test(card.oracle_text),
  };
}
