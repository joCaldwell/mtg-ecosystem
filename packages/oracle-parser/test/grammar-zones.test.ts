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

test("library scans, searches, multi-zone searches, and top-of-library mana", () => {
  runCases([
    ["Reveal cards from the top of your library until you reveal a nonland card, then put all cards revealed this way into your hand.", ([a]) => assert.ok(a.kind === "spell")],
    ["When you cast this spell, reveal cards from the top of your library until you reveal X creature cards. Put all creature cards revealed this way into your graveyard, then put the rest on the bottom of your library in a random order.\nOld Stickfingers's power and toughness are each equal to the number of creature cards in your graveyard.", (abilities) => assert.equal(abilities.length, 2), "Legendary Creature — Horror", "Old Stickfingers"],
    ["Search your library for up to X basic land cards, where X is the number of tapped creatures you control, put those cards onto the battlefield tapped, then shuffle.", ([a]) => assert.ok(a.kind === "spell")],
    ["{T}: Put this creature and target creature on top of their owners' libraries, then those players shuffle their libraries.", ([a]) => assert.ok(a.kind === "activated")],
    ["When this creature enters, you may search your library and/or graveyard for a Rune card, reveal it, and put it into your hand. If you search your library this way, shuffle.\nYou may pay {1} rather than pay the mana cost for Rune spells you cast.", (abilities) => assert.equal(abilities.length, 2)],
    ["You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library.", (abilities) => assert.equal(abilities.length, 2)],
  ]);
  runRejects([
    ["Draw X cards, where X is the number of tapped creatures you control, put a card from your hand on the bottom of your library."],
  ]);
});

test("zone origins, pools, linked exile, and enduring story", () => {
  runCases([
    ["Whenever you cast a spell from anywhere other than your hand, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Whenever you cast a spell from your graveyard, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["This creature gets +1/+1 for each creature you control and each creature card in your graveyard.", ([a]) => assert.ok(a.kind === "static")],
    ["You gain life equal to the number of creature cards in all graveyards.", ([a]) => assert.ok(a.kind === "spell")],
    ["When this enchantment enters, exile target nonland permanent an opponent controls until this enchantment leaves the battlefield.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Exile target creature until target enchantment you control leaves the battlefield.", ([a]) => assert.ok(a.kind === "spell")],
    ["As long as you have an enduring story, creatures you control get +1/+1.", ([a]) => assert.ok(a.kind === "static")],
    ["Bombur doesn't untap during your untap step unless you have an enduring story.", ([a]) => assert.ok(a.kind === "static"), "Legendary Creature — Dwarf", "Bombur"],
  ]);
  runRejects([
    ["As long as you have a story, creatures you control get +1/+1."],
    ["Whenever you play a land or cast a creature spell from anywhere other than your hand, draw a card."],
    ["This creature gets +1/+1 for each creature you control and each creature you control."],
    ["Draw a card if a graveyard has twenty or more cards in your hand."],
  ]);
});
