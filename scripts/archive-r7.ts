import { createHash, randomUUID } from "node:crypto";
import { createReadStream, readFileSync, statSync } from "node:fs";
import { link, mkdir, open, rm } from "node:fs/promises";
import { availableParallelism } from "node:os";
import { basename, dirname, resolve } from "node:path";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { buildCardNameCatalog, type CardNameSource } from "../packages/oracle-parser/src/card-names.ts";
import { parseOracleTextWithPrintedEvidence } from "../packages/oracle-parser/src/printed/evidence.ts";
import type { PrintedCard, PrintedFace, PrintedNode } from "../packages/oracle-parser/src/printed/schema.ts";
import type { ParseCardResult } from "../packages/oracle-parser/src/ast.ts";
import {
  prepareArchive, publishSourceSnapshot, requireSnapshot, verifyRecordHashes,
  type ArchiveManifest, type ArchiveRecord,
} from "./archive-parser.ts";
import { printedIdentity } from "./generate-rust-ast.ts";
import { frozenSource, lockedInput, type WriterPins } from "./lib/inputs.ts";
import { loadPaperEvidence, paperExclusion } from "./lib/paper-evidence.ts";
import { readCards } from "./lib/scryfall.ts";
import { identity, SCOPE, sha256, sourceDigest } from "./validate-parser.ts";

const ARCHIVE_LIMITS = { bytes: 1024 ** 3, lineBytes: 1024 ** 2, rows: 60_000 };
const BULK_LIMITS = { catalogBytes: 128 * 1024 ** 2, indexBytes: 32 * 1024 ** 2, manifestBytes: 64 * 1024, reasonBytes: 256 };
const digestPattern = /^[0-9a-f]{64}$/;
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const fingerprint = () => ({ revision: null, sourceSha256: sourceDigest(["scripts/archive-r7.ts"]) });
const PRINTED_FIELD = ',"printed":';
const PRINTED_SUFFIX = /^,"printed":(\{.*\}),"printedSha256":"([0-9a-f]{64})"\}\n$/s;

interface PrintedFieldOrder {
  keys: readonly string[];
  children?: Readonly<Record<string, PrintedFieldOrder>>;
}

// JSON.stringify preserves the order used by the capture constructors. Each
// list covers the keys of the writer's variants, including optional fields.
const TEXT_DIGEST_ORDER = { keys: ["bytes", "sha256"] };
const PRINTED_FIELD_ORDER: PrintedFieldOrder = {
  keys: ["artifactKind", "schemaVersion", "faces"],
  children: {
    faces: {
      keys: ["sourceFaceIndex", "status", "field", "reason", "original", "normalized", "edits", "lines", "blocks", "removedReminders"],
      children: {
        original: TEXT_DIGEST_ORDER,
        normalized: TEXT_DIGEST_ORDER,
        edits: { keys: ["edit", "reminder", "form", "role", "as", "slot", "via", "o", "n"] },
        lines: {
          keys: ["sourceId", "n", "status", "tokens", "error", "at"],
          children: { tokens: { keys: ["t", "possessive", "grammarIndex", "n", "o"] } },
        },
        blocks: {
          keys: ["status", "lines", "n", "facts", "nodes", "error", "at", "location"],
          children: {
            facts: { keys: ["fact", "form", "possessive", "value", "role", "moved", "n", "reminderIndex", "o",
              "at", "tok", "targetIndex", "scope", "selectionId", "field"] },
            nodes: { keys: ["path", "basis", "span", "folds", "clauses", "of", "reason"] },
          },
        },
        removedReminders: { keys: ["fact", "editIndex", "o"] },
      },
    },
  },
};

function verifyPrintedFieldOrder(value: unknown, order?: PrintedFieldOrder): void {
  if (value === null || typeof value !== "object") return;
  if (Array.isArray(value)) {
    for (const entry of value) verifyPrintedFieldOrder(entry, order);
    return;
  }
  if (!order) throw new Error("unexpected object in printed value");
  let previous = -1;
  for (const [key, child] of Object.entries(value)) {
    const index = order.keys.indexOf(key);
    if (index === -1) throw new Error(`unexpected printed field "${key}"`);
    if (index <= previous) throw new Error(`printed field order differs from the writer at "${key}"`);
    previous = index;
    verifyPrintedFieldOrder(child, order.children?.[key]);
  }
}

function emptyPrintedSummary() {
  return {
    records: 0,
    faces: { read: 0, "missing-oracle-text": 0, unmappable: 0 },
    blocks: { read: 0, failed: 0 },
    failedLexLines: 0,
    bases: { recorded: 0, hull: 0, alias: 0, implicit: 0, unlocated: 0 } satisfies Record<PrintedNode["basis"], number>,
  };
}

function countPrinted(summary: ReturnType<typeof emptyPrintedSummary>, printed: PrintedCard): void {
  summary.records++;
  for (const face of printed.faces) {
    summary.faces[face.status]++;
    if (face.status !== "read") continue;
    summary.failedLexLines += face.lines.filter(line => line.status === "failed").length;
    for (const block of face.blocks) {
      summary.blocks[block.status]++;
      if (block.status === "read") for (const node of block.nodes) summary.bases[node.basis]++;
    }
  }
}

export interface Baseline { cut: "r7"; manifestSha256: string; fileSha256: string }
interface Predecessor { file: string; name: string; bytes: number; baseline: Baseline }

export function parseBaseline(value: unknown): Baseline {
  const pin = value as Partial<Baseline> | null;
  if (pin?.cut !== "r7" || !digestPattern.test(pin.manifestSha256 ?? "") ||
      !digestPattern.test(pin.fileSha256 ?? "") || Object.keys(pin).length !== 3)
    throw new Error("Invalid R7 predecessor tuple");
  return { cut: "r7", manifestSha256: pin.manifestSha256!, fileSha256: pin.fileSha256! };
}
interface R7Manifest extends Omit<ArchiveManifest, "parser" | "rules"> {
  schemaVersion: 5;
  cut: "r7";
  parser: { sourceSha256: string };
  rules: ArchiveManifest["rules"] & { sha256: string };
  printed: ReturnType<typeof printedIdentity> & { recordsSha256: string };
  nameCatalog: { sha256: string; names: number };
  printedSummary: ReturnType<typeof emptyPrintedSummary>;
  baseline: Baseline;
}

