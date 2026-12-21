// The `multiverse-server` download: its build.json, the payload digest the
// server reports to the site, and `multiverse-server update`, which installs
// the download the site asked for (docs/self-hosted-server.md). The bytes come
// from GitHub; their SHA-256 comes from the site the owner already trusts, so
// neither alone can change what runs. Nothing is installed until every file
// matches.
import { createHash } from "node:crypto";
import { closeSync, constants, linkSync, lstatSync, mkdirSync, openSync, readdirSync, readFileSync, readlinkSync, renameSync, rmdirSync, rmSync, symlinkSync, unlinkSync, writeFileSync, writeSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { setImmediate } from "node:timers/promises";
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
  if (!b || typeof b !== "object" || typeof b.build !== "string" || !/^[a-f0-9]{40}$/.test(b.build) || !Number.isSafeInteger(b.release) || b.release <= 0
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
  return { lock: join(directory, "update.lock"), running: join(directory, "running"), interrupted: join(directory, "interrupted.tar.gz") };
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

/** Preserve only the original bytes on an intentional stop during handoff.
 * Never trust an unpacked tree as a substitute for the site's checksum. */
export function saveInterrupted(root: string, archive: Buffer) {
  try { writeFileSync(stateOf(root).interrupted, archive, { flag: "wx", mode: 0o600 }); }
  catch (error) { console.error(`Could not save the interrupted download: ${error}`); }
}

/** Reads the download into memory, refusing more than `release.bytes`. */
async function download(root: string, release: ServerRelease, signal: AbortSignal): Promise<Buffer> {
  const path = stateOf(root).interrupted;
  const cached = lstatSync(path, { throwIfNoEntry: false });
  if (cached) {
    try {
      if (cached.isFile() && cached.size === release.bytes) {
        const bytes = readFileSync(path);
        if (sha256(bytes) === release.sha256) return bytes;
      }
    } finally { rmSync(path, { force: true }); }
  }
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

/** Rollback could not restore the selected build. Keep both for recovery. */
export class InstallBroken extends Error {}

const launcher = "multiverse-server";
export const buildPath = (root: string, id: string) => join(root, "builds", id);

/** The only commit point, also used for rollback. Both builds remain intact. */
function select(root: string, id: string) {
  const pending = join(root, ".current.pending");
  rmSync(pending, { force: true });
  symlinkSync(join("builds", id), pending);
  renameSync(pending, join(root, "current"));
}

function stage(root: string, id: string, write: (dir: string) => void) {
  const builds = join(root, "builds"), pending = join(builds, ".pending");
  mkdirSync(builds, { recursive: true });
  if (!lstatSync(builds).isDirectory()) throw new Error("Expected an install builds directory");
  rmSync(pending, { recursive: true, force: true });
  mkdirSync(pending);
  try {
    write(pending);
    const target = buildPath(root, id);
    // A previous interrupted attempt may have staged this exact release.
    rmSync(target, { recursive: true, force: true });
    renameSync(pending, target);
  } catch (error) { rmSync(pending, { recursive: true, force: true }); throw error; }
}

function activate(root: string, id: string, signal?: AbortSignal) {
  try {
    signal?.throwIfAborted();
    select(root, id);
  } catch (error) { rmSync(buildPath(root, id), { recursive: true, force: true }); throw error; }
}

/** A flat ustar also works with the original updater, which refuses links.
 * On first launch link its verified files into place before retiring any. */
export function prepareInstall(root: string, selected: string, build: PackagedBuild) {
  const pointer = join(root, "current");
  if (selected === root) {
    const unlock = lockInstall(root);
    try {
      if (lstatSync(pointer, { throwIfNoEntry: false })) throw new Error("Another launch selected a build. Start again.");
      const paths = [...build.files.map(file => file.path), MANIFEST_FILE];
      stage(root, build.build, dir => {
        for (const path of paths) {
          mkdirSync(dirname(join(dir, path)), { recursive: true });
          linkSync(join(root, path), join(dir, path));
        }
      });
      activate(root, build.build);
      const dirs = new Set<string>();
      for (const path of paths) {
        if (path === launcher) continue;
        try { unlinkSync(join(root, path)); } catch { continue; }
        for (let d = dirname(path); d !== "."; d = dirname(d)) dirs.add(d);
      }
      for (const d of [...dirs].sort().reverse()) {
        try { rmdirSync(join(root, d)); } catch { /* leave any unrelated files */ }
      }
    } finally { unlock(); }
  } else if (selected !== buildPath(root, build.build) || readlinkSync(pointer) !== join("builds", build.build)) {
    throw new Error("The selected build changed. Start again.");
  }
  if (build.files.find(file => file.path === launcher)?.sha256 !== sha256(readFileSync(join(root, launcher)))) {
    throw new Error("The installed launcher does not match build.json");
  }
}

/** Called only after the new host connects, or a manual install commits. */
export function pruneBuilds(root: string, active: string, previous: string) {
  try {
    for (const id of readdirSync(join(root, "builds"))) {
      if (/^[a-f0-9]{40}$/.test(id) && id !== active && id !== previous) rmSync(buildPath(root, id), { recursive: true, force: true });
    }
  } catch (error) { console.error(`Could not remove an older build: ${error}`); }
}

export function rollback(root: string, previous: string, failed: string) {
  try { select(root, previous); }
  catch (error) {
    throw new InstallBroken(`Could not restore current (${error}). Point ${join(root, "current")} at ${buildPath(root, previous)}. The attempted build remains at ${buildPath(root, failed)}.`);
  }
  try { rmSync(buildPath(root, failed), { recursive: true, force: true }); }
  catch (error) { console.error(`Could not remove the failed build: ${error}`); }
}

/** Under the install lock, stage the exact bytes hashed and select them in
 * place. The caller holds the lock through restart or rollback. */
export async function installRelease(root: string, current: PackagedBuild, release: ServerRelease, signal: AbortSignal) {
  if (release.release <= current.release || release.build === current.build) throw new Error(`The site offered ${release.build.slice(0, 12)}, which is not newer than this build.`);
  const archive = await download(root, release, signal);
  const files = readArchive(archive);
  const built = verifyPackage(files);
  if (built.build !== release.build || built.release !== release.release) throw new Error("The download names a different build");
  if (!files.get(launcher)?.data.equals(readFileSync(join(root, launcher)))) throw new Error("The download needs a different launcher");
  if (!files.get("bin/node")?.executable || !files.get(ENGINE_FILE)?.executable || !files.has("app/self-hosted-main.mjs")) throw new Error("The download is missing its server executable");
  if (readlinkSync(join(root, "current")) !== join("builds", current.build)) throw new Error("The selected build changed");
  signal.throwIfAborted();
  stage(root, built.build, dir => {
    for (const [path, file] of files) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), file.data, { flag: "wx", mode: file.executable ? 0o755 : 0o644 });
    }
    signal.throwIfAborted();
  });
  // Let pending disconnect, withdrawal or shutdown notifications through
  // after the synchronous archive verification and writes.
  await setImmediate();
  activate(root, built.build, signal);
  return { manifest: built, archive, offer: release };
}
