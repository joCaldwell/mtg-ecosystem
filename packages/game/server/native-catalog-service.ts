import { spawn, type ChildProcess } from "node:child_process";
import { isAbsolute } from "node:path";
import type { GameIdentity } from "../shared/contracts.ts";

/** Rust `start::MAX_BOARD_REQUEST_BYTES`; the service holds deck requests to less. */
export const MAX_BOARD_REQUEST_BYTES = 1_248 * 1024;
const DEFAULT_MAX_REPLY_BYTES = 1 << 20;
const READY_TIMEOUT_MS = 60_000;
const HARD_REQUEST_TIMEOUT_MS = 30_000;
const BACKOFF_MS = [0, 200, 500, 1000] as const;

class ServiceRestartError extends Error {
  constructor() { super("Catalog service restarted"); }
}

interface WorkerHandle {
  child: ChildProcess;
  joined: Promise<void>;
  sendLine(line: string, maxReplyBytes: number): Promise<string>;
  stop(): Promise<void>;
}

export interface NativeCatalogServiceOptions {
  executable: string;
  identity: GameIdentity;
  env: () => NodeJS.ProcessEnv;
}

export interface NativeCatalogService {
  request(payload: string, signal: AbortSignal, maxReplyBytes?: number): Promise<string>;
  rssKb(): number | null;
  close(): Promise<void>;
}

/** Resident per-build `mtg-server catalog-service` supervisor.
 * Starts eagerly in the background at server boot, restarts automatically on
 * crash while callers wait, verifies exact build/catalog identity on ready,
 * keeps NDJSON framing intact across caller aborts, and drains cleanly on
 * close (including self-update). */