function orderedDigestEntry(row: ArchiveRecord, printedSha256: string): string {
  if (typeof row.oracleIdentity !== "string" || !row.oracleIdentity || /[\t\r\n]/.test(row.oracleIdentity))
    throw new Error("invalid Oracle identity for the ordered digest");
  return `${row.sourceIndex}\t${row.oracleIdentity}\t${printedSha256}\n`;
}

export function serializeR7Row(record: ArchiveRecord, printed?: PrintedCard) {
  const prefix = JSON.stringify(record);
  if (record.status === "excluded" && !printed) return { line: Buffer.from(prefix + "\n"), printedSha256: "excluded" };
  if (record.status === "excluded" || !printed) throw new Error("R7 printed evidence must occur on every in-scope row only");
  const printedBytes = Buffer.from(JSON.stringify(printed));
  const printedSha256 = sha256(printedBytes);
  const trailer = `${PRINTED_FIELD}${printedBytes.toString("utf8")},"printedSha256":"${printedSha256}"}\n`;
  return { line: Buffer.from(prefix.slice(0, -1) + trailer), printedSha256 };
}

function limitLine(line: Buffer, lineNumber: number): void {
  if (line.length > ARCHIVE_LIMITS.lineBytes)
    throw new Error(`line ${lineNumber}: archive exceeds the ${ARCHIVE_LIMITS.lineBytes}-byte line limit`);
}

async function* archiveLines(file: string): AsyncGenerator<Buffer> {
  let tail = Buffer.alloc(0);
  let bytes = 0;
  let count = 0;
  for await (const chunk of createReadStream(file)) {
    bytes += chunk.length;
    const data = tail.length ? Buffer.concat([tail, chunk]) : chunk;
    let start = 0;
    for (let lf = data.indexOf(10); lf !== -1; lf = data.indexOf(10, start)) {
      const line = data.subarray(start, lf + 1);
      count++;
      limitLine(line, count);
      if (count > ARCHIVE_LIMITS.rows + 1) throw new Error(`line ${count}: archive row limit exceeded`);
      yield line;
      start = lf + 1;
    }
    tail = data.subarray(start);
    limitLine(tail, count + 1);
    if (bytes > ARCHIVE_LIMITS.bytes) throw new Error(`line ${count + 1}: archive byte limit exceeded`);
  }
  if (tail.length) throw new Error(`line ${count + 1}: missing LF terminator`);
}

function canonicalObject<T>(line: Buffer): T {
  const text = utf8.decode(line.subarray(0, -1));
  const decoded = JSON.parse(text);
  if (!decoded || typeof decoded !== "object" || Array.isArray(decoded) || JSON.stringify(decoded) !== text)
    throw new Error("expected a canonically serialized JSON object");
  return decoded as T;
}

type R7HeaderFields = Pick<R7Manifest, "parser" | "printed" | "nameCatalog" | "printedSummary" | "baseline"> &
  { rules: Pick<R7Manifest["rules"], "sha256"> };
type HeaderSource = Omit<ArchiveManifest, "parser">;

function r7Manifest(old: HeaderSource, fields: R7HeaderFields): R7Manifest {
  const { schemaSha256, vocabularySha256, generatorSha256, recordsSha256 } = fields.printed;
  const { sha256, names } = fields.nameCatalog;
  const { manifestSha256, fileSha256 } = fields.baseline;
  return {
    recordType: "manifest",
    artifactKind: "oracle-ast-archive",
    schemaVersion: 5,
    executable: false,
    corpus: old.corpus,
    paperEvidence: old.paperEvidence,
    parser: { sourceSha256: fields.parser.sourceSha256 },
    rules: { edition: old.rules.edition, url: old.rules.url, sha256: fields.rules.sha256 },
    scope: old.scope,
    inputRecords: old.inputRecords,
    excluded: old.excluded,
    cardsChecked: old.cardsChecked,
    cardsOk: old.cardsOk,
    linesChecked: old.linesChecked,
    linesOk: old.linesOk,
    cut: "r7",
    printed: { schemaVersion: 1, schemaSha256, vocabularySha256, generatorSha256, recordsSha256 },
    nameCatalog: { sha256, names },
    printedSummary: fields.printedSummary,
    baseline: { cut: "r7", manifestSha256, fileSha256 },
  };
}

function serializeR7Manifest(manifest: R7Manifest): Buffer {
  return Buffer.from(JSON.stringify(manifest) + "\n");
}

function matchesSummaryFields(actual: unknown, template: object): boolean {
  if (!actual || typeof actual !== "object" || Array.isArray(actual)) return false;
  const entries = Object.entries(actual);
  const fields = Object.entries(template);
  return entries.length === fields.length && fields.every(([key, child], index) => {
    const [actualKey, actualChild] = entries[index];
    return key === actualKey && (typeof child === "object" ? matchesSummaryFields(actualChild, child)
      : Number.isSafeInteger(actualChild) && actualChild >= 0);
  });
}

type AcceptanceSummary = Pick<ArchiveManifest, "cardsOk" | "linesChecked" | "linesOk">;
/** How a row differs from its predecessor. Within one source every listed
 * row is a parse change ("parse"); across sources rows are matched by Oracle
 * identity: new to the cut, printed fields changed, paper exclusion changed,
 * the same printed fields read differently, or only other source fields. */
type ChangeKind = "added" | "printed" | "exclusion" | "parse" | "source";
interface ChangedRow {
  sourceIndex: number; oracleIdentity: string; name: string; before: string; after: string; change: ChangeKind;
}
interface RemovedRow { oracleIdentity: string; name: string; before: string }

function emptyAcceptanceSummary(): AcceptanceSummary {
  return { cardsOk: 0, linesChecked: 0, linesOk: 0 };
}

function countAcceptance(summary: AcceptanceSummary, record: ArchiveRecord): void {
  if (record.status === "excluded") return;
  if (record.status === "parsed") summary.cardsOk++;
  for (const face of record.faces) {
    if (face.status !== "attempted") continue;
    for (const line of face.result.lines) {
      summary.linesChecked++;
      if (line.ok) summary.linesOk++;
    }
  }
}

