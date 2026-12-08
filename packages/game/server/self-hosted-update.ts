// The `multiverse-server` download: its build.json, the payload digest the
// server reports to the site, and `multiverse-server update`, which installs
// the download the site asked for (docs/self-hosted-server.md). The bytes come
// from GitHub; their SHA-256 comes from the site the owner already trusts, so
// neither alone can change what runs. Nothing is installed until every file
// matches.
import { createHash } from "node:crypto";
import { closeSync, constants, mkdirSync, openSync, readdirSync, readFileSync, renameSync, rmSync, unlinkSync, writeFileSync, writeSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";
import type { GameIdentity } from "../shared/contracts.ts";
import { validIdentity, type ServerRelease } from "./relay-protocol.ts";

/** The engine binary: its bytes vary between builds of one commit, so its
 * source identity (engine and server build ids) stands for it instead. */
export const ENGINE_FILE = "bin/mtg-server";
export const MANIFEST_FILE = "build.json";
export interface PackagedFile { path: string; sha256: string }
/** build.json at the root of the download (scripts/server-release.mjs). */
export interface PackagedBuild {
  /** The commit it was built from. */
  build: string;
  /** The commit's committer time in seconds. Publishing only moves it forward,
   * and a server never installs a release that does not. */
  release: number;
  identity: GameIdentity;
  /** payloadDigest(files): everything that runs apart from the engine binary. */
  payload_sha256: string;
  node: string;
  files: PackagedFile[];
}
const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");
const SEGMENT = /^[A-Za-z0-9@_-][A-Za-z0-9@._-]*$/;
const safePath = (path: unknown): path is string => typeof path === "string" && path.length <= 255 && path.split("/").every(part => SEGMENT.test(part) && part !== "." && part !== "..");

/** One digest over the launcher, Node runtime, bundled server, automated seat
 * worker and presentation producer: sha256sum-style lines in path order. */
export function payloadDigest(files: readonly PackagedFile[]): string {
  const lines = files.filter(file => file.path !== ENGINE_FILE).map(file => `${file.sha256}  ${file.path}\n`).sort();
  return sha256(Buffer.from(lines.join("")));
}

function parseBuild(value: unknown): PackagedBuild {
  const b = value as PackagedBuild;
  if (!b || typeof b !== "object" || !/^[a-f0-9]{40}$/.test(String(b.build)) || !Number.isSafeInteger(b.release) || b.release <= 0
    || !validIdentity(b.identity) || !/^[a-f0-9]{64}$/.test(String(b.payload_sha256)) || typeof b.node !== "string" || !Array.isArray(b.files)) throw new Error("build.json is not a Multiverse Server build");
  const paths = new Set<string>();
  for (const file of b.files) {
    if (!safePath(file?.path) || file.path === MANIFEST_FILE || paths.has(file.path) || !/^[a-f0-9]{64}$/.test(String(file.sha256))) throw new Error("build.json lists an invalid file");
    paths.add(file.path);
  }
  if (!paths.has(ENGINE_FILE) || payloadDigest(b.files) !== b.payload_sha256) throw new Error("build.json's payload digest does not match its files");
  return b;
}

/** The regular files of a download, by path inside `multiverse-server/`. Only
 * POSIX ustar regular files and directories: links, devices, extended headers
 * and absolute or `..` names are refused. */
export function readArchive(gzip: Uint8Array): Map<string, { executable: boolean; data: Buffer }> {
  const tar = gunzipSync(gzip, { maxOutputLength: 1 << 30 });
  const text = (header: Buffer, start: number, length: number) => {
    const raw = header.subarray(start, start + length), end = raw.indexOf(0);
    return raw.subarray(0, end < 0 ? length : end).toString("utf8");
  };
  const octal = (header: Buffer, start: number, length: number) => {
    const value = text(header, start, length).trim();
    if (!/^[0-7]{1,12}$/.test(value)) throw new Error("The download has a corrupt tar header");
    return parseInt(value, 8);
  };
  const files = new Map<string, { executable: boolean; data: Buffer }>();
  for (let at = 0; ;) {
    if (at + 512 > tar.length) throw new Error("The download is truncated");
    const header = tar.subarray(at, at + 512);
    if (header.every(byte => byte === 0)) return files;
    let sum = 0;
    for (let i = 0; i < 512; i++) sum += i >= 148 && i < 156 ? 32 : header[i]!;
    if (sum !== octal(header, 148, 8) || text(header, 257, 6) !== "ustar") throw new Error("The download has a corrupt tar header");
    const name = [text(header, 345, 155), text(header, 0, 100)].filter(Boolean).join("/").replace(/\/$/, "");
    const type = header[156], size = octal(header, 124, 12), mode = octal(header, 100, 8);
    at += 512;
    if (at + size > tar.length) throw new Error("The download is truncated");
    if (name !== "multiverse-server" && !(name.startsWith("multiverse-server/") && safePath(name.slice("multiverse-server/".length)))) throw new Error(`The download holds an unexpected path: ${JSON.stringify(name.slice(0, 120))}`);
    if (type === 0x35 /* directory */) { if (size !== 0) throw new Error("The download has a corrupt directory"); }
    else if (type === 0x30 || type === 0) {
      const path = name.slice("multiverse-server/".length);
      if (name === "multiverse-server" || files.has(path)) throw new Error("The download repeats a file");
      files.set(path, { executable: (mode & 0o111) !== 0, data: tar.subarray(at, at + size) });
    } else throw new Error("The download holds a link or special file");
    at += Math.ceil(size / 512) * 512;
  }
}

/** build.json, after checking that the files are exactly the ones it lists. */
export function verifyPackage(files: ReadonlyMap<string, { data: Uint8Array }>): PackagedBuild {
  const manifest = files.get(MANIFEST_FILE);
  if (!manifest) throw new Error("The download has no build.json");
  let value: unknown;
  try { value = JSON.parse(Buffer.from(manifest.data).toString("utf8")); } catch { throw new Error("build.json is not JSON"); }
  const build = parseBuild(value);
  if (files.size !== build.files.length + 1) throw new Error("The download holds files build.json does not list");
  for (const file of build.files) {
    const found = files.get(file.path);
    if (!found || sha256(found.data) !== file.sha256) throw new Error(`${file.path} does not match build.json`);
  }
  return build;
}

/** build.json of the install at `root`, after hashing every file it lists. */
export function verifyInstall(root: string): PackagedBuild {
  const build = parseBuild(JSON.parse(readFileSync(join(root, MANIFEST_FILE), "utf8")));
  for (const file of build.files) if (sha256(readFileSync(join(root, file.path))) !== file.sha256) throw new Error(`${join(root, file.path)} changed since it was built`);
  return build;
}

// Install-level state beside the install, so servers using different --data
// directories still see each other and every update.
const stateOf = (root: string) => {
  const directory = join(dirname(root), `.${basename(root)}-state`);
  mkdirSync(join(directory, "running"), { recursive: true, mode: 0o700 });
  return { lock: join(directory, "update.lock"), running: join(directory, "running") };
};
const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch (error) { return (error as NodeJS.ErrnoException).code === "EPERM"; } };
const pidAt = (path: string) => { try { const pid = Number(readFileSync(path, "utf8")); return Number.isSafeInteger(pid) && pid > 1 ? pid : null; } catch { return null; } };

