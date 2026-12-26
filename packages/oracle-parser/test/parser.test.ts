// Core structural parser smoke tests across top-level ability kinds.

import assert from "node:assert/strict";
import { test } from "node:test";
import type { Ability } from "../src/ast.ts";
import { parseOracleText } from "../src/index.ts";

function parseOne(text: string, name?: string, typeLine?: string): Ability {
  const result = parseOracleText(text, name, typeLine ? { typeLine } : {});
  assert.equal(result.ok, true, `${text}: ${result.lines.find(l => !l.ok)?.error}`);
  assert.equal(result.lines.length, 1);
  return result.abilities[0];
}

test("keyword lines: bare, parameterized, non-mana costs, protection, landwalk, suspend and rejection", () => {
  const cases: [string, string[]][] = [
    ["Flying, first strike", ["flying", "first strike"]],
    ["Ward {2}", ["ward"]],
    ["Ward—Pay 3 life.", ["ward"]],
    ["Protection from red, swampwalk", ["protection", "landwalk"]],
    ["Suspend 3—{2}{U}", ["suspend"]],
  ];
  for (const [text, expected] of cases) {
    const a = parseOne(text);
    assert.equal(a.kind, "keywords", text);
    assert.deepEqual(a.keywords.map(k => k.keyword), expected, text);
  }
  assert.equal(parseOracleText("Zephyrblade, flying").ok, false);
});

test("activated and loyalty abilities with compound costs and restrictions", () => {
  const mana = parseOne("{T}: Add {G}.");
  assert.equal(mana.kind, "activated");
  assert.equal(mana.costs[0].cost, "tap-self");
  assert.equal(mana.effects[0].steps[0].effect, "add-mana");

  const compound = parseOne("{2}{B}, {T}, Sacrifice a creature: Draw a card. Activate only as a sorcery.");
  assert.equal(compound.kind, "activated");
  assert.deepEqual(compound.costs.map(c => c.cost), ["mana", "tap-self", "sacrifice"]);
  assert.deepEqual(compound.restriction, { restriction: "sorcery" });

  for (const [text, sign, amount] of [
    ["-3: Destroy target creature.", -1, 3],
    ["+1: Draw a card.", 1, 1],
    ["0: Create a Treasure token.", 0, 0],
  ] as const) {
    const a = parseOne(text);
    assert.equal(a.kind, "loyalty");
    assert.deepEqual(a.cost, { sign, amount });
  }
});

test("triggered abilities: ETB, filtered dies, cast, phases, intervening-if and ability words", () => {
  const etb = parseOne("When Mulldrifter enters, draw two cards.", "Mulldrifter");
  assert.ok(etb.kind === "triggered" && etb.trigger.trigger === "event");
  assert.deepEqual(etb.trigger.of, { act: "enters", what: { match: "object", what: { ref: "self" } } });

  const dies = parseOne("Whenever another creature you control dies, draw a card.");
  assert.ok(dies.kind === "triggered" && dies.trigger.trigger === "event" && dies.trigger.of.act === "dies");

  const cast = parseOne("Whenever you cast a noncreature spell, draw a card.");
  assert.ok(cast.kind === "triggered" && cast.trigger.trigger === "event" && cast.trigger.of.act === "casts");

  const phase = parseOne("At the beginning of combat on your turn, draw a card.");
  assert.ok(phase.kind === "triggered" && phase.trigger.trigger === "phase" && phase.trigger.phase === "combat");

  const cond = parseOne("When ~ dies, if it's your turn, draw a card.");
  assert.ok(cond.kind === "triggered");
  assert.deepEqual(cond.condition, { condition: "turn", who: { player: "you" } });

  const aw = parseOne("Landfall — Whenever a land you control enters, draw a card.");
  assert.ok(aw.kind === "triggered");
  assert.equal(aw.abilityWord, "Landfall");
});

