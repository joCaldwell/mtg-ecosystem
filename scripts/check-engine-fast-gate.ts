// Shared path selection, direct test-binary execution helpers, and overlapped
// `check:engine` runner used by `check-engine.ts` and `check-engine-end.ts`.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight,
  engineCheckPlans,
  expectedTestTargets,
  measuredCommand,
  onCancelSignal,
  ordinaryHarnesses,
  type CheckPhase,
  type MeasurementOptions,
} from "./check-engine-driver.ts";

// Every path a Rust build, test, lint or `review-diff` reads.
// Pure TS/docs paths under packages/game-server/sdk/{src,scripts} are excluded
// so SDK-only edits run client-typecheck + sdk-qualification without compiling Rust.
export const RUST_AREA = [
  "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rustfmt.toml", ".cargo",
  "clippy.toml", ".clippy.toml",
  "packages/game-engine",
  "packages/game-server/Cargo.toml", "packages/game-server/build.rs",
  "packages/game-server/src", "packages/game-server/tests",
  "packages/game-server/examples", "packages/game-server/tools",
  "packages/game-server/sdk/schema",
  "packages/game/fixtures/foundations-opening/opening-seat0.json",
  "packages/oracle-parser",
  "scripts", "package.json", "package-lock.json", "inputs.lock.json",
] as const;

const scriptsOnly = ["scripts"];
export const PHASE_AREAS: Readonly<Record<string, readonly string[]>> = {
  "sdk-qualification-guard": [
    "packages/game-server/sdk",
    "packages/game-server/src/protocol.rs",
    "packages/game-server/src/protocol",
    "packages/game-engine/crates/view",
    "packages/game",
    "packages/multiverse",
  ],
  "parser-typecheck": ["tsconfig.base.json", "packages/oracle-parser", "scripts", "package.json", "package-lock.json"],
  "client-typecheck": ["packages/game-server/sdk/schema", "packages/game-server/sdk/scripts", "packages/game-server/sdk/src"],
  "archive-parser": ["packages/oracle-parser", "packages/game-engine/tests/fixtures", "package.json", "package-lock.json"],
  "gate-typecheck": ["scripts", "tsconfig.base.json", "package.json", "package-lock.json"],
  "tooling-tests": ["scripts", "package.json", "package-lock.json", "rust-toolchain.toml", ".node-version", "packages/oracle-parser/package.json"],
  "storage-safety": scriptsOnly,
  "frozen-input-store": ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
  "structure-tests": scriptsOnly,
  "cache-tests": scriptsOnly,
  "check-cached-tests": scriptsOnly,
  "deck-harness-tests": ["scripts", "packages/game-engine/tests/fixtures"],
  "review-diff-tests": scriptsOnly,
  "card-compare-tests": scriptsOnly,
  "archive-cut-tests": ["scripts", "inputs.lock.json", "packages/game-engine/tests/fixtures"],
  "stage-deck-tests": scriptsOnly,
  "blocker-probe-tests": scriptsOnly,
  "documentation-tests": scriptsOnly,
};

const within = (file: string, area: readonly string[]) => area.some(entry => file === entry || file.startsWith(`${entry}/`));

