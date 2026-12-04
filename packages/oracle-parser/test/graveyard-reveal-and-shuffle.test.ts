import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText } from "../src/index.ts";

it("preserves the frozen protection and graveyard replacement AST", () => {
  const fixture = new URL("./fixtures/ramos/2d7e00b6-12f0-4b03-82a6-50e3d1b5395e.json", import.meta.url);
  const { source, sourceSha256, astSha256 } = JSON.parse(readFileSync(fixture, "utf8")) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string }; sourceSha256: string; astSha256: string;
  };
  const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
  assert.equal(digest(source), sourceSha256);
  const parse = (text: string, name = source.name) => parseOracleText(text, name, {
    typeLine: source.type_line ?? undefined, layout: source.layout, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.ok(result.ok, JSON.stringify(result.lines));
  assert.equal(digest([result.abilities]), astSha256);

  for (const changedText of [
    source.oracle_text.replace("Protection from everything", "Protection from red"),
    source.oracle_text.replace("from anywhere", "from the battlefield"),
    source.oracle_text.replace("its owner's library", "your library"),
    source.oracle_text.replace(`reveal ${source.name} and shuffle it`, `shuffle ${source.name}`),
    `${source.oracle_text}\nTrample`,
  ]) {
    assert.notEqual(changedText, source.oracle_text);
    const changed = parse(changedText);
    assert.ok(changed.ok, JSON.stringify(changed.lines));
  }
});
