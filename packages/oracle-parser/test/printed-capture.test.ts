import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { buildCardNameCatalog, parseOracleText, parseOracleTextWithPrintedEvidence } from "../src/index.ts";
import { lex } from "../src/lexer.ts";
import { Cursor } from "../src/parser/cursor.ts";
import { finalizeCharacteristicDefinitions } from "../src/parser/characteristic-origin.ts";
import { extent, locateNodes } from "../src/printed/nodes.ts";
import { PrintedCapture } from "../src/printed/capture.ts";
import { nodesAtPaths, quoteChecks } from "./support/printed-quotes.ts";
import type { ByteRange, PrintedBlock, PrintedFace, PrintedFact, TokenRun } from "../src/printed/schema.ts";

type ReadBlock = Extract<PrintedBlock, { status: "read" }>;
type ReadFace = Extract<PrintedFace, { status: "read" }>;

function archivedFace(file: string) {
  type ArchiveRow = {
    source: { oracle_text: string; name: string; layout: string; type_line: string };
    printed: { faces: [ReadFace] };
    faces: [{ result: Extract<ReturnType<typeof parseOracleTextWithPrintedEvidence>["result"], { ok: true }> }];
  };
  const { source, printed, faces }: ArchiveRow = JSON.parse(readFileSync(new URL("./fixtures/" + file, import.meta.url), "utf8"));
  const replay = parseOracleTextWithPrintedEvidence(source.oracle_text, source.name, { layout: source.layout, typeLine: source.type_line });
  assert.equal(replay.printed.status, "read");
  assert.equal(replay.result.ok, true, source.name);
  return { archived: printed.faces[0], archivedResult: faces[0].result, replay: replay.printed, result: replay.result };
}

function fieldValue(root: unknown, pointer: string): unknown {
  let value = root;
  for (const part of pointer.split("/").slice(1)) {
    const key = part.replaceAll("~1", "/").replaceAll("~0", "~");
    assert.ok(value && typeof value === "object" && Object.hasOwn(value, key), pointer);
    value = (value as Record<string, unknown>)[key];
  }
  return value;
}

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
function hullErrors(block: Extract<PrintedBlock, { status: "read" }>, tokenCounts: readonly number[]) {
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
  const errors: string[] = [];
  for (const node of block.nodes) {
    if (node.basis !== "hull") continue;
    const span = tokens.get(node.path)!;
    const children = childExtents.get(node.path) ?? new Set<string>();
    const clauses = node.clauses ?? [];
    let reason: string | undefined;
    for (const [index, [line, start, end]] of clauses.entries()) {
      const previous = clauses[index - 1];
      if (line < block.lines[0] || line >= block.lines[1] || start < 0 || end > (tokenCounts[line] ?? 0))
        reason = "clauses: token run out of bounds";
      else if (end <= start) reason = "clauses: empty token run";
      else if (previous) {
        const [beforeLine, beforeStart, beforeEnd] = previous;
        if (beforeLine === line && beforeStart === start && beforeEnd === end) reason = "clauses: duplicate token run";
        else if (beforeLine > line || beforeLine === line && (beforeStart > start || beforeStart === start && beforeEnd > end))
          reason = "clauses: token runs out of order";
        else if (beforeLine === line && beforeEnd > start) reason = "clauses: overlapping token runs";
        else if (beforeLine === line && beforeEnd === start) reason = "clauses: mergeable adjacent token runs";
      }
      if (reason) break;
    }
    const claimed = clauses.flatMap(([line, start, end]) =>
      reason ? [] : Array.from({ length: end - start }, (_, offset) => `${line}:${start + offset}`));
    if (!reason && claimed.some(token => !span.has(token))) reason = "hull clause run outside the hull span";
    if (!reason && claimed.some(token => children.has(token))) reason = "hull clause run overlaps a child extent";
    const expected = new Set([...children, ...claimed]);
    if (!reason && (!span.size || span.size !== expected.size || [...span].some(token => !expected.has(token))))
      reason = "hull differs from child extents and attributed clauses";
    if (reason) errors.push(reason);
  }
  return errors;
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
  assert.equal(hullErrors(hull([[0, 6, 7]]), counts).length, 0);
  // Each union equals the hull span; only the strict checks reject them.
  assert.equal(hullErrors(hull([[0, 5, 8]]), counts).length, 1, "overlaps both children");
  assert.equal(hullErrors(hull([[0, 6, 7], [0, 6, 7]]), counts).length, 1, "duplicate run");
  const wide = (clauses: TokenRun[]) => hull(clauses, [[0, 3, 8]]);
  assert.equal(hullErrors(wide([[0, 3, 4], [0, 6, 7]]), counts).length, 1, "missing token 4");
  assert.equal(hullErrors(wide([[0, 3, 5], [0, 6, 7]]), counts).length, 0);
  assert.equal(hullErrors(wide([[0, 6, 7], [0, 3, 5]]), counts).length, 1, "out of order");
  assert.equal(hullErrors(wide([[0, 3, 4], [0, 4, 5], [0, 6, 7]]), counts).length, 1, "adjacent, not maximal");
  assert.equal(hullErrors(hull([[0, 6, 7], [0, 9, 10]]), counts).length, 1, "outside the hull span");
  assert.equal(hullErrors(hull([[0, 6, 7]]), [6]).length, 1, "past the line's tokens");
  assert.equal(hullErrors(hull([[0, 6, 6], [0, 6, 7]]), counts).length, 1, "empty run");
  assert.equal(hullErrors(wide([[0, 3, 5], [0, 4, 5], [0, 6, 7]]), counts).length, 1, "overlapping runs");
  // Preserve the former verifier's complete four-token mutation matrix.
  const exact = (clauses: TokenRun[], span: TokenRun[] = [[0, 0, 4]]): ReadBlock => ({
    status: "read", lines: [0, 1], n: [0, 0], facts: [], nodes: [
      { path: "", basis: "hull", span, clauses },
      { path: "/effects/0", basis: "recorded", span: [[0, 1, 3]] },
    ],
  });
  const valid: TokenRun[] = [[0, 0, 1], [0, 3, 4]];
  assert.deepEqual(hullErrors(exact(valid), [4]), []);
  const mutations: [TokenRun[], string][] = [
    [[[0, 0, 2], [0, 3, 4]], "hull clause run overlaps a child extent"],
    [[[0, 0, 1], [0, 0, 1], [0, 3, 4]], "clauses: duplicate token run"],
    [[[0, 3, 4], [0, 0, 1]], "clauses: token runs out of order"],
    [[[0, 0, 2], [0, 1, 2]], "clauses: overlapping token runs"],
    [[[0, 0, 1], [0, 1, 2]], "clauses: mergeable adjacent token runs"],
    [[[0, 0, 1], [0, 3, 5]], "clauses: token run out of bounds"],
    [[[0, 0, 0], [0, 3, 4]], "clauses: empty token run"],
    [[[0, 0, 1]], "hull differs from child extents and attributed clauses"],
  ];
  for (const [clauses, reason] of mutations) assert.deepEqual(hullErrors(exact(clauses), [4]), [reason]);
  assert.deepEqual(hullErrors(exact(valid, [[0, 0, 3]]), [4]), ["hull clause run outside the hull span"]);


});

