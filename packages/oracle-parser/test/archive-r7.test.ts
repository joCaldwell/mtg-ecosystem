import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, type TestContext } from "node:test";
import { fileURLToPath } from "node:url";
import { prepareArchive } from "../../../scripts/archive-parser.ts";
import { serializeR7Row, verifyR7Archive } from "../../../scripts/archive-r7.ts";
import { sha256 } from "../../../scripts/validate-parser.ts";
import { paperEvidenceFixture } from "./paper-evidence-fixture.ts";

const fixture = (name: string) => fileURLToPath(new URL(`./fixtures/archive-r7/${name}.jsonl`, import.meta.url));
const baseline = readFileSync(fixture("baseline"), "utf8").trimEnd().split("\n");
const candidate = readFileSync(fixture("candidate"), "utf8").trimEnd().split("\n");
const prior = JSON.parse(baseline[0]);
const rules = { edition: prior.rules.edition, sha256: prior.rules.sha256 };
const jsonl = (lines: string[]) => lines.join("\n") + "\n";
const pin = {
  cut: "r7" as const,
  fileSha256: sha256(jsonl(baseline)),
  manifestSha256: sha256(baseline[0]),
};
const predecessor = { file: fixture("baseline"), name: "baseline.jsonl",
  bytes: Buffer.byteLength(jsonl(baseline)), baseline: pin };
const verify = (file: string, old = predecessor) => verifyR7Archive(file, rules, old.baseline, old);
const replaceLine = (index: number, replacement: string) => jsonl(candidate.map((line, i) => i === index ? replacement : line));
const printedStart = candidate[1].indexOf(',"printed":');
const printedHashStart = candidate[1].lastIndexOf(',"printedSha256":');
const printedField = candidate[1].slice(printedStart, printedHashStart);
const printedHashField = candidate[1].slice(printedHashStart, -1);

