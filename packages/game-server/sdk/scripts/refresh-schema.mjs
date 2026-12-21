// The only writer of the tracked Rust export under schema/. It runs an already
// built `mtg-server` (never Cargo), checks the envelope the generator accepts and
// replaces each file atomically. Rebuild the SDK afterwards (AGENTS.md).
//
// Usage, from the repository root:
//   sh scripts/engine-env.sh cargo build -p mtg-server --features schema --bin mtg-server
//   node packages/game-server/sdk/scripts/refresh-schema.mjs   # MTG_SERVER_BIN overrides the binary
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { parseProtocolSchema, trackedSchema } from './protocol-schema.mjs';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../..');
function serverBinary() {
  if (process.env.MTG_SERVER_BIN) return path.resolve(process.env.MTG_SERVER_BIN);
  const target = spawnSync('python3', ['-B', 'scripts/engine-cache.py', 'path'], { cwd: repo, encoding: 'utf8' });
  if (target.status !== 0) throw new Error('Cannot select the Cargo target; set MTG_SERVER_BIN');
  return path.join(target.stdout.trim(), 'debug/mtg-server');
}
const executable = serverBinary();
if (!fs.existsSync(executable)) throw new Error(`${executable} is missing; run: sh scripts/engine-env.sh cargo build -p mtg-server --features schema --bin mtg-server`);
const exported = operation => {
  const result = spawnSync(executable, [operation], { stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 16 * 1024 * 1024 });
  if (result.error || result.status !== 0) throw new Error(`mtg-server ${operation} failed: ${result.error?.message ?? result.stderr}`);
  return result.stdout;
};
const protocol = exported('schema');
const bootstrap = exported('bootstrap-schema');
parseProtocolSchema(protocol, bootstrap);
for (const [file, bytes] of [[trackedSchema.protocol, protocol], [trackedSchema.bootstrap, bootstrap]]) {
  const pending = `${file}.pending-${process.pid}`;
  fs.writeFileSync(pending, bytes);
  fs.renameSync(pending, file);
}
console.log(JSON.stringify({ status: 'schema-refreshed', executable, protocol_bytes: protocol.length, bootstrap_bytes: bootstrap.length }));