/** True while another process runs from the data directory owning `pidFile`. */
export function serverRunning(pidFile: string): boolean {
  const pid = pidAt(pidFile);
  return pid !== null && pid !== process.pid && alive(pid);
}

/** Marks a server as running from `root` until the returned release. Null
 * when an update of this install is under way. */
export function markRunning(root: string): (() => void) | null {
  const state = stateOf(root), mark = join(state.running, String(process.pid));
  writeFileSync(mark, String(process.pid), { mode: 0o600 });
  const release = () => rmSync(mark, { force: true });
  // Marked first, then checked: an update that locked first sees this mark.
  const updater = pidAt(state.lock);
  if (updater !== null && updater !== process.pid && alive(updater)) { release(); return null; }
  return release;
}

/** Takes the install's update lock and checks no server runs from it; the
 * returned function releases the lock. */
export function lockInstall(root: string): () => void {
  const state = stateOf(root);
  for (let attempt = 0; ; attempt++) {
    try {
      const fd = openSync(state.lock, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o600);
      try { writeSync(fd, String(process.pid)); } finally { closeSync(fd); }
      break;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST" || attempt > 0) throw error;
      const holder = pidAt(state.lock);
      if (holder !== null && alive(holder)) throw new Error(`Another update of this install is running (process ${holder}).`);
      unlinkSync(state.lock);
    }
  }
  const unlock = () => { if (pidAt(state.lock) === process.pid) rmSync(state.lock, { force: true }); };
  const running = readdirSync(state.running).map(Number).filter(pid => {
    if (!Number.isSafeInteger(pid) || pid === process.pid) return false;
    if (alive(pid)) return true;
    rmSync(join(state.running, String(pid)), { force: true });
    return false;
  });
  if (running.length) { unlock(); throw new Error(`Stop the Multiverse Server running from this install first (process ${running.join(", ")}).`); }
  return unlock;
}

