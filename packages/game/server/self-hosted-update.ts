// `multiverse-server update`: install the download the site asked for
// (docs/self-hosted-server.md, Phase 1 answers). The bytes come from GitHub;
// their SHA-256 comes from the site the owner already trusts, so neither alone
// can change what runs. Nothing is installed until the archive matches.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, constants, existsSync, fsyncSync, mkdirSync, openSync, readFileSync, renameSync, rmSync, writeSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import type { ServerRelease } from "./relay-protocol.ts";

export interface PackagedBuild {
  /** The commit the download was built from. */
  build: string;
}

/** Streams the download into `part`, refusing more than `release.bytes`. */
async function download(release: ServerRelease, part: string, signal: AbortSignal): Promise<void> {
  const response = await fetch(release.url, { redirect: "follow", signal });
  if (!response.ok || !response.body) throw new Error(`GitHub answered ${response.status} for ${release.url}`);
  const hash = createHash("sha256");
  const fd = openSync(part, constants.O_WRONLY | constants.O_CREAT | constants.O_TRUNC | constants.O_NOFOLLOW, 0o600);
  let size = 0;
  try {
    for await (const chunk of response.body as AsyncIterable<Uint8Array>) {
      size += chunk.length;
      if (size > release.bytes) throw new Error("The download is larger than the site said");
      hash.update(chunk);
      for (let written = 0; written < chunk.length;) written += writeSync(fd, chunk, written);
    }
    fsyncSync(fd);
  } finally { closeSync(fd); }
  if (size !== release.bytes || hash.digest("hex") !== release.sha256) throw new Error("The download does not match the build the site asked for");
}

/** Replaces the install at `root` with `release`, keeping it on any failure. */
export async function installRelease(root: string, data: string, release: ServerRelease, signal: AbortSignal, log: (line: string) => void): Promise<void> {
  const part = join(data, "update.tar.gz");
  const staging = join(dirname(root), `.${basename(root)}-${release.build.slice(0, 12)}`);
  const previous = join(dirname(root), `.${basename(root)}-previous`);
  try {
    log(`Downloading ${release.url}`);
    await download(release, part, signal);
    log("✓ Checksum matches the site's");
    rmSync(staging, { recursive: true, force: true });
    mkdirSync(staging, { mode: 0o755 });
    // GNU tar strips leading "/" and "../" from member names.
    execFileSync("tar", ["-xzf", part, "-C", staging, "--no-same-owner", "--no-same-permissions"], { stdio: ["ignore", "ignore", "inherit"] });
    const unpacked = join(staging, "multiverse-server");
    const built = JSON.parse(readFileSync(join(unpacked, "build.json"), "utf8")) as PackagedBuild;
    if (built.build !== release.build) throw new Error("The download names a different build");
    rmSync(previous, { recursive: true, force: true });
    renameSync(root, previous);
    try { renameSync(unpacked, root); } catch (error) { renameSync(previous, root); throw error; }
    rmSync(previous, { recursive: true, force: true });
  } finally {
    rmSync(staging, { recursive: true, force: true });
    rmSync(part, { force: true });
  }
}

/** True while another process still runs from this data directory. */
export function serverRunning(pidFile: string): boolean {
  if (!existsSync(pidFile)) return false;
  const pid = Number(readFileSync(pidFile, "utf8"));
  if (!Number.isSafeInteger(pid) || pid <= 1 || pid === process.pid) return false;
  try { process.kill(pid, 0); return true; } catch { return false; }
}
