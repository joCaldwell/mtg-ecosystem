import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { Ability } from "../src/ast.ts";
import { lex } from "../src/lexer.ts";
import { normalizeOracleText } from "../src/normalize.ts";
import { parseSentences } from "../src/parser/effects.ts";
import { splitFlavorLabel } from "../src/parser/flavor-labels.ts";
import { parseOracleText } from "../src/parser/index.ts";
import { parseOracleTextWithPrintedEvidence } from "../src/printed/evidence.ts";

// Flavor words (CR 207.2c–d). Wordings are
// taken from the cached Scryfall corpus; card names are noted per test.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
function parse(text: string, typeLine: string, name?: string) {
  return parseOracleText(text, name, { typeLine });
}
function only(text: string, typeLine: string, name?: string): Ability {
  const parsed = parse(text, typeLine, name);
  assert.equal(parsed.ok, true, JSON.stringify(parsed.lines));
  if (!parsed.ok) throw new Error(text);
  assert.equal(parsed.abilities.length, 1);
  return JSON.parse(JSON.stringify(parsed.abilities[0]));
}
function rejects(text: string, typeLine: string, name?: string) {
  assert.equal(parse(text, typeLine, name).ok, false, text);
}

const fixed = (value: number) => ({ amount: "fixed" as const, value });
const gainOne = [{ steps: [{ effect: "gain-life", who: { player: "you" }, amount: fixed(1) }] }];
const attacks = { trigger: "attacks", what: { ref: "this", noun: "creature" } };

describe("flavor words on chapter abilities (CR 207.2d, 714.2)", () => {
  const saga = "Enchantment Creature — Saga Bird";
  it("keeps the label next to the chapter numbers (Summon: Anima)", () => {
    assert.deepEqual(only("IV — Oblivion — Each opponent loses 3 life.", saga), {
      kind: "chapter", chapters: [4], abilityWord: "Oblivion",
      effects: [{ steps: [{ effect: "lose-life", who: { player: "each-opponent" }, amount: fixed(3) }] }],
    });
  });
  it("keeps an exclamation mark in the label (Summon: Choco/Mog)", () => {
    assert.deepEqual(only("I, II, III, IV — Stampede! — Other creatures you control get +1/+0 until end of turn.", saga), {
      kind: "chapter", chapters: [1, 2, 3, 4], abilityWord: "Stampede!",
      effects: [{ steps: [{ effect: "pump", what: { ref: "each", filter: { other: true, types: ["creature"], control: "you" } },
        power: { sign: 1, amount: fixed(1) }, toughness: { sign: 1, amount: fixed(0) }, duration: { duration: "end-of-turn" } }] }],
    });
  });
  it("leaves an unlabeled chapter without a label", () => {
    assert.deepEqual(only("I — You gain 1 life.", saga), { kind: "chapter", chapters: [1], effects: gainOne });
  });
  it("does not take a keyword or rules text for a chapter label", () => {
    rejects("I — Flying — You gain 1 life.", saga);
    rejects("I — Kicker {2} — You gain 1 life.", saga);
    rejects("I — You gain 1 life. — You gain 1 life.", saga);
  });
});