/** Reads the download into memory, refusing more than `release.bytes`. */
async function download(release: ServerRelease, signal: AbortSignal): Promise<Buffer> {
  const response = await fetch(release.url, { redirect: "follow", signal });
  if (!response.ok || !response.body) throw new Error(`GitHub answered ${response.status} for ${release.url}`);
  const bytes = Buffer.alloc(release.bytes);
  let size = 0;
  for await (const chunk of response.body as AsyncIterable<Uint8Array>) {
    if (size + chunk.length > release.bytes) throw new Error("The download is larger than the site said");
    bytes.set(chunk, size); size += chunk.length;
  }
  if (size !== release.bytes || sha256(bytes) !== release.sha256) throw new Error("The download does not match the build the site asked for");
  return bytes;
}

/** What `update` may install after a hello: only the download the site offers
 * now, and only when it is newer than the running build. Anything else
 * replaces a saved offer with none. */
export function installableOffer(required: boolean, release: ServerRelease | null, current: PackagedBuild | undefined): ServerRelease | null {
  return required && release && current && release.release > current.release ? release : null;
}

/** The install is neither the old build nor the new one. */
export class InstallBroken extends Error {}

/** Replaces the install at `root` (running `current`) with `release`. Throws
 * with the install unchanged, or InstallBroken if it could not be restored;
 * resolves with a note when the old copy could not be removed. */
export async function installRelease(root: string, current: PackagedBuild, release: ServerRelease, signal: AbortSignal, log: (line: string) => void): Promise<string | null> {
  if (release.release <= current.release) throw new Error(`The site offered ${release.build.slice(0, 12)}, which is not newer than this build.`);
  log(`Downloading ${release.url}`);
  // The bytes hashed are the bytes unpacked: nothing is read back from disk.
  const files = readArchive(await download(release, signal));
  log("✓ Checksum matches the site's");
  const built = verifyPackage(files);
  if (built.build !== release.build || built.release !== release.release) throw new Error("The download names a different build");
  log("✓ Every file matches its build.json");
  const staging = join(dirname(root), `.${basename(root)}-${release.build.slice(0, 12)}`);
  const previous = join(dirname(root), `.${basename(root)}-previous`);
  try {
    rmSync(staging, { recursive: true, force: true });
    for (const [path, file] of files) {
      mkdirSync(dirname(join(staging, path)), { recursive: true, mode: 0o755 });
      writeFileSync(join(staging, path), file.data, { flag: "wx", mode: file.executable ? 0o755 : 0o644 });
    }
    rmSync(previous, { recursive: true, force: true });
    renameSync(root, previous);
  } catch (error) { rmSync(staging, { recursive: true, force: true }); throw error; }
  try { renameSync(staging, root); }
  catch (error) {
    try { renameSync(previous, root); }
    catch { throw new InstallBroken(`The previous build is at ${previous} and the new one at ${staging}; move one of them to ${root}.`); }
    rmSync(staging, { recursive: true, force: true });
    throw error;
  }
  try { rmSync(previous, { recursive: true, force: true }); return null; }
  catch { return `The previous build is still at ${previous}; delete it when convenient.`; }
}