function nodeInventoryErrors(found: ReadBlock, face: ReadFace, ast: unknown): string[] {
  const values = nodesAtPaths(ast);
  const nodes = new Map(found.nodes.map(node => [node.path, node]));
  const errors: string[] = [];
  if (nodes.size !== found.nodes.length || values.size !== nodes.size || [...nodes.keys()].some(path => !values.has(path)))
    errors.push("node inventory differs from AST");

  const children = new Map<string, TokenRun[]>();
  const overlaps = ([a, start, end]: TokenRun, [b, from, to]: TokenRun) => a === b && from < end && start < to;
  for (const node of found.nodes) {
    if (node.path === "") continue;
    let parent = node.path.slice(0, node.path.lastIndexOf("/"));
    while (parent && !nodes.has(parent)) parent = parent.slice(0, parent.lastIndexOf("/"));
    const own = extent(node);
    const siblings = children.get(parent) ?? [];
    if (own.some(run => siblings.some(sibling => overlaps(run, sibling)))) errors.push("overlapping siblings at " + parent);
    children.set(parent, [...siblings, ...own]);
  }

  const counts = face.lines.map(line => line.status === "lexed" ? line.tokens.length : 0);
  errors.push(...hullErrors(found, counts));
  for (const node of found.nodes) {
    const { path } = node;
    const inner = children.get(path) ?? [];
    if (node.basis === "recorded") {
      const runs = extent(node);
      if (!runs.length || inner.some(([l, from, end]) => !runs.some(([line, start, to]) => line === l && start <= from && end <= to)))
        errors.push("recorded span does not contain children at " + path);
      if (node.folds?.some(fold => node.span.some(run => overlaps(run, fold)))) errors.push("recorded fold overlaps at " + path);
    } else if (node.basis !== "hull" && inner.length) {
      errors.push("unspanned parent contains spanned children at " + path);
    }
    if (node.basis === "alias") {
      const target = nodes.get(node.of);
      const parent = path.slice(0, path.lastIndexOf("/"));
      if (/\/\d+$/.test(path) && /\/\d+$/.test(node.of) && parent === node.of.slice(0, node.of.lastIndexOf("/")))
        errors.push("alias duplicates an occurrence in the same list at " + path);
      if (!target || target.basis === "alias" || target.basis === "unlocated" ||
          JSON.stringify(values.get(path)) !== JSON.stringify(values.get(node.of)))
        errors.push("alias does not resolve to an equal node at " + path);
    }
    if (node.basis === "implicit") {
      const value = values.get(path);
      const valid = {
        "default-zone": value?.zone === "battlefield" || value?.zone === "library",
        "imperative-controller": value?.player === "you",
        "implied-singular-target": value?.amount === "fixed" && value.value === 1,
      }[node.reason];
      if (!valid) errors.push("implicit default disagrees at " + path);
    }
  }
  return errors;
}

