import assert from "node:assert/strict";
import { test } from "node:test";
import { buildCardNameCatalog, parseOracleText, parseOracleTextWithPrintedEvidence } from "../src/index.ts";
import { lex } from "../src/lexer.ts";
import { Cursor } from "../src/parser/cursor.ts";
import { finalizeCharacteristicDefinitions } from "../src/parser/characteristic-origin.ts";
import { locateNodes } from "../src/printed/nodes.ts";
import { PrintedCapture } from "../src/printed/capture.ts";
import { quoteChecks } from "./support/printed-quotes.ts";
import type { ByteRange, PrintedBlock, PrintedFace, PrintedFact, TokenRun } from "../src/printed/schema.ts";

type ReadBlock = Extract<PrintedBlock, { status: "read" }>;
type ReadFace = Extract<PrintedFace, { status: "read" }>;

function read(text: string, name: string, typeLine: string): ReadFace {
  const report = parseOracleTextWithPrintedEvidence(text, name, { typeLine });
  assert.equal(report.printed.status, "read");
  return report.printed;
}

function block(face: ReadFace, index = 0): ReadBlock {
  const found = face.blocks[index];
  assert.equal(found.status, "read", JSON.stringify(found));
  return found;
}

function originalRange(face: ReadFace, [line, start, end]: TokenRun): ByteRange {
  const row = face.lines[line];
  assert.equal(row.status, "lexed");
  return [row.tokens[start].o[0], row.tokens[end - 1].o[1]];
}

function spelling(face: ReadFace, text: string, span: TokenRun): string {
  const [start, end] = originalRange(face, span);
  return Buffer.from(text).toString("utf8", start, end);
}

function span(found: ReadBlock, path: string, basis: "recorded" | "hull" = "recorded"): TokenRun {
  const node = found.nodes.find(node => node.path === path);
  assert.ok(node, path);
  assert.equal(node.basis, basis, path);
  assert.equal(node.span.length, 1, path);
  return node.span[0];
}

function fact<K extends PrintedFact["fact"]>(found: ReadBlock, kind: K,
  match: (candidate: Extract<PrintedFact, { fact: K }>) => boolean = () => true) {
  const picked = found.facts.find((candidate): candidate is Extract<PrintedFact, { fact: K }> =>
    candidate.fact === kind && match(candidate as Extract<PrintedFact, { fact: K }>));
  assert.ok(picked, kind);
  return picked;
}

function assertLocated(face: ReadFace): void {
  for (const found of face.blocks) {
    assert.equal(found.status, "read");
    assert.deepEqual(found.nodes.filter(node => node.basis === "unlocated"), []);
  }
}

function folds(face: ReadFace, text: string, found: ReadBlock, path: string): string[] {
  const node = found.nodes.find(node => node.path === path);
  assert.equal(node?.basis, "recorded", path);
  return (node.folds ?? []).map(run => spelling(face, text, run));
}

const step = "/effects/0/steps/0";

/**
 * Rust's P6 rule, made strict: a hull's clause runs are in bounds, inside the
 * hull span, sorted, disjoint, maximal and disjoint from every child extent,
 * and together with the child extents they recompute the hull span exactly.
 * The runs are validated before any set union, so overlap, duplicate tokens
 * and out-of-order runs cannot hide behind it. `tokenCounts[line]` is the
 * lexed token count of each face line.
 */
function hullViolations(block: Extract<PrintedBlock, { status: "read" }>, tokenCounts: readonly number[]) {
  const paths = new Set(block.nodes.map(node => node.path));
  const tokens = new Map<string, Set<string>>();
  const add = (path: string, runs: readonly TokenRun[]) => {
    const set = tokens.get(path) ?? new Set<string>();
    for (const [line, start, end] of runs) for (let i = start; i < end; i++) set.add(line + ":" + i);
    tokens.set(path, set);
  };
  const childExtents = new Map<string, Set<string>>();
  for (const node of block.nodes) {
    if (node.basis === "recorded") add(node.path, [...node.span, ...(node.folds ?? [])]);
    else if (node.basis === "hull") add(node.path, node.span);
    if (!node.path) continue;
    let parent = node.path.slice(0, node.path.lastIndexOf("/"));
    while (parent && !paths.has(parent)) parent = parent.slice(0, parent.lastIndexOf("/"));
    const own = childExtents.get(parent) ?? new Set<string>();
    childExtents.set(parent, own);
    if (node.basis === "recorded" || node.basis === "hull")
      for (const token of tokens.get(node.path)!) own.add(token);
  }
  let violations = 0;
  for (const node of block.nodes) {
    if (node.basis !== "hull") continue;
    const span = tokens.get(node.path)!;
    const children = childExtents.get(node.path) ?? new Set<string>();
    const clauses = node.clauses ?? [];
    const valid = clauses.every(([line, start, end], index) => {
      if (line < block.lines[0] || line >= block.lines[1] || start < 0 || end <= start || end > (tokenCounts[line] ?? 0))
        return false;
      const previous = clauses[index - 1];
      if (previous && (previous[0] > line || previous[0] === line && previous[2] >= start)) return false;
      for (let i = start; i < end; i++) {
        const token = line + ":" + i;
        if (!span.has(token) || children.has(token)) return false;
      }
      return true;
    });
    const expected = new Set(children);
    for (const [line, start, end] of clauses) for (let i = start; i < end; i++) expected.add(line + ":" + i);
    if (!valid || span.size !== expected.size || [...span].some(token => !expected.has(token))) violations++;
  }
  return violations;
}

