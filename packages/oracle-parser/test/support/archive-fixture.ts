import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { prepareArchive } from "../../../../scripts/archive-parser.ts";
import { serializeR7Row } from "../../../../scripts/archive-r7.ts";
import { sha256 } from "../../../../scripts/validate-parser.ts";

export async function archiveFixture(directory: string, archive: Parameters<typeof prepareArchive>[0]) {
  const prepared = prepareArchive(archive);
  const rulesFile = join(directory, "rules.txt");
  const rules = "Synthetic rules input for archive publication tests\n";
  await writeFile(rulesFile, rules);
  const records = Array.from(prepared.records());
  const { manifest } = prepared;
  const rulesPin = { edition: manifest.rules.edition, sha256: sha256(rules) };
  const header = JSON.stringify({
    ...manifest, schemaVersion: 5, cut: "r6", rules: { ...manifest.rules, sha256: rulesPin.sha256 },
  });
  const rows = records.map(({ record, printed }) => {
    if (record.status === "excluded") return serializeR7Row(record).line;
    // D0 treats the historical binder fields as opaque. The golden archive
    // test covers their exact removal from a previously generated R6 cut.
    const legacy = { ...record, binding: {}, bindingSha256: sha256("{}"), resolution: {}, resolutionSha256: sha256("{}") };
    return serializeR7Row(legacy, printed).line;
  });
  const bytes = Buffer.concat([Buffer.from(header + "\n"), ...rows]);
  const baseline = join(directory, "baseline.jsonl");
  await writeFile(baseline, bytes);
  const pins = {
    oracle: manifest.corpus, paperEvidence: manifest.paperEvidence, rules: rulesPin,
    archive: { file: "baseline.jsonl", bytes: bytes.length, sha256: sha256(bytes), headerSha256: sha256(header) },
  };
  return { manifest, records: records.map(entry => entry.record), pins,
    options: { baseline, rulesFile, archive, output: join(directory, "archive.jsonl") } };
}
