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

test("action outcomes, otherwise branches, and conditional search-shuffle chains", () => {
  runCases([
    ["Whenever this creature or another Elemental you control enters, look at the top card of your library. If it's a land card, you may put it onto the battlefield tapped. If you don't put the card onto the battlefield, put it into your hand.", ([a]) => assert.ok(a.kind === "triggered")],
    ["{1}, {T}, Sacrifice this artifact: Reveal the top five cards of your library. Put a land card from among them into your hand and the rest on the bottom of your library in a random order. If you didn't put a card into your hand this way, draw a card.", ([a]) => assert.ok(a.kind === "activated")],
    ["When this creature dies, reveal the top card of your library. You may put that card onto the battlefield if it's a permanent card with mana value 3 or less. Otherwise, put that card into your hand.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Revolt — At the beginning of your end step, if a permanent left the battlefield under your control this turn, reveal the top card of your library. If it's a permanent card, you may put it onto the battlefield. Otherwise, you may put it on the bottom of your library.", ([a]) => assert.ok(a.kind === "triggered")],
    ["If you control a Forest, you gain 1 life. Then draw a card.", ([a]) => assert.ok(a.kind === "spell" && a.effects.length === 2)],
    ["Counter target spell. Search its controller's graveyard, hand, and library for all cards with the same name as that spell and exile them. Then that player shuffles.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
});

test("condition histories, combat/damage/payment history, and subset conditions", () => {
  runCases([
    ["Draw a card for each creature that attacked this turn.", ([a]) => assert.ok(a.kind === "spell")],
    ["Whenever a token you control enters, you gain 1 life if this is the first time this ability has resolved this turn. If it's the second time, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Addendum — If you cast this spell during your main phase, you gain 2 life.", ([a]) => assert.ok(a.kind === "spell")],
    ["When Marina Vendrell's Grimoire enters, if you cast it, draw five cards.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Artifact", "Marina Vendrell's Grimoire"],
    ["When this creature enters, if it was kicked, you gain 10 life.", ([a]) => assert.ok(a.kind === "triggered")],
    ["{W}{W}: Draw a card. Activate only if you control no creatures and only once each turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["Whenever a creature dealt damage by this creature this turn dies, put a +1/+1 counter on this creature.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Destroy target creature that was dealt damage this turn. It can't be regenerated.", ([a]) => assert.ok(a.kind === "spell")],
    ["At the beginning of each end step, if this creature dealt damage to an opponent this turn, put a +1/+1 counter on it.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Adamant — If at least three black mana was spent to cast this spell, mill four cards.", ([a]) => assert.ok(a.kind === "spell")],
    ["Coven — At the beginning of combat on your turn, if you control three or more creatures with different powers, this creature gains flying until end of turn.", ([a]) => assert.ok(a.kind === "triggered")],
    ["At the beginning of your upkeep, if you control four or more Demons with different names, you win the game.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever an opponent attacks with creatures, if two or more of those creatures are attacking you and/or planeswalkers you control, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.condition?.condition === "declared-attackers" && a.condition.read === "current" && a.condition.defenders.length === 2)],
    ["Whenever an opponent attacks, if they attacked you and/or a planeswalker you control, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.condition?.condition === "declared-attackers" && a.condition.read === "declared" && a.condition.comparison.op === "ge")],
    ["Whenever another player attacks with two or more creatures, they draw a card if none of those creatures attacked you.", ([a]) => assert.ok(a.kind === "triggered" && a.effects[0].condition?.condition === "declared-attackers" && a.effects[0].condition.comparison.op === "eq")],
    ["Whenever a player attacks one of your opponents, if that opponent has more life than another of your opponents, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.condition?.condition === "life-total")],
  ]);
  for (const bad of [
    // The trigger's own "attacks you" already picks out some of its attackers.
    "Whenever an opponent attacks you, if two or more of those creatures are attacking you, draw a card.",
    "Whenever a player attacks one of your opponents, they draw a card if none of those creatures attacked you.",
    "When this creature enters, if each creature is renowned, draw a card.",
    "When this creature enters, if it was kicked with its {W}, draw a card.",
  ]) {
    assert.equal(parseOracleText(bad).ok, false, bad);
  }
});
