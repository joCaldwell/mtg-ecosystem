import { parentPort, workerData } from 'node:worker_threads';
import { parseOracleText } from '../../src/index.ts';

export interface ReparseJob {
  name: string;
  text: string;
  layout?: string;
  typeLine?: string;
}

// One shard of engine-archive-agreement's reparse. Abilities cross the thread
// boundary as JSON text, which also drops optional undefined properties the
// way archive interchange does.
const jobs: ReparseJob[] = workerData;
parentPort!.postMessage(jobs.map(job => {
  const parsed = parseOracleText(job.text, job.name, {
    layout: job.layout, typeLine: job.typeLine, includeSourceProvenance: true,
  });
  return parsed.ok ? JSON.stringify(parsed.abilities) : null;
}));
