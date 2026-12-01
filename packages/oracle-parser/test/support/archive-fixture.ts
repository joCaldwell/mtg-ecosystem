import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { prepareArchive } from "../../../../scripts/archive-parser.ts";
import { writeR7Candidate } from "../../../../scripts/archive-r7.ts";
import { printedIdentity } from "../../../../scripts/generate-rust-ast.ts";
import { sha256 } from "../../../../scripts/validate-parser.ts";

export async function archiveFixture(directory: string, archive: Parameters<typeof prepareArchive>[0]) {
  const prepared = prepareArchive(archive);
  const rulesFile = join(directory, "rules.txt");
  const rules = "Synthetic rules input for archive publication tests\n";
  await writeFile(rulesFile, rules);
  const records = Array.from(prepared.records());
  const { manifest } = prepared;
  const pins = { oracle: { ...manifest.corpus, path: manifest.corpus.snapshotFile },
    paperEvidence: { ...manifest.paperEvidence, path: manifest.paperEvidence.snapshotFile },
    rules: { edition: manifest.rules.edition, sha256: sha256(rules) } };
  const file = join(directory, "prior", "baseline.jsonl");
  const prior = await writeR7Candidate({
    output: file, rulesFile, archive,
    mode: {
      baseline: { cut: "r7", manifestSha256: "1".repeat(64), fileSha256: "2".repeat(64) },
      expect: { sourceSha256: manifest.parser.sourceSha256, generatorSha256: printedIdentity().generatorSha256 },
    },
  }, pins);
  const predecessor = {
    file, name: "baseline.jsonl", bytes: prior.sizes.bytes,
    baseline: { cut: "r7" as const, manifestSha256: prior.registryEntry.manifest_sha256,
      fileSha256: prior.registryEntry.file_sha256 },
  };
  return { manifest, records: records.map(entry => entry.record), pins, predecessor,
    options: { mode: { predecessor }, rulesFile, archive, output: join(directory, "archive.jsonl") } };
}
