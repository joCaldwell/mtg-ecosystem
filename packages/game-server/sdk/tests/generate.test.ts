import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { hoistDefinitions } from '../scripts/standalone.mjs';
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

test('hoistDefinitions merges identical trees and separates direct and transitive collisions', () => {
  const hoisted = hoistDefinitions({
    a: { properties: { x: { $ref: '#/definitions/Wrap' }, c: { $ref: '#/definitions/Common' } }, definitions: { Wrap: { properties: { v: { $ref: '#/definitions/Leaf' } } }, Leaf: { type: 'string' }, Common: { type: 'integer', format: 'uint32', minimum: 0 } } },
    b: { properties: { x: { $ref: '#/definitions/Wrap' }, c: { $ref: '#/definitions/Common' } }, definitions: { Wrap: { properties: { v: { $ref: '#/definitions/Leaf' } } }, Leaf: { type: 'integer' }, Common: { type: 'integer', format: 'uint32', minimum: 0, maximum: Number.MAX_SAFE_INTEGER } } },
  }, ['a', 'b']);
  assert.equal(hoisted.schemas.a.properties.c.$ref, hoisted.schemas.b.properties.c.$ref);
  assert.notEqual(hoisted.schemas.a.properties.x.$ref, hoisted.schemas.b.properties.x.$ref);
  const wrapA = hoisted.shared.definitions[hoisted.schemas.a.properties.x.$ref.slice('shared#/definitions/'.length)];
  const wrapB = hoisted.shared.definitions[hoisted.schemas.b.properties.x.$ref.slice('shared#/definitions/'.length)];
  assert.notEqual(wrapA.properties.v.$ref, wrapB.properties.v.$ref);
});
