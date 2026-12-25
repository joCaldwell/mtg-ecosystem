// "[Player] may have [someone or something] [act]": the first player only
// decides (CR 608.2d); the instruction keeps its own actor or damage source.
// "You may have …" is read by the step grammar itself.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Effect, PlayerRef } from "../ast.ts";
import type { Cursor } from "./cursor.ts";
import { performedBy } from "./player-actors.ts";

type Damage = Extract<Effect, { effect: "damage" }>;

/** "deal 4 damage to them": the deciding player's own pronoun. Only a
 * single decider gives it this antecedent. */
const toThem = (damage: Damage): boolean => damage.to.to === "player" && damage.to.ref.player === "they";

/** A token created without a stated creator is created by you (the
 * create-token node omits `who` then), so "have you create …" is yours; so
 * is a zone move with no stated mover ("have you put that card into your
 * hand"). */
function actsFor(effect: Effect, actor: PlayerRef): boolean {
  if (actor.player === "you" && (effect.effect === "create-token" || effect.effect === "move-zone") && !effect.who) return true;
  return performedBy([effect], actor);
}

/** After "[player] may", at "have". The subject is either a player, who
 * must then perform every parsed instruction, or an object dealing damage. */
export function parseOtherPlayerCausative(
  c: Cursor, decider: PlayerRef, step: (c: Cursor) => Effect[] | null, player: (c: Cursor) => PlayerRef | null,
): Effect[] | null {
  return c.attempt((c): Effect[] | null => {
    if (c.word("have") === null) return null;
    const start = c.pos;
    const actor = c.attempt(player);
    c.pos = start;
    const effects = step(c);
    if (!effects) return null;
    if (actor) return effects.every(effect => actsFor(effect, actor)) ? effects : c.fail("instruction performed by the player named after 'have'");
    const damage = effects.filter(effect => effect.effect === "damage");
    if (damage.length !== effects.length) return c.fail("player or damage source after 'have'");
    if (["each-player", "each-opponent", "group"].includes(decider.player) && damage.some(toThem)) return c.fail("single antecedent for 'them'");
    return damage;
  });
}
