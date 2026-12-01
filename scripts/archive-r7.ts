import { createHash, randomUUID } from "node:crypto";
import { createReadStream, readFileSync } from "node:fs";
import { link, mkdir, open, rm, stat } from "node:fs/promises";
import { basename, dirname, resolve } from "node:path";
import type { PrintedCard, PrintedNode } from "../packages/oracle-parser/src/printed/schema.ts";
import {
  prepareArchive, publishSourceSnapshot, requireSnapshot, verifyLegacyHashes,
  type ArchiveManifest, type ArchiveRecord,
} from "./archive-parser.ts";
import { printedIdentity } from "./generate-rust-ast.ts";
import { sha256, sourceDigest } from "./validate-parser.ts";

// Frozen input identity and limits come from the R6 grammar-batch-2 compile manifest and Rust
// bulk contracts. D0 proves the transition only; Rust acceptance belongs to B1.
const frozen = JSON.parse(readFileSync(new URL(
  "../packages/game-engine/tests/fixtures/compile-inputs-grammar-batch2.json", import.meta.url,
), "utf8")) as {
  oracle: { sha256: string; bytes: number };
  paperEvidence: { sha256: string; bytes: number };
  rules: { edition: string; sha256: string };
  archive: { file: string; sha256: string; headerSha256: string; bytes: number };
};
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

