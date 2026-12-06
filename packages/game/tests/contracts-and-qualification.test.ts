import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { boundaryViolations } from '../scripts/boundaries.ts';
import { verifyPreviewFixtures } from '../scripts/verify-preview.mjs';
import { OBSERVATION_VERSION } from '../web/src/session/read-state.ts';
import { MAX_READ_RETRY_MS, retryAfterMilliseconds } from '../web/src/session/retry.ts';

test('boundaries reject IO, SDK runtime, private packages and layer inversions while allowing pure types', () => {
  const invalid: [string, string][] = [
    ['features/a.tsx', 'fetch("/api")'],
    ['features/a.tsx', 'globalThis["fetch"]("/api")'],
    ['presentation/a.ts', 'import { useState } from "react"'],
    ['decisions/a.ts', 'window.localStorage.getItem("x")'],
    ['session/pure-example.ts', 'navigator.locks.request("seat", () => {})'],
    ['ui/a.tsx', 'import type { CardView } from "../presentation/table-model.ts"'],
    ['app/a.ts', 'import policy from "../../../game-server/sdk/src/examples/foundations-consumer.ts"'],
    ['app/a.ts', 'import policy from "../../../app/policy.ts"'],
    ['features/a.ts', 'import { GameClient } from "@multiverse/game-server-sdk"'],
    ['session/effects/a.ts', 'import { policy } from "@multiverse/game-server-sdk/src/examples/policy"'],
    ['presentation/a.ts', 'export { GameClient } from "@multiverse/game-server-sdk"'],
    ['app/a.ts', 'import("remote")'],
    ['features/a.ts', 'import { connect } from "../session/effects/connect.ts"'],
    ['session/pure-example.ts', 'export { connect } from "./effects/connect.ts"'],
    ['session/pure-example.ts', 'import type { Connection } from "./effects/connect.ts"'],
  ];
  for (const [file, source] of invalid) assert.ok(boundaryViolations(file, source).length, source);
  for (const [file, source] of [
    ['app/session.ts', 'import { connect } from "../session/effects/connect.ts"'],
    ['presentation/a.ts', 'import type { Observation } from "@multiverse/game-server-sdk"'],
    ['session/effects/a.ts', 'import { GameClient } from "@multiverse/game-server-sdk"; fetch("/api")'],
    ['presentation/a.ts', 'import type { PresentationArtifact } from "../../../generated/presentation.d.ts"'],
  ] as const) assert.deepEqual(boundaryViolations(file, source), [], source);
});

test('decision inventory matches qualified wire schemas, web request switches and pinned captures', () => {
  const pins = JSON.parse(readFileSync(new URL('../sdk-qualification.json', import.meta.url), 'utf8'));
  assert.equal(OBSERVATION_VERSION, pins.observation_version);
  const output = execFileSync(process.execPath, [new URL('../scripts/decision-inventory.mjs', import.meta.url).pathname], { encoding: 'utf8' });
  assert.match(output, /Qualified inventory: 6 shapes, 5 answers/);
});

test('public preview gate verifies unchanged qualified captures and rejects altered bytes', async () => {
  const result = await verifyPreviewFixtures();
  assert.equal(result.files, 5);
  const source = fileURLToPath(new URL('../fixtures/foundations-opening/', import.meta.url));
  const root = await mkdtemp(join(tmpdir(), 'multiverse-preview-fixtures-'));
  try {
    for (const name of ['opening-seat0.json', 'presentation.json']) {
      const fixture = join(root, name.replace('.json', ''));
      await cp(source, fixture, { recursive: true });
      await writeFile(join(fixture, name), `${await readFile(join(fixture, name), 'utf8')} `);
      await assert.rejects(verifyPreviewFixtures(fixture), new RegExp(`digest mismatch: ${name}`));
    }
  } finally { await rm(root, { recursive: true, force: true }); }
});

test('Retry-After accepts bounded delay-seconds and HTTP dates without treating malformed numbers as dates', () => {
  const now = Date.parse('Sun, 15 Nov 2026 02:00:00 GMT');
  assert.equal(retryAfterMilliseconds('35', now), 35_000);
  assert.equal(retryAfterMilliseconds(' 0 ', now), 0);
  assert.equal(retryAfterMilliseconds('Sun, 15 Nov 2026 02:00:35 GMT', now), 35_000);
  assert.equal(retryAfterMilliseconds('Sun, 15 Nov 2026 01:00:00 GMT', now), 0);
  assert.equal(retryAfterMilliseconds('9999999999999999999999999999999999999', now), MAX_READ_RETRY_MS);
  for (const value of [null, '', '-1', '1.5', '1e3', 'Infinity', 'invalid', '4'.repeat(129)]) {
    assert.equal(retryAfterMilliseconds(value, now), null, String(value));
  }
});
