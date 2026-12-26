import assert from "node:assert/strict";
import { test } from "node:test";
import type { ObjectRef } from "../src/ast.ts";
import { parseOracleText } from "../src/index.ts";
import { lex } from "../src/lexer.ts";
import { Cursor } from "../src/parser/cursor.ts";
import { parseObjectRef } from "../src/parser/refs.ts";

test("optional token and target selection provenance", () => {
  const text = "{T}: Destroy target creature.";
  const raw = lex(text);
  const tokens = lex(text, "example");
  assert.equal(raw.some(t => "provenance" in t), false);
  assert.equal(tokens[3].provenance?.index, 3);

  const plain = parseOracleText("Destroy target creature.");
  assert.ok(plain.ok);
  assert.deepEqual(parseOracleText("Destroy target creature.", undefined, { includeSourceProvenance: false }), plain);

  const cases: [string, ObjectRef][] = [
    ["up to two other target creatures", { ref: "target", filter: { types: ["creature"], other: true }, count: { amount: "fixed", value: 2 }, upTo: true, selectionId: "example:4" }],
    ["another target creature", { ref: "target", filter: { types: ["creature"], other: true }, count: { amount: "fixed", value: 1 }, selectionId: "example:1" }],
    ["one or two target creatures", { ref: "target", filter: { types: ["creature"] }, count: { amount: "chosen", minimum: 1, maximum: { amount: "fixed", value: 2 } }, selectionId: "example:3" }],
    ["any target", { ref: "any-target", selectionId: "example:1" }],
    ["any target that isn't a Dinosaur", { ref: "any-target", excluding: { subtypes: ["Dinosaur"] }, selectionId: "example:1" }],
    ["any number of targets", { ref: "any-target", count: { amount: "chosen", minimum: 0 }, selectionId: "example:3" }],
  ];
  for (const [src, expected] of cases) {
    const c = new Cursor(lex(src, "example"));
    assert.deepEqual(parseObjectRef(c), expected, src);
    assert.equal(c.done(), true, src);
  }
  for (const untargeted of ["a creature", "each creature", "that creature", "it", "any number of creatures"]) {
    const c = new Cursor(lex(untargeted, "example"));
    const ref = parseObjectRef(c);
    assert.ok(ref && c.done(), untargeted);
    assert.equal("selectionId" in ref, false, untargeted);
  }
});

test("target pool grammar, pass2 constructs, paradox haze, and secret-choice outcomes", () => {
  const positive: [string, string, string?][] = [
    ["~ deals 3 damage to any target.", "Instant"],
    ["~ deals 3 damage to any target chosen at random.", "Instant"],
    ["~ deals 3 damage to any target that isn't a Dinosaur.", "Instant"],
    ["Put one, two, or three target creature cards from graveyards onto the battlefield under your control. Each of them enters with an additional -1/-1 counter on it.", "Sorcery"],
    ["Return that card under your control with a finality counter on it.", "Sorcery"],
    ["Enchant player\nAt the beginning of enchanted player's first upkeep each turn, that player gets an additional upkeep step after this step.", "Enchantment — Aura", "Paradox Haze"],
    ["You get an additional upkeep step after this phase.", "Sorcery"],
    ["Each opponent secretly chooses silence or snitch, then the choices are revealed. If each opponent chose silence, ~ deals 4 damage to each of them. If each opponent chose snitch, ~ deals 8 damage to each of them. Otherwise, ~ deals 12 damage to each opponent who chose silence.", "Sorcery", "Prisoner's Dilemma"],
  ];
  for (const [text, typeLine, name] of positive) {
    const res = parseOracleText(text, name, { typeLine, includeSourceProvenance: true });
    assert.equal(res.ok, true, `${text}: ${JSON.stringify(res.lines.filter(l => !l.ok))}`);
  }
  const negative: [string, string][] = [
    ["~ deals 3 damage to any target that isn't.", "Instant"],
    ["~ deals 3 damage to any target chosen at random at random.", "Instant"],
    ["Each of those tokens fights a different one of those creatures.", "Sorcery"],
    ["Whenever a land or ability is put onto the stack, draw a card.", "Enchantment"],
    ["Enchant player\nAt the beginning of enchanted player's upkeep, that player gets an additional upkeep step after this step.", "Enchantment — Aura"],
    ["Each opponent chooses silence or snitch, then the choices are revealed. If each opponent chose silence, ~ deals 4 damage to each of them. If each opponent chose snitch, ~ deals 8 damage to each of them. Otherwise, ~ deals 12 damage to each opponent who chose silence.", "Sorcery"],
  ];
  for (const [text, typeLine] of negative) {
    assert.equal(parseOracleText(text, "Fixture", { typeLine }).ok, false, text);
  }
});