interface LegacyPin { sha256: string; headerSha256: string; bytes: number }
interface R7Manifest extends Omit<ArchiveManifest, "parser" | "rules"> {
  schemaVersion: 5;
  cut: "r7";
  parser: { sourceSha256: string };
  rules: ArchiveManifest["rules"] & { sha256: string };
  printed: ReturnType<typeof printedIdentity> & { recordsSha256: string };
  nameCatalog: { sha256: string; names: number };
  printedSummary: ReturnType<typeof emptyPrintedSummary>;
  baseline: { cut: "r6"; manifestSha256: string; fileSha256: string };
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

type R6Manifest = Omit<R7Manifest, "cut" | "baseline"> & { cut: "r6" };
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
    baseline: { cut: "r6", manifestSha256, fileSha256 },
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

/** Future grammar cuts may list changed in-scope rows and recount acceptance. */
export interface D0Options { legacyChanges?: "listed" }
type LegacySummary = Pick<ArchiveManifest, "cardsOk" | "linesChecked" | "linesOk">;
interface ChangedRow { sourceIndex: number; oracleIdentity: string; name: string; before: string; after: string }

function emptyLegacySummary(): LegacySummary {
  return { cardsOk: 0, linesChecked: 0, linesOk: 0 };
}

function countLegacy(summary: LegacySummary, record: ArchiveRecord): void {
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

function headerPair(baseline: Buffer, candidate: Buffer, pin: LegacyPin, rulesPin: typeof frozen.rules,
  listed: boolean) {
  if (sha256(baseline.subarray(0, -1)) !== pin.headerSha256) throw new Error("R6 header hash differs from the pin");
  const old = canonicalObject<R6Manifest>(baseline);
  const header = canonicalObject<R7Manifest>(candidate);
  const { parser, rules, printed, nameCatalog, printedSummary, baseline: baselinePin } = header;
  if (old.schemaVersion !== 5 || old.cut !== "r6" || old.rules.edition !== rulesPin.edition ||
      old.rules.sha256 !== rulesPin.sha256 || rules?.sha256 !== rulesPin.sha256 ||
      typeof parser?.sourceSha256 !== "string" || !digestPattern.test(parser.sourceSha256))
    throw new Error("R7 header differs from the frozen R6 metadata or has an invalid cut identity");
  if (baselinePin?.manifestSha256 !== pin.headerSha256 || baselinePin?.fileSha256 !== pin.sha256 ||
      ![printed?.schemaSha256, printed?.vocabularySha256, printed?.generatorSha256, printed?.recordsSha256, nameCatalog?.sha256]
        .every(value => typeof value === "string" && digestPattern.test(value)) ||
      !Number.isSafeInteger(nameCatalog.names) || nameCatalog.names < 1)
    throw new Error("R7 header has invalid archive or evidence pins");
  if (!matchesSummaryFields(printedSummary, emptyPrintedSummary()))
    throw new Error("R7 header fields or field order differ from the schema-5 writer");
  if (!listed && !candidate.equals(serializeR7Manifest(r7Manifest(old, header))))
    throw new Error("R7 header fields or field order differ from the schema-5 writer");
  return { old, header };
}

const BINDER_FIELDS = ["binding", "bindingSha256", "resolution", "resolutionSha256"] as const;

function changedRecord(old: ArchiveRecord, prefix: Buffer): ArchiveRecord {
  const record = canonicalObject<ArchiveRecord>(Buffer.concat([prefix, Buffer.from("}\n")]));
  if (record.recordType !== old.recordType || record.sourceIndex !== old.sourceIndex ||
      record.oracleIdentity !== old.oracleIdentity || record.sourceSha256 !== old.sourceSha256 ||
      JSON.stringify(record.source) !== JSON.stringify(old.source))
    throw new Error("changed row has a different source than R6");
  if (record.status !== "parsed" && record.status !== "unsupported")
    throw new Error("changed row left the paper scope");
  const keys = ["recordType", "sourceIndex", "oracleIdentity", "sourceSha256", "source", "status", "faces"];
  if (record.status === "parsed") keys.push("astSha256");
  if (JSON.stringify(Object.keys(record)) !== JSON.stringify(keys) || !Array.isArray(record.faces))
    throw new Error("changed row fields or field order differ from the R7 writer");
  return record;
}

function verifyRow(baseline: Buffer, line: Buffer, sourceIndex: number, changed?: ChangedRow[]) {
  const old = canonicalObject<ArchiveRecord & Partial<Record<(typeof BINDER_FIELDS)[number], unknown>> &
    { printed?: PrintedCard; printedSha256?: string }>(baseline);
  const rowStart = Buffer.from('{"recordType":"card","sourceIndex":' + sourceIndex + ',');
  if (old.recordType !== "card" || old.sourceIndex !== sourceIndex ||
      !line.subarray(0, rowStart.length).equals(rowStart)) throw new Error("source order differs from R6");
  if (old.status === "excluded") {
    if (!line.equals(baseline)) throw new Error("excluded row differs from R6");
    return { record: old, printedSha256: "excluded" };
  }
  if (old.status !== "parsed" && old.status !== "unsupported") throw new Error("unknown R6 row status");

  for (const field of BINDER_FIELDS) delete old[field];
  const { printed: oldPrinted, printedSha256: oldPrintedHash, ...oldRecord } = old;
  const oldPrefix = Buffer.from(JSON.stringify(oldRecord).slice(0, -1));
  let record: ArchiveRecord = oldRecord;
  let at = oldPrefix.length;
  const samePrefix = line.subarray(0, at).equals(oldPrefix) && line[at] === PRINTED_FIELD.charCodeAt(0);
  if (!samePrefix) {
    if (!changed) throw new Error("row prefix differs from stripped R6");
    at = line.lastIndexOf(PRINTED_FIELD + '{"artifactKind":');
    if (at < 0) throw new Error("expected exactly printed and printedSha256 after the record fields");
    record = changedRecord(oldRecord, line.subarray(0, at));
  }
  const appended = line.subarray(at);
  const suffix = PRINTED_SUFFIX.exec(utf8.decode(appended));
  if (!suffix) throw new Error("expected exactly printed and printedSha256 after the record fields");
  let printed: PrintedCard;
  try { printed = JSON.parse(suffix[1]) as PrintedCard; }
  catch { throw new Error("expected exactly printed and printedSha256 after the record fields"); }
  const printedSha256 = suffix[2];
  const rawPrinted = appended.subarray(PRINTED_FIELD.length, PRINTED_FIELD.length + Buffer.byteLength(suffix[1]));
  if (sha256(rawPrinted) !== printedSha256) throw new Error("printed hash mismatch");
  if (!rawPrinted.equals(Buffer.from(JSON.stringify(printed))))
    throw new Error("printed value is not compact canonical JSON");
  if (printed.artifactKind !== "oracle-printed-evidence" || printed.schemaVersion !== 1 || !Array.isArray(printed.faces))
    throw new Error("invalid printed evidence envelope");
  verifyPrintedFieldOrder(printed, PRINTED_FIELD_ORDER);
  if (!samePrefix || printedSha256 !== oldPrintedHash || suffix[1] !== JSON.stringify(oldPrinted)) {
    if (!changed) throw new Error("row bytes differ from stripped R6");
    changed.push({ sourceIndex, oracleIdentity: record.oracleIdentity, name: record.source.name,
      before: oldRecord.status, after: record.status });
  }
  return { record, printed, printedSha256 };
}

/** D0 verifies the exact LF-terminated R6 projection and candidate preimages. */

export async function verifyR7Archive(baselineFile: string, candidateFile: string, pin: LegacyPin = frozen.archive, options: D0Options = {}, rulesPin = frozen.rules) {
  const changed: ChangedRow[] | undefined = options.legacyChanges === "listed" ? [] : undefined;
  const legacySummary = emptyLegacySummary();
  let baselineHeader: R6Manifest | undefined;
  let candidateHeader: Buffer | undefined;
  const baseline = archiveLines(baselineFile);
  const baselineHash = createHash("sha256");
  const fileHash = createHash("sha256");
  const sourceHash = createHash("sha256");
  const printedHash = createHash("sha256");
  const printedSummary = emptyPrintedSummary();
  let manifest: R7Manifest | undefined;
  let manifestSha256 = "";
  let baselineBytes = 0;
  let lineNumber = 0;
  let bytes = 0;
  let largestLine = { bytes: 0, line: 0, sourceIndex: null as number | null, name: null as string | null };
  try {
    for await (const line of archiveLines(candidateFile)) {
      lineNumber++;
      const { value: oldLine } = await baseline.next();
      if (!oldLine) throw new Error(`D0 line ${lineNumber}: candidate has a row beyond R6`);
      try {
        fileHash.update(line);
        bytes += line.length;
        baselineHash.update(oldLine);
        baselineBytes += oldLine.length;
        if (lineNumber === 1) {
          const { old, header } = headerPair(oldLine, line, pin, rulesPin, !!changed);
          manifest = header;
          baselineHeader = old;
          candidateHeader = Buffer.from(line);
          manifestSha256 = sha256(line.subarray(0, -1));
          largestLine = { ...largestLine, bytes: line.length, line: 1 };
          continue;
        }
        const { record, printed, printedSha256 } = verifyRow(oldLine, line, lineNumber - 2, changed);
        sourceHash.update(verifyLegacyHashes(record)).update("\n");
        countLegacy(legacySummary, record);
        printedHash.update(orderedDigestEntry(record, printedSha256));
        if (printed) countPrinted(printedSummary, printed);
        if (line.length > largestLine.bytes) {
          largestLine = { bytes: line.length, line: lineNumber, sourceIndex: record.sourceIndex, name: record.source.name };
        }
      } catch (error) {
        throw new Error(`D0 line ${lineNumber}: ${error instanceof Error ? error.message : error}`, { cause: error });
      }
    }
    if (!manifest) throw new Error("D0 line 1: candidate header is missing");
    if (!(await baseline.next()).done || lineNumber !== manifest.inputRecords + 1)
      throw new Error(`D0 line ${lineNumber + 1}: candidate ended before the last pinned R6 row`);
    if (baselineHash.digest("hex") !== pin.sha256 || baselineBytes !== pin.bytes)
      throw new Error("D0 line 1: R6 file bytes differ from the pin");
    if (sourceHash.digest("hex") !== manifest.corpus.canonicalRecordsSha256)
      throw new Error("D0 line 1: canonical source records digest mismatch");
    if (printedHash.digest("hex") !== manifest.printed.recordsSha256 ||
        JSON.stringify(printedSummary) !== JSON.stringify(manifest.printedSummary))
      throw new Error("D0 line 1: ordered printed digest or capture summary mismatch");
    if (changed && !candidateHeader!.equals(serializeR7Manifest(r7Manifest({ ...baselineHeader!, ...legacySummary }, manifest))))
      throw new Error("D0 line 1: grammar-cut header differs from the schema-5 writer over its own legacy rows");
    return {
      manifest, manifestSha256, fileSha256: fileHash.digest("hex"), bytes, largestLine,
      rows: lineNumber - 1, lines: lineNumber,
      ...(changed ? { changedRows: changed } : {}),
    };
  } finally {
    await baseline.return(undefined);
  }
}

function reportCandidate(result: Awaited<ReturnType<typeof verifyR7Archive>>) {
  const { manifest, manifestSha256, fileSha256, rows, lines, bytes, largestLine } = result;
  const manifestFile = `archive-manifest-r7-candidate-${manifestSha256}.json`;
  return {
    status: "candidate",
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
      record_sha256: [],
    },
    rulesSha256: manifest.rules.sha256,
    baseline: manifest.baseline,
    sizes: { bytes, rows, lines, largestLine, archiveLimits: ARCHIVE_LIMITS, bulkLimits: BULK_LIMITS },
    printedSummary: manifest.printedSummary,
    d0: { status: result.changedRows ? "passed-with-listed-legacy-changes" : "passed" },
    ...(result.changedRows ? { changedRows: result.changedRows } : {}),
  };
}

export async function checkR7Candidate(baseline: string, candidate: string, options: D0Options = {}) {
  const reader = fingerprint();
  const result = await verifyR7Archive(baseline, candidate, frozen.archive, options);
  requireSnapshot(reader, fingerprint);
  if (result.manifest.parser.sourceSha256 !== reader.sourceSha256)
    throw new Error("Candidate was not built with this checkout's parser sources");
  return reportCandidate(result);
}

export async function writeR7Candidate(options: {
  baseline: string; output: string; rulesFile: string;
  archive: Parameters<typeof prepareArchive>[0];
  d0?: D0Options;
  expect?: { sourceSha256: string; generatorSha256: string };
}, pins = frozen) {
  const { baseline, output, rulesFile } = options;
  const identify = options.archive?.fingerprint ?? fingerprint;
  if (options.expect) {
    const found = { sourceSha256: identify().sourceSha256, generatorSha256: printedIdentity().generatorSha256 };
    if (found.sourceSha256 !== options.expect.sourceSha256 || found.generatorSha256 !== options.expect.generatorSha256) {
      const error = new Error(`reader identity differs from the registered cut: pinned source ${options.expect.sourceSha256}, ` +
        `generator ${options.expect.generatorSha256}; this checkout has source ${found.sourceSha256}, generator ${found.generatorSha256}`);
      error.name = "ReaderIdentityError";
      throw error;
    }
  }
  if (resolve(output) === resolve(baseline) || [pins.archive.file, "oracle-ast-phase1-r5.jsonl"].includes(basename(output)))
    throw new Error("R7 output must be separate from the frozen R5 and R6 archives");
  if (options.archive?.cacheFile && resolve(output) === resolve(options.archive.cacheFile))
    throw new Error("Archive output must not overwrite its source corpus");
  const baselineStat = await stat(baseline);
  if (!baselineStat.isFile() || baselineStat.size !== pins.archive.bytes)
    throw new Error("D0 line 1: R6 must be a regular file with the pinned length");
  const rulesSha256 = sha256(readFileSync(rulesFile));
  if (rulesSha256 !== pins.rules.sha256) throw new Error("Rules file differs from the frozen edition pin");
  const archive = prepareArchive({ ...options.archive, fingerprint: identify });
  const { manifest: legacy, cardNames } = archive;
  if (legacy.inputRecords > ARCHIVE_LIMITS.rows) throw new Error("line 1: archive row limit exceeded");
  if (legacy.corpus.sha256 !== pins.oracle.sha256 || legacy.corpus.bytes !== pins.oracle.bytes ||
      legacy.paperEvidence.sha256 !== pins.paperEvidence.sha256 || legacy.paperEvidence.bytes !== pins.paperEvidence.bytes)
    throw new Error("Oracle or paper evidence bytes differ from the frozen R6 inputs");
  const printedContract = printedIdentity();
  const names = createHash("sha256");
  for (const name of Array.from(cardNames.spellings(), name => Buffer.from(name)).sort(Buffer.compare))
    names.update(name).update("\n");
  const nameCatalog = { sha256: names.digest("hex"), names: cardNames.size };
  const directory = dirname(output);
  for (const snapshot of [legacy.corpus.snapshotFile, legacy.paperEvidence.snapshotFile]) {
    if (resolve(output) === resolve(directory, snapshot))
      throw new Error("Archive output must not overwrite a source or evidence snapshot");
  }
  await mkdir(directory, { recursive: true });
  const temporary = `${output}.${randomUUID()}.tmp`;
  const bodyFile = `${temporary}.rows`;
  try {
    const body = await open(bodyFile, "wx");
    const printedHash = createHash("sha256");
    const printedSummary = emptyPrintedSummary();
    let bytes = 0;
    try {
      for (const { record, printed } of archive.records()) {
        const { line, printedSha256 } = serializeR7Row(record, printed);
        printedHash.update(orderedDigestEntry(record, printedSha256));
        if (printed) countPrinted(printedSummary, printed);
        limitLine(line, record.sourceIndex + 2);
        bytes += line.length;
        if (bytes > ARCHIVE_LIMITS.bytes) throw new Error(`line ${record.sourceIndex + 2}: archive byte limit exceeded`);
        await body.writeFile(line);
      }
    } finally {
      await body.close();
    }
    requireSnapshot(legacy.parser, identify);
    const header = r7Manifest(legacy, {
      parser: { sourceSha256: legacy.parser.sourceSha256 },
      rules: { sha256: rulesSha256 },
      printed: { ...printedContract, recordsSha256: printedHash.digest("hex") },
      nameCatalog, printedSummary,
      baseline: { cut: "r6", manifestSha256: pins.archive.headerSha256, fileSha256: pins.archive.sha256 },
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
    const result = await verifyR7Archive(baseline, temporary, pins.archive, options.d0, pins.rules);
    const report = reportCandidate(result);
    await publishSourceSnapshot(archive.sourceBytes, header.corpus, directory);
    await publishSourceSnapshot(archive.paperEvidenceBytes, header.paperEvidence, directory);
    await publishSourceSnapshot(headerLine, {
      sha256: sha256(headerLine), bytes: headerLine.length, snapshotFile: report.registryEntry.manifest_file,
    }, directory);
    // Publish this candidate exclusively. The immutable, content-addressed
    // header and snapshots are already visible when the archive appears.
    requireSnapshot(legacy.parser, identify);
    if (JSON.stringify(printedIdentity()) !== JSON.stringify(printedContract))
      throw new Error("Printed decoder identity changed during archive generation");
    await link(temporary, output);
    return report;
  } finally {
    await rm(bodyFile, { force: true });
    await rm(temporary, { force: true });
  }
}
