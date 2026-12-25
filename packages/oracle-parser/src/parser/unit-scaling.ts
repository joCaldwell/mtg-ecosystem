// Multiplying an instruction's own quantity by a counted unit. It must never
// turn one damage, token or life instruction into a sequence of smaller
// events. CR 608.2c/h/i.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
import type { Amount, Effect } from "../ast.ts";
import type { Cursor } from "./cursor.ts";
import { parseCount } from "./ref-amounts.ts";
import { parsePooledEachFilter } from "./ref-filters.ts";
import { parseUnit } from "./units.ts";

/** Scales every instruction, or none of them (false) when one has no quantity
 * to multiply. Instructions other than the plain amounts scale only alone,
 * and a vote repeats those instead. */
export function scaleByUnit(effects: Effect[], unit: Amount): boolean {
  const product = (amount: Amount): Amount => ({ amount: "product", factors: [amount, unit] });
  if (effects.length === 1 && unit.amount !== "vote-count" && scaleSpecial(effects[0], unit, product)) return true;
  if (!effects.every(e => ["draw", "mill", "gain-life", "lose-life", "damage", "create-token", "get-counters", "put-counters", "pump"].includes(e.effect))) return false;
  for (const e of effects) switch (e.effect) {
    case "draw": case "mill": case "gain-life": case "lose-life": case "damage": e.amount = product(e.amount); break;
    case "create-token": case "get-counters": case "put-counters": e.count = product(e.count); break;
    case "pump":
      e.power = { ...e.power, amount: product(e.power.amount) };
      e.toughness = { ...e.toughness, amount: product(e.toughness.amount) };
      break;
  }
  return true;
}

/** "Add {G} for each ..." is that many {G}, the same production as "an amount
 * of {G} equal to ..."; a symbolic production multiplies its own amount;
 * "discards a card for each ..." discards that many cards in one discard. Mana
 * whose type depends on an iterated color needs a value iterator instead. */
function scaleSpecial(e: Effect, unit: Amount, product: (amount: Amount) => Amount): boolean {
  if (e.effect === "add-mana") {
    const mana = e.mana;
    if (mana.mana === "fixed" && /^[WUBRGC]$/.test(mana.symbols[0]) && mana.symbols.every(symbol => symbol === mana.symbols[0])) {
      const each = mana.symbols.length;
      e.mana = { mana: "scaled-symbol", symbol: mana.symbols[0], amount: each === 1 ? unit : product({ amount: "fixed", value: each }) };
      return true;
    }
    if (mana.mana === "any-color" || mana.mana === "any-type" || mana.mana === "chosen-color") {
      e.mana = { ...mana, amount: product(mana.amount) };
      return true;
    }
    return false;
  }
  // CR 707.10: that many copies, put onto the stack together.
  if (e.effect === "copy-stack-object") {
    e.count = product(e.count);
    return true;
  }
  if (e.effect === "discard" && e.what !== "hand" && e.what.ref === "filter" && !e.what.upTo && !e.random && !e.what.groupConstraints) {
    e.what = { ...e.what, count: product(e.what.count) };
    return true;
  }
  // "Exile a card from the top of your library for each opponent you have":
  // that many cards from the top, exiled together.
  if (e.effect === "exile" && !Array.isArray(e.what) && e.what.ref === "filter" && e.what.filter.zone?.zone === "library"
    && e.what.filter.zone.position === "top" && !e.what.upTo && !e.what.groupConstraints) {
    e.what = { ...e.what, count: product(e.what.count) };
    return true;
  }
  if (e.effect === "sacrifice" && e.what.ref === "filter" && !e.what.upTo && !e.what.groupConstraints) {
    e.what = { ...e.what, count: product(e.what.count) };
    return true;
  }
  return false;
}

/** "… loses 2 life plus 2 life for each Spirit sacrificed this way", "add {C},
 * plus an additional {C} for each art counter on ~": the restated quantity is
 * added to the first within the one event. */
export function addByUnit(c: Cursor, e: Effect): boolean | null {
  const separate = c.punct(",");
  if (c.word("plus") === null) return null;
  const additional = c.words("an", "additional");
  if (e.effect === "add-mana") {
    const mana = e.mana;
    if (mana.mana !== "fixed" || mana.symbols.length !== 1 || !additional || c.symbol() !== mana.symbols[0]) return null;
    const unit = c.words("for", "each") ? parseUnit(c, { objects: parsePooledEachFilter }) : null;
    if (!unit) return null;
    e.mana = { mana: "scaled-symbol", symbol: mana.symbols[0], amount: { amount: "plus", a: { amount: "fixed", value: 1 }, b: unit } };
    return true;
  }
  const noun = { draw: ["card", "cards"], "gain-life": ["life"], "lose-life": ["life"], damage: ["damage"] }[e.effect as "draw"];
  if (separate || !noun) return null;
  const count = parseCount(c) ?? (additional ? { amount: "fixed", value: 1 } as Amount : null);
  const unit = count && c.word(...noun) !== null && c.words("for", "each") ? parseUnit(c, { objects: parsePooledEachFilter }) : null;
  if (!count || !unit || !("amount" in e)) return null;
  (e as { amount: Amount }).amount = { amount: "plus", a: e.amount as Amount, b: { amount: "product", factors: [count, unit] } };
  return true;
}
