import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Ability } from "../src/ast.ts";
import { parseOracleText } from "../src/parser/index.ts";

// Exact Oracle text from Scryfall oracle corpus SHA256
// f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738 (archive R3).
// CR 608.2c, 701.13, 701.20, 700.2:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
const LEAP = "{G}, Sacrifice a creature: Reveal cards from the top of your library until you reveal a creature card. Put that card into your hand and the rest on the bottom of your library in a random order.";
const GOODS = "Target opponent exiles cards from the top of their library until they exile a nonland card. Until end of turn, you may cast that card without paying its mana cost.";
const STRINGS = "{2}, {T}: You may tap or untap target creature.";

function parseAbilities(text: string, name: string, typeLine: string) {
  const result = parseOracleText(text, name, { typeLine, includeSourceProvenance: true });
  assert.ok(result.ok, JSON.stringify(result));
  return result.abilities;
}

function steps(abilities: Ability[]) {
  return abilities.flatMap(ability => "effects" in ability ? ability.effects.flatMap(sentence => sentence.steps) : []);
}

describe("parsed step vocabulary", () => {
  it("parses a single scan-library step in a revealing or exiling scan", () => {
    for (const [text, name, typeLine] of [
      [LEAP, "Evolutionary Leap", "Enchantment"],
      [GOODS, "Stolen Goods", "Sorcery"],
    ] as const) {
      const abilities = parseAbilities(text, name, typeLine);
      const scans = steps(abilities).filter(step => step.effect === "scan-library");
      assert.equal(scans.length, 1, name);
    }
  });

  it("parses an optional tap or untap as a choice", () => {
    const abilities = parseAbilities(STRINGS, "Puppet Strings", "Artifact");
    const [step] = steps(abilities);
    assert.equal(step.effect, "choice");
  });
});