async function temporary(t: TestContext) {
  const directory = await mkdtemp(join(tmpdir(), "oracle-archive-r7-test-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  return directory;
}

test("R7 golden archive preserves exact source and witness bytes", async t => {
  const cacheFile = join(await temporary(t), "source.json");
  await writeFile(cacheFile, JSON.stringify(baseline.slice(1).map(line => JSON.parse(line).source)));
  const archive = prepareArchive({
    cacheFile, paperEvidence: paperEvidenceFixture(),
    fingerprint: () => ({ revision: "fixture", sourceSha256: "a".repeat(64) }),
  });
  const output = Array.from(archive.records(), ({ record, printed }) => serializeR7Row(record, printed).line);
  assert.equal(Buffer.concat(output).toString("utf8"), jsonl(candidate.slice(1)));
  const oldHeader = JSON.parse(baseline[0]);
  for (const key of ["corpus", "paperEvidence", "scope", "inputRecords", "excluded", "cardsChecked", "cardsOk",
    "linesChecked", "linesOk"] as const) assert.deepEqual(archive.manifest[key], oldHeader[key], key);

  const result = await verify(fixture("candidate"));
  assert.equal(result.fileSha256, "408ec4fa5be87e4bf1c8ce46f1176d2d622c58e688b54ffb53b93be7df7aa0c5");
  assert.equal(result.manifest.printed.recordsSha256, "d7db7f8952512833977ea89656a679d24bc4600e15b939ca54bf3d4eab6b47f3");
  assert.equal(result.bytes, 4895);
  assert.equal(result.lines, 4);
  assert.equal(result.rows, 3);
  assert.deepEqual(result.largestLine, { bytes: Buffer.byteLength(candidate[0]) + 1, line: 1, sourceIndex: null, name: null });
  assert.deepEqual(result.manifest.printedSummary.faces, { read: 2, "missing-oracle-text": 2, unmappable: 0 });
});

test("D0 rejects the first row outside the frozen transition", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const variants: [string, string, RegExp][] = [
    ["reordered row", jsonl([candidate[0], candidate[2], candidate[1], candidate[3]]), /D0 line 2: source order/],
    ["modified exclusion", jsonl(candidate.map((line, i) => i === 2 ? line.replace("layout:token", "new-reason") : line)),
      /D0 line 3: excluded row differs/],
    ["extra appended field", jsonl(candidate.map((line, i) => i === 1 ? line.slice(0, -1) + ',"extra":null}' : line)),
      /D0 line 2: expected exactly printed and printedSha256/],
    ["missing printed hash", replaceLine(1, candidate[1].slice(0, printedHashStart) + "}"),
      /D0 line 2: expected exactly printed and printedSha256/],
    ["missing printed value", replaceLine(1, candidate[1].slice(0, printedStart) + printedHashField + "}"),
      /D0 line 2: expected exactly printed and printedSha256/],
    ["reversed suffix fields", replaceLine(1, candidate[1].slice(0, printedStart) + printedHashField + printedField + "}"),
      /D0 line 2: expected exactly printed and printedSha256/],
    ["modified legacy prefix", jsonl(candidate.map((line, i) => i === 1 ? line.replace("Élan", "Elan") : line)),
      /D0 line 2: source hash mismatch/],
    ["record whitespace", replaceLine(1, candidate[1].replace('"source":{', '"source":{ ')),
      /D0 line 2: record prefix is not compact canonical JSON/],
    ["source key order", replaceLine(1, candidate[1].replace('"id":"a","oracle_id":"a"', '"oracle_id":"a","id":"a"')),
      /D0 line 2: source hash mismatch/],
    ["modified printed preimage", jsonl(candidate.map((line, i) => i === 3 ? line.replace('"field":"null"', '"field":"absent"') : line)),
      /D0 line 4: printed hash mismatch/],
    ["truncated archive", jsonl(candidate.slice(0, -1)), /D0 line 4: archive row count differs from the pin/],
    ["extra row", jsonl([...candidate, candidate.at(-1)!]), /D0 line 5: candidate has a row beyond the pinned predecessor/],
    ["missing LF", candidate.join("\n"), /line 4: missing LF terminator/],
    ["wrong predecessor", replaceLine(0, candidate[0].replace(pin.fileSha256, "9".repeat(64))),
      /D0 line 1: R7 header baseline differs from the pinned predecessor/],
  ];
  for (const [description, data, error] of variants) {
    assert.notEqual(data, jsonl(candidate), description);
    await writeFile(file, data);
    await assert.rejects(verify(file), error, description);
  }
});

test("D0 requires the exact schema-5 header fields and writer order", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const header = JSON.parse(candidate[0]);
  const { cut, ...withoutCut } = header;
  const { recordsSha256, ...printed } = header.printed;
  const { read, ...otherFaceCounts } = header.printedSummary.faces;
  const variants: [string, object][] = [
    ["cut first", { cut, ...withoutCut }],
    ["extra printed revision", { ...header, printed: { ...header.printed, revision: "extra" } }],
    ["extra baseline timestamp", { ...header, baseline: { ...header.baseline, timestamp: "extra" } }],
    ["extra name catalog field", { ...header, nameCatalog: { ...header.nameCatalog, extra: 0 } }],
    ["reordered printed fields", { ...header, printed: { recordsSha256, ...printed } }],
    ["missing summary count", { ...header, printedSummary: { ...header.printedSummary, faces: otherFaceCounts } }],
    ["reordered summary counts", { ...header, printedSummary: { ...header.printedSummary, faces: { ...otherFaceCounts, read } } }],
    ["extra summary count", { ...header, printedSummary: {
      ...header.printedSummary, faces: { ...header.printedSummary.faces, extra: 0 },
    } }],
  ];
  for (const [description, value] of variants) {
    const line = JSON.stringify(value);
    assert.notEqual(line, candidate[0], description);
    await writeFile(file, replaceLine(0, line));
    await assert.rejects(verify(file), /D0 line 1: (?:.*header.*fields|Invalid R7 predecessor tuple)/, description);
  }
});

