import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText } from "../src/index.ts";

it("preserves the frozen Mosswort Bridge AST", () => {
  const fixture = new URL("./fixtures/ramos/7cb9e29f-835f-4155-a2a5-4b778866c773.json", import.meta.url);
  const bytes = readFileSync(fixture);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), "4aa052ccabe42cbb7088633b898dd00c99ab9fbb7a267120d5bee93e1de04a06");
  const { source, faces } = JSON.parse(bytes.toString()) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string };
    faces: { result: ReturnType<typeof parseOracleText> }[];
  };
  const parse = (text: string, name = source.name) => parseOracleText(text, name, {
    typeLine: source.type_line ?? undefined, layout: source.layout, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.ok(result.ok);
  // All four serialized abilities, including the separate tapped entry, mana
  // ability, activation costs and final instruction, retain the historical AST.
  assert.ok(faces[0].result.ok);
  assert.deepEqual(JSON.parse(JSON.stringify(result.abilities)), faces[0].result.abilities);
});
