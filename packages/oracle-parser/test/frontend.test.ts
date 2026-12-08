import assert from "node:assert/strict";
import { test } from "node:test";
import { buildCardNameCatalog, canonicalizeNamePunctuation } from "../src/card-names.ts";
import { LexError, lex } from "../src/lexer.ts";
import { normalizeOracleText as normalize, normalizeOracleTextTracked } from "../src/normalize.ts";
import { parseOracleText } from "../src/index.ts";
import { parseSentences } from "../src/parser/effects.ts";
import { splitFlavorLabel } from "../src/parser/flavor-labels.ts";
import { parseOracleTextWithPrintedEvidence } from "../src/printed/evidence.ts";
import { rewriteSourcePronouns } from "../src/source-pronouns.ts";
import { canonicalSubtypeName } from "../src/vocab.ts";
import { normalizeOracleText as legacyNormalize } from "./support/reference-normalize.ts";

function normalizeBoth(...args: Parameters<typeof normalize>): string[] {
  const lines = normalize(...args);
  assert.deepEqual(lines, legacyNormalize(...args));
  assert.deepEqual(normalizeOracleTextTracked(...args).lines, lines);
  return lines;
}

test("lexes words, symbols, possessives, self-refs and throws on unknown chars", () => {
  assert.deepEqual(lex("{T}: Add {G}."), [
    { kind: "symbol", value: "T" },
    { kind: "punct", value: ":" },
    { kind: "word", value: "add", raw: "Add", possessive: false },
    { kind: "symbol", value: "G" },
    { kind: "punct", value: "." },
  ]);
  assert.deepEqual(lex("{G/P}{2/W}"), [
    { kind: "symbol", value: "G/P" },
    { kind: "symbol", value: "2/W" },
  ]);
  assert.deepEqual(lex("its owner's owners' can't ~'s"), [
    { kind: "word", value: "its", raw: "its", possessive: false },
    { kind: "word", value: "owner", raw: "owner", possessive: true, possessiveSuffix: "'s" },
    { kind: "word", value: "owners", raw: "owners", possessive: true, possessiveSuffix: "'" },
    { kind: "word", value: "can't", raw: "can't", possessive: false },
    { kind: "selfref", possessive: true },
  ]);
  assert.throws(() => lex("Flying ; % ##"), LexError);
});

test("normalizeOracleText agrees with reference implementation across reminders, self-refs and Unicode", () => {
  const cases: [string, string | undefined, string[]][] = [
    ["Flying\nWhen ~ enters, draw a card.", undefined, ["Flying", "When ~ enters, draw a card."]],
    ["Flying (Reminder (nested).)\n(Reminder only.)\nHaste", undefined, ["Flying", "Haste"]],
    ["Flying (Reminder\ncontinued.)Haste", undefined, ["Flying", "Haste"]],
    ["fly(reminder)ing", undefined, ["fly ing"]],
    ["Whenever Halsin, Emerald Archdruid enters, Halsin gets +1/+1.", "Halsin, Emerald Archdruid", ["Whenever ~ enters, ~ gets +1/+1."]],
    ["Urza's power is equal to the number of artifacts you control.", "Urza, Lord High Artificer", ["~'s power is equal to the number of artifacts you control."]],
    ["Enchanted creature has fear.", "Fear", ["Enchanted creature has fear."]],
    ["Destroy target Aurochs.", "Auro", ["Destroy target Aurochs."]],
    ["−2: Target creature can’t block.", undefined, ["-2: Target creature can't block."]],
    ["Urza’s Bauble enters tapped.", "Urza’s Bauble", ["~ enters tapped."]],
    ["Sab-Sunen enters tapped.", "Sab-Sunen, Luxa Embodied", ["~ enters tapped."]],
    ["ÆAuro Auroé Auro2 Auro_ ~ Auro", "Auro", ["ÆAuro Auroé Auro2 Auro_ ~ ~"]],
  ];
  for (const [text, name, expected] of cases) {
    assert.deepEqual(normalizeBoth(text, name), expected, text);
  }
  for (const bad of ["fly(reminder)ing", "Flying (unclosed reminder", "Flying)"]) {
    assert.equal(parseOracleText(bad).ok, false, bad);
  }
});