test("spell effects, compound chains, tokens, pumps, counters, unless and step vocabulary", () => {
  const cases: [string, string[], string?][] = [
    ["Lightning Bolt deals 3 damage to any target.", ["damage"], "Lightning Bolt"],
    ["Destroy all creatures with power 4 or greater.", ["destroy"]],
    ["Counter target spell unless its controller pays {2}.", ["counter"]],
    ["Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.", ["search", "move-zone", "shuffle"]],
    ["Create two 1/1 white Soldier creature tokens with lifelink.", ["create-token"]],
    ["Target creature gets +2/+2 and gains flying until end of turn.", ["pump", "gain-abilities"]],
    ["Put two +1/+1 counters on target creature.", ["put-counters"]],
    ["You gain 1 life for each Elf you control.", ["gain-life"]],
    ["Target opponent exiles cards from the top of their library until they exile a nonland card. Until end of turn, you may cast that card without paying its mana cost.", ["scan-library", "grant-play-permission"]],
  ];
  for (const [text, expectedSteps, name] of cases) {
    const a = parseOne(text, name);
    assert.equal(a.kind, "spell", text);
    assert.deepEqual(a.effects.flatMap(s => s.steps.map(st => st.effect)), expectedSteps, text);
  }
  const mayDo = parseOne("You may discard a card. If you do, draw two cards.");
  assert.ok(mayDo.kind === "spell" && mayDo.effects[0].steps[0].optional === true);
  assert.deepEqual(mayDo.effects[1].condition, { condition: "you-do" });

  const strings = parseOne("{2}, {T}: You may tap or untap target creature.", "Puppet Strings", "Artifact");
  assert.ok(strings.kind === "activated" && strings.effects[0].steps[0].effect === "choice");
});

test("modal abilities fold bullet lines and preserve counts", () => {
  const one = parseOne("Choose one —\n• Destroy target artifact.\n• Destroy target enchantment.");
  assert.ok(one.kind === "spell" && one.effects[0].steps[0].effect === "modal");
  assert.deepEqual(one.effects[0].steps[0].count, { exactly: 1 });
  assert.equal(one.effects[0].steps[0].options.length, 2);

  const both = parseOne("Choose one or both —\n• Draw a card.\n• You gain 2 life.");
  assert.ok(both.kind === "spell" && both.effects[0].steps[0].effect === "modal");
  assert.deepEqual(both.effects[0].steps[0].count, { min: 1, max: 2 });
});

test("static abilities: anthems, conditional statics, enters-tapped, CDAs and quoted grants", () => {
  const anthem = parseOne("Other Elves you control get +1/+1.");
  assert.ok(anthem.kind === "static" && anthem.effect.static === "modify");

  const cond = parseOne("~ gets +2/+2 as long as you control an artifact.");
  assert.ok(cond.kind === "static" && cond.effect.static === "modify" && cond.effect.condition?.condition === "control");

  const et = parseOne("~ enters the battlefield tapped.");
  assert.ok(et.kind === "static" && et.effect.static === "enters-tapped");

  const cda = parseOne("~'s power and toughness are each equal to the number of Zombies you control.");
  assert.ok(cda.kind === "static" && cda.effect.static === "cda-pt");

  const grant = parseOne('Lands you control have "{T}: Add one mana of any color."');
  assert.ok(grant.kind === "static" && grant.effect.static === "modify");
  const m = grant.effect.modifiers[0];
  assert.ok(m.modifier === "abilities" && m.abilities[0].gained === "quoted" && m.abilities[0].ability.kind === "activated");
});

test("multi-line cards parse line by line and report per-line failure diagnostics", () => {
  const ok = parseOracleText("Flying\nWhen ~ enters, draw a card.\n{T}: Add {U}.");
  assert.equal(ok.ok, true);
  assert.deepEqual(ok.abilities.map(a => a.kind), ["keywords", "triggered", "activated"]);

  const bad = parseOracleText("Flying\nEnrapture target essence.");
  assert.equal(bad.ok, false);
  assert.equal("abilities" in bad, false);
  assert.equal(bad.lines[0].ok, true);
  assert.equal(bad.lines[1].ok, false);
  assert.ok(bad.lines[1].error);
});
