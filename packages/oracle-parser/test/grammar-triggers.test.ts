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

test("combat, origin, defender, and damage triggers", () => {
  runCases([
    ["Whenever this creature attacks and isn't blocked, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "attacks-and-isnt-blocked")],
    ["Whenever enchanted creature attacks and isn't blocked, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "attacks-and-isnt-blocked")],
    ["Whenever a source an opponent controls deals damage to you or a permanent you control, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "any-of")],
    ["Whenever a creature deals combat damage to you or a Wall you control, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "any-of")],
    ["At the beginning of your combat step, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "phase" && a.trigger.phase === "combat")],
    ["Whenever equipped creature dies, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "dies")],
    ["Whenever enchanted creature dies, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "dies")],
  ]);
  runRejects([
    ["Whenever this creature attacks alone and isn't blocked, draw a card."],
    ["Whenever a creature deals damage to you or a creature you control or a player, draw a card."],
    ["Whenever an opponent is dealt damage by a single source, draw a card."],
    ["Whenever this creature deals damage greater than 3 to an opponent, draw a card."],
    ["When this creature enters under your, draw a card."],
    ["At the beginning of next turn, draw a card."],
  ]);
});

test("state, player-action, turn-first, group, and counter-change triggers", () => {
  runCases([
    ["When you control no Islands, sacrifice this creature.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "state")],
    ["Whenever you commit a crime, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "commits-crime")],
    ["Whenever you expend 4, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "expends")],
    ["Whenever you discard one or more cards, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "discards")],
    ["Whenever enchanted opponent draws a card, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "draws")],
    ["Whenever you gain life for the first time during each of your turns, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "gains-life" && a.trigger.occurrence?.ordinal === 1)],
    ["Whenever you investigate for the first time each turn, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "investigates" && a.trigger.occurrence?.ordinal === 1)],
    ["Whenever a player puts a nontoken creature onto the battlefield, draw a card.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "puts-onto-battlefield")],
    ["Whenever one or more +1/+1 counters are put on this creature, you may create a 4/4 green Beast creature token.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "counter-change")],
    ["Training\nWhenever one or more +1/+1 counters are put on one or more Humans you control, draw a card. This ability triggers only once each turn.", ([, a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "counter-change" && a.limit !== undefined)],
  ]);
  runRejects([
    ["When you attacked this turn, sacrifice this creature."],
    ["When you control target creature, draw a card."],
    ["Whenever enchanted opponent's friend draws a card, draw a card."],
    ["Whenever you cast your first spell during each of their turns, draw a card."],
    ["Whenever a player puts a Swamp into a graveyard, draw a card."],
  ]);
});

test("while-gated triggers, lifetimes, target timing, and delayed/turn-linked triggers", () => {
  runCases([
    ["Whenever this creature attacks while saddled and whenever a creature dies, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever you attack while creatures you control have total power 8 or greater, put a +1/+1 counter on this creature. Untap it.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever this creature attacks or blocks while you control a Dinosaur, this creature gets +1/+1 until end of turn.", ([a]) => assert.ok(a.kind === "triggered")],
    ["When this creature enters or becomes monstrous, destroy target permanent.", ([a]) => assert.ok(a.kind === "triggered" && a.trigger.trigger === "any-of")],
    ["Whenever a creature attacks, if that creature is tapped, destroy target artifact.", ([a]) => assert.ok(a.kind === "triggered" && a.condition !== undefined)],
    ["When target creature dies this turn, draw a card.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "create-delayed-trigger")],
    ["{1}: Draw a card. At the beginning of the next end step, sacrifice it. Activate only as a sorcery.", ([a]) => assert.ok(a.kind === "activated" && a.effects[1].steps[0].effect === "create-delayed-trigger")],
    ["Prevent the next 1 damage that would be dealt to any target this turn.\nDraw a card at the beginning of the next turn's upkeep.", ([, b]) => assert.ok(b.kind === "spell" && b.effects[0].steps[0].effect === "create-delayed-trigger")],
    ["Take an extra turn after this one. At the beginning of that turn's end step, you lose the game.", ([a]) => assert.ok(a.kind === "spell" && a.effects[1].steps[0].effect === "create-delayed-trigger")],
  ]);
  runRejects([
    ["Whenever target creature attacks, draw a card."],
    ["Whenever target opponent draws a card, draw a card."],
    ["Whenever you cast a spell that has an Adventure or flying, draw a card."],
  ]);
});