test("the strict hull check rejects clause runs that overlap, duplicate or reorder", () => {
  // "Forest or Plains": two recorded children around an attributed connector.
  const hull = (clauses: TokenRun[], span: TokenRun[] = [[0, 5, 8]]): Extract<PrintedBlock, { status: "read" }> => ({
    status: "read", lines: [0, 1], n: [0, 0], facts: [], nodes: [
      { path: "/f", basis: "hull", span, clauses },
      { path: "/f/anyOf/0", basis: "recorded", span: [[0, 5, 6]] },
      { path: "/f/anyOf/1", basis: "recorded", span: [[0, 7, 8]] },
    ] });
  const counts = [20];
  assert.equal(hullViolations(hull([[0, 6, 7]]), counts), 0);
  // Each union equals the hull span; only the strict checks reject them.
  assert.equal(hullViolations(hull([[0, 5, 8]]), counts), 1, "overlaps both children");
  assert.equal(hullViolations(hull([[0, 6, 7], [0, 6, 7]]), counts), 1, "duplicate run");
  const wide = (clauses: TokenRun[]) => hull(clauses, [[0, 3, 8]]);
  assert.equal(hullViolations(wide([[0, 3, 4], [0, 6, 7]]), counts), 1, "missing token 4");
  assert.equal(hullViolations(wide([[0, 3, 5], [0, 6, 7]]), counts), 0);
  assert.equal(hullViolations(wide([[0, 6, 7], [0, 3, 5]]), counts), 1, "out of order");
  assert.equal(hullViolations(wide([[0, 3, 4], [0, 4, 5], [0, 6, 7]]), counts), 1, "adjacent, not maximal");
  assert.equal(hullViolations(hull([[0, 6, 7], [0, 9, 10]]), counts), 1, "outside the hull span");
  assert.equal(hullViolations(hull([[0, 6, 7]]), [6]), 1, "past the line's tokens");
});

test("failed cursor branches and manual seeks discard marks, including sliced children", () => {
  const tokens = lex("You draw three cards.", "line:0");
  const capture = new PrintedCapture();
  tokens.forEach((token, index) => capture.register(token, { line: 0, index }));
  const c = capture.run(() => new Cursor(tokens));
  const actor = { player: "you" } as const;
  const amount = { amount: "fixed", value: 3 } as const;
  assert.equal(c.attempt(c => {
    c.word("you");
    c.mark(actor, 0);
    const child = capture.run(() => new Cursor(c.tokens.slice(2)));
    child.attempt(child => { child.word("three"); return amount; });
    return null;
  }), null);
  assert.equal(c.pos, 0);
  assert.equal(capture.origin(actor), undefined);
  assert.equal(capture.origin(amount), undefined);
  assert.equal(c.attempt(c => {
    assert.equal(c.word("you"), "you");
    return actor;
  }), actor);
  assert.deepEqual(capture.origin(actor), { basis: "recorded", tokens: [{ line: 0, index: 0 }] });
  c.pos = 0;
  assert.equal(capture.origin(actor), undefined);

  const accepted = c.attempt(c => {
    assert.equal(c.word("you"), "you");
    const who = c.mark(actor, 0);
    c.word("draw");
    c.word("three");
    c.mark(amount, 2);
    return { kind: "spell", effects: [{ steps: [{ effect: "draw", who, amount }] }] } as const;
  })!;
  const final = capture.run(() => finalizeCharacteristicDefinitions({ kind: "spell", effects: [{ steps: [{ effect: "draw", who: actor, amount }] }] }));
  assert.equal(final.kind, "spell");
  const draw = final.effects[0].steps[0];
  assert.equal(draw.effect, "draw");
  assert.notEqual(draw.who, actor);
  assert.equal(capture.origin(draw.who), capture.origin(actor));
  assert.equal(capture.origin(draw.amount), capture.origin(amount));
  assert.ok(capture.origin(accepted));
});

test("R5:1344 Junk Diver records the dying creature, another target, and singular default", () => {
  const text = "Flying\nWhen this creature dies, return another target artifact card from your graveyard to your hand.";
  const parse = (source: string) => read(source, "Junk Diver", "Artifact Creature — Bird");
  const face = parse(text);
  assertLocated(face);
  const trigger = block(face, 1);
  assert.equal(spelling(face, text, span(block(face), "/keywords/0")), "Flying");
  assert.deepEqual(originalRange(face, span(trigger, "/trigger/what")), [12, 25]);
  assert.equal(spelling(face, text, span(trigger, "/trigger")), "this creature dies");
  const another = fact(trigger, "exception", f => f.form === "another");
  assert.deepEqual(originalRange(face, another.tok), [39, 46]);
  assert.equal(another.field, step + "/what/filter/other");
  assert.deepEqual(originalRange(face, span(trigger, step + "/what/filter/zone")), [73, 87]);
  const selected = fact(trigger, "target");
  assert.deepEqual(originalRange(face, selected.tok), [47, 53]);
  assert.equal(selected.targetIndex, 0);
  assert.equal(selected.selectionId, "line:1:7");
  assert.deepEqual(trigger.nodes.find(node => node.path === step + "/what/count"),
    { path: step + "/what/count", basis: "implicit", reason: "implied-singular-target" });

  const changed = block(parse(text.replace("another target", "target")), 1);
  assert.equal(changed.facts.some(f => f.fact === "exception" && f.form === "another"), false);
  assert.equal(fact(changed, "target").selectionId, "line:1:6");
});