test("D0 rejects an incorrect ordered printed digest", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const header = JSON.parse(candidate[0]);
  header.printed.recordsSha256 = "0".repeat(64);
  await writeFile(file, replaceLine(0, JSON.stringify(header)));
  await assert.rejects(verify(file), /D0 line 1: ordered printed digest/);
});

test("D0 lists an evidence-only change with a valid preimage outside the witness set", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const row = JSON.parse(candidate[3]);
  row.printed.faces[1].field = "null";
  row.printedSha256 = sha256(JSON.stringify(row.printed));
  const rows = [...candidate.slice(1, 3), JSON.stringify(row)];
  const header = JSON.parse(candidate[0]);
  header.printed.recordsSha256 = sha256(rows.map(line => {
    const record = JSON.parse(line);
    return `${record.sourceIndex}\t${record.oracleIdentity}\t${record.printedSha256 ?? "excluded"}\n`;
  }).join(""));
  await writeFile(file, jsonl([JSON.stringify(header), ...rows]));
  assert.deepEqual((await verify(file)).changedRows, [{ sourceIndex: row.sourceIndex, oracleIdentity: row.oracleIdentity,
    name: row.source.name, before: row.status, after: row.status, change: "parse" }]);
});

test("D0 requires compact printed bytes in writer order even when both hashes agree", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const printed = printedField.slice(',"printed":'.length);
  const variants: [string, string, RegExp][] = [
    ["whitespace", "{ " + printed.slice(1), /D0 line 2: printed value is not compact canonical JSON/],
    ["reordered envelope", printed.replace(
      '"artifactKind":"oracle-printed-evidence","schemaVersion":1', '"schemaVersion":1,"artifactKind":"oracle-printed-evidence"'),
      /D0 line 2: printed field order differs from the writer/],
    ["reordered token", printed.replace('"t":"word","grammarIndex":0', '"grammarIndex":0,"t":"word"'),
      /D0 line 2: printed field order differs from the writer/],
  ];
  for (const [description, edited, error] of variants) {
    assert.notEqual(edited, printed, description);
    assert.deepEqual(JSON.parse(edited), JSON.parse(printed), description);
    const firstRow = candidate[1].slice(0, printedStart) + `,"printed":${edited},"printedSha256":"${sha256(edited)}"}`;
    const rows = [firstRow, ...candidate.slice(2)];
    const header = JSON.parse(candidate[0]);
    header.printed.recordsSha256 = sha256(rows.map(line => {
      const { sourceIndex, oracleIdentity, printedSha256 } = JSON.parse(line);
      return `${sourceIndex}\t${oracleIdentity}\t${printedSha256 ?? "excluded"}\n`;
    }).join(""));
    await writeFile(file, jsonl([JSON.stringify(header), ...rows]));
    await assert.rejects(verify(file), error, description);
  }
});

test("D0 checks source and AST hash preimages even when the prefixes agree", async t => {
  const directory = await temporary(t);
  const oldFile = join(directory, "baseline.jsonl");
  const newFile = join(directory, "candidate.jsonl");
  const variants = [
    ["source", '"oracle_text":"Flying"', '"oracle_text":"Lifelink"'],
    ["AST", '"keyword":"flying"', '"keyword":"lifelink"'],
  ];
  for (const [section, from, to] of variants) {
    const mutate = (line: string) => line.replaceAll(from, to);
    assert.notEqual(mutate(baseline[1]), baseline[1], section);
    const oldBytes = jsonl([baseline[0], mutate(baseline[1]), ...baseline.slice(2)]);
    const brokenPin = { ...pin, fileSha256: sha256(oldBytes) };
    const newBytes = jsonl([candidate[0].replace(pin.fileSha256, brokenPin.fileSha256), mutate(candidate[1]), ...candidate.slice(2)]);
    await writeFile(oldFile, oldBytes);
    await writeFile(newFile, newBytes);
    await assert.rejects(verify(newFile, { ...predecessor, file: oldFile, bytes: Buffer.byteLength(oldBytes), baseline: brokenPin }),
      { message: `D0 line 2: ${section} hash mismatch (SHA-256 preimage)` });
  }
});

