import { spawn, type ChildProcess } from "node:child_process";
import { isAbsolute, join } from "node:path";
import { existsSync, rmSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { timingSafeEqual } from "node:crypto";
import * as sqlite from "node:sqlite";
import { producePresentationFromCatalogBytes } from "@multiverse/game-server-sdk/presentation-producer";
import { parseSeatBootstrap, type BoardAnswer, type BoardExport, type BoardStart } from "@multiverse/game-server-sdk";
import type { GameIdentity, GameRecord, GameStopTarget, NativeGameAdapter, GameDiagnosticSink, ReplayDecisionLocator } from "../shared/contracts.ts";
import { nativeDiagnostics, nativeFailureCause, type NativeDiagnosticCause, type NativeFileDetail } from "./native-diagnostics.ts";
import { readNativeBootstrap } from "./native-bootstrap.ts";
import { nativeStatus, operatorCapability } from "./native-status.ts";
import { catalogEnvironment, createNativeAdmission } from "./native-admission.ts";
import { createNativeCatalogService, type NativeCatalogService } from "./native-catalog-service.ts";
import { privateDirectory, readPrivate, writePrivate, type NativeFileObserver } from "./native-private.ts";

interface Running {
  child: ChildProcess;
  joined: Promise<void>;
  ready: Promise<void>;
  origin?: string;
  session?: string;
  /** The match's own catalog, from the lifecycle's ready line. */
  catalog?: string;
  /** Started: seat file validated and presentation produced. */
  live?: boolean;
  presentation?: { descriptor: Awaited<ReturnType<typeof producePresentationFromCatalogBytes>>["descriptor"]; body: string };
  stopping: boolean;
  binding: string;
}
export interface NativeLifecycleOptions {
  executable: string; identity: GameIdentity; directory: string; humanOrigin: string; diagnostic?: GameDiagnosticSink;
}
export type NativeLifecycleAdapter = NativeGameAdapter & { close(): Promise<void>; catalogServiceRssKb(): number | null };
/** Rust `BindingStart`. `looks` is what each copy of a card shows, by Oracle ID for each seat's
 * deck or by the card's board handle: any text of 1-64 bytes, sent back in `Observation.card_looks`. */
type NativeStart =
  | { decks: { decks: { commanders: string[]; cards: { oracle_id: string; count: number }[] }[]; looks?: Record<string, (string | null)[]>[] } }
  | { board: { board: BoardStart; looks?: Record<string, string>; opponents: GameRecord["opponents"] } };
const MAX_PRESENTATION_CACHE = 16;
/** Rust `start::MAX_START_BYTES`: a saved board. */
const MAX_START_BYTES = 1536 * 1024;
/** The board a rules error left (Rust `KEPT_BOARD_FILE`): a saved board's cards with all the game did to them. */
const MAX_KEPT_BYTES = 8 * MAX_START_BYTES;
const same = (a: GameIdentity, b: GameIdentity) => ["catalog_sha256", "profile", "engine_build_id", "server_build_id"].every(key => a[key as keyof GameIdentity] === b[key as keyof GameIdentity]);
const unavailable = () => new Error("Native lifecycle unavailable");
// Node 26.11 renamed the class (DEP0210).
const Database = (sqlite as { Database?: typeof sqlite.DatabaseSync }).Database ?? sqlite.DatabaseSync;
/** The number of answers saved, every seat's, as `mtg-server case --before`
 * counts them (`game-server` `worker/case.rs`): what the game does by itself is
 * a record too, but no answer. Read beside the game's own writer, leaving its
 * file and log as they are: through the shared log index while there is one,
 * else from the file at rest, which has no log (https://sqlite.org/uri.html: `immutable`;
 * https://sqlite.org/wal.html#read_only_databases). */
function lastAnswer(path: string): number {
  const logged = () => existsSync(`${path}-shm`);
  const read = (access: string): number => {
    const url = pathToFileURL(path); url.search = access;
    const db = new Database(url, { readOnly: true, timeout: 1000 });
    try { return (db.prepare("SELECT COUNT(*) AS n FROM records WHERE json_extract(body,'$.record.action.operation.operation') IN ('decision','concede','go_on')").get() as { n: number }).n; }
    finally { db.close(); }
  };
  let answer = logged() ? undefined : read("mode=ro&immutable=1");
  // Its writer may have opened it meanwhile.
  if (answer === undefined || logged()) answer = read("mode=ro&readonly_shm=1");
  return answer;
}
/** Keeps the last 40 lines / 8 KB of a child's stderr in memory, nowhere else. */
function stderrTail(child: ChildProcess): () => string[] {
  const lines: string[] = [];
  let partial = "", bytes = 0;
  child.stderr!.setEncoding("utf8");
  child.stderr!.on("data", (chunk: string) => {
    const parts = (partial + chunk).split("\n");
    partial = parts.pop()!.slice(-8192);
    for (const line of parts) { lines.push(line.slice(-8192)); bytes += lines.at(-1)!.length; }
    while (lines.length > 40 || bytes > 8192) bytes -= lines.shift()!.length;
  });
  child.stderr!.on("error", () => {});
  return () => partial ? [...lines, partial] : [...lines];
}
/** Actual offline registry/native process bridge. Default browser qualification
 * remains false in composition. Foundations supplies the finite launch policy. */
export function createNativeLifecycle(options: NativeLifecycleOptions): NativeLifecycleAdapter {
  if (!isAbsolute(options.executable) || !isAbsolute(options.directory)) throw new Error("Native lifecycle requires absolute paths");
  const publicOrigin = new URL(options.humanOrigin);
  if (publicOrigin.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(publicOrigin.hostname) || `http://${publicOrigin.hostname}:${publicOrigin.port || "80"}` !== options.humanOrigin) throw new Error("Native human origin must be configured numeric loopback");
  privateDirectory(options.directory);
  const diagnostic = nativeDiagnostics(options.diagnostic);
  const catalogService: NativeCatalogService | undefined = options.identity.profile === "commander-dynamic"
    ? createNativeCatalogService({
      executable: options.executable,
      identity: options.identity,
      env: () => catalogEnvironment(),
    })
    : undefined;
  const admission = createNativeAdmission(options.executable, options.identity, catalogService);
  const presentationCache = new Map<string, NonNullable<Running["presentation"]>>();
  const cachePresentation = (catalogSha: string, value: NonNullable<Running["presentation"]>) => {
    presentationCache.delete(catalogSha);
    presentationCache.set(catalogSha, value);
    if (presentationCache.size > MAX_PRESENTATION_CACHE) {
      const oldest = presentationCache.keys().next().value;
      if (oldest !== undefined) presentationCache.delete(oldest);
    }
  };
  const running = new Map<string, Running>();
  const stoppingGames = new Set<string>();
  const nativeEnvironment = (): NodeJS.ProcessEnv => ({ PATH: "/usr/bin:/bin", ...(process.env.XDG_RUNTIME_DIR ? { XDG_RUNTIME_DIR: process.env.XDG_RUNTIME_DIR } : {}), ...(process.env.DBUS_SESSION_BUS_ADDRESS ? { DBUS_SESSION_BUS_ADDRESS: process.env.DBUS_SESSION_BUS_ADDRESS } : {}), ...(process.env.LD_LIBRARY_PATH ? { LD_LIBRARY_PATH: process.env.LD_LIBRARY_PATH } : {}), ...(process.env.MULTIVERSE_BOT_PACE_MS ? { MULTIVERSE_BOT_PACE_MS: process.env.MULTIVERSE_BOT_PACE_MS } : {}), ...(process.env.MULTIVERSE_CATALOG_DIR ? { MULTIVERSE_CATALOG_DIR: process.env.MULTIVERSE_CATALOG_DIR } : {}) });
  const joinProcess = (command: string, args: string[]) => new Promise<void>((resolve, reject) => {
    const child = spawn(command, args, { stdio: "ignore", env: nativeEnvironment() });
    child.once("error", () => reject(unavailable())); child.once("close", code => code === 0 ? resolve() : reject(unavailable()));
  });
  const root = (game: GameStopTarget) => {
    if (!/^[a-f0-9]{32}$/.test(game.id)) throw unavailable();
    return join(options.directory, game.id);
  };
  const bootstrap = (game: GameRecord, observe?: NativeFileObserver) =>
    readNativeBootstrap(game.identity, options.identity, () => running.get(game.id), () => root(game), observe);
  const validate = (bytes: string, game: GameRecord) => {
    try {
      const seat = parseSeatBootstrap(bytes);
      const authorized = parseSeatBootstrap(bootstrap(game));
      if (!timingSafeEqual(Buffer.from(seat.capability), Buffer.from(authorized.capability))) return false;
      return seat.viewer === 0 && seat.match_id === game.id && seat.server_origin === options.humanOrigin && seat.engine_build_id === game.identity.engine_build_id && seat.server_build_id === game.identity.server_build_id && seat.catalog_sha256 === running.get(game.id)?.catalog;
    } catch { return false; }
  };
  const generation = (directory: string): number => {
    const path = join(directory, "generation.json");
    const value: unknown = existsSync(path) ? JSON.parse(readPrivate(path)) : 0;
    if (!Number.isSafeInteger(value) || (value as number) < 0) throw unavailable();
    return value as number;
  };
  /** How a match this host already began to create starts, its cards' looks included. */
  const savedStart = (directory: string): NativeStart | null => {
    const path = join(directory, "binding.json");
    return existsSync(path) ? (JSON.parse(readPrivate(path, MAX_START_BYTES)) as { start: NativeStart }).start : null;
  };
  const savedBoard = (directory: string): BoardStart => {
    const start = savedStart(directory);
    if (!start || !("board" in start)) throw unavailable();
    return start.board.board;
  };
  const stopRunning = async (state: Running) => {
    state.stopping = true;
    state.child.stdin?.end();
    await state.joined;
  };
  return {
    identity: { ...options.identity },
    // Focused native lifecycle proof is retained in game-client evidence. The
    // default entrypoint independently keeps browser session qualification off.
    lifecycle_qualified: true,
    admit: (decks, signal) => admission.admit(decks, signal),
    checkBoard: (board, signal) => admission.checkBoard(board, signal),
    async branch(source, target, locator: ReplayDecisionLocator, signal) {
      signal.throwIfAborted();
      if (!same(source.identity, options.identity) || !same(target.identity, options.identity)) throw unavailable();
      if (source.id === target.id || locator.game_id !== source.id) throw unavailable();
      if (!/^[1-9]\d{0,19}$/.test(locator.cursor) || !locator.decision_token || locator.decision_token.length > 128) throw unavailable();
      if (stoppingGames.has(source.id) || stoppingGames.has(target.id) || running.has(source.id) || running.has(target.id)) throw unavailable();
      const sourceDir = root(source), targetDir = root(target);
      if (existsSync(targetDir) || !existsSync(join(sourceDir, "binding.json"))) throw unavailable();
      const request = JSON.stringify({
        version: 1,
        target_id: target.id,
        human_origin: options.humanOrigin,
        cursor: locator.cursor,
        decision_token: locator.decision_token,
      }) + "\n";
      return await new Promise<{ catalog_sha256: string; initial_boundary: number }>((resolve, reject) => {
        const child = spawn(options.executable, ["lifecycle-branch", sourceDir, targetDir], { stdio: ["pipe", "pipe", "ignore"], env: nativeEnvironment() });
        let settled = false, output = "";
        const cleanupTarget = () => { try { rmSync(targetDir, { recursive: true, force: true }); } catch { /* ignore */ } };
        const fail = () => {
          if (settled) return;
          settled = true;
          signal.removeEventListener("abort", onAbort);
          try { child.kill("SIGKILL"); } catch { /* ignore */ }
          cleanupTarget();
          reject(unavailable());
        };
        const onAbort = () => fail();
        signal.addEventListener("abort", onAbort, { once: true });
        child.stdin!.on("error", () => {});
        child.stdout!.setEncoding("utf8");
        child.stdout!.on("data", chunk => {
          output += chunk;
          if (output.length > 4096) fail();
        });
        child.once("error", () => fail());
        child.once("close", code => {
          if (settled) return;
          signal.removeEventListener("abort", onAbort);
          if (code !== 0 || signal.aborted) { cleanupTarget(); settled = true; reject(unavailable()); return; }
          try {
            const parsed = JSON.parse(output.trim()) as { version?: unknown; catalog_sha256?: unknown; initial_boundary?: unknown };
            if (parsed.version !== 1 || typeof parsed.catalog_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(parsed.catalog_sha256)
              || typeof parsed.initial_boundary !== "number" || !Number.isSafeInteger(parsed.initial_boundary) || parsed.initial_boundary < 1) {
              throw unavailable();
            }
            settled = true;
            resolve({ catalog_sha256: parsed.catalog_sha256, initial_boundary: parsed.initial_boundary });
          } catch {
            cleanupTarget();
            settled = true;
            reject(unavailable());
          }
        });
        child.stdin!.end(request);
      });
    },
    async ensure(game, signal, board) {
      let cause: NativeDiagnosticCause = "identity_failure", reported = false;
      let fileDetail: NativeFileDetail | undefined;
      try {
        signal.throwIfAborted();
        if (!same(game.identity, options.identity)) throw unavailable();
        cause = "state_unavailable";
        if (stoppingGames.has(game.id)) throw unavailable();
        cause = "private_file";
        const directory = root(game);
        // A branched practice game must already have its verified fork on disk;
        // never silently launch a fresh match if branching never completed.
        if (game.practice && !existsSync(join(directory, "binding.json"))) throw unavailable();
        privateDirectory(directory);
        const epoch = generation(directory);
        const decks = game.bots && [game.deck, ...game.bots];
        const immutableBinding = JSON.stringify([decks ?? [game.deck.sha256, game.opponents, game.board_looks], game.identity, options.humanOrigin]);
        cause = "state_unavailable";
        const previous = running.get(game.id);
        if (previous) { if (previous.binding !== immutableBinding || previous.stopping) throw unavailable(); await previous.ready; signal.throwIfAborted(); return; }
        if (running.size >= 2) throw unavailable();
        const seatDecks = () => decks?.map(deck => {
          const commanders = deck.cards.filter(c => c.role === "commander");
          if (commanders.length < 1 || commanders.length > 2 || deck.cards.some(c => c.role === "companion")) throw unavailable();
          return { commanders: commanders.map(c => c.oracle_id), cards: deck.cards.map(c => ({ oracle_id: c.oracle_id, count: c.quantity })) };
        });
        // Rust refuses a start that differs from the saved one, so a match that has one sends it back.
        let start = savedStart(directory);
        if (!start) {
          const native = seatDecks();
          if (!native && !board) throw unavailable();
          if (native && decks) {
            const looks = decks.map(deck => "deck_looks" in deck ? deck.deck_looks ?? {} : {});
            start = { decks: { decks: native, ...(looks.some(row => Object.keys(row).length) && { looks }) } };
          } else {
            start = { board: { board: board!, opponents: game.opponents!, ...(game.board_looks && { looks: game.board_looks }) } };
          }
        }
        cause = "startup_failure";
        const bindingPayload = { version: 1, generation: epoch, id: game.id, ...game.identity, deck_sha256: game.deck.sha256, human_origin: options.humanOrigin, start };
        let preparedCatalogSha: string | undefined;
        if (catalogService) {
          const recordPath = join(directory, "registry", "matches", game.id, "record.json");
          if (existsSync(recordPath)) {
            try {
              const rec = JSON.parse(readPrivate(recordPath, 4 * 1024 * 1024)) as { catalog_sha256?: unknown };
              if (typeof rec.catalog_sha256 === "string" && /^[a-f0-9]{64}$/.test(rec.catalog_sha256)) {
                preparedCatalogSha = rec.catalog_sha256;
              }
            } catch { /* fall back to lifecycle verification */ }
          } else {
            try {
              const replyRaw = await catalogService.request(
                JSON.stringify({ version: 1, operation: "prepare_match", directory, binding: bindingPayload }),
                signal,
                16_384,
              );
              const reply = JSON.parse(replyRaw) as { version?: unknown; status?: unknown; catalog_sha256?: unknown };
              if (reply.version === 1 && reply.status === "prepared" && typeof reply.catalog_sha256 === "string" && /^[a-f0-9]{64}$/.test(reply.catalog_sha256)) {
                preparedCatalogSha = reply.catalog_sha256;
              }
            } catch {
              if (signal.aborted) throw unavailable();
            }
          }
          if (signal.aborted || stoppingGames.has(game.id) || generation(directory) !== epoch) throw unavailable();
        }
        const child = spawn(options.executable, ["lifecycle", directory], { stdio: ["pipe", "pipe", "pipe"], env: nativeEnvironment() });
        child.stdin!.on("error", () => {});
        const stderr = stderrTail(child);
        const joined = new Promise<void>(resolve => { child.once("close", () => resolve()); child.once("error", () => resolve()); });
        const state: Running = { child, joined, ready: Promise.resolve(), stopping: false, binding: immutableBinding };
        running.set(game.id, state);
        child.once("exit", (code, signal) => {
          const cause = state.stopping ? "child_exit_during_stop" : "child_exit";
          state.stopping = true;
          // stderr may still be draining at exit; wait briefly for close.
          void Promise.race([joined, new Promise(resolve => setTimeout(resolve, 250).unref())]).then(() =>
            diagnostic(game.id, "child", cause, undefined, undefined, undefined, { ...(code === null ? {} : { exit_code: code }), ...(signal ? { exit_signal: signal } : {}), stderr_tail: stderr() }));
        });
        child.once("error", () => diagnostic(game.id, "child", "child_error"));
        const abort = () => { void stopRunning(state); };
        signal.addEventListener("abort", abort, { once: true });
        child.stdin!.write(JSON.stringify(bindingPayload) + "\n");

        // Overlap cold presentation build with Rust lifecycle + worker startup.
        let speculativePresentation: Promise<NonNullable<Running["presentation"]>> | undefined;
        if (preparedCatalogSha) {
          const cached = presentationCache.get(preparedCatalogSha);
          if (cached) {
            speculativePresentation = Promise.resolve(cached);
          } else {
            const targetSha = preparedCatalogSha;
            const catalogPath = join(directory, "registry", "matches", game.id, "catalog.json");
            speculativePresentation = Promise.resolve().then(async () => {
              const catalogBytes = readPrivate(catalogPath, 8 * 1024 * 1024);
              const produced = await producePresentationFromCatalogBytes(catalogBytes, targetSha);
              return { descriptor: produced.descriptor, body: new TextDecoder("utf-8", { fatal: true }).decode(produced.bytes) };
            });
            speculativePresentation.catch(() => {});
          }
        }

        state.ready = (async () => {
          try {
            const ready = await new Promise<{ origin: string; session: string; catalog_sha256: string }>((resolve, reject) => {
              let output = "";
              child.stdout!.on("data", chunk => {
                output += chunk.toString();
                if (output.length > 4096) { cause = "startup_protocol"; reject(unavailable()); child.stdin!.end(); return; }
                if (!output.endsWith("\n")) return;
                try {
                  const value = JSON.parse(output);
                  if (value.version !== 1 || !/^session-[a-f0-9]{32}$/.test(value.session) || !/^[a-f0-9]{64}$/.test(value.catalog_sha256) || !/^http:\/\/127\.0\.0\.1:[1-9][0-9]{0,4}$/.test(value.origin)) throw unavailable();
                  resolve(value);
                } catch { cause = "startup_protocol"; reject(unavailable()); }
              });
              child.once("exit", () => reject(unavailable())); child.once("error", () => reject(unavailable()));
            });
            if (signal.aborted || state.stopping || generation(directory) !== epoch) throw unavailable();
            state.origin = ready.origin; state.session = ready.session; state.catalog = ready.catalog_sha256;
            cause = "private_file";
            if (!validate(bootstrap(game, detail => { fileDetail = detail; }), game)) { cause = "identity_failure"; throw unavailable(); }
            let pres: NonNullable<Running["presentation"]>;
            if (speculativePresentation && preparedCatalogSha === ready.catalog_sha256) {
              cause = "presentation_failure";
              pres = await speculativePresentation;
            } else {
              const cached = presentationCache.get(ready.catalog_sha256);
              if (cached) {
                pres = cached;
              } else {
                cause = "presentation_failure";
                const catalogPath = join(directory, "registry", "matches", game.id, "catalog.json");
                const catalogBytes = readPrivate(catalogPath, 8 * 1024 * 1024);
                const produced = await producePresentationFromCatalogBytes(catalogBytes, ready.catalog_sha256);
                pres = { descriptor: produced.descriptor, body: new TextDecoder("utf-8", { fatal: true }).decode(produced.bytes) };
              }
            }
            if (signal.aborted || state.stopping || generation(directory) !== epoch || !same(game.identity, options.identity)) throw unavailable();
            cachePresentation(ready.catalog_sha256, pres);
            state.presentation = pres;
            state.live = true;
          } catch (error) {
            reported = true;
            diagnostic(game.id, "ensure", nativeFailureCause(error, signal, cause), undefined, fileDetail);
            diagnostic(game.id, "ensure_cleanup", "cleanup_started");
            try { await stopRunning(state); diagnostic(game.id, "ensure_cleanup", "cleanup_succeeded"); }
            catch (cleanupError) { diagnostic(game.id, "ensure_cleanup", "cleanup_failed"); throw cleanupError; }
            throw unavailable();
          }
          finally { signal.removeEventListener("abort", abort); }
        })();
        await state.ready;
      } catch (error) {
        if (!reported) diagnostic(game.id, "ensure", nativeFailureCause(error, signal, cause), undefined, fileDetail);
        throw error;
      }
    },
    async status(game, signal) {
      return nativeStatus(game, signal, { identity: options.identity, state: running.get(game.id),
        operator: observe => readNativeBootstrap(game.identity, options.identity, () => running.get(game.id), () => root(game), observe, "operator"),
        readStatus: observe => readPrivate(join(root(game), "status.json"), 65_536, observe), diagnostic });
    },
    async board(game, signal) {
      const fault = game.pause === "rule_fault", state = running.get(game.id);
      if (!fault && (!state?.origin || state.stopping || !state.live)) throw unavailable();
      // After an error the host may be gone, and its match stands where the
      // error left it; at a limit the host stands still with the same file.
      if (fault || (JSON.parse(readPrivate(join(root(game), "status.json"), 65_536)) as { limit_stop: unknown }).limit_stop) {
        if (!same(game.identity, options.identity)) throw unavailable();
        const path = join(root(game), "registry", "matches", game.id, "worker", "kept-board.json");
        return { before: fault ? "error" : "pause", started: savedBoard(root(game)), answer: existsSync(path) ? { state: "ready", export: JSON.parse(readPrivate(path, MAX_KEPT_BYTES)) as BoardExport } : { state: "not_now", reason: "nothing_kept" } };
      }
      const capability = operatorCapability(readNativeBootstrap(game.identity, options.identity, () => state, () => root(game), undefined, "operator"), game.id);
      const response = await fetch(new URL(`/v1/matches/${game.id}/board`, state!.origin), { headers: { Authorization: `Bearer ${capability}` }, redirect: "error", signal });
      if (!response.ok) { await response.body?.cancel().catch(() => {}); throw unavailable(); }
      return { before: null, started: savedBoard(root(game)), answer: await response.json() as BoardAnswer };
    },
    async lastAnswer(game, signal) {
      signal.throwIfAborted();
      const path = join(root(game), "registry", "matches", game.id, "worker", "match.sqlite3");
      // Beside a busy writer a read now and then fails; the next one doesn't.
      try { return lastAnswer(path); } catch { await delay(25, undefined, { signal }); return lastAnswer(path); }
    },
    async stop(game, reason, signal) {
      let cause: NativeDiagnosticCause = "private_file";
      try {
        const directory = root(game); privateDirectory(directory);
        const bindingPath = join(directory, "binding.json");
        if (existsSync(bindingPath)) {
          const bound = JSON.parse(readPrivate(bindingPath, MAX_START_BYTES)) as GameIdentity & { id: string };
          if (bound.id !== game.id || !same(bound, game.identity)) { cause = "identity_failure"; throw unavailable(); }
        }
        stoppingGames.add(game.id);
        // Stop can fence an older exact retained binding without loading its rules
        // or treating the current executable as a recovery-compatible build.
        // Capture-before-await generations fence late/uncertain ensure, while a
        // later explicit recovery may own a fresh generation of this same match.
        if (reason !== "shutdown") {
          const next = generation(directory) + 1;
          if (!Number.isSafeInteger(next)) throw unavailable();
          writePrivate(join(directory, "generation.json"), JSON.stringify(next));
        }
        cause = "adapter_failure";
        const state = running.get(game.id);
        if (state) {
          await stopRunning(state);
          await state.ready.catch(() => {});
        }
        // The exact persisted native unit must be quiescent even when ensure's
        // response/process ownership was lost; its worker plays every other seat.
        await joinProcess(options.executable, ["lifecycle-join", directory]);
        running.delete(game.id);
        // The owner removed the game, or deleted their account: nothing of it stays.
        if (reason === "owner_deleted") rmSync(directory, { recursive: true, force: true });
        stoppingGames.delete(game.id);
        signal.throwIfAborted();
      } catch (error) { diagnostic(game.id, "stop", nativeFailureCause(error, signal, cause)); throw error; }
    },
    async proxy(game, request, signal) {
      const state = running.get(game.id);
      signal.throwIfAborted();
      if (!same(game.identity, options.identity)) throw unavailable();
      if (!state?.origin || state.stopping || state.child.exitCode !== null || state.child.signalCode !== null || !state.live) throw unavailable();
      if (Buffer.byteLength(request.body) > 65_536 || (request.method === "GET" && request.body)) throw unavailable();
      if (request.method === "GET" && state.presentation && request.path === state.presentation.descriptor.path) return { status: 200, body: state.presentation.body };
      if (request.method === "GET" && request.path === "/client-config.json") return { status: 200, body: JSON.stringify({ client_config_version: 1, server_origin: options.humanOrigin }) };
      const human = parseSeatBootstrap(bootstrap(game));
      const expected = Buffer.from(`Bearer ${human.capability}`);
      const received = Buffer.from(request.authorization);
      if (expected.length !== received.length || !timingSafeEqual(expected, received)) throw unavailable();
      if (request.method === "GET" && request.path === `/v1/matches/${game.id}/presentation`) {
        if (!state.presentation) throw unavailable();
        return { status: 200, body: JSON.stringify(state.presentation.descriptor) };
      }
      const url = new URL(request.path, state.origin);
      if (url.origin !== state.origin || url.pathname !== request.path.split("?")[0] || request.path.includes("%") || request.path.includes("\\")) throw unavailable();
      const prefix = `/v1/matches/${game.id}/`;
      if (!url.pathname.startsWith(prefix)) throw unavailable();
      const tail = url.pathname.slice(prefix.length);
      // Reviewed route authority: game-server/src/protocol.rs ROUTES. No arbitrary
      // proxy, operator, other match, encoded path or caller-selected destination.
      if (!nativeRouteAllowed(request.method, tail) || (url.search && !(request.method === "GET" && tail === "events"))) throw unavailable();
      if (url.search) {
        const keys = [...url.searchParams.keys()];
        if (new Set(keys).size !== keys.length || keys.some(k => !["after", "limit", "wait_ms"].includes(k))) throw unavailable();
      }
      const response = await fetch(url, { method: request.method, headers: { Authorization: request.authorization, Host: new URL(state.origin).host, Origin: state.origin, Accept: "application/json", "Content-Type": "application/json" }, ...(request.method === "POST" ? { body: request.body } : {}), redirect: "error", signal });
      const declared = Number(response.headers.get("content-length"));
      if (response.redirected || !/^application\/json(?:\s*;|$)/i.test(response.headers.get("content-type") ?? "") || Number.isFinite(declared) && declared > 8 * 1024 * 1024) {
        await response.body?.cancel().catch(() => {}); throw unavailable();
      }
      const reader = response.body?.getReader();
      if (!reader) throw unavailable();
      const chunks: Uint8Array[] = []; let size = 0;
      try {
        for (;;) { const chunk = await reader.read(); if (chunk.done) break; size += chunk.value.length; if (size > 8 * 1024 * 1024) throw unavailable(); chunks.push(chunk.value); }
        signal.throwIfAborted();
        if (state.stopping || running.get(game.id) !== state || !same(game.identity, options.identity)) throw unavailable();
        return { status: response.status, body: new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)) };
      } finally { await reader.cancel().catch(() => {}); }
    },
    async humanBootstrap(game, signal) { signal.throwIfAborted(); const bytes = bootstrap(game); if (!validate(bytes, game)) throw unavailable(); return bytes; },
    validateHumanBootstrap: validate,
    async close() { await catalogService?.close(); },
    catalogServiceRssKb: () => catalogService?.rssKb() ?? null,
  };
}