test("R5:3602 Terastodon keeps optionality, one bounded introduction, and result mentions at their occurrences", () => {
  const text = "When this creature enters, you may destroy up to three target noncreature permanents. For each permanent put into a graveyard this way, its controller creates a 3/3 green Elephant creature token.";
  const parse = (source: string) => read(source, "Terastodon", "Creature — Elephant");
  const face = parse(text);
  assertLocated(face);
  const body = block(face);
  const may = fact(body, "optional", f => f.form === "may");
  assert.deepEqual(originalRange(face, may.tok), [31, 34]);
  assert.equal(may.field, step + "/optional");
  const limit = fact(body, "optional", f => f.form === "up-to");
  assert.equal(limit.field, step + "/what/upTo");
  assert.deepEqual(originalRange(face, span(body, step + "/what/count")), [49, 54]);
  assert.deepEqual(originalRange(face, fact(body, "target").tok), [55, 61]);
  assert.equal(body.facts.filter(f => f.fact === "target").length, 1);
  const non = fact(body, "polarity", f => f.form === "non-prefix");
  assert.deepEqual(non.n, [62, 65]);
  assert.equal(non.field, step + "/what/filter/nonTypes");
  const creation = "/effects/1/steps/0/effects/0/steps/0";
  const way = fact(body, "mention", f => f.form === "this-way");
  assert.deepEqual(originalRange(face, way.tok), [126, 134]);
  assert.equal(way.field, "/effects/1/steps/0/each/filter/relation/scope");
  assert.deepEqual(originalRange(face, span(body, creation + "/who")), [136, 150]);
  const power = span(body, creation + "/token/power");
  const toughness = span(body, creation + "/token/toughness");
  assert.equal(spelling(face, text, power), "3");
  assert.equal(spelling(face, text, toughness), "3");
  assert.equal(power[2] + 1, toughness[1]);

  const different = text.replace("you may destroy up to three target noncreature", "destroy up to two target creature");
  const changed = block(parse(different));
  assert.equal(changed.facts.some(f => f.fact === "optional" && f.form === "may"), false);
  assert.equal(changed.facts.some(f => f.fact === "polarity" && f.form === "non-prefix"), false);
  assert.equal(fact(changed, "quantity", f => f.field === step + "/what/count/value").value, 2);
});

test("R5:7870 Secret Rendezvous records the two recipient roles and the per-player amount", () => {
  const text = "You and target opponent each draw three cards.";
  const parse = (source: string) => read(source, "Secret Rendezvous", "Sorcery");
  const face = parse(text);
  assertLocated(face);
  const body = block(face);
  assert.deepEqual(originalRange(face, span(body, step + "/who/members/0")), [0, 3]);
  assert.deepEqual(originalRange(face, span(body, step + "/who/members/1")), [8, 23]);
  assert.deepEqual(originalRange(face, fact(body, "introducer", f => f.form === "each").tok), [24, 28]);
  assert.deepEqual(originalRange(face, span(body, step + "/amount")), [34, 39]);
  assert.equal(fact(body, "target").field, step + "/who/members/1/selectionId");
  assert.equal(fact(body, "mention", f => f.form === "you").field, step + "/who/members/0/player");

  const changed = block(parse("Target opponent draws three cards."));
  assert.ok(changed.nodes.every(node => !node.path.includes("/members/")));
  assert.equal(changed.facts.some(f => f.fact === "mention" && f.form === "you"), false);
  assert.equal(fact(changed, "target").field, step + "/who/selectionId");
});

test("R5:8135 and :37759 keep mana production, restriction and rider spans disjoint", () => {
  const boseiju = "Boseiju enters tapped.\n{T}, Pay 2 life: Add {C}. If that mana is spent on an instant or sorcery spell, that spell can't be countered.";
  const halfling = "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.";
  const land = (source: string) => read(source, "Boseiju, Who Shelters All", "Legendary Land");
  const creature = (source: string) => read(source, "Delighted Halfling", "Creature — Halfling Citizen");
  const riderPath = step + "/riders/0";
  const restrictionPath = step + "/restriction";
  for (const [source, face] of [[boseiju, land(boseiju)], [halfling, creature(halfling)]] as const) {
    assertLocated(face);
    const activation = block(face, 1);
    const production = span(activation, "/effects/0");
    const rider = span(activation, riderPath, "hull");
    assert.equal(production[0], rider[0]);
    assert.ok(production[2] <= rider[1]);
    assert.equal(spelling(face, source, span(activation, "/costs/0")), "{T}");
    assert.equal(spelling(face, source, fact(activation, "polarity", f => f.form === "can't").tok), "can't");
    assert.ok(block(face).nodes.every(node => node.path !== riderPath));
  }
  const full = land(boseiju);
  assert.deepEqual(full.edits[0], { edit: "self-name", form: "before-comma", o: [0, 7], n: [0, 1] });
  const conditional = block(full, 1);
  const filter = riderPath + "/spentOn/0/filter/allOf/0/anyOf/";
  assert.equal(spelling(full, boseiju, span(conditional, filter + "0")), "instant");
  assert.equal(spelling(full, boseiju, span(conditional, filter + "1")), "sorcery");
  assert.deepEqual(conditional.nodes.find(node => node.path === step + "/who"),
    { path: step + "/who", basis: "implicit", reason: "imperative-controller" });
  assert.equal(spelling(full, boseiju, span(conditional, riderPath, "hull")),
    "If that mana is spent on an instant or sorcery spell, that spell can't be countered.");
  const bare = block(land(boseiju.slice(0, boseiju.indexOf(" If"))), 1);
  assert.ok(bare.nodes.every(node => node.path !== riderPath));

  const split = creature(halfling);
  const activation = block(split, 1);
  const restriction = span(activation, restrictionPath);
  assert.ok(span(activation, "/effects/0")[2] <= restriction[1]);
  assert.ok(restriction[2] <= span(activation, riderPath, "hull")[1]);
  assert.equal(spelling(split, halfling, restriction), "Spend this mana only to cast a legendary spell");
  assert.deepEqual(originalRange(split, fact(activation, "polarity", f => f.form === "only").tok), [62, 66]);
  assert.deepEqual(originalRange(split, span(activation, riderPath + "/effects/0/steps/0/what")), [98, 108]);
  assert.deepEqual(activation.nodes.find(node => node.path === riderPath + "/spentOn/0"),
    { path: riderPath + "/spentOn/0", basis: "alias", of: restrictionPath + "/uses/0" });
  const noRider = block(creature(halfling.replace(", and that spell can't be countered", "")), 1);
  assert.ok(noRider.nodes.every(node => node.basis !== "alias" && node.path !== riderPath));
  assert.ok(noRider.nodes.some(node => node.path === restrictionPath && node.basis === "recorded"));
});