describe("terminal marks on flavor words (CR 207.2d)", () => {
  const squirrelGirl = "The Unbeatable Squirrel Girl";
  const squirrelBody = "Whenever The Unbeatable Squirrel Girl enters or attacks, create a 1/1 green Squirrel creature token.";
  const doctorLabel = "Would You Like A...?";
  const doctorBody = "Once each turn, you may play a historic land or cast a historic spell from the top of your library. When you do, create a Food token. (Artifacts, legendaries, and Sagas are historic.)";
  const dialogueOption = "• Could you repeat that again? — Exile Dialogue Tree. Return it to its owner's hand at the beginning of the next end step.";

  it("records Squirrel Girl's label alongside the unchanged triggered ability", () => {
    const type = "Legendary Creature — Squirrel Human Hero";
    const text = "Do You Like Squirrels? — " + squirrelBody;
    assert.deepEqual(only(text, type, squirrelGirl),
      { ...only(squirrelBody, type, squirrelGirl), abilityWord: "Do You Like Squirrels?" });
    const second = "I LOVE Squirrels! — {1}{G}{G}{G}: Create X 1/1 green Squirrel creature tokens, where X is the number of Squirrels you control.";
    const result = parse(`${text}\n${second}`, type, squirrelGirl);
    assert.ok(result.ok, JSON.stringify(result.lines));
    assert.ok(result.abilities[1].kind === "activated");
    assert.equal(result.abilities[1].abilityWord, "I LOVE Squirrels!");
  });

  it("uses the eight original label tokens and requires adjacent dots with lexical offsets", () => {
    const text = `${doctorLabel} — ${doctorBody}`;
    const [normalized] = normalizeOracleText(text);
    const tokens = lex(normalized, "line:0");
    const split = (tokens: ReturnType<typeof lex>) => splitFlavorLabel(tokens, c => parseSentences(c, { modalOptions: [] }));
    assert.equal(tokens.findIndex(t => t.kind === "punct" && t.value === "—"), 8);
    assert.equal(split(tokens)?.label, doctorLabel);
    assert.deepEqual(tokens.slice(4, 8).map(t => normalized.slice(t.provenance!.start, t.provenance!.end)), [".", ".", ".", "?"]);
    assert.equal(split(lex(normalized)), null);
    assert.equal(split(lex(normalized.replace("...?", ".. .?"), "line:0")), null);
    assert.equal(split(lex(normalized.replace("...?", "... ?"), "line:0")), null);
    assert.equal(split(lex(`Really ${normalized}`, "line:0")), null);
    const ability = only(`${doctorLabel} — Draw a card.`, "Sorcery");
    assert.ok("abilityWord" in ability && ability.abilityWord === doctorLabel);
    const result = parse(text, "Legendary Creature — Time Lord Doctor", "The Fourth Doctor");
    assert.equal(result.ok, false);
    assert.deepEqual(result.lines.map(line => line.ok ? null : line.error),
      parse(doctorBody, "Legendary Creature — Time Lord Doctor", "The Fourth Doctor").lines.map(line => line.ok ? null : line.error)
        .map(error => error?.replace(/token (\d+)/u, (_, n: string) => `token ${Number(n) + 9}`)));
  });

  it("preserves the question mark in the original UTF-8 printed range", () => {
    const text = `Désirez-vous...? — Draw a card.`;
    const { result, printed } = parseOracleTextWithPrintedEvidence(text, "Test", { typeLine: "Sorcery" });
    assert.equal(result.ok, true);
    assert.equal(printed.status, "read");
    if (printed.status !== "read") return;
    const line = printed.lines[0];
    assert.equal(line.status, "lexed");
    if (line.status !== "lexed") return;
    const bytes = Buffer.from(text);
    assert.deepEqual(line.tokens.slice(1, 5).map(token => [token.t, bytes.subarray(...token.o).toString()]),
      [["punct", "."], ["punct", "."], ["punct", "."], ["punct", "?"]]);
  });

  it("keeps a modal question and a dice title on complete bodies", () => {
    const modal = only(`Choose one —\n• Draw a card.\n${dialogueOption}`, "Sorcery", "Dialogue Tree");
    assert.ok(modal.kind === "spell");
    const step = modal.effects[0].steps[0];
    assert.ok(step.effect === "modal");
    assert.equal(step.options[1].label, "Could you repeat that again?");
    const dialogue = parse(`Scry 1. When you do, choose one —\n• Yes, I understand my mission. — Draw a card.\n${dialogueOption}`,
      "Sorcery", "Dialogue Tree");
    assert.equal(dialogue.ok, false);
    const line = dialogue.lines[0];
    assert.ok(!line.ok);
    assert.match(line.error, /modal option 1: .*"Yes"/);
    const eightTokens = only(`Choose one —\n• Draw a card.\n• ${doctorLabel} — Scry 1.`, "Sorcery");
    assert.ok(eightTokens.kind === "spell" && eightTokens.effects[0].steps[0].effect === "modal");
    assert.equal(eightTokens.effects[0].steps[0].options[1].label, doctorLabel);
    rejects(`Choose one —\n• Draw a card.\n• Really ${doctorLabel} — Scry 1.`, "Sorcery");
    const dice = only("Roll a d6.\n1 | What Now? — Draw a card.", "Sorcery");
    assert.ok(dice.kind === "spell");
    const roll = dice.effects[0].steps[0];
    assert.ok(roll.effect === "roll-dice");
    assert.equal(roll.table?.rows[0].label, "What Now?");
  });

  it("keeps rules text and mechanical words out of every marked-label reader", () => {
    for (const mark of ["?", "!"]) {
      for (const prefix of ["Draw a card", "Flying", "Forecast", "You face a villainous choice"]) {
        const line = `${prefix}${mark} — Draw two cards.`;
        rejects(line, "Sorcery");
        rejects(`I — ${line}`, "Enchantment — Saga");
        rejects(`Choose one —\n• Draw a card.\n• ${line}`, "Sorcery");
      }
      rejects(`Roll a d6.\n1 | Roll Again${mark} — Draw two cards.`, "Sorcery");
      rejects(`Roll a d6.\n1 | Flying${mark} — Draw two cards.`, "Sorcery");
      rejects(`Draw a card${mark}`, "Sorcery");
      rejects(`Draw a card. Question${mark} — Draw two cards.`, "Sorcery");
    }
    rejects("Stage 2? — Flying", "Creature");
    rejects("? — Draw a card.", "Sorcery");
    for (const prefix of ["Flying!?", "Draw a card!?", "Draw a card,?", "Draw! a card?"])
      rejects(`Choose one —\n• Draw a card.\n• ${prefix} — Draw two cards.`, "Sorcery");
    rejects("☐ Diving Gear — An artifact enters the battlefield under your control.", "Artifact");
    rejects('When this creature enters, ask a person outside the game "Do you like Squirrels?" If they do, create a 1/1 green Squirrel creature token.',
      "Creature — Squirrel", "Squirrel Dealer");
  });
});