/** Seat routes the authenticated proxy forwards under `/v1/matches/<id>/`.
 * Reviewed route authority: game-server/src/protocol.rs ROUTES. Payment
 * advice and draft checks are seat-bound POST reads; autopilot sets the
 * seat's own host-side answers. */
export function nativeRouteAllowed(method: string, tail: string): boolean {
  return method === "GET" ? /^(manifest|resume|presentation|events|commands\/[a-f0-9]{32})$/.test(tail)
    : method === "POST" && /^(commands|commands\/[a-f0-9]{32}\/cancel|payment-advice|draft-check|card-names|autopilot)$/.test(tail);
}

/** All existing admission pins plus two explicit host-private lifecycle settings.
 * No environment variable can qualify browser controls/session composition. */
export function nativeLifecycleFromEnvironment(env: NodeJS.ProcessEnv = process.env): NativeGameAdapter | undefined {
  const directory = env.MULTIVERSE_NATIVE_LIFECYCLE_DIRECTORY;
  const humanOrigin = env.MULTIVERSE_NATIVE_HUMAN_ORIGIN;
  if (!directory && !humanOrigin) return undefined;
  const executable = env.MULTIVERSE_NATIVE_EXECUTABLE;
  const catalog = env.MULTIVERSE_NATIVE_CATALOG_SHA256;
  const profile = env.MULTIVERSE_NATIVE_PROFILE;
  const engine = env.MULTIVERSE_NATIVE_ENGINE_BUILD_ID;
  const server = env.MULTIVERSE_NATIVE_SERVER_BUILD_ID;
  if (!directory || !humanOrigin || !executable || !catalog || !profile || !engine || !server) throw new Error("Native lifecycle configuration is incomplete");
  return createNativeLifecycle({ directory, humanOrigin, executable, identity: { catalog_sha256: catalog, profile, engine_build_id: engine, server_build_id: server } });
}
