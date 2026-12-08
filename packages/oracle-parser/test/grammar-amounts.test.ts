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

test("aggregates, devotion, chroma, color counts, party, and attribute amounts", () => {
  runCases([
    ["{T}: You gain life equal to the total mana value of other spells you've cast this turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["For each color among permanents you control, add one mana of that color.", ([a]) => assert.ok(a.kind === "spell")],
    ["{T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.", ([a]) => assert.ok(a.kind === "activated")],
    ["Each opponent loses X life, where X is your devotion to black. You gain life equal to the life lost this way.", ([a]) => assert.ok(a.kind === "spell")],
    ["Draw cards equal to the power of target creature you control.", ([a]) => assert.ok(a.kind === "spell")],
    ["Chroma — This creature's power and toughness are each equal to the number of green mana symbols in the mana costs of permanents you control.", ([a]) => assert.ok(a.kind === "static")],
    ["Equipped creature gets +1/+0 for each of its colors.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever you cast a spell, put a +1/+1 counter on Ramos for each of that spell's colors.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Artifact Creature — Dragon", "Ramos, Dragon Engine"],
    ["When this creature enters, scry X, where X is the number of creatures in your party.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Draw two cards for each opponent who controls fewer creatures than you.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
  runRejects([
    ["{T}: Add an amount of mana of that color equal to your devotion to that color."],
    ["Draw cards equal to the power of creatures you control."],
    ["This creature's power and toughness are each equal to the number of mana symbols in the mana costs of permanents you control."],
    ["You gain 1 life for each of their colors."],
    ["You gain 1 life for each Cleric in your party."],
  ]);
});

test("quantity ops, expressions, most/tied extrema, and unstated comparatives", () => {
  runCases([
    ["Double the number of +1/+1 counters on target creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Double the number of each kind of counter on target creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Discard all the cards in your hand, then draw that many cards plus one.", ([a]) => assert.ok(a.kind === "spell")],
    ["Choose one —\n• Return target planeswalker card with mana value X or less from your graveyard to the battlefield.\n• Remove twice X loyalty counters from target planeswalker an opponent controls.", ([a]) => assert.ok(a.kind === "spell")],
    ["Each player who controls the most creatures investigates. Then destroy all creatures.", ([a]) => assert.ok(a.kind === "spell")],
    ["This creature can't be blocked as long as defending player controls the most creatures or is tied for the most.", ([a]) => assert.ok(a.kind === "static")],
    ["As long as equipped creature is a Human, it gets an additional +1/+0.", ([a]) => assert.ok(a.kind === "static")],
    ["At the beginning of your upkeep, draw a card if you control the creature with the greatest power or tied for the greatest power.", ([a]) => assert.ok(a.kind === "triggered")],
    ["This creature can't be blocked by creatures with greater power.", ([a]) => assert.ok(a.kind === "static")],
    ["Destroy target creature with lesser toughness.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
  runRejects([
    ["Choose an opponent with the most life. That player draws a card."],
    ["Enchanted creature gets an additional."],
    ["Draw that many cards plus."],
    ["Triple your life total."],
    ["Draw a card if you control the creature with the greatest power."],
    ["Destroy target creature with greater power or toughness."],
  ]);
});
