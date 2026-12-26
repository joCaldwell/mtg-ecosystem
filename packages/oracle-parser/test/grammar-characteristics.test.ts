import assert from "node:assert/strict";
import { test } from "node:test";
import type { Ability } from "../src/ast.ts";
import { parseOracleText } from "../src/index.ts";

type Case = [text: string, check: (a: Ability[]) => void, typeLine?: string];

function runCases(cases: Case[]): void {
  for (const [text, check, typeLine] of cases) {
    const res = parseOracleText(text, undefined, typeLine ? { typeLine } : {});
    assert.equal(res.ok, true, `${text}: ${JSON.stringify(res.lines.filter(l => !l.ok))}`);
    check(res.abilities);
  }
}

function runRejects(cases: [text: string, typeLine?: string][]): void {
  for (const [text, typeLine] of cases) {
    assert.equal(parseOracleText(text, "Fixture", typeLine ? { typeLine } : {}).ok, false, text);
  }
}

test("characteristic definitions, resolving changes, relations, and color/majority predicates", () => {
  runCases([
    ["As this creature enters, it becomes your choice of a 3/3 creature with flying, a 2/5 creature with vigilance, or a 0/12 creature with defender.", ([a]) => assert.ok(a.kind === "static")],
    ["This creature has power and toughness each equal to the number of Forests you control plus the number of Bears you control.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever you cast an instant or sorcery spell from your hand, you may cast target card with the same name as that spell from your graveyard.", ([a]) => assert.ok(a.kind === "triggered")],
    ["{1}: This creature becomes a Spirit with base power and toughness 8/8, flying, and first strike.", a => assert.match(JSON.stringify(a), /"value":8}.*"flying".*"first strike"/)],
    ["As long as you control a land, this creature is a Dragon with base power and toughness 4/4, flying, and haste.", a => assert.match(JSON.stringify(a), /"value":4}.*"flying".*"haste"/)],
    ['Enchanted permanent is a Treasure artifact with "{T}: Add {C}," and it loses all other abilities.', a => assert.match(JSON.stringify(a), /"abilities-granted-by-this-effect"/)],
    ["Target permanent becomes the color of your choice.", ([a]) => assert.ok(a.kind === "spell")],
    ["Target creature becomes the color or colors of your choice until end of turn.", ([a]) => assert.ok(a.kind === "spell")],
    ["{T}: Choose a color. Add one mana of that color for each different power among creatures you control.", ([a]) => assert.ok(a.kind === "activated")],
    ["Until end of turn, target creature loses all abilities and has base power and toughness 0/1.", ([a]) => assert.ok(a.kind === "spell")],
    ["This creature gets -2/-2 as long as black is the most common color among all permanents or is tied for most common.", ([a]) => assert.ok(a.kind === "static")],
    ["Destroy target creature that's one or more colors.", ([a]) => assert.ok(a.kind === "spell")],
    ["{1}{U}: This land becomes a 2/1 blue Faerie creature with flying until end of turn. It's still a land.", ([a]) => assert.ok(a.kind === "activated")],
  ]);
  runRejects([
    ["As this creature enters, it becomes your choice of a 3/3 creature."],
    ["Target permanent becomes the colors of your choice."],
    ["{1}: This creature becomes a Spirit with base power and toughness 8/8 flying."],
    ["{T}: Add one mana of that color."],
    ["This creature gets -2/-2 as long as black is the most common color among all permanents."],
    ["Destroy target creature that's one or more."],
  ]);
});

test("choices, chosen objects/players/values, name/type choices, and designations", () => {
  runCases([
    ["As this enchantment enters, choose Island or Swamp.\nWhenever a land of the chosen type an opponent controls becomes tapped, you gain 1 life.", (abilities) => assert.equal(abilities.length, 2)],
    ["As this artifact enters, choose artifact, creature, enchantment, instant, or sorcery.\nSpells you cast of the chosen type cost {1} less to cast.", (abilities) => assert.equal(abilities.length, 2)],
    ["Choose two target creature cards in your graveyard. Sacrifice a creature. If you do, return the chosen cards to the battlefield tapped.", ([a]) => assert.ok(a.kind === "spell")],
    ["As this artifact enters, choose an opponent.\nAt the beginning of the chosen player's upkeep, this artifact deals X damage to that player, where X is 3 minus the number of cards in their hand.", (abilities) => assert.equal(abilities.length, 2)],
    ["Spells with the chosen name can't be cast.", ([a]) => assert.ok(a.kind === "static")],
    ["{U}: Counter target spell with the chosen name.", ([a]) => assert.ok(a.kind === "activated")],
    ["Choose a card type other than creature or land.", ([a]) => assert.ok(a.kind === "spell")],
    ["This land enters tapped.\nAs this land enters, choose a color other than white.\n{T}: Add {W} or one mana of the chosen color.", (abilities) => assert.equal(abilities.length, 3)],
    ["Choose a nonland card name.", ([a]) => assert.ok(a.kind === "spell")],
    ["When this creature enters, you become the monarch.", ([a]) => assert.ok(a.kind === "triggered")],
    ["When this creature enters, target opponent takes the initiative.", ([a]) => assert.ok(a.kind === "triggered")],
  ]);
  runRejects([
    ["Exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library for any number of cards with that name and exile them."],
    ["When this creature enters, take the initiative."],
    ["Choose a nonland card name and a number greater than 0."],
  ]);
});
