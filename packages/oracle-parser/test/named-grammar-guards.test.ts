import assert from "node:assert/strict";
import { test } from "node:test";
import type { Ability, Effect, Sentence, StaticEffect } from "../src/ast.ts";
import { buildCardNameCatalog } from "../src/card-names.ts";
import { parseOracleText } from "../src/index.ts";

// Named grammar guards (GG-delay, GG-quant, GG-cond, GG-perm) with paired
// unsupported neighbours that must keep failing.
const cardNames = buildCardNameCatalog([
  { name: "Bride's Gown", layout: "normal" }, { name: "Groom's Finery", layout: "normal" },
]);
function card(text: string, name: string, typeLine: string): Ability[] {
  const result = parseOracleText(text, name, { typeLine, cardNames });
  assert.ok(result.ok, `${name}: ${JSON.stringify(result.lines.filter(line => !line.ok))}`);
  return JSON.parse(JSON.stringify(result.abilities)) as Ability[];
}
function rejects(text: string, typeLine: string, name?: string): void {
  assert.equal(parseOracleText(text, name, { typeLine }).ok, false, text);
}
function effects(ability: Ability): Sentence[] {
  assert.ok("effects" in ability && Array.isArray(ability.effects));
  return ability.effects as Sentence[];
}
function only<T extends Effect["effect"]>(sentence: Sentence, kind: T): Extract<Effect, { effect: T }> {
  assert.equal(sentence.steps.length, 1);
  assert.equal(sentence.steps[0].effect, kind);
  return sentence.steps[0] as Extract<Effect, { effect: T }>;
}
function staticOf(ability: Ability): StaticEffect {
  assert.equal(ability.kind, "static");
  return ability.effect;
}

test("GG-delay: created delayed and reflexive bodies own their local continuations and reject leaks", () => {
  const [epiphany] = card("End-Blaze Epiphany deals X damage to target creature. When that creature dies this turn, exile a number of cards from the top of your library equal to its power, then choose a card exiled this way. Until the end of your next turn, you may play that card.", "End-Blaze Epiphany", "Instant");
  const delayed = only(effects(epiphany)[1], "create-delayed-trigger");
  assert.equal(delayed.effects.length, 2);
  assert.equal(only(delayed.effects[1], "grant-play-permission").duration.duration, "end-of-your-next-turn");

  const encampment = card("This land enters tapped unless you control a Swamp or a Mountain.\n{T}: Add {W}.\n{2}{W}, {T}: Whenever you attack this turn, create two 1/1 red Warrior creature tokens that are tapped and attacking. Sacrifice them at the beginning of the next end step.", "Dalkovan Encampment", "Land");
  assert.equal(only(effects(encampment[2])[0], "create-delayed-trigger").effects.length, 2);

  const [grishnakh] = card("When Grishnákh enters, amass Orcs 2. When you do, until end of turn, gain control of target nonlegendary creature an opponent controls with power less than or equal to the amassed Army's power. Untap that creature. It gains haste until end of turn.", "Grishnákh, Brash Instigator", "Legendary Creature — Goblin Soldier");
  const reflexive = effects(grishnakh).flatMap(s => s.steps).find(st => st.effect === "create-reflexive-trigger");
  assert.ok(reflexive?.effect === "create-reflexive-trigger");
  assert.deepEqual(reflexive.effects.map(s => s.steps[0].effect), ["gain-control", "untap", "gain-abilities"]);

  const [probe] = card("When an artifact enters this turn, target opponent exiles the top two cards of their library. You may cast a spell from among cards that player exiled this way without paying its mana cost.", "Probe", "Sorcery");
  assert.equal(effects(probe).flatMap(s => s.steps).find(st => st.effect === "create-delayed-trigger")?.effect, "create-delayed-trigger");

  // A new target begins an instruction of its own; a pronoun goes on under the same "if".
  const [feed] = card("Choose target creature an opponent controls. When that creature dies this turn, you gain 3 life. Target creature you control fights that creature.", "Time to Feed", "Sorcery");
  assert.deepEqual(effects(feed).map(s => s.steps[0].effect), ["declare-target", "create-delayed-trigger", "fight"]);
  const [ascension] = card("Landfall — Whenever a land you control enters, put a quest counter on this enchantment. When you do, if it has four or more quest counters on it, put a +1/+1 counter on target creature you control. It gains trample until end of turn.", "Earthbender Ascension", "Enchantment");
  const tested = effects(ascension).flatMap(s => s.steps).find(st => st.effect === "create-reflexive-trigger");
  assert.ok(tested?.effect === "create-reflexive-trigger" && tested.effects.length === 1 && tested.effects[0].condition);

  for (const [text, typeLine, name] of [
    ["{T}: Tap target noncreature artifact. When a nonartifact creature enters this turn, create a 1/1 black Rat creature token. Untap that artifact.", "Artifact", undefined],
    ["When an artifact enters this turn, each opponent exiles the top two cards of their library. You may cast a spell from among cards that player exiled this way without paying its mana cost.", "Sorcery", undefined],
    ["Exile the top two cards of your library. When an artifact enters this turn, look at the top two cards of your library. You may cast a spell from among the exiled cards without paying its mana cost.", "Sorcery", undefined],
  ] as const) {
    rejects(text, typeLine, name);
  }
});

