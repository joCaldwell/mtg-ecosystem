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

test("ability grants, keyword riders, creature types, licids, causatives, and subject lists", () => {
  runCases([
    ["This creature has flying unless you control a Forest.", ([a]) => assert.ok(a.kind === "static"), "Creature"],
    ['Equipped creature has "{T}, Unattach Leonin Bola: Tap target creature."', ([a]) => assert.ok(a.kind === "static"), "Artifact — Equipment", "Leonin Bola"],
    ['White legendary creatures you control have "bands with other legendary creatures."', ([a]) => assert.ok(a.kind === "static"), "Land"],
    ['This creature can\'t have counters put on it.', ([a]) => assert.ok(a.kind === "static"), "Artifact Creature — Scarecrow"],
    ["{T}: Target creature gains all creature types until end of turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["{T}: Target creature loses all creature types until end of turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["Whenever this creature becomes untapped, you may have target player discard a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["When you lose control of Khârn the Betrayer, draw two cards.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Creature — Astartes Berserker", "Khârn the Betrayer"],
    ['The "legend rule" doesn\'t apply to permanents you control.', ([a]) => assert.ok(a.kind === "static")],
    ["{1}{U}{U}, {T}: This creature loses this ability and becomes an Aura enchantment with enchant creature. Attach it to target creature. You may pay {U} to end this effect.", ([a]) => assert.ok(a.kind === "activated")],
    ["Other Treefolk and Forests you control have indestructible.", ([a]) => assert.ok(a.kind === "static")],
    ["Destroy target nonbasic land unless its controller has ~ deal 6 damage to them.", ([a]) => assert.ok(a.kind === "spell")],
    ["During your turn, this creature has first strike.", ([a]) => assert.ok(a.kind === "static")],
    ["During turns other than yours, this creature gets +0/+2.", ([a]) => assert.ok(a.kind === "static")],
    ["Return all cards from your graveyard to your hand. Exile ~. You have no maximum hand size for the rest of the game.", ([a]) => assert.ok(a.kind === "spell")],
    ["When this creature enters, draw cards equal to the number of opponents you have.", ([a]) => assert.ok(a.kind === "triggered")],
  ]);
  runRejects([
    ["This creature has flying unless you pay {2}.", "Creature"],
    ['Equipped creature has "{T}, Unattach an Equipment you control: Tap target creature."', "Artifact — Equipment"],
    ["Target creature loses all creature types and abilities until end of turn."],
    ["When you lose control, draw two cards."],
    ['Draw a card. The "legend rule" doesn\'t apply to permanents you control.'],
    ["{W}, {T}: Attach this creature to target creature. You may pay {W} to end this effect."],
    ["Treefolk and Merfolk you control gain indestructible until end of turn."],
    ["Destroy target nonbasic land unless its controller has ~ deal 6 damage to you."],
    ["During each turn, this creature has first strike."],
    ["Draw three cards. You have no maximum hand size."],
    ["When this creature enters, draw cards equal to the number of opponents each player has."],
  ]);
});

test("continuous statics, CDAs, type retention, soulbond, protection, and as-though rules", () => {
  runCases([
    ["Nonbasic lands are Mountains.", ([a]) => assert.ok(a.kind === "static")],
    ["Each land is a Swamp in addition to its other land types.", ([a]) => assert.ok(a.kind === "static")],
    ["Enchanted permanent is an enchantment and loses all other card types.", ([a]) => assert.ok(a.kind === "static")],
    ["{T}: Target land you control becomes an X/X Elemental creature until end of turn, where X is the number of Allies you control. It's still a land.", ([a]) => assert.ok(a.kind === "activated")],
    ["~'s power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1.", ([a]) => assert.ok(a.kind === "static")],
    ["All Sliver creatures get +1/+1 for each other Sliver on the battlefield.", ([a]) => assert.ok(a.kind === "static")],
    ["As long as this creature is paired with another creature, both creatures have flying.", ([a]) => assert.ok(a.kind === "static")],
    ["You may spend mana as though it were mana of any color.", ([a]) => assert.ok(a.kind === "static")],
    ["You may look at the top card of your library any time.", ([a]) => assert.ok(a.kind === "static")],
    ["{T}: Target creature you control gains protection from the color of your choice until end of turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["Enchanted creature has protection from the chosen color. This effect doesn't remove this Aura.", ([a]) => assert.ok(a.kind === "static")],
    ["Creatures your opponents control with hexproof can be the targets of spells and abilities you control as though they didn't have hexproof.", ([a]) => assert.ok(a.kind === "static")],
    ["This land enters tapped unless you have two or more opponents.", ([a]) => assert.ok(a.kind === "static")],
    ["Descend 4 — This creature has flying as long as there are four or more permanent cards in your graveyard.", ([a]) => assert.ok(a.kind === "static")],
    ["Lifelink, protection from mana value 3 or greater", ([a]) => assert.ok(a.kind === "keywords")],
    ["Whenever another creature you control enters, if that creature has greater power or toughness than this creature, put an oil counter on this creature.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Solved — Whenever you cast a spell, draw a card.", ([a]) => assert.ok(a.kind === "case-solved" && a.ability.kind === "triggered"), "Enchantment — Case"],
  ]);
  runRejects([
    ["Enchanted permanent is an enchantment in addition to its other types and loses all other card types."],
    ["Target land you control becomes an X/X Elemental creature until end of turn, where X is the number of Allies you control. They're still lands."],
    ["~'s toughness is equal to the number of lands you control and its toughness is equal to that number plus 1."],
    ["Both creatures have flying."],
    ["You may spend white mana as though it were mana of any color. You may spend other mana only as though it were colorless mana."],
    ["Creatures your opponents control can be the target of spells and abilities you control as though they didn't have hexproof."],
    ["This creature can't be the target of black spells or abilities."],
    ["During your turn, this creature enters tapped."],
    ["You control target creature."],
    ["If it's neither day nor night, draw a card as this creature enters."],
  ]);
});
