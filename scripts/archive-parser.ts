// A reproducible, nonexecutable archive of parser results and complete source
// records. This is deliberately separate from semantic lowering / Card IR.
import fs from "node:fs";
import { link, open, rm } from "node:fs/promises";
import path from "node:path";
import { createHash, randomUUID } from "node:crypto";
import { fileURLToPath, pathToFileURL } from "node:url";
import { buildCardNameCatalog } from "../packages/oracle-parser/src/card-names.ts";
import { parseOracleTextWithPrintedEvidence } from "../packages/oracle-parser/src/printed/evidence.ts";
import type { PrintedCard, PrintedFace } from "../packages/oracle-parser/src/printed/schema.ts";
import type { ParseCardResult } from "../packages/oracle-parser/src/ast.ts";
import { readCards, type ScryfallCard } from "./lib/scryfall.ts";
import { SCOPE, identity, sha256, sourceIdentity } from "./validate-parser.ts";
import { loadPaperEvidence, paperExclusion, type PaperEvidence } from "./lib/paper-evidence.ts";
import { archiveBaselinePin, frozenSource, inputPath } from "./lib/inputs.ts";

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const CANDIDATE_OUTPUT = path.join(ROOT, "generated/oracle-ast-phase1-r7-candidate.jsonl");
type Fingerprint = ReturnType<typeof sourceIdentity>;
type Fingerprinter = () => Fingerprint;

type ArchivedFace =
  | { sourceFaceIndex: number; status: "missing-oracle-text"; name: string }
  | { sourceFaceIndex: number; status: "attempted"; result: ParseCardResult };
interface RecordSource {
  recordType: "card";
  sourceIndex: number;
  oracleIdentity: string;
  sourceSha256: string;
  /** The original object is retained intact, including fields not consumed
   * by the parser's narrow Scryfall adapter. No characteristics are projected. */
  source: ScryfallCard;
}
export type ArchiveRecord = RecordSource & (
  | { status: "excluded"; reason: string }
  | { status: "parsed"; faces: ArchivedFace[]; astSha256: string }
  | { status: "unsupported"; faces: ArchivedFace[] }
);
export interface ArchiveManifest {
  recordType: "manifest";
  artifactKind: "oracle-ast-archive";
  executable: false;
  corpus: { sha256: string; bytes: number; canonicalRecordsSha256: string; snapshotFile: string };
  paperEvidence: PaperEvidence["fingerprint"];
  parser: Fingerprint;
  rules: { edition: string; url: string };
  scope: string;
  inputRecords: number;
  excluded: Record<string, number>;
  cardsChecked: number;
  cardsOk: number;
  linesChecked: number;
  linesOk: number;
}

/** JSON.parse can produce Infinity for a number such as 1e400. JSON.stringify
 * would silently turn that into null. Reject that loss instead of archiving it. */
function requireFiniteJson(value: unknown): void {
  if (typeof value === "number" && !Number.isFinite(value)) throw new Error("Non-finite number cannot be archived losslessly");
  if (Array.isArray(value)) for (const item of value) requireFiniteJson(item);
  else if (value !== null && typeof value === "object") {
    for (const item of Object.values(value)) requireFiniteJson(item);
  }
}

export function requireSnapshot(expected: Fingerprint, fingerprint: Fingerprinter): void {
  if (JSON.stringify(fingerprint()) !== JSON.stringify(expected)) {
    throw new Error("Parser sources changed during archive generation; retry after edits finish");
  }
}

function successfulAstHash(faces: ArchivedFace[]): string {
  const abilities = faces.map(face => {
    if (face.status !== "attempted" || !face.result.ok) throw new Error("Unsupported face cannot have a complete-card AST hash");
    return face.result.abilities;
  });
  return sha256(JSON.stringify(abilities));
}

type ArchiveOptions = { cacheFile?: string; fingerprint?: Fingerprinter; paperEvidence?: PaperEvidence };

