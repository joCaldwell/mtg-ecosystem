import test from "node:test";
import assert from "node:assert/strict";
import { cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, symlinkSync, writeFileSync, unlinkSync } from "node:fs";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { dirname, join, matchesGlob, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpdir } from "node:os";
import { createHash } from "node:crypto";

// This isolated test process and its cold-start child retain private fixtures.
process.umask(0o077);

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const dockerfile = readFileSync(join(repo, "packages/deck-builder/Dockerfile"), "utf8");
const rules = readFileSync(join(repo, ".dockerignore"), "utf8").split("\n").filter(row => row && !row.startsWith("#"));
function included(path: string) {
  let include = true;
  for (const row of rules) {
    const negated = row.startsWith("!"), pattern = (negated ? row.slice(1) : row).replace(/\/$/, "/**");
    // Docker's `**` also matches dotfiles; Node's glob does not.
    if (pattern === "**" || matchesGlob(path, pattern)) include = negated;
  }
  return include;
}
function files(root: string): string[] {
  return readdirSync(root).flatMap(name => {
    const file = join(root, name), stat = lstatSync(file);
    assert.ok(!stat.isSymbolicLink(), `Unexpected source symlink: ${file}`);
    return stat.isDirectory() ? files(file) : [file];
  });
}

test("Docker context and final image carry the public SDK closure and live session build inputs", () => {
  for (const path of ["packages/game-server/sdk/schema/protocol.schema.json", "packages/game-server/sdk/schema/bootstrap.schema.json", "packages/game-server/sdk/package-lock.json", "packages/game-server/sdk/scripts/build.mjs", "packages/game-server/tools/client-artifacts.ts", "packages/game-server/tools/presentation.schema.json", "packages/game-server/sdk/src/policies.ts", "packages/game-server/sdk/src/examples/foundations-consumer.ts", "packages/game/sdk-qualification.json", "packages/game/web/src/app/session.ts", "packages/game/web/src/session/qualification.ts", "packages/game/web/src/session/qualification-public.d.ts", "packages/game/generated/sdk-identity.ts", "packages/game/scripts/check-sdk-runtime.mjs"]) assert.ok(included(path), `Excluded runtime/build input: ${path}`);
  // A local SDK build never enters the context: the image builds its own.
  for (const path of [".env", "packages/deck-builder/data/account.db", "packages/game-server/sdk/node_modules/ajv/index.js", "packages/game-server/sdk/dist/browser.js", "packages/game-server/sdk/dist/build.json", "packages/game-server/sdk/generated/validators.js", "packages/game-server/sdk/generated/verification.json", "packages/game-server/sdk/generated/verification.log", "packages/game-server/sdk/scripts/refresh-schema.mjs", "packages/game-server/sdk/scripts/test-browser.mjs", "packages/game-server/sdk/tests/client.test.ts", "packages/game-server/tools/client-artifacts.test.ts", "packages/game-engine/src/main.rs", "packages/multiverse/web/dist/assets/old.js"]) assert.ok(!included(path), `Unexpected context input: ${path}`);
  const stages = Object.fromEntries(dockerfile.split(/^FROM /m).slice(1).map(stage => [stage.split("\n")[0]!.split(" AS ")[1]!, stage]));
  // The context carries exactly the game-server files the Dockerfile copies.
  const tracked = execFileSync("git", ["ls-files", "-z", "packages/game-server"], { cwd: repo, encoding: "utf8" }).split("\0").filter(Boolean);
  const copied = [...dockerfile.matchAll(/^COPY (?!--from)(.+) \S+$/gm)].flatMap(match => match[1]!.split(" ")).filter(source => source.startsWith("packages/game-server/"));
  assert.deepEqual(tracked.filter(included).sort(), tracked.filter(path => copied.some(source => path === source || path.startsWith(`${source}/`))).sort());
  // No native build anywhere; the SDK is built once, from the tracked export, in the sdk stage.
  assert.ok(!/^RUN.*cargo/m.test(dockerfile));
  const builds = [...dockerfile.matchAll(/^RUN .*(?:npm run build$|build\.mjs|generate\.mjs|build-browser)/gm)];
  assert.equal(builds.length, 1);
  assert.ok(stages.sdk!.includes("RUN npm ci --ignore-scripts --no-audit --no-fund\n") && stages.sdk!.includes("RUN npm run build\n"));
  const build = stages.build!;
  for (const directory of ["dist", "generated"]) assert.ok(build.indexOf(`COPY --from=sdk /app/packages/game-server/sdk/${directory} packages/game-server/sdk/${directory}`) < build.indexOf("RUN node packages/game/scripts/check-sdk-runtime.mjs --tracked-schema"));
  assert.ok(build.includes("COPY packages/game/sdk-qualification.json packages/game/sdk-qualification.json"));
  const runtime = stages.runtime!;
  for (const directory of ["dist", "src", "generated"]) assert.ok(runtime.includes(`COPY --from=build /app/packages/game-server/sdk/${directory} ./packages/game-server/sdk/${directory}`));
  for (const path of ["package.json", "web/src/session/qualification.ts", "web/src/session/qualification-public.d.ts"]) assert.ok(runtime.includes(`COPY --from=build /app/packages/game/${path} ./packages/game/${path}`));
  assert.ok(!runtime.includes("--from=sdk") && !runtime.includes("packages/game-server/tools") && !runtime.includes("sdk/schema"));
  assert.ok(runtime.includes("COPY packages/game/sdk-qualification.json ./packages/game/sdk-qualification.json"));
  assert.ok(runtime.includes("@multiverse/game/session-qualification"));
  assert.ok(runtime.includes("node packages/game/scripts/check-sdk-runtime.mjs"));
});

