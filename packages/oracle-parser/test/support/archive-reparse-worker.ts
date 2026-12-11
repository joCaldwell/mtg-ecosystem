import { parentPort, workerData } from 'node:worker_threads';
import { buildCardNameCatalog, type CardNameSource } from '../../src/card-names.ts';
import { parseOracleText } from '../../src/index.ts';

export interface ReparseJob {
  name: string;
  text: string;
  layout?: string;
  typeLine?: string;
}

// One shard of engine-archive-agreement's reparse. Abilities cross the thread
// boundary as JSON text, which also drops optional undefined properties the
// way archive interchange does. Literal names (e.g. a "Partner with" pair)
// resolve against the witnesses' own source names.
const { jobs, names }: { jobs: ReparseJob[]; names: CardNameSource[] } = workerData;
const cardNames = buildCardNameCatalog(names);
parentPort!.postMessage(jobs.map(job => {
  const parsed = parseOracleText(job.text, job.name, {
    layout: job.layout, typeLine: job.typeLine, includeSourceProvenance: true, cardNames,
  });
  return parsed.ok ? JSON.stringify(parsed.abilities) : null;
}));
