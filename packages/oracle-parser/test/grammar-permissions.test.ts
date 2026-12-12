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
    assert.equal(parseOracleText(text, undefined, typeLine ? { typeLine } : {}).ok, false, text);
  }
}

test("casting permissions, lifetimes, riders, and additional land plays", () => {
  runCases([
    ["Would You Like A...? — Once each turn, you may play a historic land or cast a historic spell from the top of your library. When you do, create a Food token. (Artifacts, legendaries, and Sagas are historic.)",
      ([a]) => {
        assert.ok(a.kind === "static" && a.effect.static === "play-permission-choice");
        assert.deepEqual(a.effect.useLimit, { maximum: 1, period: "turn", during: "any" });
        assert.deepEqual(a.effect.permissions.map(p => {
          const rider = p.riders?.[0];
          assert.ok(!p.useLimit && rider?.rider === "use-trigger" && rider.event === p.action);
          const [step] = rider.effects[0].steps;
          assert.ok(step.effect === "create-token" && "predefined" in step.token);
          return [p.action, step.token.predefined];
        }), [["play", "Food"], ["cast", "Food"]]);
      }],
    ["Until end of turn, you may play that card.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "grant-play-permission")],
    ["Until end of turn, you may play lands and cast spells from your graveyard.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "simultaneous")],
    ["Cast this spell only if you've cast another spell this turn.", ([a]) => assert.ok(a.kind === "static")],
    ["You may play two additional lands on each of your turns.", ([a]) => assert.ok(a.kind === "static")],
    ["You may cast spells as though they had flash.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever equipped creature deals combat damage to a player, you may cast an instant or sorcery spell from your hand with mana value less than or equal to that damage without paying its mana cost.",
      ([a]) => assert.ok(a.kind === "triggered")],
    ["You may pay {0} rather than pay the power-up cost of the first power-up ability you activate during each of your turns.",
      ([a]) => assert.ok(a.kind === "static")],
  ]);
  runRejects([
    ["Once each turn, you may play a historic land or cast a historic spell from the top of your library. When you do, create a Food token. Draw a card."],
    ["Any opponent may cast spells as though they had flash."],
    ["Whenever this creature deals combat damage, you may cast a sorcery spell from your hand with mana value less than or equal to that damage this turn without paying its mana cost."],
    ["You may pay {0} rather than pay the equip cost of the first power-up ability you activate during each of your turns."],
  ]);
});

test("exiled-card look/play permissions, face-down exile, and hideaway", () => {
  runCases([
    ["Exile the top two cards of target opponent's library face down. You may look at and play those cards for as long as they remain exiled.",
      ([a]) => assert.ok(a.kind === "spell" && a.effects.length === 2)],
    ["You may look at and play that card this turn.", ([a]) => assert.ok(a.kind === "spell")],
    ["When this artifact enters, exile the top five cards of target player's library face down. You may look at those cards for as long as they remain exiled.",
      ([a]) => assert.ok(a.kind === "triggered")],
    ["{T}: Exile a card from your hand face down. You may look at it for as long as it remains exiled.",
      ([a]) => assert.ok(a.kind === "activated")],
    ["Hideaway 4\nThis land enters tapped.\n{T}: Add {G}.\n{G}, {T}: You may play the exiled card without paying its mana cost if creatures you control have total power 10 or greater.",
      (abilities) => assert.equal(abilities.length, 4), "Land"],
  ]);
  runRejects([
    ["You may look at and play that card."],
    ["Exile target card from a graveyard. You may look at those cards for as long as it remains exiled."],
  ]);
});

test("prohibitions on casting, drawing, cycling, and copy-reselection rejections", () => {
  runCases([
    ["Enchanted creature's controller can't cast creature spells.", ([a]) => assert.ok(a.kind === "static")],
    ["Players can't cast spells from graveyards or libraries.", ([a]) => assert.ok(a.kind === "static")],
    ["Players can't draw cards.", ([a]) => assert.ok(a.kind === "static")],
    ["Players can't cycle cards.", ([a]) => assert.ok(a.kind === "static")],
    ["Each opponent can't cast more than one spell each turn.", ([a]) => assert.ok(a.kind === "static")],
  ]);
  runRejects([
    ["Players can't draw."],
    ["Reselect its target at random."],
  ]);
});