test("target introductions exclude a trigger mention and a removed reminder", () => {
  const text = "Whenever this creature becomes the target of a spell, destroy target creature. (Choose any target.)";
  const face = read(text, "Test", "Creature");
  const body = block(face);
  const target = fact(body, "target");
  assert.equal(target.targetIndex, 0);
  assert.equal(spelling(face, text, target.tok), "target");
  assert.equal(body.facts.filter(f => f.fact === "target").length, 1);
  assert.equal(body.facts.filter(f => f.fact === "mention" && f.form === "target").length, 1);
  assert.equal(face.removedReminders.length, 1);
  assert.equal(Buffer.from(text).toString("utf8", ...face.removedReminders[0].o), "(Choose any target.)");
});

test("R5:516 station suffix retains physical locations and cites the removed threshold", () => {
  const text = "When this Spacecraft enters, create a 2/2 colorless Robot artifact creature token.\nStation (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 9+.)\n9+ | Flying, first strike";
  const face = read(text, "Wedgelight Rammer", "Artifact — Spacecraft");
  assertLocated(face);
  const band = block(face, 2);
  const location = span(band, "/effect/abilities/0/keywords/0");
  assert.deepEqual(location, [2, 3, 4]);
  assert.equal(spelling(face, text, location), "Flying");
  const citation = fact(band, "reminder-citation");
  assert.equal(citation.field, "/effect/creature/basePT");
  assert.equal(citation.reminderIndex, 0);
  assert.equal(Buffer.from(text).toString("utf8", ...citation.o), "It's an artifact creature at 9+.");
  assert.equal(read(text.replace("at 9+", "at 8+"), "Wedgelight Rammer", "Artifact — Spacecraft").blocks[2].status, "failed");
});

test("generated literal quote anchors stay off the wire and literal tokens keep the original hull", () => {
  const cardNames = buildCardNameCatalog([{ name: "Squadron Hawk", layout: "normal" }]);
  for (const name of ["Squadron Hawk", "“Squadron Hawk”"]) {
    const text = `Search your library for a card named ${name}.`;
    const { printed } = parseOracleTextWithPrintedEvidence(text, "Test", { cardNames, typeLine: "Sorcery" });
    assert.equal(printed.status, "read");
    assert.equal("generatedQuotes" in printed, false);
    const line = printed.lines[0];
    assert.equal(line.status, "lexed");
    const literal = line.tokens.find(token => token.t === "card-name");
    assert.ok(literal);
    assert.equal(Buffer.from(text).toString("utf8", ...literal.o), name);
  }
});

test("target numbering separates quoted abilities and continues across modal options", () => {
  const text = 'Target creature gains "{T}: Tap target creature." until end of turn. Untap target creature.';
  const body = block(read(text, "Test", "Instant"));
  const targets = body.facts.filter(fact => fact.fact === "target");
  assert.deepEqual(targets.map(target => [target.targetIndex, target.scope]), [
    [0, ""], [0, step + "/abilities/0/ability"], [1, ""],
  ]);

  const modal = block(read("Choose one —\n• Destroy target creature.\n• Untap target land.", "Test", "Instant"));
  assert.deepEqual(modal.facts.filter(fact => fact.fact === "target").map(target => [target.targetIndex, target.selectionId]),
    [[0, "line:1:2"], [1, "line:2:2"]]);
  assert.deepEqual(span(modal, step), [0, 0, 3]);
});

test("printed static modifiers survive conditional sentence continuations", () => {
  const text = "Equipped creature gets +1/+1. As long as it's legendary, it gets an additional +2/+2. As long as it's red, it has trample.";
  const face = read(text, "Tenza, Godo's Maul", "Legendary Artifact — Equipment");
  const found = block(face);
  for (const [index, expected] of ["gets +1/+1", "gets an additional +2/+2", "has trample"].entries()) {
    const modifier = span(found, `/effect/effects/${index}/modifiers/0`);
    assert.equal(spelling(face, text, modifier), expected);
  }
});

test("coordinated trigger verbs share one printed subject and keep both event spans", () => {
  const text = 'Commander creatures you own have "When this creature enters or leaves the battlefield, draw a card."';
  const face = read(text, "Candlekeep Sage", "Legendary Enchantment — Background");
  const found = block(face);
  const trigger = "/effect/modifiers/0/abilities/0/ability/trigger";
  const first = trigger + "/events/0";
  const second = trigger + "/events/1";
  assert.equal(spelling(face, text, span(found, trigger)), "this creature enters or leaves the battlefield");
  assert.equal(spelling(face, text, span(found, first)), "this creature enters");
  assert.equal(spelling(face, text, span(found, second)), "leaves the battlefield");
  assert.deepEqual(found.nodes.find(node => node.path === second + "/what"),
    { path: second + "/what", basis: "alias", of: first + "/what" });
});

test("grouped trigger alternatives retain their printed introducer", () => {
  const text = "Whenever one or more creatures you control fight or become blocked, draw a card.";
  const face = read(text, "Neyith of the Dire Hunt", "Legendary Creature — Human Warrior");
  assert.equal(spelling(face, text, span(block(face), "/trigger")),
    "Whenever one or more creatures you control fight or become blocked");
});

