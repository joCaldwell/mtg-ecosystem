// Content-addressed Vite build for packages/multiverse.
// Ensures the game SDK is current, then skips `vite build` when every source
// tree (web/ excluding dist/, ../game/web/src/, ../game/shared/,
// ../game/fixtures/foundations-opening/, ../game-ui/src/,
// ../deck-builder/src/playtest/, ../deck-builder/src/contracts.ts), config,
// dotenv file, Vite-relevant env var, and web/dist/ output matches
// generated/vite-build-cache.json by SHA-256 (never mtime). Any extra CLI
// argument is forwarded straight to `vite build` and bypasses the cache;
// MTG_ENGINE_GATE_NO_CACHE=1 also bypasses.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ensureSdkBuilt } from "../../game-server/sdk/scripts/build.mjs";

const defaultPkgDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

export function parseBuildArgs(argv, env = process.env) {
  let quiet = false;
  const viteArgs = [];
  for (const arg of argv) {
    if (arg === "--quiet") quiet = true;
    else viteArgs.push(arg);
  }
  const bypassCache = viteArgs.length > 0 || env.MTG_ENGINE_GATE_NO_CACHE === "1";
  return { quiet, viteArgs, bypassCache };
}

function walkFiles(dir, prefix = "", skip = null) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
    .flatMap(entry => {
      if (skip && skip(entry.name, prefix)) return [];
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) return walkFiles(full, rel, skip);
      if (!entry.isFile()) throw new Error(`Unexpected non-file entry in build tree: ${rel}`);
      return [rel];
    });
}

