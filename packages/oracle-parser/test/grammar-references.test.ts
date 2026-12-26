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

test("quantified selections, any-player offers, villainous choice, for-each, and distributive damage", () => {
  runCases([
    ["At the beginning of each combat, any opponent may sacrifice a creature of their choice. If a player does, tap this creature and put a +1/+1 counter on it.", ([a]) => assert.ok(a.kind === "triggered"), "Creature — Demon"],
    ["At the beginning of your upkeep, any opponent may sacrifice a creature of their choice. If no one does, transform this creature.", ([a]) => assert.ok(a.kind === "triggered"), "Creature — Human Peasant"],
    ["When this creature enters, any opponent may have it deal 4 damage to them. If a player does, sacrifice this creature.", ([a]) => assert.ok(a.kind === "triggered"), "Creature — Devil"],
    ["At the beginning of combat on your turn, each opponent faces a villainous choice — That player sacrifices a creature of their choice, or you create a 3/3 black Dalek artifact creature token with menace.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Artifact Creature — Dalek"],
    ["For each opponent, that player discards a card.", ([a]) => assert.ok(a.kind === "spell" && a.effects[0].steps[0].effect === "for-each")],
    ["Target creature you control and up to one other target creature you control each deal damage equal to their power to target creature you don't control.", ([a]) => assert.ok(a.kind === "spell")],
    ["Whenever enchanted creature deals damage to a creature, destroy the other creature.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Tap all creatures target player controls. You gain 1 life for each creature tapped this way.", ([a]) => assert.ok(a.kind === "spell" && a.effects.length === 2)],
  ]);
  runRejects([
    ["You gain 1 life for each creature tapped this turn."],
    ["When this creature enters, any opponent may have it deal 4 damage to them.", "Creature — Devil"],
    ["When this creature enters, any opponent sacrifices a creature.", "Creature — Devil"],
    ["Target creature you control each deal damage equal to their power to target creature."],
    ["Each equipped creature and Elf you control gains deathtouch until end of turn."],
    ["For each opponent, you may pay {1}. If you do, draw a card."],
    ["Counter target spell unless its controller pays {X} for each card in your graveyard."],
    ["Target creature and all creatures you control gain protection from the color of your choice until end of turn."],
    ["You and each permanent you control gain protection from the color of your choice until end of turn."],
    ["Tap X target creatures. ~ deals 2 damage to each of those creatures with flying."],
    ["When this creature enters, draw a card for each kind of counter on target permanent."],
  ]);
});

