import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText } from "../src/index.ts";

it("preserves all five printed Unite modes", () => {
  const fixture = new URL("./fixtures/ramos/164651c5-b831-4070-8491-16d30ac8395b.json", import.meta.url);
  const { source, faces } = JSON.parse(readFileSync(fixture, "utf8")) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string };
    faces: { result: ReturnType<typeof parseOracleText> }[];
  };
  const parse = (text: string) => parseOracleText(text, source.name, {
    layout: source.layout, typeLine: source.type_line ?? undefined, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.ok(result.ok);
  const expected = faces[0].result;
  assert.ok(expected.ok);
  assert.deepEqual(JSON.parse(JSON.stringify(result.abilities)), expected.abilities);
  assert.equal(parse(source.oracle_text.replace("or enchantment.", "or enchantment plus nonsense.")).ok, false);
});