test("printed node inventory matches the producer AST and its extents", () => {
  const junk = "Flying\nWhen this creature dies, return another target artifact card from your graveyard to your hand.";
  const { printed: face, result } = parseOracleTextWithPrintedEvidence(junk, "Junk Diver", { typeLine: "Artifact Creature — Bird" });
  assert.equal(face.status, "read");
  assert.equal(result.ok, true);
  const flying = block(face);
  const returnBlock = block(face, 1);
  assert.deepEqual(nodeInventoryErrors(flying, face, result.abilities[0]), []);
  assert.deepEqual(nodeInventoryErrors(returnBlock, face, result.abilities[1]), []);

  const repeated = structuredClone(flying);
  const repeatedAst = structuredClone(result.abilities[0]);
  assert.equal(repeatedAst.kind, "keywords");
  repeatedAst.keywords.push(structuredClone(repeatedAst.keywords[0]));
  repeated.nodes.push({ basis: "alias", path: "/keywords/1", of: "/keywords/0" });
  assert.deepEqual(span(flying, "/keywords/0"), [0, 0, 1]);
  assert.ok(nodeInventoryErrors(repeated, face, repeatedAst)
    .includes("alias duplicates an occurrence in the same list at /keywords/1"));
  const missing = structuredClone(repeated);
  missing.nodes.pop();
  assert.ok(nodeInventoryErrors(missing, face, repeatedAst).includes("node inventory differs from AST"));
  const malformed = structuredClone(returnBlock);
  const root = malformed.nodes[0];
  assert.equal(root.basis, "recorded");
  root.span = [[1, 0, 2]];
  assert.ok(nodeInventoryErrors(malformed, face, result.abilities[1]).includes("recorded span does not contain children at "));
  const implicit = structuredClone(returnBlock);
  const count = implicit.nodes.find(node => node.basis === "implicit" && node.reason === "implied-singular-target");
  assert.ok(count?.basis === "implicit");
  count.reason = "default-zone";
  assert.ok(nodeInventoryErrors(implicit, face, result.abilities[1]).includes("implicit default disagrees at " + count.path));

  const text = "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.";
  const halfling = parseOracleTextWithPrintedEvidence(text, "Delighted Halfling", { typeLine: "Creature — Halfling Citizen" });
  assert.equal(halfling.printed.status, "read");
  assert.equal(halfling.result.ok, true);
  const ability = halfling.result.abilities[1];
  const mana = block(halfling.printed, 1);
  assert.deepEqual(nodeInventoryErrors(mana, halfling.printed, ability), []);
  const extra = structuredClone(ability);
  const riders = fieldValue(extra, step + "/riders");
  assert.ok(Array.isArray(riders));
  riders.push(structuredClone(riders[0]));
  assert.ok(nodeInventoryErrors(mana, halfling.printed, extra).includes("node inventory differs from AST"));
  const different = structuredClone(ability);
  const riderFilter = fieldValue(different, step + "/riders/0/spentOn/0/filter");
  assert.ok(riderFilter && typeof riderFilter === "object" && "supertypes" in riderFilter);
  riderFilter.supertypes = ["snow"];
  assert.ok(nodeInventoryErrors(mana, halfling.printed, different).some(error => error.startsWith("alias does not resolve")));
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
  assert.deepEqual(originalRange(face, span(trigger, "/trigger/of/what/what")), [12, 25]);
  assert.equal(spelling(face, text, span(trigger, "/trigger/of")), "this creature dies");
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

function assertFactLink(ability: unknown, evidence: PrintedFact, field: string, value: unknown): void {
  assert.equal(evidence.field, field, "printed field");
  assert.deepEqual(fieldValue(ability, field), value, field);
}

test("printed facts retain their exact spelling and links", () => {
  const source = "When this creature enters, you may destroy up to three target noncreature permanents. For each permanent put into a graveyard this way, its controller creates a 3/3 green Elephant creature token.";
  const { printed, result } = parseOracleTextWithPrintedEvidence(source, "Terastodon", { typeLine: "Creature — Elephant" });
  assert.equal(printed.status, "read");
  assert.equal(result.ok, true);
  const ast = result.abilities[0];
  const found = block(printed);
  const countField = step + "/what/count/value";
  const quantity = fact(found, "quantity", f => f.field === countField);
  const assertCount = (ability: unknown, number: typeof quantity) => {
    assert.equal(spelling(printed, source, number.tok), "three");
    assert.equal(number.form, "word");
    assert.equal(number.value, 3, "printed quantity");
    assertFactLink(ability, number, countField, 3);
  };
  assertCount(ast, quantity);
  assert.throws(() => assertCount(ast, { ...quantity, value: 2 }), /printed quantity/);
  assert.throws(() => assertCount(ast, { ...quantity, field: step + "/what" }), /printed field/);
  const twoAst = structuredClone(ast);
  const count = fieldValue(twoAst, step + "/what/count");
  assert.ok(count && typeof count === "object" && "value" in count);
  count.value = 2;
  assert.throws(() => assertCount(twoAst, quantity), /count\/value/);

  const may = fact(found, "optional", f => f.form === "may");
  assertFactLink(ast, may, step + "/optional", true);
  const limit = fact(found, "optional", f => f.form === "up-to");
  assert.equal(spelling(printed, source, limit.tok), "up to");
  assertFactLink(ast, limit, step + "/what/upTo", true);
  const polarity = fact(found, "polarity", f => f.form === "non-prefix");
  assert.equal(spelling(printed, source, polarity.tok), "noncreature");
  assertFactLink(ast, polarity, step + "/what/filter/nonTypes", ["creature"]);
  const inverse = structuredClone(ast);
  const filter = fieldValue(inverse, step + "/what/filter");
  assert.ok(filter && typeof filter === "object" && "nonTypes" in filter);
  Object.assign(filter, { types: filter.nonTypes });
  Reflect.deleteProperty(filter, "nonTypes");
  assert.throws(() => assertFactLink(inverse, polarity, step + "/what/filter/nonTypes", ["creature"]), /nonTypes/);
  assertFactLink(ast, fact(found, "mention", f => f.form === "this-way"), "/effects/1/steps/0/each/filter/relation/scope", "this-way");

  const boseiju = "Boseiju enters tapped.\n{T}, Pay 2 life: Add {C}. If that mana is spent on an instant or sorcery spell, that spell can't be countered.";
  const land = parseOracleTextWithPrintedEvidence(boseiju, "Boseiju, Who Shelters All", { typeLine: "Legendary Land" });
  assert.equal(land.printed.status, "read");
  assert.equal(land.result.ok, true);
  const lifeField = "/costs/1/amount/value";
  const life = fact(block(land.printed, 1), "quantity", f => f.field === lifeField);
  assert.equal(life.form, "digits");
  assert.equal(spelling(land.printed, boseiju, life.tok), "2");
  assertFactLink(land.result.abilities[1], life, lifeField, 2);
  const lifeThree = structuredClone(land.result.abilities[1]);
  const amount = fieldValue(lifeThree, "/costs/1/amount");
  assert.ok(amount && typeof amount === "object" && "value" in amount);
  amount.value = 3;
  assert.throws(() => assertFactLink(lifeThree, life, lifeField, 2), /costs\/1\/amount\/value/);

  const halfling = "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.";
  const mana = parseOracleTextWithPrintedEvidence(halfling, "Delighted Halfling", { typeLine: "Creature — Halfling Citizen" });
  assert.equal(mana.printed.status, "read");
  assert.equal(mana.result.ok, true);
  const restriction = block(mana.printed, 1);
  assertFactLink(mana.result.abilities[1], fact(restriction, "polarity", f => f.form === "only"), step + "/restriction/restriction", "only");
  const counter = fact(restriction, "polarity", f => f.form === "can't");
  const counterPath = step + "/riders/0/effects/0/steps/0";
  assertFactLink(mana.result.abilities[1], counter, counterPath + "/effect", "cant");
  const cleared = structuredClone(mana.result.abilities[1]);
  const stepValue = fieldValue(cleared, counterPath);
  assert.ok(stepValue && typeof stepValue === "object" && "effect" in stepValue);
  stepValue.effect = "counter";
  assert.throws(() => assertFactLink(cleared, counter, counterPath + "/effect", "cant"), /riders/);

  const junk = "Flying\nWhen this creature dies, return another target artifact card from your graveyard to your hand.";
  const diver = parseOracleTextWithPrintedEvidence(junk, "Junk Diver", { typeLine: "Artifact Creature — Bird" });
  assert.equal(diver.printed.status, "read");
  assert.equal(diver.result.ok, true);
  const returnAbility = diver.result.abilities[1];
  const returnBlock = block(diver.printed, 1);
  assertFactLink(returnAbility, fact(returnBlock, "exception", f => f.form === "another"), step + "/what/filter/other", true);
  const diverFace = diver.printed;
  const target = fact(returnBlock, "target");
  const link = step + "/what/selectionId";
  const assertSelection = (ability: unknown, selected: typeof target) => {
    assert.deepEqual(originalRange(diverFace, selected.tok), [47, 53]);
    assert.equal(selected.selectionId, "line:1:7", "physical selection");
    assert.equal(selected.scope, "", "selection scope");
    assert.equal(selected.targetIndex, 0, "selection index");
    assertFactLink(ability, selected, link, "line:1:7");
  };
  assertSelection(returnAbility, target);
  const wrong = structuredClone(returnAbility);
  const what = fieldValue(wrong, step + "/what");
  assert.ok(what && typeof what === "object" && "selectionId" in what);
  what.selectionId = "line:1:6";
  assert.throws(() => assertSelection(wrong, { ...target, selectionId: "line:1:6" }), /physical selection/);
  assert.throws(() => assertSelection(returnAbility, { ...target, scope: step }), /selection scope/);
  assert.throws(() => assertSelection(returnAbility, { ...target, targetIndex: 1 }), /selection index/);
});

test("printed lexical facts retain form, span and value even in a failed block", () => {
  const text = "Say an x 3 three up to may have may rather than other than another except this way that many the chosen the rest their target's nonland none, without.";
  const face = read(text, "Test", "Sorcery");
  const found = face.blocks[0];
  assert.equal(found.status, "failed");
  assert.deepEqual(found.facts.filter(f => f.fact === "quantity").map(f => [spelling(face, text, f.tok), f.form, f.value]), [
    ["an", "article", 1], ["x", "x", null], ["3", "digits", 3], ["three", "word", 3],
  ]);
  type FormKind = "optional" | "exception" | "mention" | "introducer" | "polarity";
  const forms = (kind: FormKind) => found.facts
    .filter((f): f is Extract<PrintedFact, { fact: FormKind }> => f.fact === kind)
    .map(f => [spelling(face, text, f.tok), f.form]);
  assert.deepEqual(forms("optional"), [["up to", "up-to"], ["may", "may-have"], ["may", "may"]]);
  assert.deepEqual(forms("exception"), [["rather than", "rather-than"], ["other than", "other-than"], ["another", "another"], ["except", "except"]]);
  assert.deepEqual(forms("mention").filter(([, form]) => ["this-way", "that-many", "the-chosen", "the-rest", "their", "target"].includes(form)), [
    ["this way", "this-way"], ["that many", "that-many"], ["the chosen", "the-chosen"], ["the rest", "the-rest"], ["their", "their"], ["target's", "target"],
  ]);
  const possessive = found.facts.find(f => f.fact === "mention" && f.form === "target");
  assert.ok(possessive?.fact === "mention" && possessive.possessive);
  assert.deepEqual(forms("introducer").filter(([, form]) => form === "numeral" || form === "up-to"), [["3", "numeral"], ["three", "numeral"], ["up to", "up-to"]]);
  assert.deepEqual(forms("polarity"), [["nonland", "non-prefix"], ["without", "without"]]);
  assert.deepEqual(found.facts.filter(f => f.fact === "punct").map(f => [spelling(face, text, f.tok), f.role]), [[",", "comma"], [".", "sentence-end"]]);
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
  const { printed: face, result } = parseOracleTextWithPrintedEvidence(text, "Wedgelight Rammer", { typeLine: "Artifact — Spacecraft" });
  assert.equal(face.status, "read");
  assertLocated(face);
  assert.equal(result.ok, true);
  const band = block(face, 2);
  const location = span(band, "/effect/abilities/0/keywords/0");
  assert.deepEqual(location, [2, 3, 4]);
  assert.equal(spelling(face, text, location), "Flying");
  const citation = fact(band, "reminder-citation");
  assert.equal(citation.field, "/effect/creature/basePT");
  assert.equal(citation.reminderIndex, 0);
  const assertCitation = (ability: unknown, cited: typeof citation) => {
    assert.equal(cited.reminderIndex, 0, "reminder index");
    const removed = face.removedReminders[cited.reminderIndex].o;
    assert.ok(removed[0] <= cited.o[0] && cited.o[1] <= removed[1], "outside removed reminder");
    assert.equal(Buffer.from(text).toString("utf8", ...cited.o), "It's an artifact creature at 9+.");
    assertFactLink(ability, cited, "/effect/creature/basePT", "printed-box");
    assert.equal(fieldValue(ability, "/effect/static"), "station-band");
    assert.equal(fieldValue(ability, "/effect/threshold"), 9, "station threshold");
  };
  assertCitation(result.abilities[2], citation);
  assert.throws(() => assertCitation(result.abilities[2], { ...citation, reminderIndex: 1 }), /reminder index/);
  assert.throws(() => assertCitation(result.abilities[2], { ...citation, o: [0, citation.o[1]] }), /outside removed reminder/);
  const lower = structuredClone(result.abilities[2]);
  const effect = fieldValue(lower, "/effect");
  assert.ok(effect && typeof effect === "object" && "threshold" in effect);
  effect.threshold = 8;
  assert.throws(() => assertCitation(lower, citation), /station threshold/);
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

test("target numbering rejects swapped physical indices in Saheeli’s modal spell", () => {
  const text = "Choose one or both —\n• Create a token that's a copy of target artifact.\n• Create a token that's a copy of target creature, except it's an artifact in addition to its other types.";
  const { printed, result } = parseOracleTextWithPrintedEvidence(text, "Saheeli's Artistry", { typeLine: "Sorcery" });
  assert.equal(printed.status, "read");
  assert.equal(result.ok, true);
  const ability = result.abilities[0];
  const targets = block(printed).facts.filter(f => f.fact === "target");
  assert.equal(targets.length, 2);
  const check = (facts: typeof targets) => {
    assert.deepEqual(facts.map(f => [f.tok[0], f.targetIndex]), [[1, 0], [2, 1]], "physical target order");
    for (const target of facts) {
      assert.ok(target.field);
      assert.equal(fieldValue(ability, target.field), target.selectionId);
      assert.equal(target.scope, "");
      assert.equal(spelling(printed, text, target.tok), "target");
    }
  };
  check(targets);
  assert.throws(() => check(targets.map(f => ({ ...f, targetIndex: 1 - f.targetIndex }))), /physical target order/);
});

test("frozen Retraction Helix rejects swapped target linkage", () => {
  const { archived, archivedResult, replay, result } = archivedFace("retraction-helix-swapped-targets.jsonl");
  const outer = step + "/what";
  const innerScope = step + "/abilities/0/ability";
  const inner = innerScope + step + "/what";
  const targets = (face: ReadFace) => block(face).facts.filter(fact => fact.fact === "target");
  const expected = [
    { fact: "target", at: outer, tok: [0, 5, 6], targetIndex: 0, scope: "", selectionId: "line:0:5", field: outer + "/selectionId" },
    { fact: "target", at: inner, tok: [0, 12, 13], targetIndex: 0, scope: innerScope, selectionId: "line:0:12", field: inner + "/selectionId" },
  ];
  assert.deepEqual(targets(replay), expected);
  for (const target of targets(replay)) {
    assert.ok(target.field);
    assert.equal(fieldValue(result.abilities[0], target.field), target.selectionId);
  }
  assert.deepEqual(targets(archived).map(({ at, tok, scope, field, selectionId }) => [at, tok, scope, field, selectionId]), [
    [outer, [0, 5, 6], innerScope, inner + "/selectionId", "line:0:5"],
    [inner, [0, 12, 13], "", outer + "/selectionId", "line:0:12"],
  ]);
  for (const [i, target] of targets(archived).entries()) {
    // The bad field does point to an AST value that agrees with the bad fact.
    // Its owner, scope and physical introduction are what make it invalid.
    assert.ok(target.field);
    assert.equal(fieldValue(archivedResult.abilities[0], target.field), target.selectionId);
    assert.notEqual(target.field, expected[i].field);
    assert.notEqual(target.scope, expected[i].scope);
    assert.notEqual(fieldValue(archivedResult.abilities[0], expected[i].field), expected[i].selectionId);
  }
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
  const first = trigger + "/events/0/of";
  const second = trigger + "/events/1/of";
  assert.equal(spelling(face, text, span(found, trigger)), "When this creature enters or leaves the battlefield");
  assert.equal(spelling(face, text, span(found, first)), "this creature enters");
  assert.equal(spelling(face, text, span(found, second)), "leaves the battlefield");
  assert.deepEqual(found.nodes.find(node => node.path === second + "/what/what"),
    { path: second + "/what/what", basis: "alias", of: first + "/what/what" });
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

const sparaText = `When this creature enters, target creature an opponent controls can't attack or block until your next turn.
{2}, Exile this card from your hand: Target land gains "{T}: Add {G}, {W}, or {U}" until this card is cast from exile. You may cast this card for as long as it remains exiled.`;

test("frozen grants reject punctuation claimed by an outer production", () => {
  const ertha = `When Ertha Jo enters, create a 1/1 red Mercenary creature token with "{T}: Target creature you control gets +1/+0 until end of turn. Activate only as a sorcery."
Whenever you activate an ability that targets a creature or player, copy that ability. You may choose new targets for the copy.`;
  const inspected = [
    [ertha, "Ertha Jo, Frontier Mentor", "Legendary Creature — Kor Advisor", 0, 31, "/effects/0"],
    [sparaText, "Spara's Adjudicators", "Creature — Cat Citizen", 1, 14, ""],
  ] as const;
  for (const [text, name, typeLine, line, index, owner] of inspected) {
    const { printed, result } = parseOracleTextWithPrintedEvidence(text, name, { typeLine });
    assert.equal(printed.status, "read");
    assert.equal(result.ok, true, name);
    const original = block(printed, line);
    const ability = result.abilities[line];
    const verify = quoteChecks(printed, result.lines.map(line => line.text).join("\n"));
    assert.deepEqual(verify(original, ability), [], name);
    const detached = structuredClone(original);
    for (const [nodeIndex, node] of detached.nodes.entries()) {
      if (node.basis !== "recorded" && node.basis !== "hull") continue;
      if (line === 0) {
        if (node.path === "/effects/0") {
          assert.equal(node.basis, "recorded");
          node.span = [[0, 4, 32]];
          node.folds = [[0, 32, 39]];
        } else if (node.path.startsWith("/effects/0/")) {
          node.span = node.span.flatMap((run): TokenRun[] => {
            const [line, start, end] = run;
            if (index < start || index >= end) return [run];
            const remaining: TokenRun[] = [];
            if (start < index) remaining.push([line, start, index]);
            if (index + 1 < end) remaining.push([line, index + 1, end]);
            return remaining;
          });
        }
      } else {
        const grant = step + "/abilities/0";
        const spans: Record<string, TokenRun> = {
          "/costs/1": [1, 2, 14], "/effects/0": [1, 15, 31], [step]: [1, 15, 23],
          [grant]: [1, 15, 23], [grant + "/ability"]: [1, 15, 22],
        };
        if (spans[node.path]) node.span = [spans[node.path]];
        if ([grant + "/ability/costs/0", step + "/what", step + "/what/filter"].includes(node.path))
          detached.nodes[nodeIndex] = { path: node.path, basis: "unlocated" };
      }
    }
    for (const f of detached.facts) {
      if (f.fact === "reminder-citation") continue;
      if (f.tok[0] === line && f.tok[1] === index && f.tok[2] === index + 1) f.at = owner;
      else if (line === 1 && f.tok[0] === 1 && [8, 9, 12].includes(f.tok[1]) && f.tok[2] === f.tok[1] + 1)
        f.at = "/costs/1";
    }
    assert.ok(verify(detached, ability).some(error => !error.startsWith("fact ")), name);
  }
});

test("frozen quote terms keep one production and reject split or unclaimed evidence", () => {
  const text = `The "legend rule" doesn't apply.`;
  const gallery = parseOracleTextWithPrintedEvidence(text, "Mirror Gallery", { typeLine: "Artifact" });
  assert.equal(gallery.printed.status, "read");
  assert.equal(gallery.result.ok, true);
  const legend = block(gallery.printed);
  const ast = gallery.result.abilities[0];
  const verifyLegend = quoteChecks(gallery.printed, gallery.result.lines[0].text);
  assert.deepEqual(verifyLegend(legend, ast), []);

  const hull = structuredClone(legend);
  const atEffect = hull.nodes.findIndex(node => node.path === "/effect");
  assert.ok(atEffect >= 0);
  hull.nodes[atEffect] = { path: "/effect", basis: "hull", span: [[0, 0, 8]], clauses: [[0, 0, 8]] };
  assert.deepEqual(verifyLegend(hull, ast), []);
  const split = structuredClone(legend);
  split.nodes[atEffect] = { path: "/effect", basis: "recorded", span: [[0, 0, 4], [0, 5, 8]], folds: [[0, 4, 5]] };
  assert.ok(verifyLegend(split, ast).some(error => error.includes("split quoted term")));
  assert.ok(verifyLegend(legend, { ...ast, effect: { static: "cast-limit" } })
    .some(error => error.startsWith("unowned quote pair")));

  const claimed = structuredClone(legend);
  claimed.nodes.push({ path: "/effect/ability", basis: "recorded", span: [[0, 2, 4]] });
  const fake = verifyLegend(claimed, { ...ast, effect: { gained: "quoted", ability: { kind: "static" } } });
  assert.ok(fake.some(error => error.startsWith("invalid quote enclosure")));
  for (const [from, to] of [["legend rule", "legend role"], ["apply", "exist"]]) {
    assert.equal(Buffer.byteLength(from), Buffer.byteLength(to));
    const replaced = text.replace(from, to);
    assert.notEqual(replaced, text);
    assert.deepEqual(gallery.printed.edits, []);
    assert.ok(quoteChecks(gallery.printed, replaced)(legend, ast).some(error => error.startsWith("unowned quote pair")));
  }

  const shelkin = parseOracleTextWithPrintedEvidence('{T}: Target creature loses all "bands with other" abilities until end of turn.',
    "Shelkin Brownie", { typeLine: "Creature — Ouphe" });
  assert.equal(shelkin.printed.status, "read");
  assert.equal(shelkin.result.ok, true);
  const term = block(shelkin.printed);
  const termAst = shelkin.result.abilities[0];
  const verifyTerm = quoteChecks(shelkin.printed, shelkin.result.lines[0].text);
  assert.deepEqual(verifyTerm(term, termAst), []);
  const cross = structuredClone(term);
  fact(cross, "exception", f => f.form === "other").tok = [0, 9, 11];
  assert.ok(verifyTerm(cross, termAst).some(error => error.includes("quote region")));
  const wrongOwner = structuredClone(term);
  fact(wrongOwner, "exception", f => f.form === "other").at = "";
  assert.ok(verifyTerm(wrongOwner, termAst).some(error => error.includes("quote region")));
  const wrongFamily = structuredClone(termAst);
  const keyword = fieldValue(wrongFamily, step + "/removal/abilities/0/keyword");
  assert.ok(keyword && typeof keyword === "object" && "keyword" in keyword);
  keyword.keyword = "landwalk";
  assert.ok(verifyTerm(term, wrongFamily).some(error => error.startsWith("unowned quote pair")));

  const spara = parseOracleTextWithPrintedEvidence(sparaText, "Spara's Adjudicators", { typeLine: "Creature — Cat Citizen" });
  assert.equal(spara.printed.status, "read");
  assert.equal(spara.result.ok, true);
  const unowned = structuredClone(block(spara.printed, 1));
  const unownedAst = structuredClone(spara.result.abilities[1]);
  const grants = fieldValue(unownedAst, step + "/abilities");
  assert.ok(Array.isArray(grants));
  grants.length = 0;
  const grant = step + "/abilities/0";
  const spans: Record<string, TokenRun[]> = {
    "": [[1, 0, 12], [1, 23, 44]], "/effects/0": [[1, 9, 12], [1, 23, 31]], [step]: [[1, 9, 12]],
  };
  unowned.nodes = unowned.nodes.filter(node => node.path !== grant && !node.path.startsWith(grant + "/"));
  for (const node of unowned.nodes) {
    const span = spans[node.path];
    if (!span) continue;
    assert.ok(node.basis === "recorded" || node.basis === "hull");
    node.span = span;
  }
  unowned.facts = unowned.facts.filter(f => f.fact === "reminder-citation" || f.tok[1] < 12 || f.tok[1] >= 23);
  const verifySpara = quoteChecks(spara.printed, spara.result.lines.map(line => line.text).join("\n"));
  assert.deepEqual(verifySpara(block(spara.printed, 1), spara.result.abilities[1]), []);
  assert.ok(verifySpara(unowned, unownedAst).some(error => error.startsWith("unowned quote pair")));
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

function punctuationOrderErrors(face: ReadFace, normalized: string, found: ReadBlock): string[] {
  const normalizedBytes = Buffer.from(normalized);
  const errors: string[] = [];
  for (let lineIndex = found.lines[0]; lineIndex < found.lines[1]; lineIndex++) {
    const line = face.lines[lineIndex];
    if (line.status !== "lexed") continue;
    const text = normalizedBytes.toString("utf8", ...line.n);
    const order = new Map(lex(text, line.sourceId).map(token => {
      assert.ok(token.provenance);
      return [line.n[0] + Buffer.byteLength(text.slice(0, token.provenance.start)), token.provenance.index];
    }));
    const moved = new Map<number, number>();
    for (const fact of found.facts) {
      if (fact.fact !== "punct" || fact.tok[0] !== lineIndex || !fact.moved) continue;
      moved.set(fact.tok[1], (moved.get(fact.tok[1]) ?? 0) + 1);
    }
    for (const [physical, token] of line.tokens.entries()) {
      const grammar = order.get(token.n[0]);
      if (grammar !== token.grammarIndex) errors.push(`grammar index at ${lineIndex}:${physical}`);
      if ((moved.get(physical) ?? 0) !== Number(grammar !== physical)) errors.push(`move flag at ${lineIndex}:${physical}`);
    }
  }
  return errors;
}

test("quote settling preserves physical punctuation order and failed blocks keep byte diagnostics", () => {
  const text = 'Equipped creature has "{T}, Unattach Leonin Bola: Tap target creature."';
  const { result, printed: face } = parseOracleTextWithPrintedEvidence(text, "Leonin Bola", { typeLine: "Artifact — Equipment" });
  assert.equal(face.status, "read");
  const found = block(face);
  const normalized = result.lines[0].text;
  const punctuation = found.facts.filter(fact => fact.fact === "punct").filter(fact => fact.moved);
  assert.deepEqual(punctuation.map(fact => spelling(face, text, fact.tok)), [".", '"']);
  const line = face.lines[0];
  assert.equal(line.status, "lexed");
  for (const fact of punctuation) assert.notEqual(line.tokens[fact.tok[1]].grammarIndex, fact.tok[1]);
  assert.deepEqual(punctuationOrderErrors(face, normalized, found), []);

  const wrongOrder = structuredClone(face);
  const changed = wrongOrder.lines[0];
  assert.equal(changed.status, "lexed");
  changed.tokens[1].grammarIndex = 2;
  assert.deepEqual(punctuationOrderErrors(wrongOrder, normalized, block(wrongOrder)), ["grammar index at 0:1"]);
  const missing = structuredClone(found);
  missing.facts = missing.facts.filter(fact => fact.fact !== "punct" || !fact.moved);
  assert.deepEqual(punctuationOrderErrors(face, normalized, missing),
    punctuation.map(fact => `move flag at 0:${fact.tok[1]}`));
  const duplicate = structuredClone(found);
  duplicate.facts.push(punctuation[0]);
  assert.deepEqual(punctuationOrderErrors(face, normalized, duplicate), [`move flag at 0:${punctuation[0].tok[1]}`]);
  const invented = structuredClone(found);
  const still = fact(invented, "punct", f => !f.moved);
  still.moved = true;
  assert.deepEqual(punctuationOrderErrors(face, normalized, invented), [`move flag at 0:${still.tok[1]}`]);

  const failed = read("Draw a card.\n@", "Test", "Sorcery").blocks[1];
  assert.equal(failed.status, "failed");
  assert.deepEqual(failed.n, [13, 14]);
  assert.equal(failed.at, 13);
  assert.equal(failed.location, "lex-error");
});

test("frozen Kiora keeps a period before its closing quote and rejects outer ownership", () => {
  const { archived, archivedResult, replay, result } = archivedFace("kiora-quoted-period.jsonl");
  const inner = step + "/abilities/0/ability/effects/0";
  const normalized = result.lines.map(line => line.text).join("\n");
  const frozen = block(archived, 2);
  assert.deepEqual(block(replay, 2), frozen);
  assert.deepEqual(JSON.parse(JSON.stringify(result.abilities[2])), archivedResult.abilities[2]);
  assert.deepEqual(punctuationOrderErrors(replay, normalized, frozen), []);
  const verify = quoteChecks(replay, normalized);
  assert.deepEqual(verify(frozen, result.abilities[2]), []);
  const f = fact(frozen, "punct", f => f.tok[0] === 2 && f.tok[1] === 23 && f.tok[2] === 24);
  assert.equal(f.at, inner);
  const line = replay.lines[2];
  assert.equal(line.status, "lexed");
  assert.equal(line.tokens[23].grammarIndex, 23);
  assert.equal(line.tokens[24].grammarIndex, 24);
  f.at = "/effects/0";
  assert.ok(verify(frozen, result.abilities[2]).some(error => error.includes("quote region")));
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

test("a sentence about a destruction or a countered spell belongs to that action", () => {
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
  const exile = "If that spell is countered this way, exile it instead of putting it into its owner's graveyard.";
  const dissipate = read("Counter target spell. " + exile, "Dissipate", "Instant");
  assert.deepEqual(folds(dissipate, "Counter target spell. " + exile, block(dissipate), step), [exile]);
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

test("records listed permanent types and the per-player pool (Cataclysmic Gearhulk, Cataclysm, Tragic Arrogance)", () => {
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
    trigger.replace("the nonland permanents they control", "the nonland permanents you control"),
    trigger.replace("then sacrifices the rest", "then sacrifices one of them"),
  ]) {
    assert.equal(parseOracleText(near, "Witness", { typeLine }).ok, false, near);
  }
  // The types may follow the pool, and "for each player, you choose" keeps
  // its "Then ... all other" sacrifice as the next sentence.
  const cataclysm = "Each player chooses from among the permanents they control an artifact, a creature, an enchantment, and a land, then sacrifices the rest.";
  const listed = read(cataclysm, "Cataclysm", "Sorcery");
  assert.equal(spelling(listed, cataclysm, span(block(listed), `${choice}/perPermanentType`)),
    "an artifact, a creature, an enchantment, and a land");
  assertLocated(listed);
  const tragic = "For each player, you choose from among the permanents that player controls an artifact, a creature, an enchantment, and a planeswalker. Then each player sacrifices all other nonland permanents they control.";
  const each = read(tragic, "Tragic Arrogance", "Sorcery");
  assert.equal(spelling(each, tragic, span(block(each), `${choice}/what/filter`)),
    "permanents that player controls");
  assert.equal(spelling(each, tragic, span(block(each), "/effects/1/steps/0/what")),
    "all other nonland permanents they control");
  assertLocated(each);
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
