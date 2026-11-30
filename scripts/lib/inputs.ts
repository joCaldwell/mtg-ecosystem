import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

export function inputPath(name: string): string {
  const resolver = fileURLToPath(new URL("../inputs.py", import.meta.url));
  return execFileSync("python3", ["-B", resolver, "path", name], { encoding: "utf8" }).trimEnd();
}

export function frozenSource(role: "oracle" | "paperEvidence"): string {
  const manifest = JSON.parse(readFileSync(new URL(
    "../../packages/game-engine/tests/fixtures/compile-inputs-phase1-r5.json", import.meta.url,
  ), "utf8")) as Record<typeof role, { path: string }>;
  return inputPath(basename(manifest[role].path));
}