test("card-name catalog resolves faces, longest matches, punctuation and rejects collisions/unknowns", () => {
  const catalog = buildCardNameCatalog([
    ...["Stangg", "Icingdeath, Frost Tyrant", "Krav, the Unredeemed", "Skoa, Embermage", "Sacrifice",
      "Llanowar Elves", "Ajani's Pridemate", "Sol Ring", "Bebop, Skull & Crossbones"].map(name => ({ name, layout: "normal" })),
    ...["Stangg Twin", "Icingdeath, Frost Tongue"].map(name => ({ name, layout: "token" })),
  ]);
  const split = buildCardNameCatalog([
    { name: "Fire // Ice", layout: "split", oracle_id: "split-oracle", card_faces: [{ name: "Fire" }, { name: "Ice" }] },
    { name: "Fire", layout: "token", oracle_id: "token-fire" },
  ]);
  assert.equal(split.exact("Fire", ["card"])?.sources.length, 1);
  assert.equal(split.exact("Fire // Ice", ["card"]), undefined);
  assert.equal(split.exact("Fire // Ice")?.sources[0].kind, "combined-face-label");
  assert.equal(parseOracleText("Search your library for a card named Fire // Ice.", undefined, { cardNames: split }).ok, false);

  assert.deepEqual(catalog.matches("Stangg Twin, a legendary", 0).map(m => m.name), ["Stangg Twin", "Stangg"]);
  for (const text of ["stangg", "Stanggs", "Stangg_", "Stangg𐐀"]) assert.equal(catalog.matches(text, 0).length, 0, text);
  assert.equal(catalog.exact("Ajani’s Pridemate")?.name, "Ajani's Pridemate");
  assert.equal(canonicalizeNamePunctuation("‘A’–−“B”"), "‘A'—-\"B\"");

  const colliding = buildCardNameCatalog([{ name: "A’s", layout: "normal" }, { name: "A's", layout: "normal" }]);
  assert.equal(colliding.exact("A’s"), undefined);
  assert.equal(parseOracleText("Partner with A’s", undefined, { cardNames: colliding }).ok, false);

  assert.deepEqual(
    normalizeBoth("When Stangg enters, create Stangg Twin, a legendary 3/4 red and green Human Warrior creature token.", "Stangg", catalog),
    ['When ~ enters, create "Stangg Twin", a legendary 3/4 red and green Human Warrior creature token.'],
  );
  assert.deepEqual(
    normalizeBoth("Gideon becomes a creature. You control a Gideon planeswalker. Gideon spells cost {1} less to cast.", "Gideon of the Trials", undefined, "Legendary Planeswalker — Gideon"),
    ["~ becomes a creature. You control a Gideon planeswalker. Gideon spells cost {1} less to cast."],
  );

  for (const good of [
    ["Partner with Krav, the Unredeemed", undefined],
    ["Partner with Bebop, Skull & Crossbones", undefined],
    ["Search your library for a card named Llanowar Elves.", undefined],
    ["Discard another card named Skoa, Embermage, Sacrifice two Mountains: Skoa deals 4 damage to any target.", "Skoa, Embermage"],
  ] as const) {
    assert.equal(parseOracleText(good[0], good[1], { cardNames: catalog }).ok, true, good[0]);
  }
  for (const bad of [
    "Partner with Unknown Partner",
    "Partner with Stangg Twin",
    "Search your library for a card named Sol Ring or Llanowar Elves.",
  ]) {
    assert.equal(parseOracleText(bad, undefined, { cardNames: catalog }).ok, false, bad);
  }
});

