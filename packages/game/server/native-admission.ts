import { spawn } from "node:child_process";
import { isAbsolute } from "node:path";
import type { BoardStart } from "@multiverse/game-server-sdk";
import { commandersFit, findFormat, playersFit, sizeFits, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { AdmissionDeck, AdmittedDeck, GameIdentity, NativeAdmission, NativeBoardAdmission, NativeGameAdapter, UnplayableCard } from "../shared/contracts.ts";
import { MAX_BOARD_REQUEST_BYTES, type NativeCatalogService } from "./native-catalog-service.ts";

type Unavailable = Extract<NativeAdmission, { state: "unavailable" }>;
const unavailable = (): Unavailable => ({ state: "unavailable", reason: "native_unavailable" });
const samePins = (answer: GameIdentity, pins: GameIdentity) => answer.profile === pins.profile && answer.engine_build_id === pins.engine_build_id && answer.server_build_id === pins.server_build_id && answer.catalog_sha256 === pins.catalog_sha256;
type NativeRow = { oracle_id: string; count: number };
type NativeDeck = { commanders: string[]; cards: NativeRow[] };
type SentDeck = NativeDeck & { sideboard: NativeRow[]; fill: boolean };

function parseAdmissionAnswer(raw: string, format: Format, pins: GameIdentity, native: readonly SentDeck[]): NativeAdmission {
  try {
    const answer = JSON.parse(raw);
    if (answer.version !== 1) return unavailable();
    if (answer.status === "rejected") {
      return answer.reason === "identity" ? { state: "unavailable", reason: "identity_mismatch" } : answer.reason === "profile" ? { state: "unsupported", format: format.id, code: "catalog", seat: 0 } : unavailable();
    }
    if (answer.status !== "answered" || !samePins(answer, pins) || !Array.isArray(answer.seats) || answer.seats.length !== native.length) {
      return { state: "unavailable", reason: "identity_mismatch" };
    }
    const admitted: AdmittedDeck[] = [];
    for (const [index, seat] of (answer.seats as { status?: unknown; deck?: unknown; sideboard?: unknown; inspection?: unknown }[]).entries()) {
      if (seat?.status === "rejected") return { state: "unsupported", format: format.id, code: "deck", seat: index, ...gaps(seat.inspection) };
      const cards = seat?.status === "admitted" ? gameCards(format, seat.deck, native[index]) : null;
      const sideboard = cards && rows(seat.sideboard, native[index].sideboard, native[index].fill);
      if (!cards || !sideboard) return { state: "unavailable", reason: "identity_mismatch" };
      admitted.push({ cards, ...(sideboard.length && { sideboard: sideboard.map(c => ({ oracle_id: c.oracle_id, quantity: c.count })) }) });
    }
    return { state: "supported", identity: pins, decks: admitted };
  } catch { return unavailable(); }
}

function parseBoardAnswer(raw: string, pins: GameIdentity): NativeBoardAdmission {
  try {
    const answer = JSON.parse(raw);
    if (answer.version !== 1) return unavailable();
    if (answer.status === "rejected") return answer.reason === "board" ? { state: "invalid" } : answer.reason === "identity" ? { state: "unavailable", reason: "identity_mismatch" } : unavailable();
    if (answer.status !== "checked" || !samePins(answer, pins) || !Array.isArray(answer.refusals)) return { state: "unavailable", reason: "identity_mismatch" };
    return { state: "checked", identity: pins, refusals: answer.refusals };
  } catch { return unavailable(); }
}

/** Admission-only real native CLI adapter. No shell, inherited secrets, catalog
 * secrets, seeds, registry mutation, or pretend provisioning. Rust admit-client
 * (or the resident catalog-service of the same build) is authoritative for the
 * profile, its catalog and each seat's deck. */
export function createNativeAdmission(executable: string, identity: GameIdentity, service?: NativeCatalogService): NativeGameAdapter {
  if (!isAbsolute(executable)) throw new Error("Native executable must be an absolute path");
  const pins = { catalog_sha256: identity.catalog_sha256, profile: identity.profile, engine_build_id: identity.engine_build_id, server_build_id: identity.server_build_id };
  /** The resident service's answer, or a one-shot admit-client's when it has none. */
  async function ask<T extends { state: string }>(input: string, signal: AbortSignal, parse: (raw: string) => T | Unavailable): Promise<T | Unavailable> {
    if (service) {
      try {
        const parsed = parse(await service.request(input, signal, OUTPUT_LIMIT));
        if (parsed.state !== "unavailable" || (parsed as Unavailable).reason === "identity_mismatch") return parsed;
      } catch {
        if (signal.aborted) return unavailable();
      }
    }
    return new Promise(resolve => {
      let child: ReturnType<typeof spawn>;
      try { child = spawn(executable, ["admit-client"], { stdio: ["pipe", "pipe", "ignore"], env: catalogEnvironment(), signal, timeout: 10_000, killSignal: "SIGKILL" }); }
      catch { resolve(unavailable()); return; }
      const chunks: Buffer[] = []; let size = 0, overflow = false;
      child.stdout!.on("data", (chunk: Buffer) => {
        size += chunk.length;
        if (size > OUTPUT_LIMIT) { overflow = true; child.kill("SIGKILL"); } else chunks.push(chunk);
      });
      child.stdin!.on("error", () => {});
      child.on("error", () => resolve(unavailable()));
      child.on("close", code => {
        if (code !== 0 || overflow || signal.aborted) { resolve(unavailable()); return; }
        resolve(parse(Buffer.concat(chunks).toString("utf8")));
      });
      child.stdin!.end(input);
    });
  }
  return {
    identity: pins,
    lifecycle_qualified: false,
    async admit(id: string, decks: readonly AdmissionDeck[], signal: AbortSignal): Promise<NativeAdmission> {
      const format = findFormat(id);
      if (!format || !playersFit(format, decks.length)) return unavailable();
      const native: SentDeck[] = [];
      for (const [index, deck] of decks.entries()) {
        const seat = index;
        if (deck.cards.some(card => card.role === "companion")) return { state: "unsupported", format: id, code: "companion", seat };
        const commanders = deck.cards.filter(card => card.role === "commander");
        // CR 903.3, 702.124: admit-client says whether two commanders pair.
        if (!commandersFit(format, commanders.length) || commanders.some(c => c.quantity !== 1)) return { state: "unsupported", format: id, code: "deck", seat };
        native.push({ commanders: commanders.map(c => c.oracle_id), cards: deck.cards.map(card => ({ oracle_id: card.oracle_id, count: card.quantity })), sideboard: (deck.sideboard ?? []).map(card => ({ oracle_id: card.oracle_id, count: card.quantity })), fill: deck.fill });
      }
      const input = JSON.stringify({ version: 1, operation: "admit", profile: pins.profile, engine_build_id: pins.engine_build_id, server_build_id: pins.server_build_id, catalog_sha256: pins.catalog_sha256, format: id, decks: native });
      if (Buffer.byteLength(input) > 65_536 || signal.aborted) return unavailable();
      return ask(input, signal, raw => parseAdmissionAnswer(raw, format, pins, native));
    },
    async checkBoard(board: BoardStart, signal: AbortSignal): Promise<NativeBoardAdmission> {
      const input = JSON.stringify({ version: 1, operation: "check_board", ...pins, board });
      // Room for `prepare_match`, which wraps the same board in a longer envelope.
      if (Buffer.byteLength(input) > MAX_BOARD_REQUEST_BYTES - 16_384) return { state: "invalid" };
      if (signal.aborted) return unavailable();
      return ask(input, signal, raw => parseBoardAnswer(raw, pins));
    },
    async ensure() { throw new Error("Native provisioning bridge is not qualified"); },
    async status() { throw new Error("Native consumer supervision is not qualified"); },
    async lastAnswer() { throw new Error("Native consumer supervision is not qualified"); },
    async changeSeat() { throw new Error("Native consumer supervision is not qualified"); },
    async board() { throw new Error("Native consumer supervision is not qualified"); },
    async stop() { throw new Error("Native consumer supervision is not qualified"); },
    async humanBootstrap() { throw new Error("Native human session delivery is not qualified"); },
    validateHumanBootstrap() { return false; },
  };
}
// A rejected deck lists every card's gaps.
const OUTPUT_LIMIT = 1 << 20;
/** Only the library path and the bulk catalog override reach admit-client. */
export function catalogEnvironment(env: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  return Object.fromEntries(["LD_LIBRARY_PATH", "MULTIVERSE_CATALOG_DIR"].filter(key => env[key]).map(key => [key, env[key]]));
}
/** admit-client's dynamic-profile inspection (Rust `DeckInspection`). */
function gaps(inspection: unknown): { unplayable?: UnplayableCard[]; deck_issues?: string[] } {
  if (!inspection || typeof inspection !== "object") return {};
  const { card_gaps, deck_issues } = inspection as { card_gaps?: unknown; deck_issues?: unknown };
  const unplayable = Array.isArray(card_gaps) ? card_gaps.flatMap(card => {
    if (typeof card?.oracle_id !== "string" || !Array.isArray(card.issues)) return [];
    const reasons = card.issues.filter((i: { code?: unknown }) => typeof i?.code === "string").map((i: { code: string; reason_code?: unknown }) => typeof i.reason_code === "string" ? `${i.code}:${i.reason_code}` : i.code);
    return reasons.length ? [{ oracle_id: card.oracle_id, reasons }] : [];
  }) : [];
  const issues = Array.isArray(deck_issues) ? deck_issues.filter((i): i is string => typeof i === "string") : [];
  return { ...(unplayable.length ? { unplayable } : {}), ...(issues.length ? { deck_issues: issues } : {}) };
}
/** An admitted pile, each row once: exactly what was sent, or for `fewer` some of it. */
function rows(value: unknown, sent: readonly NativeRow[], fewer: boolean): NativeRow[] | null {
  if (!Array.isArray(value)) return null;
  const same = value.every((row, i) => Number.isSafeInteger(row?.count) && row.count > 0
    && sent.some(c => c.oracle_id === row.oracle_id && (fewer ? row.count <= c.count : row.count === c.count))
    && value.findIndex(other => other?.oracle_id === row.oracle_id) === i);
  return same && (fewer || value.length === sent.length) ? value : null;
}
/** An admitted seat's deck as the game records it: the request's own deck,
 * or for a filled precon as many cards with the same commanders, the host's
 * basic lands among them. */
function gameCards(format: Format, value: unknown, request: SentDeck): AdmittedDeck["cards"] | null {
  const deck = value as NativeDeck | null;
  if (!deck || typeof deck !== "object" || !Array.isArray(deck.commanders) || deck.commanders.join("\n") !== request.commanders.join("\n") || !Array.isArray(deck.cards)) return null;
  const seen = new Set<string>();
  let total = 0;
  for (const card of deck.cards as unknown[]) {
    const row = card as { oracle_id?: unknown; count?: unknown } | null;
    if (!row || typeof row.oracle_id !== "string" || !row.oracle_id || row.oracle_id.length > 64 || !Number.isSafeInteger(row.count) || (row.count as number) < 1 || seen.has(row.oracle_id)) return null;
    seen.add(row.oracle_id); total += row.count as number;
    if (!request.fill && !request.cards.some(c => c.oracle_id === row.oracle_id && c.count === row.count)) return null;
  }
  if (total !== request.cards.reduce((n, c) => n + c.count, 0) || !sizeFits(format, total) || !request.fill && deck.cards.length !== request.cards.length || !request.commanders.every(id => seen.has(id))) return null;
  return deck.cards.map(c => ({ oracle_id: c.oracle_id, role: request.commanders.includes(c.oracle_id) ? "commander" as const : "card" as const, quantity: c.count }));
}
/** Configuration is opt-in and all-or-nothing. There is deliberately no env
 * switch that claims lifecycle or browser decision qualification. */
export function nativeAdmissionFromEnvironment(env: NodeJS.ProcessEnv = process.env): NativeGameAdapter | undefined {
  const keys = ["MULTIVERSE_NATIVE_EXECUTABLE", "MULTIVERSE_NATIVE_CATALOG_SHA256", "MULTIVERSE_NATIVE_PROFILE", "MULTIVERSE_NATIVE_ENGINE_BUILD_ID", "MULTIVERSE_NATIVE_SERVER_BUILD_ID"] as const;
  if (keys.every(key => env[key] === undefined)) return undefined;
  if (keys.some(key => !env[key])) throw new Error("Native admission configuration is incomplete");
  const [, catalog, profile, engine, server] = keys.map(key => env[key]!);
  if (!/^[a-f0-9]{64}$/.test(catalog) || [profile, engine, server].some(v => v.length > 256)) throw new Error("Native admission configuration is invalid");
  return createNativeAdmission(env.MULTIVERSE_NATIVE_EXECUTABLE!, { catalog_sha256: catalog, profile, engine_build_id: engine, server_build_id: server });
}
