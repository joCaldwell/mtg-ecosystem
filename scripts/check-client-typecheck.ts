// Gate phase `client-typecheck`: after a wire change, the client must still
// type-check against the SDK built from the tracked schema. In order: build the
// SDK, prepare the client's pinned fixtures, then `npm run typecheck` in
// packages/game. Each step needs its package's own lock installed; if a fresh
// worktree lacks `node_modules`, it is installed offline from that package's
// lockfile (existing mismatched installs still fail loudly).
//
// Usage: node scripts/check-client-typecheck.ts [--deps-only]
// --deps-only stops after the install checks; the gate runs it first to fail fast.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const game = path.join(root, "packages/game");

const install = (pkg: string) => `sh scripts/engine-env.sh npm --prefix packages/${pkg} ci --workspaces=false --ignore-scripts`;

function ensureOfflineInstall(pkg: string) {
  const modules = path.join(root, "packages", pkg, "node_modules");
  if (fs.existsSync(modules)) return;
  const result = spawnSync(
    "npm",
    ["--prefix", path.join("packages", pkg), "ci", "--workspaces=false", "--ignore-scripts", "--offline", "--no-audit", "--no-fund"],
    { cwd: root, stdio: "inherit" },
  );
  if (result.error || result.status !== 0) {
    console.error(`client-typecheck: packages/${pkg} dependencies are not installed from its lock; run from the repository root: ${install(pkg)}`);
    process.exit(1);
  }
}

for (const pkg of ["game-server/sdk", "game", "game-ui", "deck-builder"]) {
  ensureOfflineInstall(pkg);
}

// build.mjs checks the SDK's lock itself and names its install command.
const lock = JSON.parse(fs.readFileSync(path.join(game, "package-lock.json"), "utf8"));
const installed = path.join(game, "node_modules/typescript/package.json");
const version = fs.existsSync(installed) ? JSON.parse(fs.readFileSync(installed, "utf8")).version : undefined;
if (version !== lock.packages["node_modules/typescript"]?.version) {
  console.error(`client-typecheck: packages/game dependencies are not installed from its lock; run from the repository root: ${install("game")}`);
  process.exit(1);
}
// The client imports game-ui and deck-builder sources, which resolve their own installs.
for (const pkg of ["game-ui", "deck-builder"]) {
  if (!fs.existsSync(path.join(root, "packages", pkg, "node_modules/.package-lock.json"))) {
    console.error(`client-typecheck: packages/${pkg} dependencies are not installed; run from the repository root: ${install(pkg)}`);
    process.exit(1);
  }
}
if (process.argv.includes("--deps-only")) process.exit(0);

const steps: [string, string[], string][] = [
  [process.execPath, ["packages/game-server/sdk/scripts/build.mjs"], root],
  [process.execPath, ["packages/game/scripts/prepare-fixtures.mjs"], root],
  ["npm", ["run", "typecheck", "--workspaces=false"], game],
];
for (const [command, args, cwd] of steps) {
  const result = spawnSync(command, args, { cwd, stdio: "inherit" });
  if (result.error || result.status !== 0) {
    console.error(`client-typecheck: ${[path.basename(command), ...args].join(" ")} failed`);
    process.exit(result.status || 1);
  }
}
