import { createHash } from 'node:crypto';
import { parentPort, workerData } from 'node:worker_threads';
import { buildCardNameCatalog, type CardNameSource } from '../../src/card-names.ts';
import { parseOracleTextWithPrintedEvidence } from '../../src/index.ts';
import type { PrintedCard, PrintedFace } from '../../src/printed/schema.ts';

export interface CardFaceSource {
  name: string;
  oracle_text?: string | null;
  type_line?: string | null;
}

export interface CardRecordSource extends CardFaceSource {
  layout?: string;
  card_faces?: CardFaceSource[];
}

export interface ReparseJob {
  file: string;
  source: CardRecordSource;
}

export interface ReparseResult {
  file: string;
  status: 'parsed' | 'unsupported';
  facesJson: string;
  astSha256: string | null;
  printedJson: string;
  printedSha256: string;
}

const sha = (value: string) => createHash('sha256').update(value).digest('hex');

// One shard of engine-archive-agreement's full-record reparse. Reparses every
// non-excluded card (both parsed and unsupported) with printed evidence so a
// newly supported or differently failing fixture card is immediately noticed.
const { jobs, names }: { jobs: ReparseJob[]; names: CardNameSource[] } = workerData;
const cardNames = buildCardNameCatalog(names);
parentPort!.postMessage(jobs.map((job): ReparseResult => {
  const printedFaces: PrintedFace[] = [];
  const faces = (job.source.card_faces ?? [job.source]).map((face, sourceFaceIndex) => {
    if (face.oracle_text == null) {
      printedFaces.push({
        sourceFaceIndex,
        status: 'missing-oracle-text',
        field: Object.hasOwn(face, 'oracle_text') ? 'null' : 'absent',
      });
      return { sourceFaceIndex, status: 'missing-oracle-text' as const, name: face.name };
    }
    const context = {
      layout: job.source.layout,
      typeLine: face.type_line ?? job.source.type_line ?? undefined,
      cardNames,
    };
    const { result, printed } = parseOracleTextWithPrintedEvidence(
      face.oracle_text,
      face.name,
      context,
      sourceFaceIndex,
    );
    printedFaces.push(printed);
    return { sourceFaceIndex, status: 'attempted' as const, result };
  });
  const ok = faces.every(face => face.status === 'attempted' && face.result.ok);
  const status: 'parsed' | 'unsupported' = ok ? 'parsed' : 'unsupported';
  const astSha256 = ok
    ? sha(JSON.stringify(faces.map(face => (face as { result: { abilities: unknown } }).result.abilities)))
    : null;
  const printed: PrintedCard = {
    artifactKind: 'oracle-printed-evidence',
    schemaVersion: 1,
    faces: printedFaces,
  };
  const printedJson = JSON.stringify(printed);
  return {
    file: job.file,
    status,
    facesJson: JSON.stringify(faces),
    astSha256,
    printedJson,
    printedSha256: sha(printedJson),
  };
}));