test("printed grants keep their enclosure and own inner punctuation after AST rebuilding", () => {
  const examples = [
    { name: "Anavolver", typeLine: "Creature — Volver",
      text: 'If this creature was kicked with its {B} kicker, it enters with a +1/+1 counter on it and with "Pay 3 life: Regenerate this creature."',
      ability: "Pay 3 life: Regenerate this creature.", separator: "colon",
      grant: "/effect/effect/effects/1/abilities/0" },
    { name: "Sugar Coat", typeLine: "Enchantment — Aura",
      text: 'Enchanted permanent is a colorless Food artifact with "{2}, {T}, Sacrifice this artifact: You gain 3 life" and loses all other card types and abilities.',
      ability: "{2}, {T}, Sacrifice this artifact: You gain 3 life", separator: "colon",
      grant: "/effect/modifiers/2/abilities/0" },
    { name: "Falcon, Winged Wonder", typeLine: "Legendary Creature — Human Hero", token: "Redwing",
      text: 'Avian Telepathy — When Falcon enters, create Redwing, a legendary 1/1 blue Bird Scout creature token with flying and "Whenever Redwing attacks, surveil 1." (Look at the top card of your library. You may put it into your graveyard.)',
      ability: "Whenever Redwing attacks, surveil 1.", separator: "comma",
      grant: step + "/token/abilities/0" },
    { name: "Ka-Zar of the Savage Land", typeLine: "Legendary Creature — Human Barbarian Hero", token: "Zabu",
      text: 'When Ka-Zar enters, create Zabu, a legendary 2/2 green Cat creature token with "Landfall — Whenever a land you control enters, put a +1/+1 counter on Zabu."',
      ability: "Landfall — Whenever a land you control enters, put a +1/+1 counter on Zabu.", separator: "dash",
      grant: step + "/token/abilities/0" },
  ] as const;
  for (const example of examples) {
    const { name, typeLine, text, ability, grant, separator } = example;
    const cardNames = buildCardNameCatalog("token" in example ? [{ name: example.token, layout: "token" }] : []);
    const parse = (text: string) => parseOracleTextWithPrintedEvidence(text, name, { typeLine, cardNames });
    const { result, printed } = parse(text);
    assert.equal(printed.status, "read", name);
    assert.ok(result.ok, name);
    const found = block(printed);
    const verify = quoteChecks(printed, result.lines[0].text);
    assert.deepEqual(verify(found, result.abilities[0]), [], name);
    const body = grant + "/ability";
    const bodyText = spelling(printed, text, span(found, body));
    assert.ok(ability === bodyText || ability === bodyText + ".", name);
    assert.deepEqual(found.facts.flatMap(f => f.fact === "punct" && f.role === "quote" ? [f.at] : []), [grant, grant], name);
    const delimiter = fact(found, "punct", f => f.role === separator && f.at === body);
    const moved = structuredClone(found);
    moved.facts[found.facts.indexOf(delimiter)] = { ...delimiter, at: grant };
    assert.ok(verify(moved, result.abilities[0]).some(error => error.startsWith("fact ")), name);
    if (name === "Sugar Coat") {
      const you = fact(found, "mention", f => f.form === "you" && f.at.endsWith("/who"));
      const rootOwned = structuredClone(found);
      rootOwned.facts[found.facts.indexOf(you)] = { ...you, at: body };
      assert.ok(verify(rootOwned, result.abilities[0]).some(error => error.includes("innermost containing node")), name);
    }
    const split = structuredClone(found);
    const grantNode = split.nodes.find(node => node.path === grant);
    assert.equal(grantNode?.basis, "recorded", name);
    grantNode.span[0][1]++;
    assert.ok(verify(split, result.abilities[0]).some(error => error.startsWith("invalid quote enclosure")), name);
    assert.equal(parse(text.replace(ability, "Unreadable nonsense.")).result.ok, false, name);
  }
});

test("quoted rule and keyword-family terms retain evidence in the enclosing ability", () => {
  const examples = [
    { name: "The Master, Multiplied", typeLine: "Legendary Creature — Time Lord Rogue",
      text: 'The "legend rule" doesn\'t apply to creature tokens you control.', term: "legend rule", change: ["doesn't", "needn't"] },
    { name: "Shelkin Brownie", typeLine: "Creature — Ouphe",
      text: '{T}: Target creature loses all "bands with other" abilities until end of turn.', term: "bands with other", change: ["all", "any"] },
  ];
  for (const { name, typeLine, text, term, change } of examples) {
    const parse = (text: string) => parseOracleTextWithPrintedEvidence(text, name, { typeLine });
    const { result, printed } = parse(text);
    assert.equal(printed.status, "read");
    assert.ok(result.ok, name);
    const found = block(printed);
    const verify = quoteChecks(printed, result.lines[0].text);
    assert.deepEqual(verify(found, result.abilities[0]), [], name);
    assert.ok(found.nodes.every(node => !node.path.endsWith("/ability")), name);
    assert.ok(verify(found, {}).some(error => error.startsWith("span ")), name);
    const changed = quoteChecks(printed, result.lines[0].text.replace(change[0], change[1]));
    assert.ok(changed(found, result.abilities[0]).some(error => error.startsWith("span ")), name);
    assert.equal(parse(text.replace(term, "unrecognized term")).result.ok, false, name);
    assert.equal(parse(text.replaceAll('"', "")).result.ok, false, name);
  }
});

test("a coordinated grant has one enclosure, and separately printed nested grants have their own", () => {
  const radiance = 'Radiance — Until end of turn, target creature and each other creature that shares a color with it gain "This creature can\'t block."';
  const first = step + "/steps/0/abilities/0";
  const second = step + "/steps/1/abilities/0";
  const found = block(read(radiance, "Incite Hysteria", "Sorcery"));
  assert.deepEqual(found.nodes.find(node => node.path === second), { path: second, basis: "alias", of: first });
  assert.equal(fact(found, "polarity", f => f.form === "can't").at.startsWith(first + "/ability"), true);

  const nested = `-6: You get an emblem with "Islands you control have haste, '{T}: Draw a card' and '{T}: Draw a card.'"`;
  const { result, printed } = parseOracleTextWithPrintedEvidence(nested, "Test", { typeLine: "Legendary Planeswalker — Test" });
  assert.ok(result.ok);
  assert.equal(printed.status, "read");
  const emblem = block(printed);
  assert.deepEqual(quoteChecks(printed, result.lines[0].text)(emblem, result.abilities[0]), []);
  const inner = step + "/abilities/0/ability/effect/modifiers/0/abilities/";
  assert.deepEqual(emblem.facts.flatMap(f => f.fact === "punct" && f.role === "colon" ? [f.at] : []),
    ["", inner + "1/ability", inner + "2/ability"]);
  const movedPeriod = fact(emblem, "punct", f => f.role === "sentence-end");
  assert.equal(movedPeriod.at.startsWith(inner), false);
});

