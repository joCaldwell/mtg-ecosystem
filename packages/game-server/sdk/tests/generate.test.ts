import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
const sdk = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const source = JSON.parse(fs.readFileSync(path.join(sdk, 'schema/protocol.schema.json'), 'utf8'));
test('a schema override never writes the real generated tree', () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'mtg-sdk-override-'));
  try {
    const input = path.join(directory, 'source.json');
    fs.writeFileSync(input, JSON.stringify(source));
    for (const output of [undefined, path.join(sdk, 'generated'), path.join(sdk, 'generated/nested')]) {
      const env: NodeJS.ProcessEnv = { ...process.env, MTG_SERVER_SCHEMA: input };
      delete env.MTG_SERVER_OUTPUT;
      if (output) env.MTG_SERVER_OUTPUT = output;
      const result = spawnSync(process.execPath, [path.join(sdk, 'scripts/generate.mjs')], { encoding: 'utf8', env });
      assert.notEqual(result.status, 0);
      assert.match(result.stderr, /MTG_SERVER_OUTPUT outside sdk\/generated/);
    }
  } finally { fs.rmSync(directory, { recursive: true, force: true }); }
});
