import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

function pythonInput(...args: string[]): string {
  const resolver = fileURLToPath(new URL("../inputs.py", import.meta.url));
  return execFileSync("python3", ["-B", resolver, ...args], { encoding: "utf8" }).trimEnd();
}

function readLock(): { inputs: Record<string, { sha256: string; bytes: number }> } {
  return JSON.parse(readFileSync(new URL("../../inputs.lock.json", import.meta.url), "utf8"));
}

function lockedEntry(prefix: string, suffix: string): { name: string; sha256: string; bytes: number } {
  const entries = Object.entries(readLock().inputs).filter(([name]) => name.startsWith(prefix) && name.endsWith(suffix));
  if (entries.length !== 1) throw new Error(`Expected one locked input matching ${prefix}*${suffix}, found ${entries.length}`);
  const [name, pin] = entries[0];
  return { name, sha256: pin.sha256, bytes: pin.bytes };
}

export function inputPath(name: string): string {
  return pythonInput("path", name);
}

/** Whether a snapshot file is a locked input with exactly these bytes. */
export function lockedInput(snapshot: { snapshotFile: string; sha256: string; bytes: number }): boolean {
  const pin = readLock().inputs[snapshot.snapshotFile];
  return pin?.sha256 === snapshot.sha256 && pin.bytes === snapshot.bytes;
}

/** The SHA-256 of a locked input, by name. */
export function lockedSha256(name: string): string {
  const pin = readLock().inputs[name];
  if (!pin) throw new Error(`${name} is not a locked input`);
  return pin.sha256;
}

export interface WriterPins {
  oracle: { path: string; sha256: string; bytes: number };
  paperEvidence: { path: string; sha256: string; bytes: number };
  rules: { edition: string; sha256: string };
}

/** Locked Scryfall, paper-evidence and rules pins read directly from inputs.lock.json. */
export function lockedSourcePins(rulesEdition: string, rulesFile: string): WriterPins {
  const oracle = lockedEntry("oracle-source-", ".json");
  const paper = lockedEntry("paper-printing-evidence-", ".json");
  return {
    oracle: { path: oracle.name, sha256: oracle.sha256, bytes: oracle.bytes },
    paperEvidence: { path: paper.name, sha256: paper.sha256, bytes: paper.bytes },
    rules: { edition: rulesEdition, sha256: lockedSha256(rulesFile) },
  };
}

export function frozenSource(role: "oracle" | "paperEvidence"): string {
  const entry = role === "oracle"
    ? lockedEntry("oracle-source-", ".json")
    : lockedEntry("paper-printing-evidence-", ".json");
  return inputPath(entry.name);
}
