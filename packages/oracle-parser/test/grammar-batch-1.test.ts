import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { shortNameForm } from "../src/normalize.ts";
import { parseOracleText } from "../src/parser/index.ts";

// Capability grammar batch 1. Exact card clauses from the pinned Scryfall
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

describe("grammar batch 1", () => {
  it("reads the Urza's land subtype pair (CR 205.3i) only before its paired subtype", () => {
    // Urza's Tower.
    const tower = ast("{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.", "Urza's Tower");
    assert.deepEqual(find(tower, node => node.condition === "control").map(node => node.what), [
      { ref: "filter", filter: { subtypes: ["Urza's", "Mine"] }, count: fixed(1) },
      { ref: "filter", filter: { subtypes: ["Urza's", "Power-Plant"] }, count: fixed(1) },
    ]);
    // An Urza's possessive before anything else stays a possessive.
    rejects("{T}: Add {C}. If you control an Urza's Saga, add {C}{C} instead.", "Qq");
  });

  it("reads an exact power/toughness filter after a, an, each or target (CR 208.1)", () => {
    // Pendelhaven Elder.
    const elder = ast("{T}: Each 1/1 creature you control gets +1/+2 until end of turn.", "Pendelhaven Elder");
    assert.deepEqual(find(elder, node => node.effect === "pump")[0].what, { ref: "each", filter: {
      properties: [
        { property: "power", comparison: { op: "eq", value: fixed(1) } },
        { property: "toughness", comparison: { op: "eq", value: fixed(1) } },
      ], types: ["creature"], control: "you" } });
    // "1/1 creature tokens" is a token's printed characteristics, not a filter.
    rejects("{T}: Each 1/1 creature token you control gets +1/+2 until end of turn.", "Qq");
  });

  it("reads 'the creature that died' as the trigger's object", () => {
    // Death's Presence.
    const presence = ast("Whenever a creature you control dies, put X +1/+1 counters on target creature you control, where X is the power of the creature that died.", "Death's Presence");
    assert.deepEqual(find(presence, node => node.variable === "x")[0].value,
      { amount: "attribute", of: { ref: "that", filter: { types: ["creature"] } }, attribute: "power" });
    rejects("Whenever a creature you control dies, put X +1/+1 counters on target creature you control, where X is the power of the creature that fled.", "Qq");
  });

  it("accepts 'total' before a zone only for a zone summed over several players", () => {
    // Avatar of Woe.
    const avatar = ast("If there are ten or more creature cards total in all graveyards, this spell costs {6} less to cast.", "Avatar of Woe");
    assert.deepEqual(find(avatar, node => node.condition === "count")[0].of,
      { types: ["creature"], cls: "card", zone: { zone: "graveyard", owner: "all-players" } });
    rejects("If there are ten or more creature cards total in your graveyard, this spell costs {6} less to cast.", "Qq");
  });

  it("rounds every pending half by a following 'Round up/down each time.' (CR 107.1a)", () => {
    // Peer into the Abyss.
    const peer = ast("Target player draws cards equal to half the number of cards in their library and loses half their life. Round up each time.", "Peer into the Abyss");
    assert.deepEqual(find(peer, node => node.amount === "half").map(node => node.round), ["up", "up"]);
    // Fraying Omnipotence: three halves, one rounding sentence.
    const fraying = ast("Each player loses half their life, then discards half the cards in their hand, then sacrifices half the creatures they control. Round up each time.", "Fraying Omnipotence");
    assert.deepEqual(find(fraying, node => node.amount === "half").map(node => node.round), ["up", "up", "up"]);
    // One half is not "each time"; a half without any rounding never resolves.
    rejects("Target player loses half their life. Round up each time.", "Qq");
    rejects("Target player draws cards equal to half the number of cards in their library and loses half their life.", "Qq");
  });

  it("reads a serial static subject list of a player and objects", () => {
    // Shalai, Voice of Plenty.
    const shalai = ast("You, planeswalkers you control, and other creatures you control have hexproof.", "Shalai, Voice of Plenty");
    const group = find(shalai, node => node.static === "group")[0];
    assert.deepEqual((group.effects as Record<string, unknown>[]).map(effect => effect.static), ["player-abilities", "modify"]);
    // Without the serial comma the list does not close.
    rejects("You, planeswalkers you control and other creatures you control have hexproof.", "Qq");
  });

  it("reads a serial 'A, B, or C' action cost as one choice", () => {
    // Dusk Mangler.
    const mangler = ast("As an additional cost to cast this spell, sacrifice a creature, discard a card, or pay 4 life.", "Dusk Mangler");
    assert.deepEqual(find(mangler, node => node.cost === "choice")[0].options, [
      [{ cost: "sacrifice", what: { ref: "filter", filter: { types: ["creature"] }, count: fixed(1) } }],
      [{ cost: "discard", what: { ref: "filter", filter: { cls: "card" }, count: fixed(1) } }],
      [{ cost: "pay-life", amount: fixed(4) }],
    ]);
    rejects("As an additional cost to cast this spell, sacrifice a creature, discard a card, and or pay 4 life.", "Qq");
    // Chthonian Nightmare: a serial list without "or" pays every cost.
    const nightmare = ast("Pay X {E}, Sacrifice a creature, Return this enchantment to its owner's hand: Return target creature card with mana value X from your graveyard to the battlefield. Activate only as a sorcery.", "Chthonian Nightmare");
    assert.equal(find(nightmare, node => node.cost === "choice").length, 0);
    assert.deepEqual(find(nightmare, node => Array.isArray(node.costs))[0].costs, [
      { cost: "energy", amount: { amount: "x" } },
      { cost: "sacrifice", what: { ref: "filter", filter: { types: ["creature"] }, count: fixed(1) } },
      { cost: "return", what: { ref: "this", noun: "enchantment" }, to: "hand", owner: "owner" },
    ]);
  });

  it("lets the two-word Time Lord subtype join a nominal or-list", () => {
    // Gallifrey Council Chamber.
    const chamber = ast("{T}: Add one mana of any color. Spend this mana only to cast a Time Lord or Alien spell or activate an ability of a Time Lord or Alien.", "Gallifrey Council Chamber");
    const unions = find(chamber, node => Array.isArray(node.anyOf) && JSON.stringify(node.anyOf).includes("Time Lord"));
    assert.ok(unions.length >= 2);
    for (const union of unions) assert.deepEqual(union.anyOf, [{ subtypes: ["Time Lord"] }, { subtypes: ["Alien"] }]);
    // "Time" alone is no subtype.
    rejects("{T}: Add one mana of any color. Spend this mana only to cast a Time or Alien spell.", "Qq");
  });

  it("short names stop at 'and the', 'the' or 'of' epithets", () => {
    // CR 201.5c: a legendary card's name may be shortened.
    const legend = "Legendary Creature — Human Warrior";
    assert.deepEqual(shortNameForm("Shang-Chi and the Ten Rings", legend), ["Shang-Chi", "before-epithet"]);
    assert.deepEqual(shortNameForm("Meren of Clan Nel Toth", legend), ["Meren", "before-epithet"]);
    // "and" without "the" is part of the name, not an epithet.
    assert.deepEqual(shortNameForm("Gisa and Geralf", legend), ["Gisa", "first-word"]);
  });
});