/** Paths changed since `baseCommit` (default: merge base with origin/main), or null when absent. */
export function changedPaths(root: string, baseCommit?: string | null): string[] | null {
  const git = (...args: string[]) => {
    const result = spawnSync("git", ["--no-optional-locks", ...args], { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    return result.status === 0 ? result.stdout : null;
  };
  const base = baseCommit ?? git("merge-base", "HEAD", "refs/remotes/origin/main")?.trim();
  if (!base) return null;
  const committed = git("diff", "--name-only", "--no-renames", "-z", base, "HEAD");
  const status = git("status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all");
  if (committed === null || status === null) return null;
  const files = [...committed.split("\0"), ...status.split("\0").map(entry => entry.slice(3))].filter(Boolean);
  return [...new Set(files)].sort();
}

export interface BuiltArtifact {
  name: string;
  kind: string[];
  pkgName: string;
  pkgVersion: string;
  executable: string;
  manifestPath: string;
}

export interface TestBinaryResult {
  name: string;
  pkgName: string;
  kind: string[];
  code: number;
  signal: NodeJS.Signals | null;
  passed: number;
  wallSeconds: number;
}

const targetId = (bin: { pkgName: string; name: string }) => `${bin.pkgName}/${bin.name}`;

/**
 * Package name and version from a Cargo package id: spec form or legacy form.
 * https://doc.rust-lang.org/cargo/reference/pkgid-spec.html
 */
export function parsePackageId(id: string): { name: string; version: string } | null {
  const spec = /^[a-z+]+:\/\/[^#]*?([^/#]+)#(?:([^@#/]+)@)?([^@#/\s]+)$/.exec(id);
  if (spec) return { name: spec[2] ?? spec[1], version: spec[3] };
  const legacy = /^(\S+) (\S+) \(.+\)$/.exec(id);
  return legacy ? { name: legacy[1], version: legacy[2] } : null;
}

export interface RustRuntime {
  cargo: string | null;
  hostLib: string | null;
}

export function probeRustRuntime(env: NodeJS.ProcessEnv): RustRuntime {
  const printed = spawnSync("rustc", ["--print", "sysroot", "--print", "host-tuple"], { env, encoding: "utf8" });
  const [sysroot, host] = printed.status === 0 ? printed.stdout.trim().split("\n") : [];
  if (!sysroot || !host) return { cargo: null, hostLib: null };
  const cargo = path.join(sysroot, "bin", "cargo");
  return { cargo: fs.existsSync(cargo) ? cargo : null, hostLib: path.join(sysroot, "lib", "rustlib", host, "lib") };
}

/**
 * The runtime variables `cargo test` gives a test process, apart from manifest metadata text.
 * https://doc.rust-lang.org/cargo/reference/environment-variables.html#environment-variables-cargo-sets-for-crates
 */
export function cargoRuntimeEnv(bin: BuiltArtifact, runtime: RustRuntime, inherited: NodeJS.ProcessEnv): Record<string, string> {
  const semver = /^(\d+)\.(\d+)\.(\d+)(?:-([^+]*))?/.exec(bin.pkgVersion);
  const libraryPath = [path.dirname(path.dirname(bin.executable)), runtime.hostLib, inherited.LD_LIBRARY_PATH].filter(Boolean).join(path.delimiter);
  return {
    ...(runtime.cargo ? { CARGO: runtime.cargo } : {}),
    CARGO_MANIFEST_DIR: path.dirname(bin.manifestPath),
    CARGO_MANIFEST_PATH: bin.manifestPath,
    CARGO_PKG_NAME: bin.pkgName,
    CARGO_PKG_VERSION: bin.pkgVersion,
    CARGO_PKG_VERSION_MAJOR: semver?.[1] ?? "",
    CARGO_PKG_VERSION_MINOR: semver?.[2] ?? "",
    CARGO_PKG_VERSION_PATCH: semver?.[3] ?? "",
    CARGO_PKG_VERSION_PRE: semver?.[4] ?? "",
    LD_LIBRARY_PATH: libraryPath,
  };
}

export function missingExpectedTargets(
  binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[],
  expected: readonly (readonly [string, string])[] = expectedTestTargets,
): string[] {
  const present = new Set(binaries.map(targetId));
  return expected.map(([pkgName, name]) => targetId({ pkgName, name })).filter(id => !present.has(id));
}

export function validateHarnessResults(
  binaries: readonly Pick<BuiltArtifact, "name" | "pkgName">[],
  results: readonly TestBinaryResult[],
  expected: readonly (readonly [string, string])[] = expectedTestTargets,
): { ok: boolean; failed: string | null; reason: string | null } {
  const missingBuilt = missingExpectedTargets(binaries, expected);
  if (missingBuilt.length) {
    return {
      ok: false,
      failed: `missing:${missingBuilt.join(",")}`,
      reason: `workspace-tests: missing expected test binaries: ${missingBuilt.join(", ")}`,
    };
  }
  const failedRun = results.find(r => r.code !== 0);
  if (failedRun) {
    return { ok: false, failed: `test:${failedRun.name}`, reason: null };
  }
  const expectedNames = new Set(expected.map(([, name]) => name));
  const zeroPassed = results.filter(r => r.passed <= 0).map(targetId);
  const passedNames = new Set(results.filter(r => r.passed > 0).map(r => r.name));
  const missingOrdinary = ordinaryHarnesses.filter(name => expectedNames.has(name) && !passedNames.has(name));
  const missingAll = [...new Set([...missingOrdinary, ...zeroPassed])];
  if (missingAll.length) {
    return {
      ok: false,
      failed: `missing:${missingAll.join(",")}`,
      reason: `workspace-tests: missing passing tests for ${missingAll.join(", ")}`,
    };
  }
  return { ok: true, failed: null, reason: null };
}

export function parsePassedCount(stdout: string): number {
  let passed = 0;
  for (const raw of stdout.split("\n")) {
    const line = stripVTControlCharacters(raw).trimStart();
    const match = /^test result: ok\. (\d+) passed;/.exec(line);
    if (match) passed = Number(match[1]);
  }
  return passed;
}

export async function runPool<T, R>(
  items: readonly T[],
  limit: number,
  fn: (item: T) => Promise<R>,
  shouldStop?: () => boolean,
): Promise<R[]> {
  const results: R[] = [];
  let next = 0;
  const workers = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (next < items.length && !shouldStop?.()) {
      const index = next++;
      results[index] = await fn(items[index]);
    }
  });
  await Promise.all(workers);
  return results.filter((r): r is R => r !== undefined);
}

/**
 * Overlapped `check:engine` mode: after cache-preflight under the held lock,
 * runs the non-Cargo guards in parallel alongside the sequential Cargo checks
 * (`rust-check`, then `production-check`). Coverage equals `engineCheckPlans.check`.
 */
export async function runFastCheck(
  options: MeasurementOptions,
  changed: readonly string[] | null = null,
): Promise<{ code: number; completed: string[]; failed: string | null }> {
  const completed: string[] = [];
  const env = options.env ?? process.env;
  let cancelledSignal: NodeJS.Signals | null = null;
  const detachCancel = onCancelSignal(signal => { cancelledSignal = signal; });
  const isCancelled = () => cancelledSignal !== null;
  const cancelledCode = () => 128 + os.constants.signals[cancelledSignal!];
  const finish = (code: number, failed: string | null) => ({ code, completed, failed });

  try {
    const preflight = await measuredCommand(cachePreflight.label, cachePreflight.command, [...cachePreflight.args], {
      ...options,
      lockFd: options.lockFd,
      env: options.lockFd !== undefined ? { ...env, MTG_ENGINE_LOCK_FD: "3" } : env,
    });
    if (preflight.code !== 0) return finish(preflight.code ?? 1, cachePreflight.label);
    completed.push(cachePreflight.label);

    const phases = engineCheckPlans.check.phases.filter(p => p.label !== cachePreflight.label);
    const cargoPhases = phases.filter(p => p.command === "cargo");
    const nonCargoPhases = phases.filter(p =>
      p.command !== "cargo" && (changed === null || !PHASE_AREAS[p.label] || changed.some(file => within(file, PHASE_AREAS[p.label]))));
    const phaseEnv = (p: CheckPhase) => (p.env ? { ...env, ...p.env } : env);
    const overlapped = { ...options, env, lockFd: undefined, concurrency: "overlapped:check" };

    const runCargoLane = async (): Promise<{ code: number; failed: string | null }> => {
      for (const p of cargoPhases) {
        if (isCancelled()) return { code: cancelledCode(), failed: "cancelled" };
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...overlapped, env: phaseEnv(p) });
        if (res.code !== 0) return { code: res.code ?? 1, failed: p.label };
        completed.push(p.label);
      }
      return { code: 0, failed: null };
    };
    const runGuardLane = async (): Promise<{ code: number; failed: string | null }> => {
      let anyFailed = false;
      const results = await runPool(nonCargoPhases, 6, async p => {
        const res = await measuredCommand(p.label, p.command, [...p.args], { ...overlapped, env: phaseEnv(p) });
        const code = res.code ?? 1;
        if (code === 0) completed.push(p.label);
        else anyFailed = true;
        return { label: p.label, code };
      }, () => anyFailed || isCancelled());
      const failed = results.find(r => r.code !== 0);
      return failed ? { code: failed.code, failed: failed.label } : { code: 0, failed: null };
    };

    const [cargoResult, guardResult] = await Promise.all([runCargoLane(), runGuardLane()]);
    if (isCancelled()) return finish(cancelledCode(), "cancelled");
    if (guardResult.code !== 0) return finish(guardResult.code, guardResult.failed);
    if (cargoResult.code !== 0) return finish(cargoResult.code, cargoResult.failed);
    return finish(0, null);
  } finally {
    detachCancel();
  }
}
