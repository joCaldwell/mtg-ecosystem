import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { parseOracleText } from "../src/parser/index.ts";

// Capability grammar batch 2. Exact card clauses from the pinned Scryfall
// source (oracle-source-f8cb9da2…); each production has a negative neighbour.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
const fixed = (value: number) => ({ amount: "fixed" as const, value });

function ast(text: string, name?: string): unknown[] {
  const result = parseOracleText(text, name);
  assert.equal(result.ok, true, JSON.stringify(result.lines));
  return JSON.parse(JSON.stringify(result.abilities));
}
function rejects(text: string, name?: string): void {
  assert.equal(parseOracleText(text, name).ok, false, text);
}
const find = (value: unknown, test: (node: Record<string, unknown>) => boolean): Record<string, unknown>[] => {
  const found: Record<string, unknown>[] = [];
  const walk = (node: unknown) => {
    if (Array.isArray(node)) node.forEach(walk);
    else if (node && typeof node === "object") {
      if (test(node as Record<string, unknown>)) found.push(node as Record<string, unknown>);
      Object.values(node).forEach(walk);
    }
  };
  walk(value);
  return found;
};

describe("grammar batch 2", () => {
  it("limits draws per turn as a player rule (Narset, Parter of Veils)", () => {
    const narset = ast("Each opponent can't draw more than one card each turn.");
    assert.deepEqual(find(narset, node => node.rule === "draw-limit"), [
      { who: { player: "each-opponent" }, rule: "draw-limit", maximum: fixed(1), period: "turn" },
    ]);
    rejects("Each opponent can't draw more than one card.");
    rejects("Each opponent can't draw more than one card each combat.");
  });

  it("takes the greater of two amounts only with \"whichever is greater\"", () => {
    // Triumphant Chomp.
    const chomp = ast("~ deals damage to target creature equal to 2 or the greatest power among Dinosaurs you control, whichever is greater.", "Triumphant Chomp");
    const [greater] = find(chomp, node => node.amount === "greater-of");
    assert.deepEqual((greater.of as unknown[])[0], fixed(2));
    assert.equal(((greater.of as Record<string, unknown>[])[1]).amount, "attribute-extremum");
    // Prophet of the Scarab: two counts.
    assert.equal(find(ast("When this creature enters, draw cards equal to the number of Zombies you control or the number of Zombie cards in your graveyard, whichever is greater."),
      node => node.amount === "greater-of").length, 1);
    rejects("~ deals damage to target creature equal to 2 or the greatest power among Dinosaurs you control, whichever is less.", "Triumphant Chomp");
  });

  it("keeps a separate multiplier on each entering counter part (Ulasht, the Hate Seed)", () => {
    const ulasht = ast("~ enters with a +1/+1 counter on it for each other red creature you control and a +1/+1 counter on it for each other green creature you control.", "Ulasht, the Hate Seed");
    const parts = find(ulasht, node => node.static === "enters-with-counters");
    assert.deepEqual(parts.map(part => (part.multiplier as { of: { colors: string[] } }).of.colors), [["red"], ["green"]]);
    // A second part without its own multiplier would share the first's.
    rejects("~ enters with a +1/+1 counter on it for each other red creature you control and a +1/+1 counter on it.", "Ulasht, the Hate Seed");
  });

  it("scales mana by a completed-action count (Kydele, Chosen of Kruphix)", () => {
    const kydele = ast("{T}: Add {C} for each card you've drawn this turn.");
    assert.deepEqual(find(kydele, node => node.mana === "scaled-symbol"), [{ mana: "scaled-symbol", symbol: "C",
      amount: { amount: "player-action-count", who: { player: "you" }, action: { action: "draw" }, during: "this-turn" } }]);
    rejects("{T}: Add {C} for each card you've drawn.");
  });

  it("scales a top-of-library exile by the opponents you have (Wall of Mourning)", () => {
    const wall = ast("When this creature enters, exile a card from the top of your library face down for each opponent you have.");
    const [exile] = find(wall, node => node.effect === "exile");
    assert.deepEqual((exile.what as { count: unknown }).count,
      { amount: "product", factors: [fixed(1), { amount: "opponent-count", who: { player: "you" } }] });
    assert.equal(exile.faceDown, true);
    // Exiling a chosen card is not a quantity that scales.
    rejects("Exile target card from a graveyard for each opponent you have.");
  });

  it("reads Auras attached to a permanent from the permanent's side (Daybreak Coronet)", () => {
    const coronet = ast("Enchant creature with another Aura attached to it");
    assert.deepEqual(find(coronet, node => "hasAttached" in node).map(node => node.hasAttached), [{ subtypes: ["Aura"], other: true }]);
    rejects("Enchant creature with another Aura attached to target creature");
  });

  it("negates the conjunction of every color (Iridian Maelstrom)", () => {
    const maelstrom = ast("Destroy each creature that isn't all colors.");
    assert.deepEqual(find(maelstrom, node => "noneOf" in node).map(node => node.noneOf),
      [[{ colors: ["white", "blue", "black", "red", "green"] }]]);
    rejects("Destroy each creature that isn't all colors and red.");
  });

  it("binds \"that result\" and \"the other result\" to a choice between two results (Grave Endeavor)", () => {
    const grave = ast("Roll two d10 and choose one result. Return a creature card from your graveyard to the battlefield with a number of +1/+1 counters on it equal to that result. Then each opponent loses X life and you gain X life, where X is the other result.");
    assert.equal(find(grave, node => node.effect === "roll-dice")[0].choose, "one-result");
    assert.deepEqual(find(grave, node => node.amount === "dice-result").map(node => node.measure), ["chosen", "other"]);
    // A returned card's counters are one object's; "them" has no single count.
    rejects("Return two creature cards from your graveyard to the battlefield with a number of +1/+1 counters on them equal to the number of cards in your hand.");
  });
});
