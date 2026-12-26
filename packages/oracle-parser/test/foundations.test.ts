import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { parseOracleText } from "../src/index.ts";
import type { Ability, Effect, ObjectFilter } from "../src/ast.ts";

function one(text: string): Ability {
  const result = parseOracleText(text);
  assert.equal(result.ok, true, JSON.stringify(result.lines));
  assert.equal(result.abilities.length, 1);
  return result.abilities[0];
}
function steps(text: string): Effect[] {
  const ability = one(text);
  assert.equal(ability.kind, "spell");
  return ability.effects.flatMap(sentence => sentence.steps);
}
function filter(text: string): ObjectFilter {
  const step = steps(`Destroy target ${text}.`)[0];
  assert.equal(step.effect, "destroy");
  assert.equal(step.what.ref, "target");
  return step.what.filter;
}
function failure(text: string): string {
  const result = parseOracleText(text);
  assert.equal(result.ok, false, text);
  assert.equal("abilities" in result, false);
  const line = result.lines.find(line => !line.ok);
  assert.ok(line && !line.ok);
  return line.error;
}

describe("semantic distinctions", () => {
  it("distinguishes type intersection from union", () => {
    assert.deepEqual(filter("artifact creature"), { types: ["artifact", "creature"] });
    assert.deepEqual(filter("artifact or creature"), {
      allOf: [{ anyOf: [{ types: ["artifact"] }, { types: ["creature"] }] }],
    });
    assert.deepEqual(filter("artifact or enchantment you control"), {
      allOf: [{ anyOf: [{ types: ["artifact"] }, { types: ["enchantment"] }] }], control: "you",
    });
  });
  it("distinguishes color conjunction from disjunction", () => {
    assert.deepEqual(filter("red and green creature"), { colors: ["red", "green"], types: ["creature"] });
    assert.deepEqual(filter("red or green creature"), {
      allOf: [{ anyOf: [{ colors: ["red"] }, { colors: ["green"] }] }], types: ["creature"],
    });
    assert.deepEqual(filter("blue, black, or red spell"), {
      allOf: [{ anyOf: [{ colors: ["blue"] }, { colors: ["black"] }, { colors: ["red"] }] }], cls: "spell",
    });
    failure("Destroy target red and green or blue creature.");
  });
  it("retains event grouping (CR 603.2c and 700.1)", () => {
    const single = one("Whenever a creature dies, draw a card.");
    const group = one("Whenever one or more creatures die, draw a card.");
    assert.equal(single.kind, "triggered"); assert.equal(group.kind, "triggered");
    const of = { act: "dies", what: { match: "object", what: { ref: "filter", filter: { types: ["creature"] }, count: { amount: "fixed", value: 1 } } } };
    assert.deepEqual(single.trigger, { trigger: "event", of });
    assert.deepEqual(group.trigger, { trigger: "event", of: { ...of, together: true } });
  });
  it("retains both endpoints of graveyard events", () => {
    // Skola Grovedancer's text checked in the cached 2026-08-26 Scryfall corpus.
    const a = one("Whenever a land card is put into your graveyard from anywhere, you gain 1 life.");
    assert.equal(a.kind, "triggered");
    const of = {
      act: "moves",
      what: { match: "object", what: { ref: "filter", filter: { types: ["land"], cls: "card" }, count: { amount: "fixed", value: 1 } } },
      from: "anywhere", to: { zone: "graveyard", owner: "your" },
    };
    assert.deepEqual(a.trigger, { trigger: "event", of });
    const b = one("Whenever a land card is put into a graveyard from the battlefield, you gain 1 life.");
    assert.equal(b.kind, "triggered");
    assert.deepEqual(b.trigger, { trigger: "event", of: { ...of, from: { zone: "battlefield" }, to: { zone: "graveyard", owner: "any" } } });
  });
  it("preserves the object being blocked", () => {
    const a = one("Whenever this creature blocks a red creature, draw a card.");
    assert.equal(a.kind, "triggered");
    assert.deepEqual(a.trigger, {
      trigger: "event", of: { act: "blocks", what: { match: "object", what: { ref: "this", noun: "creature" } },
        other: { role: "attacker", thing: { match: "object", what: { ref: "filter", filter: { colors: ["red"], types: ["creature"] }, count: { amount: "fixed", value: 1 } } } } },
    });
  });
  it("preserves battlefield controllers and hand recipients", () => {
    const what = { ref: "target", filter: { types: ["creature"] }, count: { amount: "fixed", value: 1 } };
    for (const [text, controller] of [["your", "you"], ["its owner's", "owner"]]) {
      assert.deepEqual(steps(`Return target creature to the battlefield under ${text} control.`), [
        { effect: "move-zone", what, to: { zone: "battlefield" }, controller },
      ]);
      assert.deepEqual(steps(`Return target creature to ${text} hand.`), [
        { effect: "return-to-hand", what, to: controller === "you" ? "your" : "owner" },
      ]);
    }
    failure("Return target creature to the battlefield under your.");
  });
  it("preserves search zone ownership", () => {
    for (const [text, owner] of [["your", "your"], ["an opponent's", "an-opponent"], ["each opponent's", "each-opponent"]]) {
      assert.deepEqual(steps(`Search ${text} library for a land card.`), [{
        effect: "search", who: { player: "you" }, zones: { selection: "all", of: [{ zone: "library", owner }] },
        for: { ref: "filter", filter: { types: ["land"], cls: "card" }, count: { amount: "fixed", value: 1 } },
      }]);
    }
  });
  it("keeps shared durations within their coordinated instruction", () => {
    const effects = steps("Target creature gets +1/+1, then target creature gets +2/+2 and gains flying until end of turn.");
    assert.equal(effects[0].duration, undefined);
    assert.deepEqual(effects.slice(1).map(e => e.duration), [
      { duration: "end-of-turn" }, { duration: "end-of-turn" },
    ]);
    const separate = steps("Target creature gets +1/+1. Target creature gains flying until end of turn.");
    assert.equal(separate[0].duration, undefined);
  });
});

