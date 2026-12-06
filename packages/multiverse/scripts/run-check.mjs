import { spawn } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const pkgDir = fileURLToPath(new URL("../", import.meta.url));
const tsc = join(pkgDir, "node_modules", "typescript", "bin", "tsc");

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

// The game SDK is built from its tracked Rust export (no-op when current by digest).
const sdk = await run("sdk:build", process.execPath, [join(pkgDir, "..", "game-server", "sdk", "scripts", "build.mjs")]);
if (sdk.code !== 0) {
  process.stderr.write(sdk.out + sdk.err);
  process.exit(sdk.code);
}

const results = await Promise.all([
  run("tsc:server", process.execPath, [tsc, "--noEmit"]),
  run("tsc:web", process.execPath, [tsc, "-p", "web", "--noEmit"]),
  run("test", process.execPath, ["--test", "test/**/*.test.ts"]),
]);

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
