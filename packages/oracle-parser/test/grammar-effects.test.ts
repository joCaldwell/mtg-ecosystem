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

test("compound instructions, comma lists, differences, agendas, cascade grants, and same-is-true", () => {
  runCases([
    ["Put two +1/+1 counters and a reach counter on target creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Put a +1/+1 counter on that creature and a +1/+1 counter on this creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Counter target spell, activated ability, or triggered ability.", ([a]) => assert.ok(a.kind === "spell")],
    ["At the beginning of your upkeep, if you have fewer than seven cards in hand, draw cards equal to the difference.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Choose an opponent who controls more lands than you. Search your library for a number of Plains cards equal to the difference, put them into your hand, then shuffle.",
      ([a]) => assert.ok(a.kind === "spell" && a.effects[1].steps[0].effect === "search")],
    ["Search your library for a card, then shuffle and put that card third from the top.", ([a]) => assert.ok(a.kind === "spell")],
    ["You may tap or untap target permanent.", ([a]) => assert.ok(a.kind === "spell")],
    ["Hidden agenda\nSpells with the chosen name you cast cost {1} less to cast.", (abilities) => assert.equal(abilities.length, 2)],
    ["As long as an opponent controls a creature with flying, this creature has flying. The same is true for first strike and trample.", ([a]) => assert.ok(a.kind === "static")],
    ["Trample\nWhenever Yidris deals combat damage to a player, as you cast spells from your hand this turn, they gain cascade.", ([, a]) => assert.ok(a.kind === "triggered" && a.effects[0].steps[0].effect === "grant-cast-keyword"), "Legendary Creature — Ogre Wizard", "Yidris, Maelstrom Wielder"],
    ["Choose five. You may choose the same mode more than once.\n• Target permanent phases out.\n• Target player draws a card.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "modal")],
  ]);
  runRejects([
    ["~ deals also 2 damage to target creature."],
    ["Hidden agenda 2"],
    ["Exile target enchantment, tapped artifact, or creature you control."],
    ["Draw cards equal to the difference."],
    ["You may tap or untap target creature and target land."],
    ["As long as a card exiled with this creature has flying, this creature has flying. The same is true for first strike, landwalk, and trample."],
  ]);
});

test("tokens, copy exceptions, card-copy casting, and stack copies", () => {
  runCases([
    ["Create a Map token.", ([a]) => assert.ok(a.kind === "spell")],
    ["Create two 1/1 red, green, and white Sand Warrior creature tokens.", ([a]) => assert.ok(a.kind === "spell")],
    ['Each player creates a green Elephant creature token. Those creatures have "This token\'s power and toughness are each equal to the number of creature cards in its controller\'s graveyard."', ([a]) => assert.ok(a.kind === "spell")],
    ['Create a token that\'s a copy of that creature, except it\'s a 1/1 Food Golem artifact creature in addition to its other types and it has "{2}, {T}, Sacrifice this token: You gain 3 life."', ([a]) => assert.ok(a.kind === "spell")],
    ["-2: Target artifact you control becomes a copy of another target artifact or creature you control until end of turn, except it's an artifact in addition to its other types.", ([a]) => assert.ok(a.kind === "loyalty")],
    ["Whenever this creature attacks, exile up to one target instant or sorcery card from your graveyard. Copy it. You may cast the copy.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever you cast an instant or sorcery spell from your library, copy it. You may choose new targets for the copy.", ([a]) => assert.ok(a.kind === "triggered")],
    ["{1}, {T}: Copy target activated or triggered ability you control from a colorless source. You may choose new targets for the copy.", ([a]) => assert.ok(a.kind === "activated")],
  ]);
  runRejects([
    ["Create a 1/1 red, green Sand Warrior creature token."],
    ["{1}: This creature becomes a copy of target creature, except it enters with a +1/+1 counter on it."],
    ["Whenever a creature you control deals combat damage to a player this turn, copy the exiled card. Draw a card."],
  ]);
});

test("mana, life totals, untap rules, temporal/skip effects, and game outcomes", () => {
  runCases([
    ["Add {G}, {W}, or {U}.", ([a]) => assert.ok(a.kind === "spell")],
    ["Its controller adds an additional one mana of any color.", ([a]) => assert.ok(a.kind === "spell")],
    ["Target player's life total becomes 20.", ([a]) => assert.ok(a.kind === "spell")],
    ["This creature doesn't untap during your untap step.", ([a]) => assert.ok(a.kind === "static")],
    ["This creature can't untap.", ([a]) => assert.ok(a.kind === "static")],
    ["Take an extra turn after this one.", ([a]) => assert.ok(a.kind === "spell")],
    ["{3}{R}{R}: Untap all creatures you control. After this main phase, there is an additional combat phase followed by an additional main phase. Activate only as a sorcery.", ([a]) => assert.ok(a.kind === "activated")],
    ["Flying, trample\nWhen this creature enters, you skip your next two turns.", (abilities) => assert.equal(abilities.length, 2)],
    ["At the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.", ([a]) => assert.ok(a.kind === "spell"), "Instant"],
    ["{W}{W}{U}{U}{B}{B}{R}{R}{G}{G}, {T}, Sacrifice this artifact: Target player loses the game.", ([a]) => assert.ok(a.kind === "activated")],
  ]);
  runRejects([
    ["Add two mana in any combination of {2} and/or {G}."],
    ["Add {G}, {U}."],
    ["Add one mana of any color in your commander's power."],
    ["Your life total becomes 10 until end of turn."],
    ["At the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.", "Enchantment"],
  ]);
});
