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

test("aggregates, devotion, chroma, color counts, party, and attribute amounts", () => {
  runCases([
    ["{T}: You gain life equal to the total mana value of other spells you've cast this turn.", ([a]) => assert.ok(a.kind === "activated")],
    ["For each color among permanents you control, add one mana of that color.", ([a]) => assert.ok(a.kind === "spell")],
    ["{T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.", ([a]) => assert.ok(a.kind === "activated")],
    ["Each opponent loses X life, where X is your devotion to black. You gain life equal to the life lost this way.", ([a]) => assert.ok(a.kind === "spell")],
    ["Draw cards equal to the power of target creature you control.", ([a]) => assert.ok(a.kind === "spell")],
    ["Chroma — This creature's power and toughness are each equal to the number of green mana symbols in the mana costs of permanents you control.", ([a]) => assert.ok(a.kind === "static")],
    ["Equipped creature gets +1/+0 for each of its colors.", ([a]) => assert.ok(a.kind === "static")],
    ["Whenever you cast a spell, put a +1/+1 counter on Ramos for each of that spell's colors.", ([a]) => assert.ok(a.kind === "triggered"), "Legendary Artifact Creature — Dragon", "Ramos, Dragon Engine"],
    ["When this creature enters, scry X, where X is the number of creatures in your party.", ([a]) => assert.ok(a.kind === "triggered")],
    ["Draw two cards for each opponent who controls fewer creatures than you.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
  runRejects([
    ["{T}: Add an amount of mana of that color equal to your devotion to that color."],
    ["Draw cards equal to the power of creatures you control."],
    ["This creature's power and toughness are each equal to the number of mana symbols in the mana costs of permanents you control."],
    ["You gain 1 life for each of their colors."],
    ["You gain 1 life for each Cleric in your party."],
  ]);
});

test("quantity ops, expressions, most/tied extrema, and unstated comparatives", () => {
  runCases([
    ["Double the number of +1/+1 counters on target creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Double the number of each kind of counter on target creature.", ([a]) => assert.ok(a.kind === "spell")],
    ["Double the number of each kind of counter you have.", ([a]) => assert.ok(a.kind === "spell")],
    ["For each kind of counter on target permanent or player, give that permanent or player another counter of that kind.", ([a]) => assert.ok(a.kind === "spell")],
    ["Choose a counter on a permanent you control. Put a counter of that kind on target permanent you control if it doesn't have a counter of that kind on it.", ([a]) => assert.ok(a.kind === "spell")],
    ["Choose a kind of counter on a creature you control. Put a counter of that kind on each other creature you control.", ([a]) => assert.ok(a.kind === "spell")],
    ["Discard all the cards in your hand, then draw that many cards plus one.", ([a]) => assert.ok(a.kind === "spell")],
    ["Choose one —\n• Return target planeswalker card with mana value X or less from your graveyard to the battlefield.\n• Remove twice X loyalty counters from target planeswalker an opponent controls.", ([a]) => assert.ok(a.kind === "spell")],
    ["Each player who controls the most creatures investigates. Then destroy all creatures.", ([a]) => assert.ok(a.kind === "spell")],
    ["This creature can't be blocked as long as defending player controls the most creatures or is tied for the most.", ([a]) => assert.ok(a.kind === "static")],
    ["As long as equipped creature is a Human, it gets an additional +1/+0.", ([a]) => assert.ok(a.kind === "static")],
    ["At the beginning of your upkeep, draw a card if you control the creature with the greatest power or tied for the greatest power.", ([a]) => assert.ok(a.kind === "triggered")],
    ["This creature can't be blocked by creatures with greater power.", ([a]) => assert.ok(a.kind === "static")],
    ["Destroy target creature with lesser toughness.", ([a]) => assert.ok(a.kind === "spell")],
  ]);
  runRejects([
    ["Choose an opponent with the most life. That player draws a card."],
    ["Enchanted creature gets an additional."],
    ["Draw that many cards plus."],
    ["Triple your life total."],
    ["Double the number of each kind of counter you put."],
    ["For each kind of counter on target permanent, put another counter of that kind on it or remove one from it."],
    ["Put a +1/+1 counter on target permanent you control if it doesn't have a counter of that kind on it."],
    ["Choose a kind of counter at random on target creature. Put a counter of that kind on target creature."],
    ["Draw a card if you control the creature with the greatest power."],
    ["Destroy target creature with greater power or toughness."],
  ]);
});

test("extremum tie rules, seat directions, secret choices, and counter kinds", () => {
  const has = (...parts: string[]) => (abilities: Ability[]) => {
    const json = JSON.stringify(abilities);
    for (const part of parts) assert.ok(json.includes(part), `${part} in ${json}`);
  };
  runCases([
    ["At the beginning of your upkeep, destroy the creature with the least power. It can't be regenerated. If two or more creatures are tied for least power, you choose one of them.", has('"ref":"extremum"', '"tieChooser":{"player":"you"}', '"regenerationForbidden":true')],
    ["Each player sacrifices the creature they control with the greatest mana value unless they pay that creature's mana cost. If two or more creatures a player controls are tied for greatest, that player chooses one.", has('"tieChooser":{"player":"that-player"}')],
    ["At the beginning of your upkeep, the player with the lowest life total gains control of this creature. If two or more players are tied for lowest life total, you choose one of them, and that player gains control of this creature.", has('"extremum":"minimum"', '"tieChooser":{"player":"you"}')],
    ["Each creature with the greatest mana value has protection from each color.", has('"among":{"types":["creature"]}')],
    ["Destroy target creature if it has the least power or is tied for least power among creatures on the battlefield.", has('"condition":"is-filter"', '"extremum":"minimum"')],
    ["Whenever you attack with one or more creatures, untap up to X lands, where X is the greatest power among those creatures.", has('"amount":"referenced-extremum"')],
    ["-6: Choose left or right. Each player gains control of all nonland permanents other than Aminatou controlled by the next player in the chosen direction.", has('"effect":"choose-direction"', '"seat":"next-player"'), "Legendary Planeswalker — Aminatou", "Aminatou"],
    ["Each player may attack only the nearest opponent in the last chosen direction and planeswalkers controlled by that opponent.", has('"rule":"attack-only"', '"seat":"nearest-opponent"')],
    ["As this creature enters, secretly choose an opponent.", has('"secret":true')],
    ["Reveal the player you chose: Exile target creature that's attacking you if it's controlled by the chosen player. Activate only once.", has('"cost":"reveal-chosen-player"', '"controlledBy":{"player":"chosen-player"')],
    ["Whenever an opponent puts one or more counters on a creature they control, they put the same number and kind of counters on this creature.", has('"ref":"same-number-and-kind"', '"who":{"player":"they"}')],
  ]);
  runRejects([
    ["Destroy the creature with the least power. If two or more creatures are tied for greatest power, you choose one of them."],
  ]);
});