test("quote settling preserves physical punctuation order and failed blocks keep byte diagnostics", () => {
  const text = 'Equipped creature has "{T}, Unattach Leonin Bola: Tap target creature."';
  const face = read(text, "Leonin Bola", "Artifact — Equipment");
  const punctuation = block(face).facts.filter(fact => fact.fact === "punct").filter(fact => fact.moved);
  assert.deepEqual(punctuation.map(fact => spelling(face, text, fact.tok)), [".", '"']);
  const line = face.lines[0];
  assert.equal(line.status, "lexed");
  for (const fact of punctuation) assert.notEqual(line.tokens[fact.tok[1]].grammarIndex, fact.tok[1]);

  const failed = read("Draw a card.\n@", "Test", "Sorcery").blocks[1];
  assert.equal(failed.status, "failed");
  assert.deepEqual(failed.n, [13, 14]);
  assert.equal(failed.at, 13);
  assert.equal(failed.location, "lex-error");
});


test("the mutation guard keeps only child or folded spans after an uncovered scalar change", () => {
  const tokens = lex("Destroy target creature. It can't be regenerated.", "line:0");
  const capture = new PrintedCapture();
  tokens.forEach((token, index) => capture.register(token, { line: 0, index }));
  const c = capture.run(() => new Cursor(tokens));
  const what = c.mark({ ref: "target" }, 1, 3);
  const destroy = { effect: "destroy", what, regenerationForbidden: false };
  c.mark(destroy, 0, 3);
  destroy.regenerationForbidden = true;

  const audit = () => {
    const defects = { nesting: 0, overlap: 0, conflict: 0, unlocatedSelections: 0, mutationGuardDemotions: 0 };
    const nodes = locateNodes(destroy, capture, [0, 1], defects);
    return { root: nodes[0].node, demotions: defects.mutationGuardDemotions };
  };

  assert.deepEqual(audit(), { root: { path: "", basis: "hull", span: [[0, 1, 3]] }, demotions: 1 });
  c.fold(destroy, 4, tokens.length);
  assert.deepEqual(audit(), { root: { path: "", basis: "recorded", span: [[0, 0, 3]], folds: [[0, 4, tokens.length]] }, demotions: 0 });

  const amount = { amount: "fixed", value: 1 };
  c.mark(amount, 1, 2);
  amount.value = 2;
  const defects = { nesting: 0, overlap: 0, conflict: 0, unlocatedSelections: 0, mutationGuardDemotions: 0 };
  assert.deepEqual(locateNodes(amount, capture, [0, 1], defects)[0].node, { path: "", basis: "unlocated" });
  assert.equal(defects.mutationGuardDemotions, 1);

  // A primitive array is an own value: an in-place push is a change, while
  // an equal replacement and an object-array push remain child slots.
  const located = (node: object) => {
    const found = { nesting: 0, overlap: 0, conflict: 0, unlocatedSelections: 0, mutationGuardDemotions: 0 };
    return { node: locateNodes(node, capture, [0, 1], found)[0].node, demotions: found.mutationGuardDemotions };
  };
  const filter = { types: ["creature"], allOf: [] as object[] };
  c.mark(filter, 2, 3);
  filter.types = ["creature"];
  filter.allOf.push({ ref: "target" });
  assert.deepEqual(located(filter), { node: { path: "", basis: "recorded", span: [[0, 2, 3]] }, demotions: 0 });
  filter.types.push("artifact");
  assert.deepEqual(located(filter), { node: { path: "", basis: "unlocated" }, demotions: 1 });
});

test("a hull emits the clause runs it folds, so Rust can recompute it from its children", () => {
  // Exact Oracle text, frozen R5 archive ("Safewright Quest").
  const text = "Search your library for a Forest or Plains card, reveal it, put it into your hand, then shuffle.";
  const face = read(text, "Safewright Quest", "Sorcery");
  const found = block(face);
  const filter = step + "/for/filter/allOf/0";
  const hull = found.nodes.find(node => node.path === filter);
  // The clause is only the connector: the children already cover "Forest" and "Plains".
  assert.deepEqual(hull, { path: filter, basis: "hull", span: [[0, 5, 8]], clauses: [[0, 6, 7]] });
  assert.equal(spelling(face, text, span(found, filter + "/anyOf/0")), "Forest");
  assert.equal(spelling(face, text, span(found, filter + "/anyOf/1")), "Plains");
  // The connector "or" belongs to no child, so only the attributed clause covers it.
  assert.equal(spelling(face, text, [0, 6, 7]), "or");
});

test("hull and rider clause runs exclude every child extent", () => {
  // Exact Oracle text, frozen R5 archive (sourceIndex 67, "Goblin Barrage").
  const barrage = "Kicker—Sacrifice an artifact or Goblin. (You may sacrifice an artifact or Goblin in addition to any other costs as you cast this spell.)\nGoblin Barrage deals 4 damage to target creature. If this spell was kicked, it also deals 4 damage to target player or planeswalker.";
  const kicked = read(barrage, "Goblin Barrage", "Sorcery");
  const filter = "/keywords/0/cost/0/what/filter/allOf/0";
  assert.deepEqual(block(kicked).nodes.find(node => node.path === filter),
    { path: filter, basis: "hull", span: [[0, 4, 7]], clauses: [[0, 5, 6]] });
  assert.equal(spelling(kicked, barrage, span(block(kicked), filter + "/anyOf/0")), "artifact");
  assert.equal(spelling(kicked, barrage, span(block(kicked), filter + "/anyOf/1")), "Goblin");

  // R5:8135: the mana rider's clauses are its condition words and comma;
  // the spending filter and the uncounterable effect are its children.
  const boseiju = "Boseiju enters tapped.\n{T}, Pay 2 life: Add {C}. If that mana is spent on an instant or sorcery spell, that spell can't be countered.";
  const land = read(boseiju, "Boseiju, Who Shelters All", "Legendary Land");
  const rider = block(land, 1).nodes.find(node => node.path === step + "/riders/0");
  assert.ok(rider?.basis === "hull");
  assert.deepEqual(rider.clauses?.map(run => spelling(land, boseiju, run)), ["If that mana is spent on an", ","]);
});