test("flavor word labels on chapters, abilities and modal options preserve terminal punctuation", () => {
  const saga = "Enchantment Creature — Saga Bird";
  const c1 = parseOracleText("IV — Oblivion — Each opponent loses 3 life.", undefined, { typeLine: saga });
  assert.ok(c1.ok && c1.abilities[0].kind === "chapter");
  assert.equal(c1.abilities[0].abilityWord, "Oblivion");

  const c2 = parseOracleText("I, II, III, IV — Stampede! — Other creatures you control get +1/+0 until end of turn.", undefined, { typeLine: saga });
  assert.ok(c2.ok && c2.abilities[0].kind === "chapter");
  assert.equal(c2.abilities[0].abilityWord, "Stampede!");

  const sq = parseOracleText("Do You Like Squirrels? — Whenever The Unbeatable Squirrel Girl enters or attacks, create a 1/1 green Squirrel creature token.",
    "The Unbeatable Squirrel Girl", { typeLine: "Legendary Creature — Squirrel Human Hero" });
  assert.ok(sq.ok && sq.abilities[0].kind === "triggered");
  assert.equal(sq.abilities[0].abilityWord, "Do You Like Squirrels?");

  const modal = parseOracleText("Choose one —\n• Draw a card.\n• Could you repeat that again? — Exile Dialogue Tree.", "Dialogue Tree", { typeLine: "Sorcery" });
  assert.ok(modal.ok && modal.abilities[0].kind === "spell");
  const step = modal.abilities[0].effects[0].steps[0];
  assert.ok(step.effect === "modal");
  assert.equal(step.options[1].label, "Could you repeat that again?");

  const doc = "Would You Like A...? — Draw a card.";
  const tokens = lex(normalize(doc)[0], "line:0");
  assert.equal(splitFlavorLabel(tokens, c => parseSentences(c, { modalOptions: [] }))?.label, "Would You Like A...?");
  assert.equal(splitFlavorLabel(lex(doc.replace("...?", ".. .?"), "line:0"), c => parseSentences(c, { modalOptions: [] })), null);

  const utf8 = parseOracleTextWithPrintedEvidence("Désirez-vous...? — Draw a card.", "Test", { typeLine: "Sorcery" });
  assert.equal(utf8.result.ok, true);
  assert.equal(utf8.printed.status, "read");

  for (const bad of [
    "I — Flying — You gain 1 life.",
    "I — Kicker {2} — You gain 1 life.",
    "I — You gain 1 life. — You gain 1 life.",
  ]) {
    assert.equal(parseOracleText(bad, undefined, { typeLine: saga }).ok, false, bad);
  }
});

test("gendered source pronouns rewrite safely for legendary sources and reject ambiguous uses", () => {
  const NAME = "Kara, Test Hero";
  const LEGEND = "Legendary Creature — Human Hero";
  assert.deepEqual(
    normalize("Whenever Kara attacks, she gets +1/+0 until end of turn.", NAME, undefined, LEGEND),
    ["Whenever ~ attacks, it gets +1/+0 until end of turn."],
  );
  assert.deepEqual(
    normalize("When Kara enters, you may discard a card. If you do, put a +1/+1 counter on her.", NAME, undefined, LEGEND),
    ["When ~ enters, you may discard a card. If you do, put a +1/+1 counter on ~."],
  );
  const parsed = parseOracleText("Whenever Kara attacks, she gets +1/+0 until end of turn.", NAME, { typeLine: LEGEND });
  const neuter = parseOracleText("Whenever Kara attacks, it gets +1/+0 until end of turn.", NAME, { typeLine: LEGEND });
  assert.ok(parsed.ok && neuter.ok);
  assert.deepEqual(parsed.abilities, neuter.abilities);

  for (const [text, typeLine] of [
    ["She gets +1/+0 until end of turn.", LEGEND],
    ["Whenever Kara attacks, tap her friend.", LEGEND],
    ["Whenever Kara attacks, she gets +1/+0 until end of turn.", "Creature — Human"],
  ] as const) {
    assert.equal(parseOracleText(text, NAME, { typeLine }).ok, false, text);
  }
  assert.equal(rewriteSourcePronouns("Whenever ~ attacks, he taps her friend."), "Whenever ~ attacks, he taps her friend.");
});

test("canonicalSubtypeName preserves singulars, plurals, and rejects non-subtypes", () => {
  for (const name of ["Plains", "Aurochs", "Fungus", "Homunculus", "Pegasus", "Assembly-Worker", "Time Lord"]) {
    assert.equal(canonicalSubtypeName(name), name);
    assert.equal(parseOracleText(`Destroy target ${name}.`).ok, true, name);
  }
  for (const [plural, singular] of [
    ["Elves", "Elf"], ["Werewolves", "Werewolf"], ["Oxen", "Ox"], ["Fungi", "Fungus"], ["Homunculi", "Homunculus"], ["Time Lords", "Time Lord"],
  ]) {
    assert.equal(canonicalSubtypeName(plural), singular);
  }
  for (const unknown of ["They", "Sharuum", "Modified", "Commander", "Goaded", "Fortified", "Dinosaurish"]) {
    assert.equal(canonicalSubtypeName(unknown), undefined);
  }
  assert.equal(parseOracleText("When Sharuum enters, draw a card.").ok, false);
  const fort = parseOracleText("Fortified land has indestructible.");
  assert.ok(fort.ok && fort.abilities[0].kind === "static" && fort.abilities[0].effect.static === "modify");
  assert.deepEqual(fort.abilities[0].effect.what, { ref: "fortified", noun: "land" });
});
