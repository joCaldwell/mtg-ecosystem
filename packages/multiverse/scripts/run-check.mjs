import { spawn } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { ensureFixturesPrepared } from "../../game/scripts/prepare-fixtures.mjs";

const pkgDir = fileURLToPath(new URL("../", import.meta.url));
const tsc = join(pkgDir, "node_modules", "typescript", "bin", "tsc");
const noCache = process.env.MTG_ENGINE_GATE_NO_CACHE === "1";
const typecheckOnly = process.argv.includes("--typecheck");

function run(label, cmd, args) {
  return new Promise((resolve) => {
    const child = spawn(cmd, args, { cwd: pkgDir, stdio: ["ignore", "pipe", "pipe"] });
    let out = "", err = "";
    child.stdout.on("data", (d) => { out += d; });
    child.stderr.on("data", (d) => { err += d; });
    child.on("error", (e) => resolve({ label, code: 1, out, err: `${err}${e.message}\n` }));
    child.on("close", (code) => resolve({ label, code: code ?? 1, out, err }));
  });
}

// Ensure game SDK and pinned presentation types are built (no-op when current by digest).
await ensureFixturesPrepared({ force: noCache, quiet: true });

const noCacheFlags = noCache ? ["--incremental", "false"] : [];
const steps = [
  run("tsc:server", process.execPath, [tsc, "--noEmit", ...noCacheFlags]),
  run("tsc:web", process.execPath, [tsc, "-p", "web", "--noEmit", ...noCacheFlags]),
];
if (!typecheckOnly) {
  steps.push(run("test", process.execPath, ["--test", "test/**/*.test.ts"]));
}
const results = await Promise.all(steps);

let failed = false;
for (const r of results) {
  if (r.label === "test" || r.code !== 0) {
    if (r.out) process.stdout.write(r.out);
    if (r.err) process.stderr.write(r.err);
  }
  if (r.code !== 0) {
    console.error(`[${r.label}] failed with exit code ${r.code}`);
    failed = true;
  }
}
if (failed) process.exit(1);