test("Polymorph and Pongify attach the regeneration sentence to the destruction", () => {
  const instruction = "Destroy target creature. It can't be regenerated.";
  const examples = [
    ["Polymorph", "Sorcery", instruction + " Its controller reveals cards from the top of their library until they reveal a creature card. The player puts that card onto the battlefield, then shuffles all other cards revealed this way into their library."],
    ["Pongify", "Instant", instruction + " Its controller creates a 3/3 green Ape creature token."],
  ];
  for (const [name, type, text] of examples) {
    const face = read(text, name, type);
    const body = block(face);
    assert.equal(spelling(face, text, span(body, step)), "Destroy target creature");
    assert.deepEqual(folds(face, text, body, step), ["It can't be regenerated."]);
  }
  const clause = "Destroy target creature and it can't be regenerated.";
  const face = read(clause, "Test", "Instant");
  assert.deepEqual(folds(face, clause, block(face), step), ["and it can't be regenerated"]);
});

test("unpreventable damage folds supported riders and retains Banefire's failed paragraph", () => {
  const combust = "This spell can't be countered.\nCombust deals 5 damage to target white or blue creature. The damage can't be prevented.";
  const direct = read(combust, "Combust", "Instant");
  assert.deepEqual(folds(direct, combust, block(direct, 1), step), ["The damage can't be prevented."]);

  const rage = "Kicker {8}{R} (You may pay an additional {8}{R} as you cast this spell.)\nThis spell can't be countered.\nUrza's Rage deals 3 damage to any target. If this spell was kicked, instead it deals 10 damage to that permanent or player and the damage can't be prevented.";
  const kicked = read(rage, "Urza's Rage", "Instant");
  assert.deepEqual(folds(kicked, rage, block(kicked, 2), step + "/instead/0"), ["and the damage can't be prevented"]);

  const banefire = "Banefire deals X damage to any target.\nIf X is 5 or more, this spell can't be countered and the damage can't be prevented.";
  const unsupported = read(banefire, "Banefire", "Sorcery");
  assert.deepEqual(folds(unsupported, banefire, block(unsupported), step), []);
  assert.equal(unsupported.blocks[1].status, "failed");
});

test("an explicit optional prefix belongs to the action or to its enclosing group", () => {
  const direct = "You may draw a card.";
  const solo = read(direct, "Test", "Sorcery");
  assert.deepEqual(folds(solo, direct, block(solo), step), ["You may"]);
  assert.equal(spelling(solo, direct, span(block(solo), step + "/who")), "You");

  const coordinated = "You may draw a card and discard a card.";
  const group = read(coordinated, "Test", "Sorcery");
  const body = block(group);
  assert.equal(spelling(group, coordinated, span(body, step)), coordinated.slice(0, -1));
  assert.equal(spelling(group, coordinated, span(body, step + "/steps/0")), "draw a card");
  assert.equal(spelling(group, coordinated, span(body, step + "/steps/1")), "discard a card");
});

test("coordinated characteristic modifiers keep their own spans and one shared duration", () => {
  const text = "Target creature gets +2/+2 and gains flying until end of turn.";
  const face = read(text, "Test", "Instant");
  const body = block(face);
  const second = "/effects/0/steps/1";
  assert.equal(spelling(face, text, span(body, step, "hull")), "Target creature gets +2/+2");
  assert.equal(spelling(face, text, span(body, second)), "gains flying");
  assert.deepEqual(folds(face, text, body, second), ["until end of turn"]);
  assert.deepEqual(body.nodes.find(node => node.path === step + "/duration"),
    { path: step + "/duration", basis: "alias", of: second + "/duration" });
});


test("an omitted actor aliases a printed you in its sentence, and a you-may group shares its you", () => {
  const who = (found: ReadBlock, path: string) => found.nodes.find(node => node.path === path);
  const second = "/effects/0/steps/1/who";
  const actors = (text: string) => {
    const report = parseOracleTextWithPrintedEvidence(text, "Test", { typeLine: "Sorcery" });
    assert.deepEqual(report.result, parseOracleText(text, "Test", { typeLine: "Sorcery", includeSourceProvenance: true }));
    assert.equal(report.printed.status, "read");
    return block(report.printed);
  };
  const stated = actors("You draw a card and lose 1 life.");
  assert.deepEqual(who(stated, step + "/who"), { path: step + "/who", basis: "recorded", span: [[0, 0, 1]] });
  assert.deepEqual(who(stated, second), { path: second, basis: "alias", of: step + "/who" });
  const imperative = actors("Draw a card and lose 1 life.");
  for (const path of [step + "/who", second])
    assert.deepEqual(who(imperative, path), { path, basis: "implicit", reason: "imperative-controller" });
  const player = actors("Target player draws a card and loses 1 life.");
  assert.deepEqual(who(player, second), { path: second, basis: "alias", of: step + "/who" });
  const separate = actors("You draw a card. Draw a card.");
  assert.deepEqual(who(separate, "/effects/1/steps/0/who"),
    { path: "/effects/1/steps/0/who", basis: "implicit", reason: "imperative-controller" });
  // Return keeps no actor, so the elided draw has no printed subject in the AST.
  const dropped = actors("You return target creature card from your graveyard to your hand and draw a card.");
  assert.deepEqual(who(dropped, second), { path: second, basis: "implicit", reason: "imperative-controller" });

  const optional = actors("You may draw a card and lose 1 life.");
  assert.deepEqual(who(optional, step + "/who"), { path: step + "/who", basis: "recorded", span: [[0, 0, 1]] });
  for (const member of [0, 1]) {
    const path = `${step}/steps/${member}/who`;
    assert.deepEqual(who(optional, path), { path, basis: "alias", of: step + "/who" });
  }
  // A shuffle's library owner aliases its actor, and so the group's "you".
  const search = actors("You may search your library for a basic land card, reveal it, put it into your hand, then shuffle.");
  const owner = `${step}/steps/3/library/owner`;
  assert.deepEqual(who(search, `${step}/steps/3/who`), { path: `${step}/steps/3/who`, basis: "alias", of: step + "/who" });
  assert.deepEqual(who(search, owner), { path: owner, basis: "alias", of: step + "/who" });
  const wish = "You may reveal a sorcery card you own from outside the game and put it into your hand. Exile Burning Wish.";
  const burning = block(read(wish, "Burning Wish", "Sorcery"));
  assert.deepEqual(who(burning, step + "/steps/0/who"), { path: step + "/steps/0/who", basis: "alias", of: step + "/who" });
  assert.equal(spelling(read(wish, "Burning Wish", "Sorcery"), wish, span(burning, step + "/who")), "You");
});

