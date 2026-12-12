// One foreground owner of the install mark and data pid across child restarts.
import { fork, type ChildProcess } from "node:child_process";
import { existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import { readPrivate, writePrivate } from "./native-private.ts";
import { parseRelease, type ServerRelease } from "./relay-protocol.ts";
import { buildPath, installRelease, lockInstall, prepareInstall, pruneBuilds, rollback, saveInterrupted, type PackagedBuild } from "./self-hosted-update.ts";

const deadline = () => AbortSignal.timeout(15 * 60_000);
const short = (build: PackagedBuild | ServerRelease) => build.build.slice(0, 12);
const reason = (error: unknown) => error instanceof Error ? error.message : String(error);

export async function manualUpdate(root: string, selected: string, current: PackagedBuild, path: string) {
  prepareInstall(root, selected, current);
  const unlock = lockInstall(root);
  try {
    const offer = existsSync(path) ? parseRelease(JSON.parse(readPrivate(path))) : null;
    if (!offer) throw new Error("No update is waiting.");
    if (offer.release <= current.release) {
      rmSync(path, { force: true });
      throw new Error("The waiting update is not newer than this build.");
    }
    console.log(`Updating to ${short(offer)}…`);
    const { manifest: next } = await installRelease(root, current, offer, deadline());
    pruneBuilds(root, next.build, current.build);
    console.log(`✓ Updated to ${short(next)}`);
    rmSync(path, { force: true });
  } finally { unlock(); }
}

// Sent only after the relay accepts hello, then on any retry or withdrawal.
// No site credentials cross this channel.
export type HostMessage = { type: "offer"; release: ServerRelease | null } | { type: "withdraw" };

export async function supervise(root: string, selected: string, current: PackagedBuild, path: string): Promise<number> {
  prepareInstall(root, selected, current);
  let child: ChildProcess | undefined, stopping = false, quiet = false;
  let attempt: AbortController | undefined, unlock: (() => void) | undefined;
  let candidate: Awaited<ReturnType<typeof installRelease>> | undefined, broken = false;
  // A heartbeat repeats the same offer every 15 seconds. Back off for that
  // exact archive across reconnects, without delaying a corrected release.
  let failed: { sha256: string; retryAt: number; delay: number } | undefined;
  function backoff(offer: ServerRelease) {
    const delay = failed?.sha256 === offer.sha256 ? Math.min(30 * 60_000, failed.delay * 2) : 5 * 60_000;
    failed = { sha256: offer.sha256, retryAt: Date.now() + delay, delay };
  }
  function releaseLock() {
    try { unlock?.(); } catch (error) { console.error(`Cannot release update lock: ${reason(error)}`); }
    unlock = undefined;
  }
  function stop() {
    stopping = true;
    attempt?.abort();
    child?.kill("SIGTERM");
  }
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  process.once("exit", releaseLock);

  while (!stopping) {
    const build = candidate?.manifest ?? current, dir = buildPath(root, build.build);
    let timer: NodeJS.Timeout | undefined, failure = "", draining = false;
    let installing: Promise<void> | undefined, offered = "";
    async function update(offer: ServerRelease) {
      const controller = attempt = new AbortController();
      try {
        unlock = lockInstall(root);
        console.log(`Updating to ${short(offer)}…`);
        candidate = await installRelease(root, current, offer, AbortSignal.any([controller.signal, deadline()]));
        draining = true;
        child!.kill("SIGTERM");
        timer = setTimeout(() => child?.kill("SIGKILL"), 30_000);
      } catch (error) {
        if (!controller.signal.aborted) {
          backoff(offer);
          console.error(`Update failed: ${reason(error)}. Keeping ${short(current)}.`);
        }
        releaseLock();
      } finally { attempt = undefined; }
    }
    function receive(message: HostMessage) {
      if (draining || stopping || failure) return;
      if (message.type === "withdraw") { attempt?.abort(); return; }
      if (candidate) {
        clearTimeout(timer);
        pruneBuilds(root, candidate.manifest.build, current.build);
        current = candidate.manifest;
        failed = undefined;
        candidate = undefined;
        releaseLock();
        console.log(`✓ Running ${short(current)}`);
      }
      const offer = message.release;
      const key = JSON.stringify(offer);
      if (key !== offered) {
        attempt?.abort();
        try {
          if (offer) writePrivate(path, key);
          else rmSync(path, { force: true });
          offered = key;
        } catch (error) { console.error(`Cannot save update offer: ${reason(error)}`); }
      }
      if (!offer || installing || broken) return;
      if (failed?.sha256 === offer.sha256 && Date.now() < failed.retryAt) return;
      installing = update(offer).finally(() => { installing = undefined; });
    }

    let code: number | null = null;
    try {
      child = fork(join(dir, "app/self-hosted-main.mjs"), process.argv.slice(2), {
        execPath: join(dir, "bin/node"), stdio: ["inherit", "inherit", "inherit", "ipc"],
        env: { ...process.env, MULTIVERSE_RESTART: quiet ? "1" : "" },
      });
      child.on("message", receive);
      child.on("error", error => { failure = reason(error); });
      if (candidate) timer = setTimeout(() => {
        failure = "The new server did not connect within 60 seconds";
        child?.kill("SIGKILL");
      }, 60_000);
      code = await new Promise<number | null>(resolve => child!.once("close", resolve));
    } catch (error) { failure = reason(error); }
    clearTimeout(timer);
    child = undefined;
    attempt?.abort();
    await installing;
    if (draining && !stopping) { quiet = true; continue; }
    if (!candidate) {
      if (failure) console.error(failure);
      return stopping ? 0 : code ?? 1;
    }
    if (!stopping) backoff(candidate.offer);
    try {
      rollback(root, current.build, candidate.manifest.build);
      if (stopping) {
        saveInterrupted(root, candidate.archive);
        console.log(`Update cancelled. Keeping ${short(current)}.`);
      }
    } catch (error) { broken = true; console.error(`Update failed partway. ${reason(error)}`); }
    candidate = undefined;
    releaseLock();
    if (!stopping) console.error(`Update failed: ${failure || "The new server exited before connecting"}. Restarting ${short(current)}.`);
  }
  return 0;
}