export function createNativeCatalogService(options: NativeCatalogServiceOptions): NativeCatalogService {
  if (!isAbsolute(options.executable)) {
    throw new Error("Native catalog service requires an absolute executable path");
  }

  let closed = false;
  const closeController = new AbortController();
  const liveChildren = new Set<ChildProcess>();
  let active: WorkerHandle | null = null;
  let starting: Promise<WorkerHandle> | null = null;
  let restartTimer: ReturnType<typeof setTimeout> | undefined;
  let consecutiveFailures = 0;
  let lastRssKb: number | null = null;
  let queue: Promise<void> = Promise.resolve();

  const onProcessExit = () => {
    closed = true;
    if (restartTimer) { clearTimeout(restartTimer); restartTimer = undefined; }
    for (const child of liveChildren) {
      try { child.kill("SIGTERM"); } catch { /* ignore */ }
    }
  };
  process.once("exit", onProcessExit);

  function scheduleRestart() {
    if (closed || active || starting || restartTimer) return;
    const delay = BACKOFF_MS[Math.min(consecutiveFailures, BACKOFF_MS.length - 1)]!;
    restartTimer = setTimeout(() => {
      restartTimer = undefined;
      if (!closed && !active && !starting) void startWorker().catch(() => {});
    }, delay);
    restartTimer.unref();
  }

  function startWorker(): Promise<WorkerHandle> {
    if (closed) return Promise.reject(new Error("Catalog service closed"));
    if (active) return Promise.resolve(active);
    if (starting) return starting;
    if (restartTimer) { clearTimeout(restartTimer); restartTimer = undefined; }

    const promise = (async (): Promise<WorkerHandle> => {
      const child = spawn(options.executable, ["catalog-service"], {
        stdio: ["pipe", "pipe", "ignore"],
        env: options.env(),
      });
      liveChildren.add(child);
      child.stdin!.on("error", () => {});

      let exited = false;
      const joined = new Promise<void>(resolve => {
        const done = () => { exited = true; liveChildren.delete(child); resolve(); };
        child.once("close", done);
        child.once("error", done);
      });

      let pending: { maxBytes: number; chunks: Buffer[]; bytes: number; resolve(line: string): void; reject(err: Error): void } | null = null;
      let leftover: Buffer = Buffer.alloc(0);

      const failPending = (err: Error) => {
        const p = pending;
        pending = null;
        p?.reject(err);
      };

      const consume = () => {
        while (pending && leftover.length > 0) {
          const nl = leftover.indexOf(0x0a);
          if (nl === -1) {
            pending.bytes += leftover.length;
            if (pending.bytes > pending.maxBytes) {
              leftover = Buffer.alloc(0);
              child.kill("SIGKILL");
              failPending(new Error("Catalog service reply exceeds bound"));
              return;
            }
            pending.chunks.push(leftover);
            leftover = Buffer.alloc(0);
            return;
          }
          const part = leftover.subarray(0, nl);
          leftover = leftover.subarray(nl + 1);
          pending.bytes += part.length;
          if (pending.bytes > pending.maxBytes) {
            child.kill("SIGKILL");
            failPending(new Error("Catalog service reply exceeds bound"));
            return;
          }
          pending.chunks.push(part);
          const line = Buffer.concat(pending.chunks).toString("utf8");
          const p = pending;
          pending = null;
          p.resolve(line);
        }
      };

      child.stdout!.on("data", (chunk: Buffer) => {
        leftover = leftover.length ? Buffer.concat([leftover, chunk]) : chunk;
        consume();
      });

      const readOneLine = (maxBytes: number, timeoutMs: number, abortSignal?: AbortSignal): Promise<string> => new Promise<string>((resolve, reject) => {
        if (exited) return reject(new ServiceRestartError());
        if (abortSignal?.aborted) return reject(new Error("Catalog service closed"));
        let timer: ReturnType<typeof setTimeout> | undefined;
        const cleanup = () => {
          if (timer) { clearTimeout(timer); timer = undefined; }
          abortSignal?.removeEventListener("abort", onAbort);
        };
        const onAbort = () => {
          if (pending && pending.resolve === onResolve) {
            cleanup();
            pending = null;
            reject(new Error("Catalog service closed"));
          }
        };
        const onResolve = (line: string) => {
          cleanup();
          resolve(line);
        };
        const onReject = (err: Error) => {
          cleanup();
          reject(err);
        };
        timer = setTimeout(() => {
          if (pending && pending.resolve === onResolve) {
            cleanup();
            pending = null;
            child.kill("SIGKILL");
            reject(new ServiceRestartError());
          }
        }, timeoutMs);
        timer.unref();
        abortSignal?.addEventListener("abort", onAbort, { once: true });
        pending = { maxBytes, chunks: [], bytes: 0, resolve: onResolve, reject: onReject };
        consume();
      });

      const stopChild = async () => {
        if (!exited) {
          try { child.stdin!.end(); } catch { /* ignore */ }
          const killTimer = setTimeout(() => { if (!exited) child.kill("SIGKILL"); }, 3_000);
          killTimer.unref();
          await joined;
          clearTimeout(killTimer);
        }
      };

      const handle: WorkerHandle = {
        child,
        joined,
        sendLine(line: string, maxReplyBytes: number) {
          if (exited || active !== handle) return Promise.reject(new ServiceRestartError());
          const reply = readOneLine(maxReplyBytes, HARD_REQUEST_TIMEOUT_MS);
          try { child.stdin!.write(line + "\n"); }
          catch {
            failPending(new ServiceRestartError());
            return reply;
          }
          return reply;
        },
        stop: stopChild,
      };

      void joined.then(() => {
        const wasActive = active === handle;
        if (wasActive) active = null;
        failPending(new ServiceRestartError());
        if (!closed && wasActive) {
          consecutiveFailures++;
          scheduleRestart();
        }
      });

      try {
        const readyLine = await readOneLine(4096, READY_TIMEOUT_MS, closeController.signal);
        const ready = JSON.parse(readyLine) as {
          version?: unknown; status?: unknown; profile?: unknown;
          engine_build_id?: unknown; server_build_id?: unknown; catalog_sha256?: unknown; rss_kb?: unknown;
        };
        if (
          ready.version !== 1 || ready.status !== "ready"
          || ready.profile !== options.identity.profile
          || ready.engine_build_id !== options.identity.engine_build_id
          || ready.server_build_id !== options.identity.server_build_id
          || ready.catalog_sha256 !== options.identity.catalog_sha256
        ) {
          throw new Error("Catalog service identity mismatch");
        }
        if (typeof ready.rss_kb === "number" && Number.isFinite(ready.rss_kb)) lastRssKb = ready.rss_kb;
        if (closed) { await stopChild(); throw new Error("Catalog service closed"); }
        consecutiveFailures = 0;
        active = handle;
        return handle;
      } catch (err) {
        consecutiveFailures++;
        await stopChild();
        throw err;
      }
    })();

    starting = promise;
    const clear = () => { if (starting === promise) starting = null; };
    void promise.then(clear, clear);
    return promise;
  }

  const waitWithAbort = <T>(work: Promise<T>, signal: AbortSignal): Promise<T> => new Promise<T>((resolve, reject) => {
    if (signal.aborted) return reject(new Error("Aborted"));
    const onAbort = () => reject(new Error("Aborted"));
    signal.addEventListener("abort", onAbort, { once: true });
    work.then(
      v => { signal.removeEventListener("abort", onAbort); resolve(v); },
      e => { signal.removeEventListener("abort", onAbort); reject(e); },
    );
  });

  // Eager background warm-up on creation.
  void startWorker().catch(() => {});

  return {
    rssKb: () => lastRssKb,
    async request(payload: string, signal: AbortSignal, maxReplyBytes = DEFAULT_MAX_REPLY_BYTES): Promise<string> {
      if (closed || signal.aborted) throw new Error("Catalog service unavailable");
      if (Buffer.byteLength(payload) > MAX_BOARD_REQUEST_BYTES || payload.includes("\n")) {
        throw new Error("Catalog service request exceeds bound");
      }
      // Serialize writes/reads on the shared NDJSON stream. If a caller aborts
      // after its request was written, the caller rejects immediately while
      // `queue` drains that request's reply so the service finishes atomically
      // (no torn registry staging dir) and stays in sync for later callers.
      const run = queue.then(async (): Promise<string> => {
        for (let attempt = 0; attempt < 3; attempt++) {
          if (closed || signal.aborted) throw new Error("Catalog service unavailable");
          let worker: WorkerHandle;
          try { worker = await waitWithAbort(startWorker(), signal); }
          catch (err) {
            if (closed || signal.aborted || attempt === 2) throw err;
            await waitWithAbort(new Promise<void>(r => setTimeout(r, BACKOFF_MS[Math.min(attempt + 1, BACKOFF_MS.length - 1)]!)), signal);
            continue;
          }
          if (closed || signal.aborted) throw new Error("Catalog service unavailable");
          try {
            const reply = await worker.sendLine(payload, maxReplyBytes);
            try {
              const parsed = JSON.parse(reply) as { rss_kb?: unknown };
              if (typeof parsed.rss_kb === "number" && Number.isFinite(parsed.rss_kb)) lastRssKb = parsed.rss_kb;
            } catch { /* caller validates reply */ }
            return reply;
          } catch (err) {
            if (err instanceof ServiceRestartError && !closed && !signal.aborted && attempt < 2) continue;
            throw err;
          }
        }
        throw new Error("Catalog service unavailable");
      });
      queue = run.then(() => {}, () => {});
      return await waitWithAbort(run, signal);
    },
    async close(): Promise<void> {
      closed = true;
      closeController.abort();
      process.off("exit", onProcessExit);
      if (restartTimer) { clearTimeout(restartTimer); restartTimer = undefined; }
      const pendingStart = starting;
      const current = active;
      active = null;
      if (current) await current.stop();
      if (pendingStart) {
        const started = await pendingStart.catch(() => null);
        if (started && started !== current) await started.stop();
      }
    },
  };
}
