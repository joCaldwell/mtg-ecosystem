// Client type-check phase: builds the SDK from the tracked schema, prepares
// client fixtures, and runs tsc across `packages/game` (or all client packages
// with `--all`). On a fresh worktree or after any `package-lock.json` change,
// installs missing/stale locked `node_modules` once under a worktree-local
// lock (`npm ci --workspaces=false --ignore-scripts --prefer-offline`) and
// writes a SHA-256 lock stamp, instead of reporting a false failure.
//
// Usage: node scripts/check-client-typecheck.ts [--deps-only] [--all]
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const depsOnly = process.argv.includes("--deps-only");
const checkAll = process.argv.includes("--all");
const noAutoInstall = process.env.MTG_NO_AUTO_INSTALL === "1";

const requiredPkgs = checkAll
  ? ["game-server/sdk", "game", "game-ui", "deck-builder", "multiverse"]
  : ["game-server/sdk", "game", "game-ui", "deck-builder"];

const STAMP_NAME = ".mtg-lock-sha256";
const lockDigest = (lockPath: string) => createHash("sha256").update(fs.readFileSync(lockPath)).digest("hex");

function needsInstall(pkg: string): boolean {
  const pkgDir = path.join(root, "packages", pkg);
  const lockPath = path.join(pkgDir, "package-lock.json");
  if (!fs.existsSync(lockPath)) return false;
  if (!fs.existsSync(path.join(pkgDir, "node_modules/.package-lock.json"))) return true;
  const stampPath = path.join(pkgDir, "node_modules", STAMP_NAME);
  try {
    return fs.readFileSync(stampPath, "utf8").trim() !== lockDigest(lockPath);
  } catch {
    return true;
  }
}

const installCmd = (pkg: string) =>
  `sh scripts/engine-env.sh npm --prefix packages/${pkg} ci --workspaces=false --ignore-scripts --prefer-offline --no-audit --no-fund`;

const missing = requiredPkgs.filter(needsInstall);
if (missing.length > 0) {
  if (noAutoInstall) {
    console.error(`client-typecheck: packages/${missing[0]} dependencies are missing or stale vs its lock; run from the repository root: ${installCmd(missing[0])}`);
    process.exit(1);
  }
  const lockFile = path.join(root, "generated", ".npm-install.lock");
  fs.mkdirSync(path.dirname(lockFile), { recursive: true });
  const script = missing
    .map(pkg => `npm --prefix ${JSON.stringify(`packages/${pkg}`)} ci --workspaces=false --ignore-scripts --prefer-offline --no-audit --no-fund`)
    .join(" && ");
  const res = spawnSync("flock", [lockFile, "sh", "-ec", script], { cwd: root, stdio: "pipe", encoding: "utf8" });
  if (res.error || res.status !== 0) {
    console.error(`client-typecheck: auto-install failed for ${missing.join(", ")}:`);
    if (res.stderr) console.error(res.stderr.trim().slice(-600));
    console.error(`Run manually: ${installCmd(missing[0])}`);
    process.exit(res.status || 1);
  }
  for (const pkg of missing) {
    const pkgDir = path.join(root, "packages", pkg);
    const lockPath = path.join(pkgDir, "package-lock.json");
    if (fs.existsSync(lockPath) && fs.existsSync(path.join(pkgDir, "node_modules"))) {
      fs.writeFileSync(path.join(pkgDir, "node_modules", STAMP_NAME), `${lockDigest(lockPath)}\n`, "utf8");
    }
  }
}

if (depsOnly) process.exit(0);

const prepSteps: [string, string[], string][] = [
  [process.execPath, ["packages/game-server/sdk/scripts/build.mjs"], root],
  [process.execPath, ["packages/game/scripts/prepare-fixtures.mjs"], root],
];
for (const [command, args, cwd] of prepSteps) {
  const result = spawnSync(command, args, { cwd, stdio: "inherit" });
  if (result.error || result.status !== 0) {
    console.error(`client-typecheck: ${[path.basename(command), ...args].join(" ")} failed`);
    process.exit(result.status || 1);
  }
}

const typecheckPkgs = checkAll ? ["game", "game-ui", "multiverse", "deck-builder"] : ["game"];

function runTypecheck(pkg: string) {
  return new Promise<{ pkg: string; code: number; output: string }>(resolve => {
    const child = spawn(process.execPath, ["scripts/run-check.mjs", "--typecheck"], {
      cwd: path.join(root, "packages", pkg),
      stdio: ["ignore", "pipe", "pipe"],
    });
    let output = "";
    child.stdout.on("data", chunk => { output += String(chunk); });
    child.stderr.on("data", chunk => { output += String(chunk); });
    child.on("error", err => resolve({ pkg, code: 1, output: `${output}${err.message}\n` }));
    child.on("close", code => resolve({ pkg, code: code ?? 1, output }));
  });
}

const results = await Promise.all(typecheckPkgs.map(runTypecheck));
let failed = false;
for (const r of results) {
  if (r.code !== 0) {
    failed = true;
    console.error(`client-typecheck: packages/${r.pkg} failed (exit ${r.code})`);
    if (r.output.trim()) process.stderr.write(`${r.output.trimEnd()}\n`);
  }
}
if (failed) process.exit(1);
