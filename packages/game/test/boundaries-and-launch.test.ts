import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, mkdirSync, mkdtempSync, cpSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { admissionMessage } from "@multiverse/game/admission";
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

test("SDK verification alone cannot admit launch; admission messages distinguish states", () => {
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
});

test("both public package names preserve clean declarations and typecheck in an isolated consumer without SDK", () => {
  const modern = JSON.parse(readFileSync(join(repo, "packages/game/package.json"), "utf8"));
  const legacy = JSON.parse(readFileSync(join(repo, "packages/game-client/package.json"), "utf8"));
  for (const name of ["preview", "session", "session-qualification"]) {
    assert.ok(legacy.exports[`./${name}`]);
    assert.doesNotMatch(readFileSync(join(repo, "packages/game", modern.exports[`./${name}`].types), "utf8"), /generated|game-server-sdk|server\//);
  }
  assert.equal(execFileSync(process.execPath, ["--input-type=module", "-e", "import assert from 'node:assert/strict'; import { isQualifiedProductSession as a } from '@multiverse/game/session-qualification'; import { isQualifiedProductSession as b } from '@multiverse/game-client/session-qualification'; assert.equal(a,b); assert.equal(a(undefined),false)"], { cwd: join(repo, "packages/game-client"), encoding: "utf8" }), "");

  const consumer = mkdtempSync(join(tmpdir(), "game-clean-consumer-"));
  const modules = join(consumer, "node_modules");
  for (const [name, pkg] of [["game", modern], ["game-client", legacy]] as const) {
    const destination = join(modules, "@multiverse", name);
    mkdirSync(destination, { recursive: true });
    cpSync(join(repo, "packages", name, "package.json"), join(destination, "package.json"));
    for (const subpath of ["preview", "session", "session-qualification", "verify-preview"]) {
      const entry = pkg.exports[`./${subpath}`];
      const file = typeof entry === "string" ? entry : entry.types;
      mkdirSync(dirname(join(destination, file)), { recursive: true });
      cpSync(join(repo, "packages", name, file), join(destination, file));
    }
  }
  mkdirSync(join(modules, "@types"), { recursive: true });
  symlinkSync(join(repo, "packages/game/node_modules/@types/react"), join(modules, "@types/react"));
  symlinkSync(join(repo, "packages/game/node_modules/csstype"), join(modules, "csstype"));
  writeFileSync(join(consumer, "consumer.ts"), `import { OpeningTablePreview } from '@multiverse/game/preview';
import { GameSession } from '@multiverse/game/session';
import { GameSession as LegacySession } from '@multiverse/game-client/session';
import { OpeningTablePreview as LegacyPreview } from '@multiverse/game-client/preview';
import { isQualifiedProductSession } from '@multiverse/game-client/session-qualification';
import { verifyPreviewFixtures } from '@multiverse/game-client/verify-preview';
void verifyPreviewFixtures;
const session: typeof GameSession = LegacySession; const preview: typeof OpeningTablePreview = LegacyPreview;
void [session, preview, isQualifiedProductSession(undefined)];\n`);
  execFileSync(process.execPath, [join(repo, "packages/game/node_modules/typescript/bin/tsc"), "--noEmit", "--strict", "--skipLibCheck", "--target", "ES2023", "--module", "ESNext", "--moduleResolution", "Bundler", "--allowImportingTsExtensions", "--types", "react", "consumer.ts"], { cwd: consumer, encoding: "utf8" });
});
