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
import { currentInputs, currentPredecessor, frozenSource, inputPath, lockedSha256 } from "./lib/inputs.ts";

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const CANDIDATE_OUTPUT = path.join(ROOT, "generated/archive-cuts/oracle-ast-candidate.jsonl");
// The Comprehensive Rules edition this checkout cites; its text is the locked input RULES_FILE.
const RULES = { edition: "2026-11-06", url: "https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt" };
const RULES_FILE = `ComprehensiveRules-${RULES.edition.replaceAll("-", "")}.txt`;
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
export interface ArchiveJob {
  sourceIndex: number;
  source: ScryfallCard;
  excludedReason?: string;
}
export interface ArchiveRow {
  record: ArchiveRecord;
  printed?: PrintedCard;
  linesChecked: number;
  linesOk: number;
}

/** Turn one source card into its archive row, printed evidence, hashes and line counts. */
export function archiveCardRow(
  source: ScryfallCard,
  sourceIndex: number,
  cardNames: ReturnType<typeof buildCardNameCatalog>,
  excludedReason?: string,
): ArchiveRow {
  const canonicalSource = JSON.stringify(source);
  const base: RecordSource = {
    recordType: "card", sourceIndex, oracleIdentity: identity(source), sourceSha256: sha256(canonicalSource), source,
  };
  if (excludedReason) {
    return { record: { ...base, status: "excluded", reason: excludedReason }, linesChecked: 0, linesOk: 0 };
  }
  const printedFaces: PrintedFace[] = [];
  let linesChecked = 0;
  let linesOk = 0;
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
      linesChecked++;
      if (line.ok) linesOk++;
    }
    requireFiniteJson(result);
    return { sourceFaceIndex, status: "attempted", result };
  });
  const parsed = faces.every(face => face.status === "attempted" && face.result.ok);
  const record: ArchiveRecord = parsed ? { ...base, status: "parsed", faces, astSha256: successfulAstHash(faces) }
    : { ...base, status: "unsupported", faces };
  const printed: PrintedCard = { artifactKind: "oracle-printed-evidence", schemaVersion: 1, faces: printedFaces };
  requireFiniteJson(printed);
  return { record, printed, linesChecked, linesOk };
}