function rootFiles(dir, pattern = null, prefix = "") {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter(name => !pattern || pattern.test(name))
    .filter(name => {
      try {
        return statSync(path.join(dir, name)).isFile();
      } catch {
        return false;
      }
    })
    .map(name => (prefix ? `${prefix}/${name}` : name))
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

export function hasDotenvExpansion(pkgDir = defaultPkgDir) {
  const dirs = [pkgDir, path.resolve(pkgDir, "../deck-builder/web")];
  for (const dir of dirs) {
    for (const rel of rootFiles(dir, /^\.env(?:\.|$)/)) {
      const content = readFileSync(path.resolve(dir, rel), "utf8");
      if (content.includes("$")) return true;
    }
  }
  return false;
}

function envSnapshot(env) {
  const vite = Object.keys(env)
    .filter(key => key.startsWith("VITE_"))
    .sort()
    .map(key => [key, env[key] ?? ""]);
  return {
    mode: "production",
    node_env: env.NODE_ENV ?? "",
    base_url: env.BASE_URL ?? "",
    skip_precompress: env.MULTIVERSE_SKIP_PRECOMPRESS ?? "",
    vite,
  };
}

export function computeBuildInputs(pkgDir = defaultPkgDir, env = process.env) {
  const gameDir = path.resolve(pkgDir, "../game");
  const gameUiDir = path.resolve(pkgDir, "../game-ui");
  const deckDir = path.resolve(pkgDir, "../deck-builder");
  const treeFiles = [
    ...walkFiles(path.join(pkgDir, "web"), "web", (name, prefix) => prefix === "web" && name === "dist"),
    ...walkFiles(path.join(gameDir, "web/src"), "../game/web/src"),
    ...walkFiles(path.join(gameDir, "shared"), "../game/shared"),
    ...walkFiles(path.join(gameDir, "fixtures/foundations-opening"), "../game/fixtures/foundations-opening"),
    ...walkFiles(path.join(gameUiDir, "src"), "../game-ui/src"),
    ...walkFiles(path.join(deckDir, "src/playtest"), "../deck-builder/src/playtest"),
  ];
  const pkgRootFiles = rootFiles(pkgDir).filter(name => !name.endsWith(".tsbuildinfo"));
  const deckEnvFiles = rootFiles(path.join(deckDir, "web"), /^\.env(?:\.|$)/, "../deck-builder/web");
  const requiredConfigs = [
    "scripts/build-web.mjs",
    "node_modules/vite/package.json",
    "../deck-builder/package.json",
    "../deck-builder/package-lock.json",
    "../deck-builder/src/contracts.ts",
    "../game/package.json",
    "../game/package-lock.json",
    "../game-ui/package.json",
    "../game-ui/package-lock.json",
    "../game-server/sdk/package.json",
    "../game-server/sdk/schema/protocol.schema.json",
    "../game-server/sdk/dist/build.json",
    "../game-server/sdk/dist/browser.js",
  ];
  const optionalConfigs = [
    "../../tsconfig.base.json",
    "node_modules/.package-lock.json",
    "../game-ui/node_modules/.package-lock.json",
  ].filter(rel => existsSync(path.resolve(pkgDir, rel)));

  const allPaths = [...new Set([...pkgRootFiles, ...deckEnvFiles, ...requiredConfigs, ...optionalConfigs, ...treeFiles])]
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

  const files = allPaths.map(rel => ({
    path: rel,
    sha256: sha(readFileSync(path.resolve(pkgDir, rel))),
  }));
  return {
    version: 1,
    env: envSnapshot(env),
    files,
  };
}

function distOutputs(distDir) {
  const manifest = path.join(distDir, ".vite", "manifest.json");
  if (!existsSync(manifest)) return null;
  const files = walkFiles(distDir);
  if (files.length === 0) return null;
  return files.map(rel => ({ path: rel, sha256: sha(readFileSync(path.join(distDir, rel))) }));
}

function isCurrent(pkgDir, inputs) {
  try {
    const cacheFile = path.join(pkgDir, "generated", "vite-build-cache.json");
    if (!existsSync(cacheFile)) return false;
    const cached = JSON.parse(readFileSync(cacheFile, "utf8"));
    const outputs = distOutputs(path.join(pkgDir, "web", "dist"));
    if (!outputs) return false;
    return cached.version === inputs.version
      && JSON.stringify(cached.env) === JSON.stringify(inputs.env)
      && JSON.stringify(cached.files) === JSON.stringify(inputs.files)
      && JSON.stringify(cached.outputs) === JSON.stringify(outputs);
  } catch {
    return false;
  }
}

export async function ensureWebBuilt({
  pkgDir = defaultPkgDir,
  env = process.env,
  quiet = false,
  viteArgs = [],
  bypassCache = viteArgs.length > 0 || env.MTG_ENGINE_GATE_NO_CACHE === "1",
} = {}) {
  const noCache = env.MTG_ENGINE_GATE_NO_CACHE === "1";
  ensureSdkBuilt({ force: noCache, quiet: true });
  const effectiveBypass = bypassCache || hasDotenvExpansion(pkgDir);

  const preInputs = effectiveBypass ? null : computeBuildInputs(pkgDir, env);
  if (!effectiveBypass && isCurrent(pkgDir, preInputs)) {
    if (!quiet) console.log("Multiverse Vite build current (digest match); skipping rebuild.");
    return false;
  }

  const viteBin = path.join(pkgDir, "node_modules", "vite", "bin", "vite.js");
  const result = spawnSync(process.execPath, [viteBin, "build", ...viteArgs], {
    cwd: pkgDir,
    env,
    stdio: quiet ? ["ignore", "ignore", "inherit"] : ["ignore", "inherit", "inherit"],
  });
  if (result.error || result.status !== 0) {
    process.exit(result.status ?? 1);
  }

  if (!effectiveBypass && !hasDotenvExpansion(pkgDir)) {
    const postInputs = computeBuildInputs(pkgDir, env);
    const outputs = distOutputs(path.join(pkgDir, "web", "dist"));
    if (outputs && JSON.stringify(preInputs) === JSON.stringify(postInputs)) {
      const cacheFile = path.join(pkgDir, "generated", "vite-build-cache.json");
      mkdirSync(path.dirname(cacheFile), { recursive: true });
      const tmp = `${cacheFile}.${process.pid}.tmp`;
      writeFileSync(tmp, JSON.stringify({ ...postInputs, outputs }, null, 2) + "\n");
      renameSync(tmp, cacheFile);
    }
  }
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const parsed = parseBuildArgs(process.argv.slice(2), process.env);
  await ensureWebBuilt(parsed);
}