test("GG-quant: text after a loop coalesces proven searches/shuffles and rejects per-member leaks", () => {
  const [chant] = card("For each creature you control, you may search your library for a creature card with the same name as that creature. Put those cards onto the battlefield, then shuffle.", "Doubling Chant", "Sorcery");
  const [, put] = effects(chant);
  assert.equal(only({ ...put, steps: put.steps.slice(1) }, "shuffle").coalesceEarlierLibrarySearches, true);

  const [ashes] = card("Destroy all nonbasic lands. For each land destroyed this way, its controller may search their library for a basic land card and put it onto the battlefield. Then each player who searched their library this way shuffles.", "From the Ashes", "Sorcery");
  assert.equal(only(effects(ashes)[2], "shuffle").coalesceEarlierLibrarySearches, true);

  const [graveyard] = card("For each creature you control, search your graveyard for a creature card and put it into your hand. Then shuffle.", "Probe", "Sorcery");
  assert.equal(only(effects(graveyard)[1], "shuffle").coalesceEarlierLibrarySearches, undefined);

  const [culmination] = card("Exile the top X cards of your library. For each land card exiled this way, create a Treasure token. For each blue card exiled this way, draw a card. For each red card exiled this way, Culmination of Studies deals 1 damage to each opponent.", "Culmination of Studies", "Sorcery");
  assert.deepEqual(effects(culmination).map(s => s.steps[0].effect), ["exile", "for-each", "for-each", "for-each"]);

  for (const [text, typeLine] of [
    ["At the beginning of your end step, for each opponent, choose up to one target creature they control with a rejection counter on it. That creature's owner puts it on their choice of the top or bottom of their library.", "Enchantment"],
    ["Each player reveals the top card of their library. For each land card revealed this way, reveal the top two cards of your library. Then each player draws a card for each nonland card revealed this way.", "Sorcery"],
    ["For each creature you control, scry 1, then draw a card.", "Sorcery"],
    ["For each creature you control, search your library for a basic land card. Put those cards onto the battlefield, then shuffle this spell into your library.", "Sorcery"],
    ["Destroy all nonbasic lands. For each land destroyed this way, its controller may search their library for a basic land card and put it onto the battlefield. Then each opponent who searched their library this way shuffles.", "Sorcery"],
    ["Exile the top two cards of your library. For each land card exiled this way, discover 3. For each creature card exiled this way, draw a card.", "Sorcery"],
  ] as const) {
    rejects(text, typeLine);
  }
});

test("GG-cond: trailing condition after ', then' governs only the final instruction and rejects unsafe splits", () => {
  const [swallowed] = card("Choose target spell. Surveil 2, then counter the chosen spell unless its controller pays {1} for each card in your graveyard.", "Swallowed by Leviathan", "Instant");
  assert.equal(effects(swallowed)[1].condition, undefined);
  assert.equal(effects(swallowed)[2].conditionKind, "unless");

  const [image] = card("Reveal a card in your hand, then put that card onto the battlefield if it has the same name as a permanent.", "Retraced Image", "Sorcery");
  assert.equal(effects(image)[1].conditionKind, "if");
  assert.equal(effects(image)[1].conditionPosition, "after");

  for (const [text, typeLine] of [
    ["Draw a card and sacrifice this creature if it's tapped.", "Sorcery"],
    ["Counter target activated ability from an artifact source and destroy that artifact if it's on the battlefield.", "Instant"],
    ["Each player reveals the top card of their library, then puts it onto the battlefield if it's a permanent card.", "Sorcery"],
    ["Draw X cards, then gain 2 life unless an opponent pays {X}, where X is the number of creatures you control.", "Sorcery"],
  ] as const) {
    rejects(text, typeLine);
  }
});

test("GG-perm: static unless-state, linked-exile permissions, and sentence-scoped static conditions", () => {
  const tadeas = card("Reach\nTadeas has hexproof unless it's attacking.", "Tadeas, Juniper Ascendant", "Legendary Creature — Human Monk");
  const mod = staticOf(tadeas[1]);
  assert.ok(mod.static === "modify" && mod.condition?.condition === "not");

  const kheru = card("You may look at cards exiled with this creature, and you may play lands and cast spells from among those cards.", "Kheru Mind-Eater", "Creature — Vampire");
  const group = staticOf(kheru[0]);
  assert.equal(group.static, "group");
  assert.ok(!JSON.stringify(group).includes('"ref":"that"'));

  const tenza = card("Equipped creature gets +1/+1. As long as it's legendary, it gets an additional +2/+2. As long as it's red, it has trample.", "Tenza, Godo's Maul", "Legendary Artifact — Equipment");
  const tenzaGroup = staticOf(tenza[0]);
  assert.ok(tenzaGroup.static === "group" && tenzaGroup.effects.length === 3);

  const gown = card("Equipped creature gets +2/+0. It gets an additional +0/+2 and has first strike as long as an Equipment named Groom's Finery is attached to a creature you control.", "Bride's Gown", "Artifact — Equipment");
  assert.ok(staticOf(gown[0]).static === "group");

  for (const [text, typeLine] of [
    ["This creature has hexproof unless an opponent pays {2}.", "Creature — Human"],
    ["Creatures you control have hexproof unless it's attacking.", "Enchantment"],
    ["Each player may look at cards they exiled with this enchantment.", "Enchantment"],
    ["Equipped creature gets +1/+1. As long as this Equipment is tapped, it doesn't untap during your untap step.", "Artifact — Equipment"],
    ["Equipped creature gets +1/+1. As long as it's red, they have trample.", "Artifact — Equipment"],
    ["{T}: Add one mana of any type that a land you control could produce. If this creature has a +1/+1 counter on it, add three mana of that type instead.", "Creature — Elf Druid"],
    ["When you sacrifice this creature while casting a spell with emerge, create a 3/2 colorless Eldrazi Horror creature token.", "Creature — Human Horror"],
  ] as const) {
    rejects(text, typeLine);
  }
});
