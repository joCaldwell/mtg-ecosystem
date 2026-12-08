import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { admissionMessage, refusalMessage } from "@multiverse/game/admission";
import type { GameAdmission } from "../shared/contracts.ts";
import { isQualifiedProductSession } from "../web/src/session/qualification.ts";

const repo = fileURLToPath(new URL("../../../", import.meta.url));
function sources(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap(row => row.isDirectory() ? sources(join(directory, row.name)) : row.name.endsWith(".ts") ? [join(directory, row.name)] : []);
}

test("deck source has no game/SDK/generated imports; game server uses public deck ports", () => {
  for (const file of sources(join(repo, "packages/deck-builder/src"))) {
    assert.doesNotMatch(readFileSync(file, "utf8"), /(?:from\s*|import\s*\()\s*["'][^"']*(?:@multiverse\/game|game-server|\/generated\/)/, file);
  }
  for (const file of sources(join(repo, "packages/game/server"))) {
    assert.doesNotMatch(readFileSync(file, "utf8"), /["'][^"']*(?:deck-builder\/src|deck-builder\/(?!application["']))/, file);
  }
});

test("SDK verification alone cannot admit launch; admission and refusal messages distinguish states", () => {
  const current = JSON.parse(readFileSync(join(repo, "packages/game/sdk-qualification.json"), "utf8"));
  assert.equal(isQualifiedProductSession(current), false);
  const historical = JSON.parse(readFileSync(join(repo, "packages/game/fixtures/native21-hosted-qualification.json"), "utf8"));
  assert.equal(isQualifiedProductSession({ ...historical, profile: "commander-foundations-v1", catalog_sha256: "ff307bd50c7714f3ad99c1bd558217cd38b0223c1fe48dfd200d2b611abc8b56" }), false);
  assert.equal(isQualifiedProductSession(undefined), false);

  const cases: Array<[GameAdmission, RegExp]> = [
    [{ state: "not_checked" }, /Check compatibility to start/],
    [{ state: "checking" }, /Checking/],
    [{ state: "stale_revision", current_revision: 9 }, /Your deck changed/],
    [{ state: "unsupported", code: "multiple_commanders" }, /multiple commanders/],
    [{ state: "unsupported", code: "companion" }, /companions/],
    [{ state: "unavailable", reason: "native_unavailable" }, /unavailable/],
    [{ state: "unavailable", reason: "identity_mismatch" }, /unavailable/],
    [{ state: "supported", identity: { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "engine", server_build_id: "host" }, deck_sha256: "c".repeat(64), launch_ready: false }, /Live games are unavailable/],
  ];
  for (const [admission, expected] of cases) assert.match(admissionMessage(admission), expected);
  // A definite 4xx shows the server's reason; a lost response stays unknown (null).
  const refused = Object.assign(new Error("Another game is still open. End it before starting another."), { status: 409 });
  assert.deepEqual([refused, Object.assign(new Error("HTTP 502"), { status: 502 }), new TypeError("Failed to fetch")].map(refusalMessage), [refused.message, null, null]);
});