function verifyHeader(line: Buffer, rulesPin: WriterPins["rules"], expected: Baseline): R7Manifest {
  const header = canonicalObject<R7Manifest>(line);
  const { parser, rules, printed, nameCatalog, printedSummary, baseline } = header;
  if (rules?.edition !== rulesPin.edition || rules.sha256 !== rulesPin.sha256 ||
      ![parser?.sourceSha256, printed?.schemaSha256, printed?.vocabularySha256,
        printed?.generatorSha256, printed?.recordsSha256, nameCatalog?.sha256]
        .every(value => typeof value === "string" && digestPattern.test(value)) ||
      !Number.isSafeInteger(nameCatalog.names) || nameCatalog.names < 1)
    throw new Error("R7 header has invalid archive or evidence pins");
  const actual = parseBaseline(baseline);
  if (actual.manifestSha256 !== expected.manifestSha256 || actual.fileSha256 !== expected.fileSha256)
    throw new Error("R7 header baseline differs from the pinned predecessor");
  if (!matchesSummaryFields(printedSummary, emptyPrintedSummary()) ||
      !line.equals(serializeR7Manifest(r7Manifest(header, header))))
    throw new Error("R7 header fields or field order differ from the schema-5 writer");
  return header;
}

function verifyRow(line: Buffer, sourceIndex: number) {
  const rowStart = Buffer.from('{"recordType":"card","sourceIndex":' + sourceIndex + ',');
  if (!line.subarray(0, rowStart.length).equals(rowStart)) throw new Error("source order differs from the pinned predecessor");

  const text = utf8.decode(line);
  const keys = ["recordType", "sourceIndex", "oracleIdentity", "sourceSha256", "source", "status"];
  const raw = JSON.parse(text) as ArchiveRecord;
  if (raw.status === "excluded") {
    if (JSON.stringify(Object.keys(raw)) !== JSON.stringify([...keys, "reason"]) ||
        !line.equals(serializeR7Row(raw).line))
      throw new Error("excluded row fields or field order differ from the R7 writer");
    return { record: raw, printedSha256: "excluded" };
  }
  const tail = Object.keys(raw).slice(-2);
  if (tail[0] !== "printed" || tail[1] !== "printedSha256")
    throw new Error("expected exactly printed and printedSha256 after the record fields");
  const { printed: _printed, printedSha256: _printedSha256, ...record } =
    raw as ArchiveRecord & { printed?: unknown; printedSha256?: unknown };
  const prefix = Buffer.from(JSON.stringify(record).slice(0, -1));
  if (!line.subarray(0, prefix.length).equals(prefix))
    throw new Error("record prefix is not compact canonical JSON");
  const suffix = PRINTED_SUFFIX.exec(utf8.decode(line.subarray(prefix.length)));
  if (!suffix) throw new Error("expected exactly printed and printedSha256 after the record fields");
  if (record.status !== "parsed" && record.status !== "unsupported")
    throw new Error("changed row left the paper scope");
  keys.push("faces");
  if (record.status === "parsed") keys.push("astSha256");
  if (JSON.stringify(Object.keys(record)) !== JSON.stringify(keys) || !Array.isArray(record.faces))
    throw new Error("changed row fields or field order differ from the R7 writer");

  const printed = JSON.parse(suffix[1]) as PrintedCard;
  const printedSha256 = suffix[2];
  if (sha256(suffix[1]) !== printedSha256) throw new Error("printed hash mismatch");
  if (JSON.stringify(printed) !== suffix[1]) throw new Error("printed value is not compact canonical JSON");
  if (printed.artifactKind !== "oracle-printed-evidence" || printed.schemaVersion !== 1 || !Array.isArray(printed.faces))
    throw new Error("invalid printed evidence envelope");
  verifyPrintedFieldOrder(printed, PRINTED_FIELD_ORDER);
  return { record, printed, printedSha256 };
}

function compareRow(oldLine: Buffer, line: Buffer, record: ArchiveRecord, changed: ChangedRow[]): void {
  if (oldLine.equals(line)) return;
  const old = canonicalObject<ArchiveRecord>(oldLine);
  if (record.status === "excluded" || old.status === "excluded")
    throw new Error("excluded row differs from the pinned predecessor");
  if (record.sourceIndex !== old.sourceIndex || record.oracleIdentity !== old.oracleIdentity ||
      record.sourceSha256 !== old.sourceSha256 || JSON.stringify(record.source) !== JSON.stringify(old.source))
    throw new Error("changed row has a different source than the pinned predecessor");
  changed.push({ sourceIndex: record.sourceIndex, oracleIdentity: record.oracleIdentity, name: record.source.name,
    before: old.status, after: record.status, change: "parse" });
}

/** A predecessor read from a different source: rows by Oracle identity.
 * Excluded and duplicate rows share their identity with the in-scope row. */
interface PredecessorIdentity {
  name: string; lines: Set<string>; seen: boolean; excluded: boolean;
  inScope?: { status: string; printedSha256: string; facesSha256: string };
}