test("isolated production layout imports verified SDK exports and cold-starts the actual native-disabled server", { skip: process.env.MULTIVERSE_TEST_CONTAINER_RUNTIME !== "1", timeout: 120_000 }, async () => {
  const evidence = mkdtempSync(join(process.env.MULTIVERSE_TEST_CONTAINER_EVIDENCE_DIRECTORY ?? tmpdir(), "product-container-runtime-"));
  const context = join(evidence, "context"), runtime = join(evidence, "runtime");
  mkdirSync(context); mkdirSync(runtime);
  const env = { PATH: process.env.PATH, ...(process.env.LD_LIBRARY_PATH ? { LD_LIBRARY_PATH: process.env.LD_LIBRARY_PATH } : {}), NODE_ENV: "production" };
  const candidates = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z"], { cwd: repo, encoding: "utf8" }).split("\0").filter(Boolean);
  candidates.push(...files(join(repo, "packages/game/generated")).map(file => relative(repo, file)));
  for (const path of new Set(candidates.filter(included))) { mkdirSync(dirname(join(context, path)), { recursive: true }); cpSync(join(repo, path), join(context, path)); }
  // Stand in for the Dockerfile's sdk stage with this checkout's SDK build (the
  // package test script builds it first): its dist/ and generated/ output only.
  for (const path of [...files(join(repo, "packages/game-server/sdk/dist")), ...files(join(repo, "packages/game-server/sdk/generated"))].map(file => relative(repo, file)).filter(path => !/\/verification\.(json|log)$/.test(path))) {
    mkdirSync(dirname(join(context, path)), { recursive: true }); cpSync(join(repo, path), join(context, path));
  }
  // This dependent packaging branch intentionally does not own server/client
  // qualification changes. Exercise the parent's exact integration entrypoint
  // in the copied context, using current files once that boundary is merged.
  const parent = "0bec90de98b5c299e6fcf952838efadcca90541e";
  const qualificationFiles = ["packages/multiverse/src/server.ts", "packages/game/package.json", "packages/game/web/src/session/qualification.ts", "packages/game/web/src/session/qualification-public.d.ts"];
  const integrated = existsSync(join(repo, qualificationFiles[2]!)) && readFileSync(join(repo, qualificationFiles[0]!), "utf8").includes("@multiverse/game/session-qualification");
  const qualificationSources = qualificationFiles.map(path => {
    assert.ok(included(path));
    const bytes = integrated ? readFileSync(join(repo, path)) : execFileSync("git", ["show", `${parent}:${path}`], { cwd: repo });
    mkdirSync(dirname(join(context, path)), { recursive: true }); writeFileSync(join(context, path), bytes);
    return { path, sha256: createHash("sha256").update(bytes).digest("hex") };
  });
  assert.doesNotMatch(readFileSync(join(context, qualificationFiles[2]!), "utf8"), /^import\s|^export.*\bfrom\s/m, "qualification must remain a pure SDK/React-free runtime boundary");
  writeFileSync(join(evidence, "qualification-inputs.json"), JSON.stringify({ source: integrated ? "current integration files" : parent, files: qualificationSources }, null, 2) + "\n");
  // Build dependencies are copied from existing local locked installs; no npm
  // install, source generation, native command or network bootstrap occurs.
  for (const pkg of ["deck-builder", "multiverse"]) cpSync(join(repo, "packages", pkg, "node_modules"), join(context, "packages", pkg, "node_modules"), { recursive: true, verbatimSymlinks: true });
  // Root workspace links provided by Docker's existing npm-ci stage. Local
  // isolated package installs put these links elsewhere, so recreate them here.
  for (const [name, target] of [["@mtg-ecosystem/deck-builder", "deck-builder"], ["@multiverse/app", "multiverse"], ["@multiverse/game", "game"], ["@multiverse/game-ui", "game-ui"], ["@multiverse/game-server-sdk", "game-server/sdk"]]) {
    const link = join(context, "node_modules", name!); mkdirSync(dirname(link), { recursive: true }); symlinkSync(relative(dirname(link), join(context, "packages", target!)), link);
  }
  const run = (args: string[], cwd = context) => execFileSync(process.execPath, args, { cwd, env, encoding: "utf8", maxBuffer: 8 * 1024 * 1024 });
  writeFileSync(join(evidence, "context-sdk.log"), run(["packages/game/scripts/check-sdk-runtime.mjs", "--tracked-schema"]));
  // The build stage fails closed on a missing or edited pin and on a schema edited without a re-pin.
  const contextNegative = (label: string, path: string, edit: (bytes: Buffer) => Buffer | null) => {
    const file = join(context, path), bytes = readFileSync(file), edited = edit(Buffer.from(bytes));
    if (edited) writeFileSync(file, edited); else unlinkSync(file);
    const broken = spawnSync(process.execPath, ["packages/game/scripts/check-sdk-runtime.mjs", "--tracked-schema"], { cwd: context, env, encoding: "utf8" });
    writeFileSync(join(evidence, `build-stage-${label}.log`), broken.stdout + broken.stderr);
    writeFileSync(file, bytes);
    assert.notEqual(broken.status, 0, `${label} must fail the build stage`);
  };
  contextNegative("missing-qualification", "packages/game/sdk-qualification.json", () => null);
  contextNegative("edited-qualification", "packages/game/sdk-qualification.json", bytes => Buffer.from(bytes.toString("utf8").replace(/("sdk_build_manifest_sha256": ")(.)/, (_, key, digit) => key + (digit === "0" ? "1" : "0"))));
  contextNegative("edited-schema", "packages/game-server/sdk/schema/protocol.schema.json", bytes => { bytes[bytes.length - 2] = bytes[bytes.length - 2] === 0x7d ? 0x20 : 0x7d; return bytes; });
  writeFileSync(join(evidence, "context-build.log"), run(["node_modules/vite/bin/vite.js", "build"], join(context, "packages/multiverse")));
  for (const pkg of ["deck-builder", "multiverse", "game"]) run(["packages/deck-builder/scripts/check-runtime.mjs", "--manifest", "--package", `packages/${pkg}`]);
  const runtimeImports = JSON.parse(readFileSync(join(context, "packages/multiverse/runtime-imports.json"), "utf8")) as { file: string; name: string }[];
  assert.ok(runtimeImports.some(row => row.file === "src/server.ts" && row.name === "@multiverse/game/session-qualification"));
  // Materialize the Dockerfile's final COPY instructions from the isolated
  // build context, substituting existing locked production dependencies below.
  for (const line of dockerfile.split(" AS runtime\n")[1]!.split("\n")) {
    const copy = line.match(/^COPY (?:--from=\S+ )?(\S+) (\S+)$/);
    if (!copy || copy[1]!.includes("node_modules")) continue;
    const source = join(context, copy[1]!.replace(/^\/app\//, ""));
    const target = join(runtime, copy[2]!.replace(/^\.\//, "").replace(/^\//, ""));
    mkdirSync(dirname(target), { recursive: true }); cpSync(source, target, { recursive: true });
  }
  for (const pkg of ["deck-builder", "multiverse"]) {
    const lock = JSON.parse(readFileSync(join(repo, "packages", pkg, "package-lock.json"), "utf8"));
    for (const [path, value] of Object.entries(lock.packages) as [string, { dev?: boolean; link?: boolean }][]) {
      if (!path.startsWith("node_modules/") || value.dev || value.link) continue;
      const target = join(runtime, "packages", pkg, path);
      if (!existsSync(target)) { mkdirSync(dirname(target), { recursive: true }); cpSync(join(context, "packages", pkg, path), target, { recursive: true }); }
    }
  }
  for (const [name, target] of [["@mtg-ecosystem/deck-builder", "deck-builder"], ["@multiverse/game", "game"], ["@multiverse/game-server-sdk", "game-server/sdk"]]) {
    const link = join(runtime, "node_modules", name!); mkdirSync(dirname(link), { recursive: true }); symlinkSync(relative(dirname(link), join(runtime, "packages", target!)), link);
  }
  assert.ok(!existsSync(join(runtime, "packages/game-server/sdk/node_modules")));
  assert.ok(!existsSync(join(runtime, "packages/game-server/tools")));
  assert.ok(!existsSync(join(runtime, "packages/deck-builder/node_modules/typescript")));
  const sandbox = ["--permission", `--allow-fs-read=${runtime}`, `--allow-fs-write=${runtime}`, "--allow-net"];
  const checked = run([...sandbox, "packages/game/scripts/check-sdk-runtime.mjs"], runtime);
  writeFileSync(join(evidence, "runtime-sdk.log"), checked);
  for (const pkg of ["deck-builder", "multiverse", "game"]) writeFileSync(join(evidence, `${pkg}-runtime.log`), run([...sandbox, "packages/deck-builder/scripts/check-runtime.mjs", "--package", `packages/${pkg}`], runtime));
  const qualificationProbe = "import assert from 'node:assert/strict'; import { isQualifiedProductSession } from '@multiverse/game/session-qualification'; assert.equal(isQualifiedProductSession(undefined), false)";
  writeFileSync(join(evidence, "runtime-qualification.log"), run([...sandbox, "--input-type=module", "-e", qualificationProbe], runtime));
  const gameRuntime = files(join(runtime, "packages/game")).map(path => relative(join(runtime, "packages/game"), path)).sort();
  const expectedGameRuntime = ["package.json", "runtime-imports.json", "scripts/check-sdk-runtime.mjs", "sdk-qualification.json", "web/src/session/qualification-public.d.ts", "web/src/session/qualification.ts",
    ...files(join(repo, "packages/game/server")).map(path => relative(join(repo, "packages/game"), path)), "shared/contracts.ts"].sort();
  assert.deepEqual(gameRuntime, expectedGameRuntime);
  const qualifier = join(runtime, "packages/game/web/src/session/qualification.ts"), qualifierBytes = readFileSync(qualifier);
  unlinkSync(qualifier);
  const missingQualifier = spawnSync(process.execPath, [...sandbox, "--input-type=module", "-e", qualificationProbe], { cwd: runtime, env, encoding: "utf8" });
  writeFileSync(join(evidence, "missing-qualification.log"), missingQualifier.stdout + missingQualifier.stderr);
  assert.notEqual(missingQualifier.status, 0); writeFileSync(qualifier, qualifierBytes);
  for (const path of ["game-server/sdk/dist/presentation.schema.json", "game-server/sdk/generated/validators.js", "game/sdk-qualification.json"]) {
    const file = join(runtime, "packages", path), bytes = readFileSync(file); unlinkSync(file);
    const broken = spawnSync(process.execPath, [...sandbox, "packages/game/scripts/check-sdk-runtime.mjs"], { cwd: runtime, env, encoding: "utf8" });
    writeFileSync(join(evidence, `missing-${path.replaceAll("/", "-")}.log`), broken.stdout + broken.stderr);
    assert.notEqual(broken.status, 0, `Missing ${path} must fail in a fresh process`); writeFileSync(file, bytes);
  }
  const data = join(runtime, "disposable-data");
  assert.ok(!existsSync(data));
  const child = spawn(process.execPath, [...sandbox, "../multiverse/src/server.ts"], { cwd: join(runtime, "packages/deck-builder"), env: { ...env, DECKBUILDER_MODE: "local", DECKBUILDER_DATA: data, DECKBUILDER_PORT: "0" }, stdio: ["ignore", "pipe", "pipe"] });
  let stdout = "", stderr = "";
  child.stdout.on("data", chunk => { stdout += chunk; }); child.stderr.on("data", chunk => { stderr += chunk; });
  const closed = new Promise<number | null>(resolve => child.once("close", code => resolve(code)));
  try {
    const started = await new Promise<{ port: number }>((resolve, reject) => {
      const timer = setTimeout(() => reject(Error("Production cold-start deadline")), 15_000);
      child.once("error", reject); child.once("exit", () => { clearTimeout(timer); reject(Error("Production cold-start exited")); });
      child.stdout.on("data", () => { for (const line of stdout.split("\n")) try { const value = JSON.parse(line); if (value.event === "application_started") { clearTimeout(timer); resolve(value); } } catch {} });
    });
    const base = `http://127.0.0.1:${started.port}`;
    for (const path of ["/api/health", "/api/session", "/api/games", "/"]) {
      const response = await fetch(base + path); assert.equal(response.status, 200, path); await response.arrayBuffer();
    }
    assert.ok(existsSync(join(data, "deck-builder.db")));
    assert.equal(lstatSync(join(data, "deck-builder.db")).mode & 0o777, 0o600);
    child.kill("SIGTERM"); assert.equal(await closed, 0);
    writeFileSync(join(evidence, "report.json"), JSON.stringify({ result: "passed", native: "disabled", context, runtime, sdk: JSON.parse(checked), actual_entrypoint: "packages/multiverse/src/server.ts", qualification_source: integrated ? "current integration files" : parent, qualification_sources: qualificationSources, public_qualifier_import: "passed from final runtime layout", filesystem_reads_confined_to_runtime: true, background_children: "denied by Node permission boundary; no refresh/download", http: ["health", "session", "games", "product"], negative_missing_files: ["qualification.ts", "presentation.schema.json", "validators.js", "sdk-qualification.json"], negative_build_stage: ["missing-qualification", "edited-qualification", "edited-schema"] }, null, 2) + "\n");
  } finally {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL"); await closed;
    writeFileSync(join(evidence, "server.stdout.log"), stdout); writeFileSync(join(evidence, "server.stderr.log"), stderr);
    console.log(`Retained production-layout evidence: ${evidence}`);
  }
});
