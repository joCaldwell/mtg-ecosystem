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

test("cost adjustments, reduction caps, coordinated reductions, and target-counted discounts", () => {
  runCases([
    ["This spell costs {1} less to cast for each creature type among creatures you control. This effect can't reduce the amount of mana this spell costs by more than {5}.",
      ([a]) => assert.ok(a.kind === "static" && a.effect.static === "cost-modification" && a.effect.maximumReduction !== undefined), "Creature — Shapeshifter"],
    ["This spell costs {1} less to cast if you control an artifact and {1} less to cast if you control an enchantment.",
      ([a]) => assert.ok(a.kind === "static" && a.effect.static === "group"), "Instant"],
    ["This spell costs {1} less to cast if you control an artifact. It also costs {1} less to cast if you control an enchantment.",
      ([a]) => assert.ok(a.kind === "static" && a.effect.static === "group"), "Instant"],
    ["As an additional cost to cast this spell, you may sacrifice any number of artifacts and/or creatures. This spell costs {2} less to cast for each permanent sacrificed this way and {2} less to cast for each other artifact or creature you've sacrificed this turn.",
      ([a]) => assert.ok(a.kind === "additional-cost" && a.costModifications?.length === 2), "Legendary Creature — Giant Pirate"],
    ["Each instant and sorcery spell you cast costs {1} less to cast for each creature it targets.",
      ([a]) => assert.ok(a.kind === "static" && a.effect.static === "cost-modification"), "Creature — Human Wizard"],
    ["{T}: The next instant or sorcery spell you cast this turn costs {X} less to cast, where X is the number of Wizards you control as you activate this ability.",
      ([a]) => assert.ok(a.kind === "activated" && a.effects[0].steps[0].effect === "cost-modification"), "Creature — Human Wizard"],
  ]);
  runRejects([
    ["This spell costs {1} less to cast. This effect can't reduce the amount of mana this spell costs by more than {R}.", "Creature — Shapeshifter"],
    ["This spell costs {1} more to cast. This effect can't reduce the amount of mana this spell costs by more than {5}.", "Creature — Shapeshifter"],
    ["This spell costs {1} less to cast if you control an artifact. It also costs you 2 life.", "Instant"],
    ["Spells you cast cost {1} less to cast if you control an artifact. It also costs {1} less to cast if you control an enchantment.", "Enchantment"],
  ]);
});

test("activation permissions, restrictions, timing, and alternative costs", () => {
  runCases([
    ["You may activate abilities of creatures you control as though those creatures had haste.",
      ([a]) => assert.ok(a.kind === "static" && a.effect.static === "activation-as-though-haste")],
    ["You may activate the loyalty abilities of planeswalkers you control twice each turn rather than only once.",
      ([a]) => assert.ok(a.kind === "static")],
    ["{3}: Destroy this Aura. Only your opponents may activate this ability and only as a sorcery.",
      ([a]) => assert.ok(a.kind === "activated" && a.restriction !== undefined)],
    ["{T}: Target unblocked attacking creature becomes blocked. Activate only during combat after blockers are declared.",
      ([a]) => assert.ok(a.kind === "activated" && a.restriction?.restriction === "timing"), "Creature — Human"],
    ["{4}, {T}: Transform ~. Activate only if there are four or more permanent types among cards in your graveyard.",
      ([a]) => assert.ok(a.kind === "activated" && a.restriction?.restriction === "condition"), "Artifact"],
    ["You may pay {0} rather than pay the equip cost of the first equip ability you activate each turn.",
      ([a]) => assert.ok(a.kind === "static"), "Legendary Creature — Dwarf"],
    ["You may pay {0} rather than pay the cycling cost of the first card you cycle each turn.",
      ([a]) => assert.ok(a.kind === "static")],
    ["Once each turn, you may pay {0} rather than pay the mana cost for a spell you cast from exile.",
      ([a]) => assert.ok(a.kind === "static")],
  ]);
  runRejects([
    ["You may activate abilities of creatures you control as though those creatures had flash."],
    ["You may activate abilities of target creature as though it had haste."],
    ["You may pay {0} rather than pay the cycling cost of the first equip ability you activate each turn."],
    ["You may pay {0} rather than pay the equip cost of the first card you cycle each turn."],
    ["Once each turn, you may pay {0} rather than pay this spell's mana cost."],
    ["{T}: You gain 1 life. Activate only during your upkeep after blockers are declared.", "Creature — Human"],
  ]);
});

test("mana spent, keyword costs, modal costs, and repeated payments", () => {
  runCases([
    ["Other creatures you control enter with an additional +1/+1 counter on them for each mana from a Treasure spent to cast them.",
      ([a]) => assert.ok(a.kind === "static")],
    ["~ enters with a +1/+1 counter on it for each mana spent to cast it.",
      ([a]) => assert.ok(a.kind === "static")],
    ["At the beginning of each upkeep, if no spells were cast last turn, transform this creature.",
      ([a]) => assert.ok(a.kind === "triggered" && a.condition !== undefined)],
    ["Kicker {2}{R}", ([a]) => assert.ok(a.kind === "keywords" && a.keywords[0].keyword === "kicker")],
    ["Offspring {2}", ([a]) => assert.ok(a.kind === "keywords" && a.keywords[0].keyword === "offspring")],
    ["Spree\n+ {1} — Draw a card.\n+ {2} — Create a 2/2 green Bear creature token.",
      ([s]) => assert.ok(s.kind === "spell" && s.effects[0].steps[0].effect === "modal")],
    ["When this creature enters, you may pay {1} any number of times. When you pay this cost one or more times, draw that many cards.",
      ([a]) => assert.ok(a.kind === "triggered")],
  ]);
  runRejects([
    ["~ enters with a +1/+1 counter on it for each mana from spent to cast it."],
    ["Kicker—Frobnicate a creature."],
  ]);
});