/** Stream parser results and printed evidence in source order under the paper scope. */
export function prepareArchive(options: ArchiveOptions = {}) {
  const fingerprint = options.fingerprint ?? sourceIdentity;
  const parser = fingerprint();
  const corpus = fs.readFileSync(options.cacheFile ?? frozenSource("oracle"));
  const evidence = options.paperEvidence ?? loadPaperEvidence();
  const cards = readCards(corpus);
  const cardNames = buildCardNameCatalog(cards);
  requireFiniteJson(cards);
  const sourceRecordsHash = createHash("sha256");
  const corpusSha256 = sha256(corpus);
  const manifest: ArchiveManifest = {
    recordType: "manifest", artifactKind: "oracle-ast-archive", executable: false,
    corpus: { sha256: corpusSha256, bytes: corpus.length, canonicalRecordsSha256: "", snapshotFile: `oracle-source-${corpusSha256}.json` },
    paperEvidence: evidence.fingerprint,
    parser,
    rules: { edition: "2026-09-25", url: "https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt" },
    scope: SCOPE, inputRecords: cards.length, excluded: {},
    cardsChecked: 0, cardsOk: 0, linesChecked: 0, linesOk: 0,
  };
  function* records(): Generator<{ record: ArchiveRecord; printed?: PrintedCard }> {
    const seen = new Set<string>();
    for (const [sourceIndex, source] of cards.entries()) {
      const canonicalSource = JSON.stringify(source);
      sourceRecordsHash.update(canonicalSource).update("\n");
      const oracleIdentity = identity(source);
      const base: RecordSource = {
        recordType: "card", sourceIndex, oracleIdentity, sourceSha256: sha256(canonicalSource), source,
      };
      const reason = paperExclusion(source, evidence) ?? (seen.has(oracleIdentity) ? "duplicate" : undefined);
      if (reason) {
        manifest.excluded[reason] = (manifest.excluded[reason] ?? 0) + 1;
        yield { record: { ...base, status: "excluded", reason } };
        continue;
      }
      seen.add(oracleIdentity);
      manifest.cardsChecked++;
      const printedFaces: PrintedFace[] = [];
      const faces = (source.card_faces ?? [source]).map((face, sourceFaceIndex): ArchivedFace => {
        if (face.oracle_text == null) {
          printedFaces.push({ sourceFaceIndex, status: "missing-oracle-text",
            field: Object.hasOwn(face, "oracle_text") ? "null" : "absent" });
          return { sourceFaceIndex, status: "missing-oracle-text", name: face.name };
        }
        const context = { layout: source.layout, typeLine: face.type_line ?? source.type_line ?? undefined, cardNames };
        const { result, printed } = parseOracleTextWithPrintedEvidence(face.oracle_text, face.name, context, sourceFaceIndex);
        printedFaces.push(printed);
        for (const line of result.lines) {
          manifest.linesChecked++;
          if (line.ok) manifest.linesOk++;
        }
        requireFiniteJson(result);
        return { sourceFaceIndex, status: "attempted", result };
      });
      const parsed = faces.every(face => face.status === "attempted" && face.result.ok);
      if (parsed) manifest.cardsOk++;
      const record: ArchiveRecord = parsed ? { ...base, status: "parsed", faces, astSha256: successfulAstHash(faces) }
        : { ...base, status: "unsupported", faces };
      const printed: PrintedCard = { artifactKind: "oracle-printed-evidence", schemaVersion: 1, faces: printedFaces };
      requireFiniteJson(printed);
      yield { record, printed };
    }
    manifest.corpus.canonicalRecordsSha256 = sourceRecordsHash.digest("hex");
    requireSnapshot(parser, fingerprint);
  }
  return { manifest, records, cardNames, sourceBytes: corpus, paperEvidenceBytes: evidence.bytes };
}

async function verifySourceSnapshot(snapshotFile: string, expected: { sha256: string; bytes: number }): Promise<void> {
  const hash = createHash("sha256");
  let bytes = 0;
  for await (const chunk of fs.createReadStream(snapshotFile)) {
    hash.update(chunk);
    bytes += chunk.length;
  }
  if (hash.digest("hex") !== expected.sha256 || bytes !== expected.bytes) {
    throw new Error("Raw source snapshot hash mismatch");
  }
}

