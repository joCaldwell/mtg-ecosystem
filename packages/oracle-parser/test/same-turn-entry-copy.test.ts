import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { parseOracleText } from "../src/index.ts";

it("parses the frozen Sakashima's Protege entry copy alongside Flash and Cascade", () => {
  const fixture = new URL("./fixtures/ramos/cf127842-5fb1-44df-8d91-8cc0f48c559a.json", import.meta.url);
  const { source, sourceSha256, astSha256 } = JSON.parse(readFileSync(fixture, "utf8")) as {
    source: { name: string; layout: string; type_line?: string | null; oracle_text: string }; sourceSha256: string; astSha256: string;
  };
  const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
  const parse = (text: string, name = source.name) => parseOracleText(text, name, {
    typeLine: source.type_line ?? undefined, layout: source.layout, includeSourceProvenance: true,
  });
  const result = parse(source.oracle_text);
  assert.equal(digest(source), sourceSha256);
  assert.ok(result.ok, JSON.stringify(result.lines));
  assert.equal(digest([result.abilities]), astSha256);
  for (const [original, mutation] of [
    ["any permanent", "any creature"],
    ["permanent that entered", "permanent you control that entered"],
    ["You may have this creature enter", "This creature enters"],
    ["enter as a copy", "enter tapped as a copy"],
    ["entered this turn.", "entered this turn until end of turn."],
    ["entered this turn.", "entered this turn, except it isn't legendary."],
  ]) {
    const text = source.oracle_text.replace(original, mutation);
    assert.notEqual(text, source.oracle_text);
    const changed = parse(text);
    assert.ok(changed.ok, JSON.stringify(changed.lines));
  }
  for (const [original, mutation] of [
    ["any permanent", "target permanent"],
    ["entered this turn", "entered last turn"],
    ["You may have this creature enter as", "When this creature enters, you may have it become"],
    ["entered this turn.", "entered this turn. You may choose new targets for the copy."],
  ]) {
    const text = source.oracle_text.replace(original, mutation);
    assert.notEqual(text, source.oracle_text);
    assert.equal(parse(text).ok, false, mutation);
  }
});
