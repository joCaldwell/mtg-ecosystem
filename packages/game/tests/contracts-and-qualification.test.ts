import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { boundaryViolations } from '../scripts/boundaries.ts';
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
