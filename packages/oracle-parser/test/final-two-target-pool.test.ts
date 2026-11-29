import assert from "node:assert/strict";
import { test } from "node:test";
import { parseOracleText } from "../src/index.ts";

const haze = "Enchant player\nAt the beginning of enchanted player's first upkeep each turn, that player gets an additional upkeep step after this step.";
const dilemma = "Each opponent secretly chooses silence or snitch, then the choices are revealed. If each opponent chose silence, ~ deals 4 damage to each of them. If each opponent chose snitch, ~ deals 8 damage to each of them. Otherwise, ~ deals 12 damage to each opponent who chose silence.";
const aura = "Enchantment — Aura";

function parse(text: string, typeLine: string, name = "Fixture") {
  return parseOracleText(text, name, { typeLine, includeSourceProvenance: true });
}

function parseAbilities(text: string, typeLine: string, name = "Fixture") {
  const result = parse(text, typeLine, name);
  assert.ok(result.ok, JSON.stringify(result.lines));
  return result.abilities;
}

test("capture the active player and first actual upkeep before inserting a step", () => {
  const abilities = parseAbilities(haze, aura, "Paradox Haze");
  assert.equal(abilities.length, 2);
  const triggered = abilities[1];
  assert.equal(triggered.kind, "triggered");
  assert.deepEqual(triggered.trigger, {
    trigger: "phase", phase: "upkeep", whose: { player: "enchanted-player" }, firstEachTurn: true,
  });
  assert.deepEqual(triggered.effects[0].steps, [{
    effect: "add-steps", step: "upkeep", count: { amount: "fixed", value: 1 },
    who: { player: "that-player" }, after: { step: "current" },
  }]);
});

test("upkeep insertion needs the printed step anchor and an identified participant", () => {
  for (const adjacent of [
    haze.replace("first upkeep each turn", "upkeep"),
    haze.replace("first upkeep each turn", "first upkeep each game"),
    haze.replace("first upkeep each turn", "first draw step each turn"),
    haze.replace("each turn,", "each turn during your turn,"),
    haze.replace("each turn,", "each turn during combat,"),
    haze.replace("each turn,", "each turn for the first time each turn,"),
    haze.replace("after this step", "after this phase"),
    haze.replace("after this step", "at the end of this step"),
    haze.replace("that player gets", "you get"),
    haze.replace("that player gets", "draw a card. That player gets"),
  ]) assert.equal(parse(adjacent, aura).ok, false, adjacent);
  const abilities = parseAbilities("You get an additional upkeep step after this phase.", "Sorcery");
  assert.equal(abilities[0].kind, "spell");
  assert.equal(abilities[0].effects[0].steps[0].effect, "add-phases");
});

test("one revealed choice cohort feeds two unanimous outcomes and an exclusive fallback", () => {
  const abilities = parseAbilities(dilemma.replaceAll("~", "Prisoner's Dilemma") + "\nFlashback {5}{R}{R}",
    "Sorcery", "Prisoner's Dilemma");
  assert.equal(abilities.length, 2);
  assert.equal(abilities[0].kind, "spell");
  const effect = abilities[0].effects[0].steps[0];
  assert.deepEqual(effect, {
    effect: "secret-choice-damage", who: { player: "each-opponent" }, choices: ["silence", "snitch"],
    outcomes: [
      { when: "unanimous", choice: "silence", recipients: "all-choosers", source: { ref: "self" }, amount: { amount: "fixed", value: 4 } },
      { when: "unanimous", choice: "snitch", recipients: "all-choosers", source: { ref: "self" }, amount: { amount: "fixed", value: 8 } },
      { when: "otherwise", recipients: { chose: "silence" }, source: { ref: "self" }, amount: { amount: "fixed", value: 12 } },
    ],
  });
  assert.equal(abilities[1].kind, "keywords");
  assert.equal(abilities[1].keywords[0].keyword, "flashback");
});

test("secret choice outcomes require one reveal, distinct offered options, and the same chooser group", () => {
  const labels = dilemma.replaceAll("silence", "left").replaceAll("snitch", "right");
  assert.equal(parse(labels, "Sorcery").ok, true);
  for (const adjacent of [
    dilemma.replace("secretly chooses", "chooses"),
    dilemma.replace("secretly chooses", "secretly votes for"),
    dilemma.replace(", then the choices are revealed", ""),
    dilemma.replace("snitch, then", "silence, then"),
    dilemma.replace("chose snitch", "chose silence"),
    dilemma.replace("chose snitch", "chose leave"),
    dilemma.replace("each of them", "each player"),
    dilemma.replace("each opponent who chose silence", "each opponent who chose leave"),
    dilemma.replace("each opponent who chose silence", "target opponent who chose silence"),
    dilemma.replace("If each opponent chose snitch, ~ deals 8 damage to each of them. ", ""),
    dilemma + " Those players draw a card.",
  ]) assert.equal(parse(adjacent, "Sorcery").ok, false, adjacent);
});
