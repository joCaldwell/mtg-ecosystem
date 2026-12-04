import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText, type ParseCardResult } from "../src/index.ts";

it("parses the frozen Omnath trigger with its mana and hand outcomes", () => {
  const fixture = new URL("./fixtures/ramos/26445dc7-8363-4205-aee8-1cafeb4ba4c0.json", import.meta.url);
  const { source, status, sourceSha256, faces } = JSON.parse(readFileSync(fixture, "utf8")) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string };
    status: string;
    sourceSha256: string;
    faces: { result: ParseCardResult }[];
  };
  assert.equal(status, "unsupported");
  assert.equal(createHash("sha256").update(JSON.stringify(source)).digest("hex"), sourceSha256);
  const [replacement, trigger] = faces[0].result.lines;
  assert.ok(replacement.ok && !trigger.ok);

  const parse = (text: string, name = source.name) => parseOracleText(text, name, {
    typeLine: source.type_line ?? undefined, layout: source.layout, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.ok(result.ok, JSON.stringify(result.lines));
  const three = { amount: "fixed", value: 3 };
  const step = {
    effect: "look-top-may-reveal-for-mana", who: { player: "you" }, library: { zone: "library", owner: "your" },
    revealIf: { op: "ge", value: three }, mana: three, to: { zone: "hand", owner: "your" },
  };
  const expectedTrigger = { kind: "triggered", abilityWord: undefined,
    trigger: { trigger: "phase", phase: "precombat-main", whose: "your" },
    condition: undefined, effects: [{ steps: [step] }] };
  assert.equal(result.abilities.length, 2);
  assert.equal(JSON.stringify(result.abilities[0]), JSON.stringify(replacement.ability));
  assert.deepEqual(result.abilities[1], expectedTrigger);
  const variant = parse(source.oracle_text.replace("first main phase", "precombat main phase")
    .replace("add three mana", "add two mana"), "Another Card");
  assert.ok(variant.ok);
  assert.deepEqual(variant.abilities[1], { ...expectedTrigger,
    effects: [{ steps: [{ ...step, mana: { amount: "fixed", value: 2 } }] }] });
  for (const [original, mutation] of [
    ["You may reveal", "You must reveal"],
    ["colored mana symbols", "different colors of mana symbols"],
    ["of its colors", "of any colors"],
    ["If you don't reveal it, put it into your hand.", "If you don't reveal it, exile it."],
    ["If you don't reveal it, put it into your hand.", ""],
  ]) {
    const mutated = source.oracle_text.replace(original, mutation);
    assert.notEqual(mutated, source.oracle_text, original);
    assert.equal(parse(mutated).ok, false, mutation);
  }
});