export async function publishSourceSnapshot(sourceBytes: Buffer, expected: { sha256: string; bytes: number; snapshotFile: string }, directory: string): Promise<void> {
  if (sourceBytes.length !== expected.bytes || sha256(sourceBytes) !== expected.sha256) {
    throw new Error("Raw source bytes do not match the archive corpus hash");
  }
  const destination = path.join(directory, expected.snapshotFile);
  const temporary = `${destination}.${randomUUID()}.tmp`;
  try {
    const handle = await open(temporary, "wx");
    try {
      await handle.writeFile(sourceBytes);
      await handle.sync();
    } finally { await handle.close(); }
    // Hard-link publication is atomic and exclusive. An existing content-
    // addressed snapshot is verified, never overwritten (including races).
    try { await link(temporary, destination); }
    catch (error) {
      if (!(error instanceof Error) || !("code" in error) || error.code !== "EEXIST") throw error;
    }
    await verifySourceSnapshot(destination, expected);
  } finally { await rm(temporary, { force: true }); }
}

/** Call after canonical serialization is established, so these preimages
 * are exactly the ones written in the row. */
export function verifyLegacyHashes(record: ArchiveRecord): string {
  const canonicalSource = JSON.stringify(record.source);
  if (sha256(canonicalSource) !== record.sourceSha256) throw new Error("source hash mismatch (SHA-256 preimage)");
  if (record.status === "parsed" && successfulAstHash(record.faces) !== record.astSha256)
    throw new Error("AST hash mismatch (SHA-256 preimage)");
  return canonicalSource;
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const options = new Map<string, string>();
  const flags = ["--input", "--output", "--paper-evidence", "--legacy-baseline", "--rules", "--verify-candidate", "--legacy-rows",
    "--expect-source", "--expect-generator"];
  const literal = new Set(["--legacy-rows", "--expect-source", "--expect-generator"]);
  for (let i = 0; i < args.length; i += 2) {
    const [flag, value] = [args[i], args[i + 1]];
    if (!flags.includes(flag) || !value || value.startsWith("--") || options.has(flag))
      throw new Error(`Usage: npm run archive-parser -- [${flags.join(" PATH] [")} PATH]`);
    options.set(flag, literal.has(flag) ? value : path.resolve(value));
  }
  // A grammar cut lists its changed legacy rows instead of failing D0.
  const legacyRows = options.get("--legacy-rows");
  if (legacyRows !== undefined && legacyRows !== "changed") throw new Error("--legacy-rows takes only the value changed");
  options.delete("--legacy-rows");
  const d0 = legacyRows ? { legacyChanges: "listed" as const } : {};
  // A frozen-input fresh compile names the registered reader. A checkout
  // whose parser or printed generator differs cannot reproduce that cut.
  const expectSource = options.get("--expect-source"), expectGenerator = options.get("--expect-generator");
  options.delete("--expect-source");
  options.delete("--expect-generator");
  if ((expectSource === undefined) !== (expectGenerator === undefined))
    throw new Error("--expect-source and --expect-generator go together");
  const expect = expectSource && expectGenerator ? { sourceSha256: expectSource, generatorSha256: expectGenerator } : undefined;
  const verify = options.get("--verify-candidate");
  const rules = options.get("--rules");
  if (verify && expect) throw new Error("--expect-source applies only to writing a candidate");
  if (verify && [...options.keys()].some(key => key !== "--verify-candidate" && key !== "--legacy-baseline"))
    throw new Error("--verify-candidate takes only --legacy-baseline in addition to its candidate path");
  const { checkR7Candidate, writeR7Candidate } = await import("./archive-r7.ts");
  const baseline = options.get("--legacy-baseline") ?? inputPath(archiveBaselinePin().file);
  if (verify) {
    console.log(JSON.stringify(await checkR7Candidate(baseline, verify, d0), null, 2));
    return;
  }
  const cacheFile = options.get("--input") ?? frozenSource("oracle");
  const outputFile = options.get("--output") ?? CANDIDATE_OUTPUT;
  const evidenceFile = options.get("--paper-evidence");
  if (path.resolve(cacheFile) === path.resolve(outputFile)) throw new Error("Archive output must not overwrite its source corpus");
  const report = await writeR7Candidate({
    baseline, output: outputFile, rulesFile: rules ?? inputPath("ComprehensiveRules-20260925.txt"), d0, expect,
    archive: { cacheFile, ...(evidenceFile ? { paperEvidence: loadPaperEvidence(evidenceFile) } : {}) },
  });
  console.log(JSON.stringify(report, null, 2));
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main().catch(error => {
    console.error(error instanceof Error ? error.message : error);
    // Exit 3 tells a fresh frozen-input compile that this reader is not the registered one.
    process.exitCode = error instanceof Error && error.name === "ReaderIdentityError" ? 3 : 1;
  });
}