/** Stream parser results and printed evidence in source order under the paper scope. */
export function prepareArchive(options: ArchiveOptions = {}) {
  const fingerprint = options.fingerprint ?? sourceIdentity;
  const parser = fingerprint();
  const corpus = fs.readFileSync(options.cacheFile ?? frozenSource("oracle"));
  const evidence = options.paperEvidence ?? loadPaperEvidence();
  const cards = readCards(corpus);
  const cardNames = buildCardNameCatalog(cards);
  requireFiniteJson(cards);
  const corpusSha256 = sha256(corpus);
  const manifest: ArchiveManifest = {
    recordType: "manifest", artifactKind: "oracle-ast-archive", executable: false,
    corpus: { sha256: corpusSha256, bytes: corpus.length, canonicalRecordsSha256: "", snapshotFile: `oracle-source-${corpusSha256}.json` },
    paperEvidence: evidence.fingerprint,
    parser,
    rules: { ...RULES },
    scope: SCOPE, inputRecords: cards.length, excluded: {},
    cardsChecked: 0, cardsOk: 0, linesChecked: 0, linesOk: 0,
  };
  function planRows(): ArchiveJob[] {
    const seen = new Set<string>();
    const sourceRecordsHash = createHash("sha256");
    const jobs: ArchiveJob[] = new Array(cards.length);
    for (let sourceIndex = 0; sourceIndex < cards.length; sourceIndex++) {
      const source = cards[sourceIndex];
      sourceRecordsHash.update(JSON.stringify(source)).update("\n");
      const oracleIdentity = identity(source);
      const excludedReason = paperExclusion(source, evidence) ?? (seen.has(oracleIdentity) ? "duplicate" : undefined);
      if (excludedReason) manifest.excluded[excludedReason] = (manifest.excluded[excludedReason] ?? 0) + 1;
      else { seen.add(oracleIdentity); manifest.cardsChecked++; }
      jobs[sourceIndex] = { sourceIndex, source, excludedReason };
    }
    cards.length = 0;
    manifest.corpus.canonicalRecordsSha256 = sourceRecordsHash.digest("hex");
    return jobs;
  }
  function* records(): Generator<{ record: ArchiveRecord; printed?: PrintedCard }> {
    for (const job of planRows()) {
      const row = archiveCardRow(job.source, job.sourceIndex, cardNames, job.excludedReason);
      if (row.record.status === "parsed") manifest.cardsOk++;
      manifest.linesChecked += row.linesChecked;
      manifest.linesOk += row.linesOk;
      yield { record: row.record, printed: row.printed };
    }
    requireSnapshot(parser, fingerprint);
  }
  return { manifest, planRows, records, cardNames, sourceBytes: corpus, paperEvidenceBytes: evidence.bytes };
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
export function verifyRecordHashes(record: ArchiveRecord): string {
  const canonicalSource = JSON.stringify(record.source);
  if (sha256(canonicalSource) !== record.sourceSha256) throw new Error("source hash mismatch (SHA-256 preimage)");
  if (record.status === "parsed" && successfulAstHash(record.faces) !== record.astSha256)
    throw new Error("AST hash mismatch (SHA-256 preimage)");
  return canonicalSource;
}

async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const options = new Map<string, string>();
  const flags = ["--input", "--output", "--paper-evidence", "--rules", "--verify-candidate",
    "--expect-source", "--expect-generator", "--reproduce-baseline"];
  const literal = new Set(["--expect-source", "--expect-generator", "--reproduce-baseline"]);
  for (let i = 0; i < args.length; i += 2) {
    const [flag, value] = [args[i], args[i + 1]];
    if (!flags.includes(flag) || !value || value.startsWith("--") || options.has(flag))
      throw new Error(`Usage: node scripts/archive-parser.ts [${flags.join(" VALUE] [")} VALUE]`);
    options.set(flag, literal.has(flag) ? value : path.resolve(value));
  }
  const verify = options.get("--verify-candidate");
  const { checkR7Candidate, writeR7Candidate } = await import("./archive-r7.ts");
  // A cut carries this checkout's locked rules; a predecessor on older rules is
  // a listed header change.
  const pins = { ...currentInputs(), rules: { edition: RULES.edition, sha256: lockedSha256(RULES_FILE) } };
  if (verify) {
    if (options.size !== 1) throw new Error("--verify-candidate takes just the candidate path");
    console.log(JSON.stringify(await checkR7Candidate(verify, currentPredecessor(), pins), null, 2));
    return;
  }
  const sourceSha256 = options.get("--expect-source"), generatorSha256 = options.get("--expect-generator");
  const reproduce = options.get("--reproduce-baseline");
  if ((sourceSha256 || generatorSha256 || reproduce) && !(sourceSha256 && generatorSha256 && reproduce))
    throw new Error("--expect-source, --expect-generator and --reproduce-baseline go together");
  const mode = reproduce && sourceSha256 && generatorSha256
    ? { baseline: JSON.parse(reproduce) as unknown, expect: { sourceSha256, generatorSha256 } }
    : { predecessor: currentPredecessor() };
  const cacheFile = options.get("--input") ?? inputPath(path.basename(pins.oracle.path));
  const outputFile = options.get("--output") ?? CANDIDATE_OUTPUT;
  const evidenceFile = options.get("--paper-evidence") ?? inputPath(path.basename(pins.paperEvidence.path));
  const report = await writeR7Candidate({
    mode, output: outputFile, rulesFile: options.get("--rules") ?? inputPath(RULES_FILE),
    archive: { cacheFile, paperEvidence: loadPaperEvidence(evidenceFile) },
  }, pins);
  console.log(JSON.stringify(report, null, 2));
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main().catch(error => {
    console.error(error instanceof Error ? error.message : error);
    // Exit 3 tells a fresh frozen-input compile that this reader is not the registered one.
    process.exitCode = error instanceof Error && error.name === "ReaderIdentityError" ? 3 : 1;
  });
}