test("printed actors and zones have local spans while a bare shuffle records both defaults", () => {
  const implicit = block(read("Shuffle.", "Test", "Sorcery"));
  assert.deepEqual(implicit.nodes.find(node => node.path === step + "/who"),
    { path: step + "/who", basis: "implicit", reason: "imperative-controller" });
  assert.deepEqual(implicit.nodes.find(node => node.path === step + "/library"),
    { path: step + "/library", basis: "implicit", reason: "default-zone" });
  const explicit = "You shuffle your library.";
  const shuffle = read(explicit, "Test", "Sorcery");
  assert.equal(spelling(shuffle, explicit, span(block(shuffle), step + "/who")), "You");
  assert.equal(spelling(shuffle, explicit, span(block(shuffle), step + "/library")), "your library");
});

test("printed counts, zones, and cost adjustments retain their own token spans", () => {
  for (const [text, typeLine, path, expected] of [
    ["Return target creature card from your graveyard to the battlefield.", "Sorcery", step + "/what/filter/zone", "your graveyard"],
    ["Return target creature card from your graveyard to the battlefield.", "Sorcery", step + "/to", "the battlefield"],
    ["Look at the top card of your library.", "Sorcery", step + "/what/top", "card"],
    ["Each opponent sacrifices a creature of their choice.", "Sorcery", step + "/who", "Each opponent"],
    ["Each opponent sacrifices a creature of their choice.", "Sorcery", step + "/what/count", "a"],
    ["You get {E}{E}.", "Sorcery", step + "/count", "{E}{E}"],
    ["+1: Draw a card.", "Legendary Planeswalker — Test", "/cost", "+1"],
    ["This spell costs {2} less to cast for each creature you control.", "Creature", "/effect/change", "{2} less"],
  ]) {
    const face = read(text, "Test", typeLine);
    assert.equal(spelling(face, text, span(block(face), path)), expected, path);
  }
});

test("records listed permanent types and the per-player pool (Cataclysmic Gearhulk)", () => {
  const trigger = "When this creature enters, each player chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest.";
  const text = `Vigilance\n${trigger}`;
  const typeLine = "Artifact Creature — Construct";
  const face = read(text, "Cataclysmic Gearhulk", typeLine);
  const found = block(face, 1);
  const choice = "/effects/0/steps/0";
  assert.equal(spelling(face, text, span(found, `${choice}/perPermanentType`)),
    "an artifact, a creature, an enchantment, and a planeswalker");
  assert.equal(spelling(face, text, span(found, `${choice}/what/filter`)),
    "nonland permanents they control");
  assert.equal(spelling(face, text, span(found, "/effects/0/steps/1/what")), "the rest");
  assertLocated(face);
  for (const near of [
    trigger.replace(", and a planeswalker", ", and a creature"),
    trigger.replace("the nonland permanents they control", "the permanents they control"),
    trigger.replace("then sacrifices the rest", "then sacrifices one of them"),
  ]) {
    assert.equal(parseOracleText(near, "Witness", { typeLine }).ok, false, near);
  }
});

test("limits a nonbasic qualifier to the land branch (Wave of Vitriol)", () => {
  const text = "Each player sacrifices all artifacts, enchantments, and nonbasic lands they control. For each land sacrificed this way, its controller may search their library for a basic land card and put it onto the battlefield tapped. Then each player who searched their library this way shuffles.";
  const face = read(text, "Wave of Vitriol", "Sorcery");
  const found = block(face);
  const path = "/effects/0/steps/0/what/filter";
  assert.equal(spelling(face, text, span(found, `${path}/allOf/0/anyOf/2`)), "nonbasic lands");
  assert.equal(spelling(face, text, span(found, `${path}/controlledBy`)), "they");
  assertLocated(face);
  const unclear = text.replace("and nonbasic lands they control", "or nonbasic lands they control");
  assert.equal(parseOracleText(unclear, "Witness", { typeLine: "Sorcery" }).ok, false);
});

test("records the last matching linked card and retained subtype (Duplicant)", () => {
  const text = "Imprint — When this creature enters, you may exile target nontoken creature.\nAs long as a card exiled with this creature is a creature card, this creature has the power, toughness, and creature types of the last creature card exiled with it. It's still a Shapeshifter.";
  const typeLine = "Artifact Creature — Shapeshifter";
  const face = read(text, "Duplicant", typeLine);
  const found = block(face, 1);
  assert.equal(spelling(face, text, span(found, "/effect/effect/from")), "the last creature card exiled with it");
  assert.equal(spelling(face, text, span(found, "/effect/effect/attributes")), "power, toughness, and creature types");
  assertLocated(face);
  for (const near of [
    text.replace("the last creature card", "any creature card"),
    text.replace("exiled with it", "exiled this turn"),
    text.replace("still a Shapeshifter", "still a Nonsense"),
  ]) {
    assert.equal(parseOracleText(near, "Witness", { typeLine }).ok, false, near);
  }
});