// A new source shifts most rows; only the bytes after sourceIndex are a change.
function rowDigest(line: Buffer): string {
  return sha256(utf8.decode(line).replace(/^\{"recordType":"card","sourceIndex":\d+,/, ""));
}

function facesDigest(record: ArchiveRecord): string {
  return record.status === "excluded" ? "excluded" : sha256(JSON.stringify(record.faces));
}

async function indexPredecessor(predecessor: Predecessor, expected: Baseline) {
  const rows = new Map<string, PredecessorIdentity>();
  const fileHash = createHash("sha256");
  let bytes = 0;
  let header: R7Manifest | undefined;
  for await (const line of archiveLines(predecessor.file)) {
    fileHash.update(line);
    bytes += line.length;
    if (!header) {
      if (sha256(line.subarray(0, -1)) !== expected.manifestSha256) throw new Error("predecessor header hash differs from the pin");
      header = canonicalObject<R7Manifest>(line);
      if (header.cut !== "r7" || header.schemaVersion !== 5) throw new Error("predecessor must carry the frozen R7 schema");
      continue;
    }
    const row = JSON.parse(utf8.decode(line)) as ArchiveRecord & { printedSha256?: string };
    const entry = rows.get(row.oracleIdentity) ??
      { name: row.source.name, lines: new Set<string>(), seen: false, excluded: false };
    entry.lines.add(rowDigest(line));
    if (row.status === "excluded") entry.excluded = true;
    else
      entry.inScope = { status: row.status, printedSha256: row.printedSha256!, facesSha256: facesDigest(row) };
    rows.set(row.oracleIdentity, entry);
  }
  if (!header || fileHash.digest("hex") !== expected.fileSha256 || bytes !== predecessor.bytes)
    throw new Error("predecessor file bytes differ from the pin");
  return { header, rows };
}

function compareIdentity(line: Buffer, record: ArchiveRecord, printedSha256: string,
  rows: Map<string, PredecessorIdentity>, changed: ChangedRow[]): void {
  const old = rows.get(record.oracleIdentity);
  if (old) old.seen = true;
  if (old?.lines.has(rowDigest(line))) return;
  // Match the predecessor row on the same side of the exclusion line, so an
  // identity with both kinds of row is labelled by its own kind.
  const inScope = record.status !== "excluded";
  const same = inScope ? old?.inScope : old?.excluded;
  const change: ChangeKind = !old ? "added" : !same ? "exclusion" : !inScope ? "source"
    : old.inScope!.printedSha256 !== printedSha256 ? "printed"
      : old.inScope!.facesSha256 !== facesDigest(record) ? "parse" : "source";
  const before = !old ? "absent" : inScope ? old.inScope?.status ?? "excluded" : old.excluded ? "excluded" : old.inScope!.status;
  changed.push({ sourceIndex: record.sourceIndex, oracleIdentity: record.oracleIdentity, name: record.source.name,
    before, after: record.status, change });
}

async function firstLine(file: string): Promise<R7Manifest> {
  const lines = archiveLines(file);
  try {
    const { value } = await lines.next();
    if (!value) throw new Error("D0 line 1: archive header is missing");
    return canonicalObject<R7Manifest>(value);
  } finally { await lines.return(undefined); }
}

async function sharesSource(candidateFile: string, predecessorFile: string): Promise<boolean> {
  const [candidate, predecessor] = [await firstLine(candidateFile), await firstLine(predecessorFile)];
  return candidate.corpus?.sha256 === predecessor.corpus?.sha256 &&
    candidate.paperEvidence?.sha256 === predecessor.paperEvidence?.sha256;
}

// Fresh reproduction verifies the generated archive itself. D0 also compares
// every row with the exact pinned predecessor and lists every byte change.
export async function verifyR7Archive(candidateFile: string, rulesPin: WriterPins["rules"],
  expected: Baseline, predecessor?: Predecessor) {
  const changedRows: ChangedRow[] = [];
  const removedRows: RemovedRow[] = [];
  const acceptance = emptyAcceptanceSummary();
  // The same source and paper evidence compare row by row in source order. A
  // new source is a listed difference matched by Oracle identity instead.
  const sameSource = predecessor && await sharesSource(candidateFile, predecessor.file);
  const byIdentity = predecessor && !sameSource ? await indexPredecessor(predecessor, expected) : undefined;
  const baseline = sameSource ? archiveLines(predecessor.file) : undefined;
  const baselineHash = createHash("sha256");
  const fileHash = createHash("sha256");
  const sourceHash = createHash("sha256");
  const printedHash = createHash("sha256");
  const printedSummary = emptyPrintedSummary();
  let baselineHeader: R7Manifest | undefined;
  let candidateHeader: Buffer | undefined;
  let manifest: R7Manifest | undefined;
  let manifestSha256 = "";
  let baselineBytes = 0;
  let lineNumber = 0;
  let bytes = 0;
  let largestLine = { bytes: 0, line: 0, sourceIndex: null as number | null, name: null as string | null };
  try {
    for await (const line of archiveLines(candidateFile)) {
      lineNumber++;
      try {
        fileHash.update(line);
        bytes += line.length;
        const oldLine = baseline && (await baseline.next()).value;
        if (baseline && !oldLine) throw new Error("candidate has a row beyond the pinned predecessor");
        if (oldLine) {
          baselineHash.update(oldLine);
          baselineBytes += oldLine.length;
        }
        if (lineNumber === 1) {
          if (oldLine) {
            if (sha256(oldLine.subarray(0, -1)) !== expected.manifestSha256)
              throw new Error("predecessor header hash differs from the pin");
            baselineHeader = canonicalObject<R7Manifest>(oldLine);
            if (baselineHeader.cut !== "r7" || baselineHeader.schemaVersion !== 5)
              throw new Error("predecessor must carry the frozen R7 schema");
          }
          manifest = verifyHeader(line, rulesPin, expected);
          candidateHeader = Buffer.from(line);
          manifestSha256 = sha256(line.subarray(0, -1));
          largestLine = { ...largestLine, bytes: line.length, line: 1 };
          continue;
        }
        const { record, printed, printedSha256 } = verifyRow(line, lineNumber - 2);
        sourceHash.update(verifyRecordHashes(record)).update("\n");
        if (oldLine) compareRow(oldLine, line, record, changedRows);
        if (byIdentity) compareIdentity(line, record, printedSha256, byIdentity.rows, changedRows);
        countAcceptance(acceptance, record);
        printedHash.update(orderedDigestEntry(record, printedSha256));
        if (printed) countPrinted(printedSummary, printed);
        if (line.length > largestLine.bytes) {
          largestLine = { bytes: line.length, line: lineNumber, sourceIndex: record.sourceIndex, name: record.source.name };
        }
      } catch (error) {
        throw new Error(`D0 line ${lineNumber}: ${error instanceof Error ? error.message : error}`, { cause: error });
      }
    }
    if (!manifest || !candidateHeader) throw new Error("D0 line 1: candidate header is missing");
    if ((baseline && !(await baseline.next()).done) || lineNumber !== manifest.inputRecords + 1)
      throw new Error(`D0 line ${lineNumber + 1}: archive row count differs from the pin`);
    if (baseline && (baselineHash.digest("hex") !== expected.fileSha256 || baselineBytes !== predecessor!.bytes))
      throw new Error("D0 line 1: predecessor file bytes differ from the pin");
    if (sourceHash.digest("hex") !== manifest.corpus.canonicalRecordsSha256)
      throw new Error("D0 line 1: canonical source records digest mismatch");
    if (printedHash.digest("hex") !== manifest.printed.recordsSha256 ||
        JSON.stringify(printedSummary) !== JSON.stringify(manifest.printedSummary))
      throw new Error("D0 line 1: ordered printed digest or capture summary mismatch");
    // The candidate's rules equal the pin (verifyHeader); a predecessor on
    // other rules is a listed header change.
    const before = (baselineHeader ?? byIdentity?.header)?.rules;
    const headerChanges = before && (before.edition !== manifest.rules.edition || before.sha256 !== manifest.rules.sha256)
      ? [{ field: "rules" as const, before: { edition: before.edition, sha256: before.sha256 },
        after: { edition: manifest.rules.edition, sha256: manifest.rules.sha256 } }]
      : [];
    const old = baselineHeader && headerChanges.length ? { ...baselineHeader, rules: manifest.rules } : baselineHeader;
    if (!candidateHeader.equals(serializeR7Manifest(r7Manifest({ ...(old ?? manifest), ...acceptance }, manifest))))
      throw new Error("D0 line 1: grammar-cut header differs from the schema-5 writer over its own rows");
    for (const [oracleIdentity, old] of byIdentity?.rows ?? [])
      if (!old.seen) removedRows.push({ oracleIdentity, name: old.name, before: old.inScope?.status ?? "excluded" });
    return { manifest, manifestSha256, fileSha256: fileHash.digest("hex"), bytes, largestLine,
      rows: lineNumber - 1, lines: lineNumber, changedRows, removedRows, headerChanges };
  } finally {
    await baseline?.return(undefined);
  }
}

function reportArchive(result: Awaited<ReturnType<typeof verifyR7Archive>>, compared: boolean) {
  const { manifest, manifestSha256, fileSha256, rows, lines, bytes, largestLine } = result;
  const manifestFile = `archive-manifest-r7-candidate-${manifestSha256}.json`;
  return {
    status: compared ? "candidate" : "reproduced",
    registryEntry: {
      cut: manifest.cut,
      manifest_file: manifestFile,
      manifest_sha256: manifestSha256,
      file_sha256: fileSha256,
      parser_revision: "",
      parser_source_sha256: manifest.parser.sourceSha256,
      corpus_sha256: manifest.corpus.sha256,
      r6: {
        file_bytes: bytes, max_line_bytes: largestLine.bytes, input_records: rows,
        canonical_records_sha256: manifest.corpus.canonicalRecordsSha256,
        printed_schema_sha256: manifest.printed.schemaSha256,
        printed_vocabulary_sha256: manifest.printed.vocabularySha256,
        printed_generator_sha256: manifest.printed.generatorSha256,
        printed_records_sha256: manifest.printed.recordsSha256,
        name_catalog_sha256: manifest.nameCatalog.sha256,
        name_catalog_names: manifest.nameCatalog.names,
      },
      baseline: manifest.baseline,
    },
    rulesSha256: manifest.rules.sha256,
    baseline: manifest.baseline,
    sizes: { bytes, rows, lines, largestLine, archiveLimits: ARCHIVE_LIMITS, bulkLimits: BULK_LIMITS },
    printedSummary: manifest.printedSummary,
    ...(compared ? { d0: { status: "passed" }, changedRows: result.changedRows, removedRows: result.removedRows,
      ...(result.headerChanges.length ? { headerChanges: result.headerChanges } : {}) } : {}),
  };
}

export async function checkR7Candidate(candidate: string, predecessor: Predecessor, pins: WriterPins) {
  const reader = fingerprint();
  const result = await verifyR7Archive(candidate, pins.rules, predecessor.baseline, predecessor);
  requireSnapshot(reader, fingerprint);
  if (result.manifest.parser.sourceSha256 !== reader.sourceSha256)
    throw new Error("Candidate was not built with this checkout's parser sources");
  return reportArchive(result, true);
}

const RULES = { edition: "2026-11-06", url: "https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt" };
const WRITE_FLUSH_BYTES = 4 * 1024 * 1024;
const PARALLEL_THRESHOLD = 256;

interface ParseJobFace {
  name: string;
  oracle_text?: string | null;
  hasOracleText: boolean;
  type_line?: string | null;
}
interface ParseJob {
  sourceIndex: number;
  layout: string;
  typeLine?: string;
  faces: ParseJobFace[];
}
interface ShardResult {
  indices: Int32Array;
  parsedFlags: Uint8Array;
  lengths: Uint32Array;
  printedSha256s: string[];
  tails: Uint8Array;
  cardsOk: number;
  linesChecked: number;
  linesOk: number;
  printedSummary: ReturnType<typeof emptyPrintedSummary>;
}

function requireFiniteJson(value: unknown): void {
  if (typeof value === "number" && !Number.isFinite(value)) throw new Error("Non-finite number cannot be archived losslessly");
  if (Array.isArray(value)) for (const item of value) requireFiniteJson(item);
  else if (value !== null && typeof value === "object") {
    for (const item of Object.values(value)) requireFiniteJson(item);
  }
}

function archiveWorkerCount(jobCount: number): number {
  const override = Number(process.env.MTG_ARCHIVE_THREADS);
  if (Number.isInteger(override) && override >= 1) return Math.min(16, override, jobCount);
  // 4 workers stays ~4.8 GiB peak RSS on a shared 30 GiB machine while giving ~4.5-5x speedup.
  return Math.max(1, Math.min(4, Math.floor(availableParallelism() / 4), jobCount));
}

function mergePrintedSummary(target: ReturnType<typeof emptyPrintedSummary>, part: ReturnType<typeof emptyPrintedSummary>): void {
  target.records += part.records;
  for (const k of ["read", "missing-oracle-text", "unmappable"] as const) target.faces[k] += part.faces[k];
  for (const k of ["read", "failed"] as const) target.blocks[k] += part.blocks[k];
  target.failedLexLines += part.failedLexLines;
  for (const k of ["recorded", "hull", "alias", "implicit", "unlocated"] as const) target.bases[k] += part.bases[k];
}

function parseShard(jobs: ParseJob[], names: CardNameSource[]): ShardResult {
  const cardNames = buildCardNameCatalog(names);
  const printedSummary = emptyPrintedSummary();
  const indices = new Int32Array(jobs.length);
  const parsedFlags = new Uint8Array(jobs.length);
  const lengths = new Uint32Array(jobs.length);
  const printedSha256s: string[] = new Array(jobs.length);
  const chunks: Buffer[] = new Array(jobs.length);
  let totalBytes = 0;
  let cardsOk = 0;
  let linesChecked = 0;
  let linesOk = 0;

  for (let i = 0; i < jobs.length; i++) {
    const job = jobs[i];
    const printedFaces: PrintedFace[] = [];
    const faces = job.faces.map((face, sourceFaceIndex) => {
      if (face.oracle_text == null) {
        printedFaces.push({
          sourceFaceIndex,
          status: "missing-oracle-text",
          field: face.hasOracleText ? "null" : "absent",
        });
        return { sourceFaceIndex, status: "missing-oracle-text" as const, name: face.name };
      }
      const context = { layout: job.layout, typeLine: face.type_line ?? job.typeLine, cardNames };
      const { result, printed } = parseOracleTextWithPrintedEvidence(face.oracle_text, face.name, context, sourceFaceIndex);
      printedFaces.push(printed);
      for (const line of result.lines) {
        linesChecked++;
        if (line.ok) linesOk++;
      }
      requireFiniteJson(result);
      return { sourceFaceIndex, status: "attempted" as const, result };
    });
    const parsed = faces.every((face): face is { sourceFaceIndex: number; status: "attempted"; result: ParseCardResult } =>
      face.status === "attempted" && face.result.ok);
    if (parsed) cardsOk++;
    const printed: PrintedCard = { artifactKind: "oracle-printed-evidence", schemaVersion: 1, faces: printedFaces };
    requireFiniteJson(printed);
    countPrinted(printedSummary, printed);
    const printedBytes = Buffer.from(JSON.stringify(printed));
    const printedSha256 = sha256(printedBytes);
    const astField = parsed
      ? `,"astSha256":"${sha256(JSON.stringify(faces.map(f => (f as { result: Extract<ParseCardResult, { ok: true }> }).result.abilities)))}"`
      : "";
    const tail = Buffer.from(
      `,"faces":${JSON.stringify(faces)}${astField}${PRINTED_FIELD}${printedBytes.toString("utf8")},"printedSha256":"${printedSha256}"}\n`,
    );
    indices[i] = job.sourceIndex;
    parsedFlags[i] = parsed ? 1 : 0;
    lengths[i] = tail.length;
    printedSha256s[i] = printedSha256;
    chunks[i] = tail;
    totalBytes += tail.length;
  }
  const tails = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    tails.set(chunk, offset);
    offset += chunk.length;
  }
  return { indices, parsedFlags, lengths, printedSha256s, tails, cardsOk, linesChecked, linesOk, printedSummary };
}

