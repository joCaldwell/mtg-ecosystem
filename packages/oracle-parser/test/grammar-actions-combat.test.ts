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

test("keyword actions: behold, face-down, collect evidence, ring, half, rooms, dice, forecast, power-up", () => {
  runCases([
    ["As an additional cost to cast this spell, behold a Kithkin and exile it.", ([a]) => assert.ok(a.kind === "additional-cost")],
    ["As an additional cost to cast this spell, behold a Dragon or pay {1}.", ([a]) => assert.ok(a.kind === "additional-cost")],
    ["Exile all creature cards from target player's graveyard in a face-down pile, shuffle that pile, then manifest those cards.", ([a]) => assert.ok(a.kind === "spell")],
    ["Whenever this creature attacks, you may collect evidence 4. If you do, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["As long as ~ is your Ring-bearer, it must be blocked if able.", ([a]) => assert.ok(a.kind === "static")],
    ["Wraiths you control have protection from Ring-bearers.", ([a]) => assert.ok(a.kind === "static")],
    ["Target opponent loses half their life, rounded up.", ([a]) => assert.ok(a.kind === "spell")],
    ["Roll a six-sided die.", ([a]) => assert.ok(a.kind === "spell")],
    ["III — Exile this Saga, then return it to the battlefield transformed under your control.", ([a]) => assert.ok(a.kind === "chapter")],
    ["Each player draws X cards.\nForecast — {2}{U}, Reveal this card from your hand: Each player draws a card.", (abilities) => assert.equal(abilities.length, 2)],
    ["Whenever you fully unlock a Room, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Target creature you control deals damage equal to its power to another target creature. If excess damage was dealt this way, discover X, where X is that excess damage.", ([a]) => assert.ok(a.kind === "spell")],
    ["Power-up abilities of other creatures you control cost {3} less to activate.\nPower-up — {6}{R}{G}: Put five +1/+1 counters on Hulk.", (abilities) => assert.equal(abilities.length, 2), "Legendary Creature — Gamma Hero", "Hulk"],
    ["Exhaust — {5}{U}: Draw a card.", ([a]) => assert.ok(a.kind === "activated")],
  ]);
  runRejects([
    ["As an additional cost to cast this spell, you may choose a creature type and behold two creatures of that type."],
    ["Exile the top two cards of your library in a face-down pile, shuffle that pile and put it back on top of your library."],
    ["Whenever this creature attacks, you may collect evidence."],
    ["As long as ~ is their Ring-bearer, it must be blocked if able."],
    ["You may vote an additional time."],
    ["Return it to the battlefield transformed and face down under your control."],
    ["Whenever you fully unlock a creature, draw a card."],
  ]);
});

test("combat rules, requirements, as-though, crew contributions, landwalk pretenses, and combat references", () => {
  runCases([
    ["Whenever this creature attacks and isn't blocked, it assigns no combat damage this turn and defending player loses 2 life.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Enchanted Wall can attack as though it didn't have defender.", ([a]) => assert.ok(a.kind === "static")],
    ["Target creature gets +3/+3 until end of turn and must be blocked this turn if able.", ([a]) => assert.ok(a.kind === "spell")],
    ["All creatures able to block target creature this turn do so.", ([a]) => assert.ok(a.kind === "spell")],
    ["Target creature can block any number of creatures this turn.", ([a]) => assert.ok(a.kind === "spell")],
    ["This creature attacks each combat if able.", ([a]) => assert.ok(a.kind === "static")],
    ["This creature saddles Mounts and crews Vehicles as though its power were 2 greater.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever this creature becomes blocked by a creature, the blocking creature gets -1/-1 until end of turn.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever a creature blocks a creature with lesser power, destroy the attacking creature.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever enchanted player is attacked, you draw a card. Each opponent attacking that player does the same.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever you attack a player, create a 1/1 white Glimmer enchantment creature token that's tapped and attacking that player.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever you attack, for each opponent, create a 1/1 white Human creature token that's tapped and attacking that player or a planeswalker they control.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Put it onto the battlefield tapped and attacking that player or a planeswalker they control.", ([a]) => assert.ok(a.kind === "spell")],
    ["Creatures with mountainwalk can be blocked as though they didn't have mountainwalk.", ([a]) => assert.ok(a.kind === "static")],
  ]);
  runRejects([
    ["This creature can attack as though it had flying."],
    ["This creature must be blocked."],
    ["Put it onto the battlefield tapped and attacking that player or a planeswalker you control."],
    ["This creature crews Mounts as though its power were 2 greater."],
    ["Whenever a creature blocks, destroy the tapped creature."],
    ["Whenever enchanted player is attacked, you may draw a card. Each opponent attacking that player does the same."],
    ["Whenever ~ blocks a creature, create a 1/1 white Cat Soldier creature token that's blocking."],
    ["Creatures with mountainwalk can be blocked as though they didn't have those abilities."],
  ]);
});
