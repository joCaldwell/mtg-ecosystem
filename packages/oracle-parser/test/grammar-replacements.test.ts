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

test("static and temporary replacement effects across zones, counters, tokens, mana, and skips", () => {
  runCases([
    ["If a creature an opponent controls would die, exile it instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a card or token would be put into a graveyard from anywhere, exile it instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If you would create a Clue, Food, or Treasure token, instead create one of each.", ([a]) => assert.deepEqual(a.kind === "static" && a.effect.static === "replacement" && a.effect.replacement.replace,
      { replacement: "replace-token-specs", tokens: [{ predefined: "Clue" }, { predefined: "Food" }, { predefined: "Treasure" }] })],
    ["If you would create a Food token, instead create a Food token and a Treasure token.", ([a]) => assert.deepEqual(a.kind === "static" && a.effect.static === "replacement" && a.effect.replacement.replace,
      { replacement: "replace-token-specs", tokens: [{ predefined: "Food" }, { predefined: "Treasure" }] })],
    ["If you would draw a card while your library has no cards in it, skip that draw instead.", ([a]) => assert.deepEqual(a.kind === "static" && a.effect.static === "replacement" && a.effect.replacement.replace, { replacement: "skip" })],
    ["If you would draw a card, exile the top two cards of your library instead. You may play those cards this turn.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement"
      && a.effect.replacement.replace.replacement === "effects" && a.effect.replacement.replace.effects.length === 2)],
    ["If one or more counters would be put on an artifact or creature you control, that many plus one of each of those kinds of counters are put on that permanent instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a source would deal damage to an opponent or a permanent an opponent controls, that source deals double that damage to that player or permanent instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If an opponent would mill one or more cards, they mill twice that many cards instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If this creature would be destroyed, regenerate it.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If this creature would leave the battlefield, exile it instead of putting it anywhere else.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a land is tapped for mana, it produces {B} instead of any other type and amount.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a player would begin an extra turn, that player skips that turn instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If a creature an opponent controls would die, exile it instead. When you do, create a 2/2 green Wolf creature token.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["If Progenitus would be put into a graveyard from anywhere, reveal Progenitus and shuffle it into its owner's library instead.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement"), "Legendary Creature — Hydra Avatar", "Progenitus"],
    ["The next time you would draw a card this turn, each opponent discards a card instead.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "create-replacement")],
    ["Until end of turn, you may cast instant and sorcery spells from any graveyard. If a spell cast this way would be put into a graveyard, exile it instead.", ([a]) => assert.ok(a.kind === "spell" && a.effects[1].steps[0].effect === "create-replacement")],
  ]);
  runRejects([
    ["If you would scry, scry that many cards plus one instead."],
    ["If you would create one or more artifact tokens, instead create one of each."],
    ["If you would draw a card, put that card into your graveyard instead. You may play it this turn."],
    ["If a spell cast this way would be put into your graveyard, exile it instead."],
    ["If a source would deal damage to a permanent or player, it deals half that damage to that permanent or player instead."],
    ["If this creature would be destroyed, exile it."],
    ["If a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your hand."],
    ["If this creature would die, exile it instead of putting it anywhere else."],
    ["If a land is tapped for mana, it produces colorless mana instead of any other type and amount."],
    ["If a player would begin an extra turn, that player skips that step instead."],
    ["If a creature an opponent controls would die, exile it instead. When you do, put a +1/+1 counter on it."],
    ["If ~ would be put into a graveyard from anywhere, shuffle target card from a graveyard into its owner's library instead."],
  ]);
});

test("battlefield entry replacements, entry copies, and entry prohibitions", () => {
  runCases([
    ["As this land enters, you may reveal a Mountain or Forest card from your hand. If you don't, this land enters tapped.", ([a]) => assert.ok(a.kind === "static")],
    ["This enchantment enters with a hope counter on it for each creature you control.", ([a]) => assert.ok(a.kind === "static")],
    ["You may have this creature enter as a copy of any creature card in a graveyard.", ([a]) => assert.ok(a.kind === "static")],
    ["Flash\nCascade\nYou may have this creature enter as a copy of any permanent that entered this turn.", (abilities) => assert.equal(abilities.length, 3), "Creature — Shapeshifter"],
    ["If this land would enter, sacrifice two untapped lands instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.", ([a]) => assert.ok(a.kind === "static" && a.effect.static === "replacement")],
    ["Creature cards in graveyards and libraries can't enter the battlefield.", ([a]) => assert.ok(a.kind === "static")],
  ]);
  runRejects([
    ["Creature cards in graveyards can't enter."],
    ["If this land would enter, sacrifice a Forest instead. If you do, put this land onto the battlefield."],
    ["You may have this creature enter as a copy of target permanent that entered this turn."],
  ]);
});

test("self-replacements, cost-condition replacements, and whole-sentence replacements", () => {
  runCases([
    ["Burst Lightning deals 2 damage to any target. If this spell was kicked, it deals 4 damage instead.", ([a]) => assert.ok(a.kind === "spell"), "Instant", "Burst Lightning"],
    ["Put a +1/+1 counter on target creature. Put two +1/+1 counters on that creature instead if a creature died this turn.", ([a]) => assert.ok(a.kind === "spell")],
    ["Target player draws four cards, then discards three cards. If you control an Island, instead that player draws four cards, then discards two cards.", ([a]) => assert.ok(a.kind === "spell")],
    ["Exile target creature with mana value 3 or less. If this spell was cast using teamwork, instead exile target creature and you gain 3 life.", ([a]) => assert.ok(a.kind === "spell")],
    ["~ deals 2 damage to target creature or planeswalker. If this spell's additional cost was paid, ~ deals 4 damage instead.", ([a]) => assert.ok(a.kind === "spell")],
    ["At the beginning of your upkeep, each player draws a card. If you have the city's blessing, instead only you draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["At the beginning of your upkeep, you may put a land card from your hand onto the battlefield. If you're the monarch, instead you may put a creature or land card from your hand onto the battlefield.", ([a]) => assert.ok(a.kind === "triggered")],
  ]);
  runRejects([
    ["Draw a card. Draw two cards instead if you control an Island instead."],
    ["Draw a card. Draw two cards instead if the moon is full."],
    ["Draw a card, then discard a card. If you control an Island, draw two cards instead."],
    ["Exile target creature with mana value 3 or less. If you control a Wizard, instead exile target creature and you gain 3 life."],
    ["Draw a card. If this creature's additional cost was paid, draw two cards instead."],
  ]);
});

test("damage prevention, riders, redirection, and excess damage", () => {
  runCases([
    ["Prevent all combat damage that would be dealt by enchanted creature.", ([a]) => assert.ok(a.kind === "static")],
    ["If a source would deal damage to another Dinosaur you control, prevent all but 1 of that damage.", ([a]) => assert.ok(a.kind === "static")],
    ["During your turn, prevent all damage that would be dealt to you.", ([a]) => assert.ok(a.kind === "static")],
    ["Prevent all damage that would be dealt to you this turn. If damage from a black source is prevented this way, you gain that much life.", ([a]) => assert.ok(a.kind === "spell")],
    ["If damage would be dealt to this creature, prevent that damage. When damage is prevented this way, this creature deals that much damage to any other target.", ([a]) => assert.ok(a.kind === "static")],
    ["The next 1 damage that would be dealt to target creature this turn is dealt to another target creature instead.", ([a]) => assert.ok(a.kind === "spell")],
    ["The next X damage that a source of your choice would deal to you and/or creatures you control this turn is dealt to any target instead.", ([a]) => assert.ok(a.kind === "spell")],
    ["~ deals 4 damage to target creature. Excess damage is dealt to that creature's controller instead.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
  runRejects([
    ["Prevent all damage that would be dealt to you during your next turn.", "Enchantment"],
    ["Prevent all damage that would be dealt this turn to any number of targets, divided as you choose."],
    ["All damage that would be dealt to you this turn is dealt instead."],
    ["~ deals 4 damage to each creature. Excess damage is dealt to that creature's controller instead."],
  ]);
});