describe("flavor words with punctuation, digits, or more than four words (CR 207.2d)", () => {
  const creature = "Creature — Human";
  it("keeps the printed label (Barret, Ace, Jumbo Cactuar, Aloy, Vislor Turlough)", () => {
    for (const label of ["Avalanche!", "Nitro-9", "10,000 Needles", "In You, All Things Are Possible", "Deal with the Black Guardian"]) {
      assert.deepEqual(only(`${label} — Whenever this creature attacks, you gain 1 life.`, creature),
        { kind: "triggered", abilityWord: label, trigger: attacks, effects: gainOne }, label);
    }
  });
  it("labels a static ability (Kraven, Proud Predator)", () => {
    const ability = only("Top of the Food Chain — Creatures you control have haste.", creature);
    assert.equal(ability.kind, "static");
    if (ability.kind === "static") assert.equal(ability.abilityWord, "Top of the Food Chain");
  });
  it("does not let such a label hide a keyword line or a parameter", () => {
    rejects("Stage 2 — Evolve", creature);
    rejects("Stage 2! — Flying", creature);
    rejects("Avalanche! —", creature);
  });
  it("does not read rules text in front of a dash as a label", () => {
    rejects("{T} — Whenever this creature attacks, you gain 1 life.", creature);
    rejects("You gain 1 life. Avalanche — Whenever this creature attacks, you gain 1 life.", creature);
    rejects("! — Whenever this creature attacks, you gain 1 life.", creature);
  });
});
