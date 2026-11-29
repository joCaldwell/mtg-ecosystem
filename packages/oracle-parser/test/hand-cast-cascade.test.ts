import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText } from "../src/index.ts";

it("parses Yidris's trigger granting cascade to later hand casts", () => {
  // Physical archive row 23979 (source index 23977).
  const fixture = new URL("./fixtures/ramos/9efe8aff-9a7d-4397-b5fd-c1a0fad7c15f.json", import.meta.url);
  const { source } = JSON.parse(readFileSync(fixture, "utf8")) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string };
  };
  const parse = (text: string) => parseOracleText(text, source.name, {
    typeLine: source.type_line ?? undefined, layout: source.layout, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.ok(result.ok, JSON.stringify(result.lines));
  assert.deepEqual(result.abilities, [
    { kind: "keywords", keywords: [{ keyword: "trample" }] },
    { kind: "triggered", trigger: { trigger: "deals-damage", what: { ref: "self" }, combat: true, to: "any" },
      effects: [{ steps: [{ effect: "grant-cast-keyword", timing: "as-cast", caster: { player: "you" },
        from: { zone: "hand", owner: "your" }, what: { recipient: "they" },
        duration: { duration: "this-turn" }, keyword: "cascade" }] }] },
  ]);
  for (const [original, mutation] of [
    ["as you cast", "after you cast"],
    ["to a player", "to a creature"],
    ["from your hand", "from your graveyard"],
  ]) {
    assert.ok(source.oracle_text.includes(original));
    assert.equal(parse(source.oracle_text.replace(original, mutation)).ok, false, mutation);
  }
});
