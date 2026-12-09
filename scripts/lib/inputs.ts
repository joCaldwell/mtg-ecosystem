import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

function pythonInput(...args: string[]): string {
  const resolver = fileURLToPath(new URL("../inputs.py", import.meta.url));
  return execFileSync("python3", ["-B", resolver, ...args], { encoding: "utf8" }).trimEnd();
}

export function inputPath(name: string): string {
  return pythonInput("path", name);
}

/** Whether a snapshot file is a locked input with exactly these bytes. */
export function lockedInput(snapshot: { snapshotFile: string; sha256: string; bytes: number }): boolean {
  const lock = JSON.parse(readFileSync(new URL("../../inputs.lock.json", import.meta.url), "utf8"));
  const pin = lock.inputs[snapshot.snapshotFile];
  return pin?.sha256 === snapshot.sha256 && pin.bytes === snapshot.bytes;
}

/** The SHA-256 of a locked input, by name. */
export function lockedSha256(name: string): string {
  const pin = JSON.parse(readFileSync(new URL("../../inputs.lock.json", import.meta.url), "utf8")).inputs[name];
  if (!pin) throw new Error(`${name} is not a locked input`);
  return pin.sha256;
}

export interface WriterPins {
  oracle: { path: string; sha256: string; bytes: number };
  paperEvidence: { path: string; sha256: string; bytes: number };
  rules: { edition: string; sha256: string };
}

export function currentInputs(): WriterPins & { archive: { file: string; sha256: string; headerSha256: string; bytes: number } } {
  return JSON.parse(readFileSync(pythonInput("current-compile-inputs"), "utf8"));
}

export function frozenSource(role: "oracle" | "paperEvidence"): string {
  return inputPath(basename(currentInputs()[role].path));
}

export function currentPredecessor() {
  const compile = currentInputs().archive;
  const [current] = JSON.parse(readFileSync(new URL(
    "../../packages/game-engine/tests/fixtures/accepted-archives.json", import.meta.url,
  ), "utf8"));
  if (current.cut !== "r7" || compile.sha256 !== current.file_sha256 ||
      compile.headerSha256 !== current.manifest_sha256 || compile.bytes !== current.r6.file_bytes)
    throw new Error("Compile manifest disagrees with the current archive registration");
  return { file: inputPath(compile.file), name: compile.file, bytes: compile.bytes,
    baseline: { cut: "r7" as const, manifestSha256: current.manifest_sha256 as string, fileSha256: current.file_sha256 as string } };
}