if (!isMainThread && workerData?.kind === "r7-parse-shard") {
  const result = parseShard(workerData.jobs as ParseJob[], workerData.names as CardNameSource[]);
  parentPort!.postMessage(result, [
    result.indices.buffer as ArrayBuffer,
    result.parsedFlags.buffer as ArrayBuffer,
    result.lengths.buffer as ArrayBuffer,
    result.tails.buffer as ArrayBuffer,
  ]);
}

async function writeBodyParallel(
  options: Parameters<typeof prepareArchive>[0],
  identify: () => { revision: string | null; sourceSha256: string },
  pins: WriterPins,
  expectPinned: boolean,
  bodyFile: string,
) {
  const parser = identify();
  const oracleFile = options?.cacheFile ?? frozenSource("oracle");
  const evidence = options?.paperEvidence ?? loadPaperEvidence();
  let manifest: ArchiveManifest;
  let cardNames: ReturnType<typeof buildCardNameCatalog>;
  let rowMeta: (
    | { excluded: true; line: Buffer; oracleIdentity: string; sourceIndex: number }
    | { excluded: false; sourceIndex: number; oracleIdentity: string; sourceSha256: string; canonicalSource: string }
  )[];
  const jobs: ParseJob[] = [];
  let nameSources: CardNameSource[];

  // Scope raw corpus & parsed Scryfall objects so V8 can reclaim ~800 MiB before spawning workers.
  {
    const sourceBytes = readFileSync(oracleFile);
    const cards = readCards(sourceBytes);
    cardNames = buildCardNameCatalog(cards);
    requireFiniteJson(cards);
    const corpusSha256 = sha256(sourceBytes);
    manifest = {
      recordType: "manifest", artifactKind: "oracle-ast-archive", executable: false,
      corpus: { sha256: corpusSha256, bytes: sourceBytes.length, canonicalRecordsSha256: "", snapshotFile: `oracle-source-${corpusSha256}.json` },
      paperEvidence: evidence.fingerprint,
      parser,
      rules: { ...RULES },
      scope: SCOPE, inputRecords: cards.length, excluded: {},
      cardsChecked: 0, cardsOk: 0, linesChecked: 0, linesOk: 0,
    };
    if (manifest.inputRecords > ARCHIVE_LIMITS.rows) throw new Error("line 1: archive row limit exceeded");
    const sources = [manifest.corpus, manifest.paperEvidence];
    const pinned = sources.map((source, i) =>
      source.sha256 === [pins.oracle, pins.paperEvidence][i].sha256 && source.bytes === [pins.oracle, pins.paperEvidence][i].bytes);
    if (expectPinned ? !pinned.every(Boolean) : !sources.every((source, i) => pinned[i] || lockedInput(source)))
      throw new Error("Oracle or paper evidence bytes differ from the frozen inputs");

    const sourceRecordsHash = createHash("sha256");
    const seen = new Set<string>();
    rowMeta = new Array(cards.length);
    nameSources = new Array(cards.length);

    for (let sourceIndex = 0; sourceIndex < cards.length; sourceIndex++) {
      const source = cards[sourceIndex];
      const canonicalSource = JSON.stringify(source);
      sourceRecordsHash.update(canonicalSource).update("\n");
      const oracleIdentity = identity(source);
      const sourceSha256 = sha256(canonicalSource);
      nameSources[sourceIndex] = {
        name: source.name,
        layout: source.layout,
        ...(source.oracle_id ? { oracle_id: source.oracle_id } : {}),
        ...(source.card_faces ? { card_faces: source.card_faces.map(f => ({ name: f.name, ...(f.oracle_id ? { oracle_id: f.oracle_id } : {}) })) } : {}),
      };
      const reason = paperExclusion(source, evidence) ?? (seen.has(oracleIdentity) ? "duplicate" : undefined);
      if (reason) {
        manifest.excluded[reason] = (manifest.excluded[reason] ?? 0) + 1;
        const line = Buffer.from(
          `{"recordType":"card","sourceIndex":${sourceIndex},"oracleIdentity":${JSON.stringify(oracleIdentity)},"sourceSha256":"${sourceSha256}","source":${canonicalSource},"status":"excluded","reason":${JSON.stringify(reason)}}\n`,
        );
        rowMeta[sourceIndex] = { excluded: true, line, oracleIdentity, sourceIndex };
        continue;
      }
      seen.add(oracleIdentity);
      manifest.cardsChecked++;
      rowMeta[sourceIndex] = { excluded: false, sourceIndex, oracleIdentity, sourceSha256, canonicalSource };
      const rawFaces = source.card_faces ?? [source];
      jobs.push({
        sourceIndex,
        layout: source.layout,
        typeLine: source.type_line ?? undefined,
        faces: rawFaces.map(face => ({
          name: face.name,
          oracle_text: face.oracle_text,
          hasOracleText: Object.hasOwn(face, "oracle_text"),
          type_line: face.type_line,
        })),
      });
    }
    manifest.corpus.canonicalRecordsSha256 = sourceRecordsHash.digest("hex");
  }

  const shards = archiveWorkerCount(jobs.length);
  const workerUrl = new URL(import.meta.url);
  const shardResults = await Promise.all(Array.from({ length: shards }, (_, shard) => {
    const shardJobs = jobs.filter((_, i) => i % shards === shard);
    return new Promise<ShardResult>((resolveWorker, rejectWorker) => {
      const worker = new Worker(workerUrl, { workerData: { kind: "r7-parse-shard", jobs: shardJobs, names: nameSources } });
      let settled = false;
      worker.once("message", (msg: ShardResult) => { settled = true; resolveWorker(msg); });
      worker.once("error", err => { settled = true; rejectWorker(err); });
      worker.once("exit", code => { if (!settled) rejectWorker(new Error(`archive worker exited ${code}`)); });
    });
  }));
  nameSources.length = 0;

  const printedSummary = emptyPrintedSummary();
  const parsedByRow = new Map<number, { parsed: boolean; printedSha256: string; tail: Buffer }>();
  for (const res of shardResults) {
    manifest.cardsOk += res.cardsOk;
    manifest.linesChecked += res.linesChecked;
    manifest.linesOk += res.linesOk;
    mergePrintedSummary(printedSummary, res.printedSummary);
    let offset = 0;
    for (let i = 0; i < res.indices.length; i++) {
      const len = res.lengths[i];
      parsedByRow.set(res.indices[i], {
        parsed: res.parsedFlags[i] === 1,
        printedSha256: res.printedSha256s[i],
        tail: Buffer.from(res.tails.buffer, res.tails.byteOffset + offset, len),
      });
      offset += len;
    }
  }
  requireSnapshot(parser, identify);

  const printedHash = createHash("sha256");
  let bytes = 0;
  const body = await open(bodyFile, "wx");
  let pending: Buffer[] = [];
  let pendingBytes = 0;
  const flush = async () => {
    if (!pending.length) return;
    await body.writeFile(pending.length === 1 ? pending[0] : Buffer.concat(pending, pendingBytes));
    pending = [];
    pendingBytes = 0;
  };
  try {
    for (let sourceIndex = 0; sourceIndex < rowMeta.length; sourceIndex++) {
      const meta = rowMeta[sourceIndex];
      let line: Buffer;
      let printedSha256: string;
      if (meta.excluded) {
        line = meta.line;
        printedSha256 = "excluded";
      } else {
        const parsed = parsedByRow.get(sourceIndex)!;
        parsedByRow.delete(sourceIndex);
        const prefix = Buffer.from(
          `{"recordType":"card","sourceIndex":${sourceIndex},"oracleIdentity":${JSON.stringify(meta.oracleIdentity)},"sourceSha256":"${meta.sourceSha256}","source":${meta.canonicalSource},"status":"${parsed.parsed ? "parsed" : "unsupported"}"`,
        );
        line = Buffer.concat([prefix, parsed.tail]);
        printedSha256 = parsed.printedSha256;
      }
      printedHash.update(`${sourceIndex}\t${meta.oracleIdentity}\t${printedSha256}\n`);
      limitLine(line, sourceIndex + 2);
      bytes += line.length;
      if (bytes > ARCHIVE_LIMITS.bytes) throw new Error(`line ${sourceIndex + 2}: archive byte limit exceeded`);
      pending.push(line);
      pendingBytes += line.length;
      if (pendingBytes >= WRITE_FLUSH_BYTES) await flush();
    }
    await flush();
  } finally {
    await body.close();
  }
  return { sourceManifest: manifest, cardNames, sourceBytes: readFileSync(oracleFile), paperEvidenceBytes: evidence.bytes, printedHash, printedSummary, bytes };
}

