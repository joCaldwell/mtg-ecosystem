import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

export function inputPath(name: string): string {
  const resolver = fileURLToPath(new URL("../inputs.py", import.meta.url));
  return execFileSync("python3", ["-B", resolver, "path", name], { encoding: "utf8" }).trimEnd();
}

export const frozenInputs = JSON.parse(readFileSync(new URL(
  "../../packages/game-engine/tests/fixtures/compile-inputs-phase1-r7.json", import.meta.url,
), "utf8")) as {
  oracle: { path: string; sha256: string; bytes: number };
  paperEvidence: { path: string; sha256: string; bytes: number };
  rules: { edition: string; sha256: string };
};

export function frozenSource(role: "oracle" | "paperEvidence"): string {
  return inputPath(basename(frozenInputs[role].path));
}

export function archiveBaselinePin() {
  // Existing R7 headers pin cut=r6 and both hashes. This blob is only used
  // by the archive writer's D0 certification.
  const lock = JSON.parse(readFileSync(new URL("../../inputs.lock.json", import.meta.url), "utf8")) as {
    archiveBaseline: string;
    inputs: Record<string, { sha256: string; headerSha256: string; bytes: number }>;
  };
  const file = lock.archiveBaseline;
  const { sha256, headerSha256, bytes } = lock.inputs[file];
  return { file, sha256, headerSha256, bytes };
}