test("D0 checks the predecessor file length and both pinned digests", async t => {
  const file = join(await temporary(t), "baseline.jsonl");
  await writeFile(file, jsonl([baseline[0], baseline[1].replace('"printedSha256":"', '"printedSha256":"0'), ...baseline.slice(2)]));
  await assert.rejects(verify(fixture("candidate"), { ...predecessor, file }), /predecessor file bytes differ from the pin/);
  await assert.rejects(verify(fixture("candidate"), { ...predecessor, baseline: { ...pin, manifestSha256: "0".repeat(64) } }),
    /predecessor header hash differs from the pin/);
  await assert.rejects(verify(fixture("candidate"), { ...predecessor, bytes: predecessor.bytes + 1 }),
    /predecessor file bytes differ from the pin/);
});

test("a cut lists each changed row and header field and recounts its header", async t => {
  const file = join(await temporary(t), "candidate.jsonl");
  const printedSuffix = candidate[1].slice(printedStart);
  const original = JSON.parse(candidate[1].slice(0, printedStart) + "}");
  const legacy = { ...original };
  delete legacy.astSha256;
  legacy.status = "unsupported";
  legacy.faces[0].result = { ok: false, lines: [{ ok: false, text: "Flying", error: "fixture rejection" }] };
  const changedRow = JSON.stringify(legacy).slice(0, -1) + printedSuffix;
  const rows = [changedRow, ...candidate.slice(2)];
  const header = JSON.parse(candidate[0]);
  const recounted = { ...header, cardsOk: 0, linesOk: 0 };
  await writeFile(file, jsonl([JSON.stringify(recounted), ...rows]));
  const result = await verify(file);
  assert.deepEqual(result.changedRows, [{ sourceIndex: 0, oracleIdentity: legacy.oracleIdentity, name: "Élan",
    before: "parsed", after: "unsupported", change: "parse" }]);
  assert.deepEqual((await verify(fixture("candidate"))).changedRows, []);
  const newRules = { edition: "2099-01-01", sha256: "f".repeat(64) };
  await writeFile(file, jsonl([JSON.stringify({ ...header, rules: { ...header.rules, ...newRules } }), ...candidate.slice(1)]));
  assert.deepEqual((await verifyR7Archive(file, newRules, pin, predecessor)).headerChanges,
    [{ field: "rules", before: rules, after: newRules }]);
  const changedSource = JSON.parse(changedRow);
  changedSource.source.name = "Elan";
  changedSource.sourceSha256 = sha256(JSON.stringify(changedSource.source));
  const negatives: [string, string, RegExp][] = [
    ["predecessor counts kept", jsonl([candidate[0], ...rows]), /D0 line 1: grammar-cut header differs/],
    ["binder key", jsonl([JSON.stringify(recounted), changedRow.replace(',"printed":', ',"binding":null,"printed":'), ...rows.slice(1)]),
      /D0 line 2: changed row fields/],
    ["changed source", jsonl([JSON.stringify(recounted), JSON.stringify(changedSource), ...rows.slice(1)]),
      /D0 line 2: changed row has a different source than the pinned predecessor/],
    ["changed exclusion", jsonl([JSON.stringify(recounted), rows[0], rows[1].replace("layout:token", "new-reason"), rows[2]]),
      /D0 line 3: excluded row differs/],
  ];
  for (const [description, data, error] of negatives) {
    await writeFile(file, data);
    await assert.rejects(verify(file), error, description);
  }
});