export async function writeR7Candidate(options: {
  output: string; rulesFile: string;
  archive: Parameters<typeof prepareArchive>[0];
  mode: { predecessor: Predecessor } | { baseline: unknown; expect: { sourceSha256: string; generatorSha256: string } };
}, pins: WriterPins) {
  const { mode, output, rulesFile } = options;
  const identify = options.archive?.fingerprint ?? fingerprint;
  if ("expect" in mode) {
    const found = { sourceSha256: identify().sourceSha256, generatorSha256: printedIdentity().generatorSha256 };
    if (found.sourceSha256 !== mode.expect.sourceSha256 || found.generatorSha256 !== mode.expect.generatorSha256) {
      const error = new Error(`reader identity differs from the registered cut: pinned source ${mode.expect.sourceSha256}, ` +
        `generator ${mode.expect.generatorSha256}; this checkout has source ${found.sourceSha256}, generator ${found.generatorSha256}`);
      error.name = "ReaderIdentityError";
      throw error;
    }
  }
  const predecessor = "predecessor" in mode ? mode.predecessor : undefined;
  const baseline = "baseline" in mode ? parseBaseline(mode.baseline) : mode.predecessor.baseline;
  if (predecessor && (resolve(output) === resolve(predecessor.file) || basename(output) === predecessor.name))
    throw new Error("R7 output must be separate from the pinned predecessor archive");
  if (options.archive?.cacheFile && resolve(output) === resolve(options.archive.cacheFile))
    throw new Error("Archive output must not overwrite its source corpus");
  const rulesSha256 = sha256(readFileSync(rulesFile));
  if (rulesSha256 !== pins.rules.sha256) throw new Error("Rules file differs from the frozen edition pin");
  const directory = dirname(output);
  await mkdir(directory, { recursive: true });
  const temporary = `${output}.${randomUUID()}.tmp`;
  const bodyFile = `${temporary}.rows`;
  try {
    // Use worker_threads for large archives (39k cards) and stay synchronous on tiny test fixtures.
    const useParallel = archiveWorkerCount(PARALLEL_THRESHOLD) > 1
      && statSync(options.archive?.cacheFile ?? frozenSource("oracle")).size > 1024 * 1024;
    let sourceManifest: ArchiveManifest;
    let cardNames: ReturnType<typeof buildCardNameCatalog>;
    let sourceBytes: Buffer;
    let paperEvidenceBytes: Buffer;
    let printedHash: ReturnType<typeof createHash>;
    let printedSummary: ReturnType<typeof emptyPrintedSummary>;
    let bytes: number;
    if (useParallel) {
      ({ sourceManifest, cardNames, sourceBytes, paperEvidenceBytes, printedHash, printedSummary, bytes } =
        await writeBodyParallel(options.archive, identify, pins, "expect" in mode, bodyFile));
      for (const snapshot of [sourceManifest.corpus.snapshotFile, sourceManifest.paperEvidence.snapshotFile]) {
        if (resolve(output) === resolve(directory, snapshot))
          throw new Error("Archive output must not overwrite a source or evidence snapshot");
      }
    } else {
      const archive = prepareArchive({ ...options.archive, fingerprint: identify });
      ({ manifest: sourceManifest, cardNames, sourceBytes, paperEvidenceBytes } = archive);
      if (sourceManifest.inputRecords > ARCHIVE_LIMITS.rows) throw new Error("line 1: archive row limit exceeded");
      const sources = [sourceManifest.corpus, sourceManifest.paperEvidence];
      const pinned = sources.map((source, i) =>
        source.sha256 === [pins.oracle, pins.paperEvidence][i].sha256 && source.bytes === [pins.oracle, pins.paperEvidence][i].bytes);
      if ("expect" in mode ? !pinned.every(Boolean) : !sources.every((source, i) => pinned[i] || lockedInput(source)))
        throw new Error("Oracle or paper evidence bytes differ from the frozen inputs");
      for (const snapshot of [sourceManifest.corpus.snapshotFile, sourceManifest.paperEvidence.snapshotFile]) {
        if (resolve(output) === resolve(directory, snapshot))
          throw new Error("Archive output must not overwrite a source or evidence snapshot");
      }
      const body = await open(bodyFile, "wx");
      printedHash = createHash("sha256");
      printedSummary = emptyPrintedSummary();
      bytes = 0;
      let pending: Buffer[] = [];
      let pendingBytes = 0;
      const flush = async () => {
        if (!pending.length) return;
        await body.writeFile(pending.length === 1 ? pending[0] : Buffer.concat(pending, pendingBytes));
        pending = [];
        pendingBytes = 0;
      };
      try {
        for (const { record, printed } of archive.records()) {
          const { line, printedSha256 } = serializeR7Row(record, printed);
          printedHash.update(orderedDigestEntry(record, printedSha256));
          if (printed) countPrinted(printedSummary, printed);
          limitLine(line, record.sourceIndex + 2);
          bytes += line.length;
          if (bytes > ARCHIVE_LIMITS.bytes) throw new Error(`line ${record.sourceIndex + 2}: archive byte limit exceeded`);
          pending.push(line);
          pendingBytes += line.length;
          if (pendingBytes >= WRITE_FLUSH_BYTES) await flush();
        }
        await flush();
      } finally {
        await body.close();
      }
    }
    const printedContract = printedIdentity();
    const names = createHash("sha256");
    for (const name of Array.from(cardNames.spellings(), name => Buffer.from(name)).sort(Buffer.compare))
      names.update(name).update("\n");
    const nameCatalog = { sha256: names.digest("hex"), names: cardNames.size };
    requireSnapshot(sourceManifest.parser, identify);
    const header = r7Manifest(sourceManifest, {
      parser: { sourceSha256: sourceManifest.parser.sourceSha256 },
      rules: { sha256: rulesSha256 },
      printed: { ...printedContract, recordsSha256: printedHash.digest("hex") },
      nameCatalog, printedSummary,
      baseline,
    });
    const headerLine = serializeR7Manifest(header);
    limitLine(headerLine, 1);
    if (bytes + headerLine.length > ARCHIVE_LIMITS.bytes) throw new Error("line 1: archive byte limit exceeded");
    const candidate = await open(temporary, "wx");
    try {
      await candidate.writeFile(headerLine);
      await candidate.writeFile(createReadStream(bodyFile));
      await candidate.sync();
    } finally {
      await candidate.close();
    }
    const result = await verifyR7Archive(temporary, pins.rules, baseline, predecessor);
    const report = reportArchive(result, predecessor !== undefined);
    await publishSourceSnapshot(sourceBytes, header.corpus, directory);
    await publishSourceSnapshot(paperEvidenceBytes, header.paperEvidence, directory);
    await publishSourceSnapshot(headerLine, {
      sha256: sha256(headerLine), bytes: headerLine.length, snapshotFile: report.registryEntry.manifest_file,
    }, directory);
    // Publish this candidate exclusively. The immutable, content-addressed
    // header and snapshots are already visible when the archive appears.
    requireSnapshot(sourceManifest.parser, identify);
    if (JSON.stringify(printedIdentity()) !== JSON.stringify(printedContract))
      throw new Error("Printed decoder identity changed during archive generation");
    await link(temporary, output);
    return report;
  } finally {
    await rm(bodyFile, { force: true });
    await rm(temporary, { force: true });
  }
}