describe("complete supported ability blocks", () => {
  it("types restrictions on activated and loyalty abilities", () => {
    for (const prefix of ["{T}", "+1"]) {
      const a = one(`${prefix}: Draw a card. Activate only once each turn.`);
      assert.ok(a.kind === "activated" || a.kind === "loyalty");
      assert.deepEqual(a.restriction, { restriction: "once-each-turn" });
      const b = one(`${prefix}: Draw a card. Activate only as a sorcery.`);
      assert.ok(b.kind === "activated" || b.kind === "loyalty");
      assert.deepEqual(b.restriction, { restriction: "sorcery" });
      failure(`${prefix}: Draw a card. Activate nonsense.`);
      failure(`${prefix}: Draw a card. Activate only as a sorcery. Destroy target creature.`);
    }
  });
  it("rejects invalid mana in production, costs, and payment conditions", () => {
    for (const symbol of ["NOT_MANA", "", "T", "Q", "E", "2/P", "W/W", "W/C", "02"]) {
      failure(`Add {${symbol}}.`);
      if (symbol !== "E") failure(`Counter target spell unless its controller pays {${symbol}}.`);
    }
    failure("{NOT_MANA}: Draw a card.");
    assert.deepEqual(steps("Add {G}{G}."), [{ effect: "add-mana", who: { player: "you" }, mana: { mana: "fixed", symbols: ["G", "G"] } }]);
    // Energy is a valid nonmana payment (CR 107.14 / 118.12a).
    assert.deepEqual(one("Counter target spell unless its controller pays {E}."), {
      kind: "spell", abilityWord: undefined, effects: [{
        steps: [{ effect: "counter", what: { ref: "target", filter: { cls: "spell" }, count: { amount: "fixed", value: 1 } } }],
        condition: { condition: "pays", who: { player: "controller", of: { ref: "it" } }, cost: [{ cost: "energy", amount: { amount: "fixed", value: 1 } }] },
        conditionKind: "unless",
      }],
    });
  });
  it("rejects incomplete productions, orphaned bullets, invalid options, and extra clauses", () => {
    for (const text of [
      "Flying\n• Draw a card.", "• Draw a card.", "Choose one —\n• Frobnicate a card.",
      "Choose one —\n• Draw a card.\n• %", "Choose three —\n• Draw a card.",
      "{T},: Draw a card.", "{T}: Draw a card. Frobnicate.",
      "Whenever", "At the beginning of", "Destroy target", "Draw 1 plus", "{T}:",
      "Target creature gets +1/+1 unsupported.",
    ]) failure(text);
    const bad = parseOracleText("Choose one —\n• Draw a card.\n• %");
    assert.equal(bad.lines.length, 1);
    assert.equal(bad.lines[0].text, "Choose one —\n• Draw a card.\n• %");
  });
  it("reports failures in activated, loyalty, prefixed, and modal bodies", () => {
    assert.match(failure("{T}: draw a banana."), /"banana" \(token 4\)/);
    assert.match(failure("+1: draw a banana."), /"banana" \(token 5\)/);
    assert.match(failure("Landfall — Whenever a land enters, draw a banana."), /"banana" \(token 9\)/);
    assert.match(failure("Choose one —\n• draw a banana."), /modal option 1:.*"banana"/);
  });
});
