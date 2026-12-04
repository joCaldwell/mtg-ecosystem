import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createReadStream, readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { printedIdentity } from "../../../../scripts/generate-rust-ast.ts";

const archive = process.argv[2];
assert.ok(archive, "a frozen R7 archive is required");
const registry = JSON.parse(readFileSync(new URL(
  "../../../game-engine/tests/fixtures/accepted-archives.json", import.meta.url,
), "utf8"));
const registered = registry.at(-1);
const hash = createHash("sha256");
for await (const chunk of createReadStream(archive)) hash.update(chunk);
assert.equal(hash.digest("hex"), registered.file_sha256);

const witnesses = new Set(["Boseiju, Who Shelters All", "Delighted Halfling", "Junk Diver",
  "Terastodon", "Secret Rendezvous", "Wedgelight Rammer"]);

async function output(value: unknown) {
  if (!process.stdout.write(JSON.stringify(value) + "\n")) await once(process.stdout, "drain");
}

// Send the exact TypeScript-produced evidence values from the locked cut.
const identity = printedIdentity();
await output(identity);
const lines = createInterface({ input: createReadStream(archive), crlfDelay: Infinity });
for await (const line of lines) {
  const row = JSON.parse(line);
  if (row.recordType === "manifest") {
    assert.equal(row.cut, "r7");
    assert.equal(createHash("sha256").update(line).digest("hex"), registered.manifest_sha256);
    assert.deepEqual(row.printed, { ...identity, recordsSha256: row.printed.recordsSha256 });
    continue;
  }
  if (row.status === "excluded" || (row.sourceIndex % 127 !== 0 && !witnesses.has(row.source.name))) continue;
  assert.equal(createHash("sha256").update(JSON.stringify(row.printed)).digest("hex"), row.printedSha256);
  await output({ sourceIndex: row.sourceIndex, name: row.source.name, printed: row.printed });
}
