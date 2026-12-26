import assert from "node:assert/strict";
import { test } from "node:test";
import type { Ability } from "../src/ast.ts";
import { parseOracleText } from "../src/index.ts";

type Case = [text: string, check: (a: Ability[]) => void, typeLine?: string, name?: string];

function runCases(cases: Case[]): void {
  for (const [text, check, typeLine, name] of cases) {
    const res = parseOracleText(text, name, typeLine ? { typeLine } : {});
    assert.equal(res.ok, true, `${text}: ${JSON.stringify(res.lines.filter(l => !l.ok))}`);
    check(res.abilities);
  }
}

function runRejects(cases: [text: string, typeLine?: string][]): void {
  for (const [text, typeLine] of cases) {
    assert.equal(parseOracleText(text, "Fixture", typeLine ? { typeLine } : {}).ok, false, text);
  }
}

test("special card structures: Case, Class, Level, Cleave, Station, Stickers, Prepare, Brackets, Nested Quotes", () => {
  runCases([
    ["Reveal the top five cards of your library. You may put a creature card and/or an enchantment card from among them into your hand. Put the rest into your graveyard.", ([a]) => assert.ok(a.kind === "spell")],
    ["Solved — At the beginning of your upkeep, if you control a creature, draw a card.", ([a]) => assert.ok(a.kind === "case-solved"), "Enchantment — Case"],
    ["{1}{U}: Level 2\n{T}: Draw a card. Activate only once each turn.\n{2}{U}: Level 3\nCreatures you control have flying.", (abilities) => assert.ok(abilities.length >= 2), "Enchantment — Class"],
    ["Level up {1}\nLEVEL 2-3\n3/3\nFlying\nLEVEL 4+\n4/4\nFlying\nOther Merfolk creatures you control get +1/+1.", (abilities) => assert.ok(abilities.length >= 2), "Creature — Merfolk Wizard"],
    ['Planeswalkers you control have "[-4]: Draw two cards."', ([a]) => assert.ok(a.kind === "static")],
    ['Planeswalkers you control have "[0]: Draw a card" and "[+1]: Draw two cards."', ([a]) => assert.ok(a.kind === "static")],
    ["Cleave {2}{W}\nDestroy target [attacking] creature.", (abilities) => assert.equal(abilities.length, 2)],
    ['-8: You get an emblem with "Islands you control have \'{T}: Draw a card.\'"', ([a]) => assert.ok(a.kind === "loyalty")],
    ["This creature enters prepared.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever Crovax attacks, draw a card.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Creature — Vampire", "Crovax the Cursed"],
    ["Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 8+.)\n8+ | Flying", (abilities) => assert.ok(abilities.length >= 2), "Artifact — Spacecraft"],
    ["{TK} — {T}: Target creature gains haste until end of turn.", ([a]) => assert.ok(a.kind === "sticker"), "Stickers"],
  ]);
});

test("audit and deck-grammar regressions", () => {
  runCases([
    ["Put up to four target basic land cards from a player's graveyard on top of their library in any order.", ([a]) => assert.ok(a.kind === "spell")],
    ["Artifact creatures and Heroes you control get +1/+1.", a => assert.match(JSON.stringify(a), /"control":"you","anyOf":\[{"types":\["artifact","creature"\]},{"subtypes":\["Hero"\]}\]/)],
    ["Destroy target artifact, enchantment, or creature with flying.", ([a]) => assert.ok(a.kind === "spell")],
    ["{X}: Destroy each nonland permanent with mana value X whose controller was dealt combat damage by this creature this turn. Activate only once each turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["Flying\nAs this creature enters, each player chooses war or peace.\nCreatures controlled by players who chose war get +3/+0.\nCreatures controlled by players who chose peace get +0/+3.", (abilities) => assert.equal(abilities.length, 4)],
  ]);
  runRejects([
    ["Snow creatures and Heroes you control get +1/+1.", "Enchantment"],
    ["Whenever this creature deals combat damage to a player, that player draws a card if they don't have any +1/+1 counters."],
    ["Destroy each creature whose controller dealt combat damage to you this turn."],
    ["{T}: Add {C}. If you control an Urza's Saga, add {C}{C} instead."],
    ["Each opponent can't draw more than one card."],
  ]);
});