test("object/player references, filters, branches, negated predicates, stat and choice filters", () => {
  runCases([
    ["{G}, Sacrifice this creature: Exile target noncreature artifact or noncreature enchantment.", ([a]) => assert.ok(a.kind === "activated")],
    ["Return each creature that isn't a Kraken, Leviathan, Merfolk, Octopus, or Serpent to its owner's hand.", ([a]) => assert.ok(a.kind === "spell")],
    ["Target creature and all creatures you control get +1/+1 until end of turn.", a => assert.match(JSON.stringify(a), /"effect":"simultaneous"/)],
    ["Destroy target creature that isn't a Demon.", ([a]) => assert.ok(a.kind === "spell")],
    ["Whenever a creature you control with a +1/+1 counter on it dies, draw a card.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Choose target player with no cards in hand.", ([a]) => assert.ok(a.kind === "spell")],
    ["Exile target artifact you both own and control.", ([a]) => assert.ok(a.kind === "spell")],
    ["{1}, {T}, Sacrifice another creature: You gain life equal to the sacrificed creature's toughness. Draw a card.", ([a]) => assert.ok(a.kind === "activated")],
    ["When this land enters, exile target player's graveyard.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Destroy target creature with power or toughness 4 or greater.", ([a]) => assert.ok(a.kind === "spell")],
    ["Destroy all creatures of the creature type of your choice.", ([a]) => assert.ok(a.kind === "spell")],
    ["Return all permanents of the color of your choice to their owners' hands.", ([a]) => assert.ok(a.kind === "spell")],
    ["Whenever you cast a Vehicle or artifact creature spell, draw a card.", a => assert.match(JSON.stringify(a), /"anyOf":\[{"subtypes":\["Vehicle"\]},{"types":\["artifact","creature"\]}\]}\],"cls":"spell"/)],
    ["Other snow and Zombie creatures you control get +1/+1.", a => assert.match(JSON.stringify(a), /"other":true,"allOf":\[{"anyOf":\[{"supertypes":\["snow"\]},{"subtypes":\["Zombie"\]}\]}\],"types":\["creature"\],"control":"you"/)],
    ["Creatures and nonbasic lands your opponents control enter tapped.", a => assert.match(JSON.stringify(a), /"control":"opponent","anyOf"/)],
    ["Green creatures and white creatures can't block.", a => assert.match(JSON.stringify(a), /"ref":"each","filter":{"anyOf":/)],
    ["Destroy all Auras and Equipment attached to target creature.", a => assert.match(JSON.stringify(a), /"allOf":\[{"anyOf":\[{"subtypes":\["Aura"\]},{"subtypes":\["Equipment"\]}\]}\],"attachedTo"/)],
    ["Whenever a creature you control enters, if it has greater power than each other creature you control, draw a card.", a => assert.match(JSON.stringify(a), /"is":{"compared":"extremum","attribute":"power","extremum":"maximum","among":{"types":\["creature"\],"control":"you"}}/), "Enchantment"],
    ["Whenever you attack, if you control eight or more artifacts with the same name as one another, draw a card.", a => assert.match(JSON.stringify(a), /"groupConstraints":\[{"compared":"shares","characteristic":"name","with":{"operand":"each-other"}}\]/), "Enchantment"],
    ["If you put fewer than two lands onto the battlefield this way, draw a card.", a => assert.match(JSON.stringify(a), /"of":{"act":"put-into-zone","who":{"player":"you"},"what":{"match":"filter","filter":{"types":\["land"\]}},"comparison":{"op":"lt",[^|]*"scope":"this-way"}/), "Sorcery"],
    ["Put the exiled card into your hand if it wasn't cast this way.", a => assert.match(JSON.stringify(a), /"condition":"not","of":{"condition":"happened","of":{"act":"cast","what":{"match":"object","what":{"ref":"it"}},"scope":"this-way"}}/), "Sorcery"],
    ["You and another target player each draw a card.", a => assert.match(JSON.stringify(a), /"player":"group","members":\[{"player":"you"},{"player":"filtered","base":{"player":"target-player"[^}]*},"filter":{"other":true}}\]/), "Sorcery"],
    [`If you control artifacts named "Crown of Empires" and Throne of Empires, draw a card.`, a => assert.match(JSON.stringify(a), /"all-of","conditions":\[.*"value":"Crown of Empires".*"value":"Throne of Empires"/), "Sorcery"],
    ["This creature deals 1 damage to target creature token, player, or planeswalker.", a => assert.match(JSON.stringify(a), /"anyOf":\[{"cls":"token","types":\["creature"\]},{"types":\["planeswalker"\]}\]/), "Sorcery"],
    ["Destroy target creature that shares no colors or creature types with this creature.", a => assert.match(JSON.stringify(a), /"filter":{"types":\["creature"\],"compared":\[{"compared":"not".*},{"compared":"not"/), "Sorcery"],
    ["Create a 1/1 black Demon creature token named Minor Demon with haste.", a => assert.match(JSON.stringify(a), /"subtypes":\["Demon"\],"keywords":\[{"keyword":"haste"}\],.*"name":"Minor Demon"/), "Sorcery"],
    ["Destroy target nonland permanent if another permanent with the same name is on the battlefield.", a => assert.match(JSON.stringify(a), /"compared":\[{"compared":"shares","characteristic":"name","with":{"operand":"unstated"}}\]/), "Instant"],
    ["Each equipped creature and Equipment you control gains deathtouch until end of turn.", a => assert.match(JSON.stringify(a), /"control":"you","anyOf":\[{"status":\["equipped"\],"types":\["creature"\]},{"subtypes":\["Equipment"\]}\]/)],
    ["Other red creatures and white creatures you control gain first strike until end of turn.", a => assert.match(JSON.stringify(a), /"filter":{"other":true,"anyOf":\[{"colors":\["red"\],"types":\["creature"\]},{"colors":\["white"\],"types":\["creature"\]}\],"control":"you"/)],
    ["Whenever an enchanted creature or enchantment creature you control attacks, draw a card.", a => assert.match(JSON.stringify(a), /"control":"you","anyOf":\[{"status":\["enchanted"\],"types":\["creature"\]},{"types":\["enchantment","creature"\]}\]/)],
    ["{T}: Add one mana of any color among legendary creatures and planeswalkers you control.", a => assert.match(JSON.stringify(a), /"supertypes":\["legendary"\],"allOf":\[{"anyOf":\[{"types":\["creature"\]},{"types":\["planeswalker"\]}\]}\],"control":"you"/)],
    ["This creature and land creatures you control get +2/+2.", a => assert.match(JSON.stringify(a), /"types":\["land","creature"\],"control":"you","other":true/)],
    ["Destroy target Elf or Goblin creature.", a => assert.match(JSON.stringify(a), /"anyOf":\[{"subtypes":\["Elf"\]},{"subtypes":\["Goblin"\]}\]}\],"types":\["creature"\]/)],
  ]);
  runRejects([
    ["Destroy target artifact or enchantment creature."],
    ["Destroy target Elf or artifact creature."],
    ["Whenever a creature you control enters, if it has greater power than another creature you control, draw a card.", "Enchantment"],
    ["Destroy target creature with greater power and toughness.", "Instant"],
    ["If you put fewer than two lands onto the battlefield, draw a card.", "Sorcery"],
    ["You and another player each draw a card.", "Sorcery"],
    ["If a creature attacked and died this turn, draw a card.", "Sorcery"],
    ["If no creatures entered or died this turn, draw a card.", "Sorcery"],
    ["If a creature you controlled was dealt damage this turn, draw a card.", "Sorcery"],
    ["Whenever you lose life, for each 1 life you lost, sacrifice a permanent unless you discard a card.", "Enchantment"],
    [`If you control artifacts named "Crown of Empires" and Equipment, draw a card.`, "Sorcery"],
    ["Attacking Ninjas and Rogues you control get +1/+1.", "Enchantment"],
    ["White creatures and nonbasic lands your opponents control enter tapped.", "Enchantment"],
    ["Tapped red creatures and white creatures you control gain first strike until end of turn."],
    ["Destroy target legendary enchanted creature or enchantment creature you control."],
    ["Red creatures and white creatures with flying gain first strike until end of turn."],
    ["{T}: Add one mana of any color among nontoken creatures and planeswalkers you control."],
    ["Destroy each permanent that isn't an artifact creature."],
    ["Each opponent sacrifices an artifact or creature of their choice with flying."],
    ["Destroy target creature. If a creature card is put into a graveyard, return it to the battlefield under your control."],
    ["At the beginning of your upkeep, the player with the most life or tied for most life gains control of this creature."],
    ["That player may put its counters on target creature."],
    ["That player may destroy target creature."],
    ["Exile target artifact an opponent doesn't own."],
    ["Draw a card for each spell countered."],
    ["Burning Fields deals 5 damage to target player or opponent."],
    ["Destroy target nonblack creature that entered since your last turn ended."],
    ["Destroy target creature with power or toughness."],
    ["Return up to three target creature cards of the creature type of your choice from your graveyard to your hand."],
  ]);
});

test("turn-history player qualifiers, library-origin graveyard pools, per-turn counted permissions, failure constructs", () => {
  const json = (a: Ability[]) => JSON.stringify(a);
  runCases([
    ["Draw a card for each opponent who discarded a card this turn.", a => assert.match(json(a), /"happened":\[\{"act":"discard","who":"candidate"/)],
    ["Each player who had two or more creatures enter the battlefield under their control this turn loses 2 life.", a => assert.match(json(a), /"happened":\[\{"act":"enter".*"under":"candidate"/)],
    ["Exile all cards in graveyards that were put there from libraries this turn.", a => assert.match(json(a), /"from":\{"zone":"library","owner":"any"\}/)],
    ["During each of your turns, you may cast an instant spell from among cards in your graveyard.", a => assert.match(json(a), /"useLimit":\{"maximum":1,"period":"turn","during":"your"\}/)],
    ["Create X 1/1 white Soldier creature tokens, where X is the number of nontoken creatures you had enter the battlefield under your control this turn.", a => assert.match(json(a), /"act":"enter","what":{"match":"candidate"},"under":{"player":"you"},"during"/)],
    ["At the beginning of your end step, if three or more creatures attacked this turn, draw a card.", a => assert.match(json(a), /"act":"attack","measure":"attackers","comparison":\{"op":"ge"/)],
    ["Untap each creature you control that didn't attack or enter this turn.", a => assert.equal(json(a).match(/"comparison":\{"op":"eq"/g)?.length, 2)],
    ["You gain life equal to the noncombat damage dealt to your opponents this turn.", a => assert.match(json(a), /"who":\{"player":"each-opponent"\}.*"damage":"noncombat","measure":"amount"/)],
    ["Whenever a creature you control enters, if that creature is 1/1, put two +1/+1 counters on it.", a => assert.match(json(a), /"property":"power","comparison":{"op":"eq".*"property":"toughness","comparison":{"op":"eq"/)],
    ["At the beginning of your upkeep, if you control no permanents other than this enchantment and have no cards in hand, you win the game.", a => assert.equal(json(a).match(/"who":{"player":"you"},"of":/g)?.length, 2)],
    ["At the beginning of your upkeep, if all nonland permanents you control are white, you gain 1 life.", a => assert.match(json(a), /"noneOf":\[{"colors":\["white"\]}\]},"comparison":{"op":"eq"/)],
    ["Whenever a creature you control enters, target opponent loses life equal to the difference between that creature's power and its toughness.", a => assert.match(json(a), /"attribute":"power"},"b":.*"attribute":"toughness"},"absolute":true/)],
    ["Target player loses 2 life plus 2 life for each creature you control.", a => assert.match(json(a), /"amount":"plus","a":{"amount":"fixed","value":2},"b":{"amount":"product"/)],
    ["Draw a card for each of your opponents who lost life this turn.", a => assert.match(json(a), /"amount":"player-count","of":{"player":"filtered","base":{"player":"each-opponent"}/)],
    ["Destroy each creature that didn't enter this turn.", a => assert.match(json(a), /"act":"enter","what":{"match":"candidate"},"during":"this-turn","comparison":{"op":"eq"/)],
    ["Draw a card for each opponent who was dealt combat damage by this creature or a Dragon this turn.", a => assert.match(json(a), /"any-of","things":\[{"match":"object","what":{"ref":"this","noun":"creature"}},{"match":"filter","filter":{"subtypes":\["Dragon"\]}/)],
    ["At the beginning of your end step, if a counter was put on this creature this turn, draw a card.", a => assert.match(json(a), /"act":"put-counters","counter":"any","other":{"role":"holder","thing":{"match":"object"/)],
    ["For each spell you've cast this turn, create a Treasure token.", a => assert.match(json(a), /"factors":\[.*"amount":"happened","of":{"act":"cast"/)],
    ["For any number of opponents, destroy target nonland permanent that player controls.", a => assert.match(json(a), /"each":{"player":"each-opponent"}.*"control":"that-player"}.*"upTo":true/)],
  ]);
  runRejects([
    ["Draw a card for each creature you had enter this turn."],
    ["At the beginning of your end step, if a source you controlled dealt 5 or more damage this turn, draw a card."],
    ["At the beginning of your upkeep, if an opponent controls no creatures and has no cards in hand, you win the game."],
    ["At the beginning of your upkeep, if all nonland permanents you control are, you gain 1 life."],
    ["Target opponent loses life equal to the difference between that creature's power."],
    ["Target player loses 2 life plus 2 cards for each creature you control."],
    ["Draw a card for each of your opponents this turn."],
    ["Destroy each creature that didn't enter the battlefield under your control this turn."],
    ["Untap each creature you control that didn't attack and enter this turn."],
    ["You gain life equal to the damage dealt to your opponents this turn by artifacts."],
    ["Draw a card for each opponent who was dealt combat damage by this creature and a Dragon this turn."],
    ["At the beginning of your end step, if two counters were put on this creature this turn, draw a card."],
    ["For each spell you've cast this turn, create a Treasure token, then draw a card."],
    ["For each spell you've cast this turn, draw a card."],
    ["For any number of opponents, destroy target nonland permanent that player controls and that player loses 1 life."],
    ["For any number of opponents, that player loses 1 life."],
  ]);
  const [line] = parseOracleText("Destroy target creature. Its controller loses life equal to that mana value.").lines;
  assert.deepEqual(line.ok ? null : [line.construct, line.token], ["ref-amounts.parseAmountTerm", "mana"]);
});
