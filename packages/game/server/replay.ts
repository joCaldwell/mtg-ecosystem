import { validateStreamPage } from '@multiverse/game-server-sdk';
import { gunzipSync, gzipSync } from "node:zlib";
import { ServiceError } from "@mtg-ecosystem/deck-builder/application";
import type { GameRecord } from "../shared/contracts.ts";
import {
  MAX_CHOICE_SUMMARY_CHARS,
  MAX_REPLAY_COMPRESSED_BYTES,
  MAX_REPLAY_EXPANDED_BYTES,
  MAX_REPLAY_POOL,
  MAX_REPLAY_STEPS,
  MAX_REPLAY_WEIGHT,
  REPLAY_SCHEMA_VERSION,
  type StoredReplay,
  type StoredReplayCard,
  type StoredReplayFace,
  type StoredReplayMetadata,
  type StoredReplayObject,
  type StoredReplayRead,
  type StoredReplayStep,
} from "../web/src/presentation/replay-format.ts";

const CURSOR = /^(0|[1-9]\d{0,19})$/;
const SHA256 = /^[0-9a-f]{64}$/;
const UUID = "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
const PRIVATE_GRID = new RegExp(`^/api/card-images/private/grid/(?:front|back)/${UUID}@\\d{1,12}$`);
function invalid(message = "Invalid game replay."): never { throw new ServiceError(message, 400); }
function tooLarge(): never { throw new ServiceError("This game replay is too large to save.", 413); }
function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
function checkKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>): void {
  for (const key of Object.keys(obj)) if (!allowed.has(key)) invalid();
}
function int(value: unknown, min: number, max: number): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= min && value <= max ? value : invalid();
}
function str(value: unknown, min: number, max: number): string {
  return typeof value === "string" && value.length >= min && value.length <= max ? value : invalid();
}
function nullableStr(value: unknown, max: number): string | null {
  return value === null ? null : str(value, 0, max);
}
const TOP_KEYS = new Set(["schema_version", "read", "partial", "metadata", "pool", "steps", "choices"]);
const READ_KEYS = new Set(["match_id", "viewer", "profile", "catalog_sha256", "protocol_version", "engine_build_id", "server_build_id", "next", "outcome"]);
const META_KEYS = new Set(["presentation_version", "catalog_sha256", "cards"]);
const CARD_KEYS = new Set(["oracle_id", "printing_id", "source_sha256", "ability_mapping", "faces"]);
const FACE_KEYS = new Set(["face_index", "name", "oracle_text", "mana_cost", "type_line", "image_url"]);
const STEP_KEYS = new Set(["cursor", "observation", "events"]);
const OBS_KEYS = new Set(["observation_version", "view", "decision", "decision_context", "combat_forecast"]);

function checkOutcome(value: unknown, game: GameRecord): StoredReplayRead["outcome"] {
  if (!game.outcome || !isRecord(value)) invalid();
  if (game.outcome.kind === "draw") {
    checkKeys(value, new Set(["outcome"]));
    if (value.outcome !== "draw") invalid();
    return { outcome: "draw" };
  }
  checkKeys(value, new Set(["outcome", "player"]));
  if (value.outcome !== "win" || value.player !== game.outcome.winner) invalid();
  return { outcome: "win", player: game.outcome.winner };
}

function checkMetadata(value: unknown, expectedCatalog: string): StoredReplayMetadata | null {
  if (value === null) return null;
  if (!isRecord(value)) invalid();
  checkKeys(value, META_KEYS);
  if (value.presentation_version !== 1 || value.catalog_sha256 !== expectedCatalog || !Array.isArray(value.cards) || value.cards.length > 1000) invalid();
  const cards: StoredReplayCard[] = value.cards.map(card => {
    if (!isRecord(card)) invalid();
    checkKeys(card, CARD_KEYS);
    if (card.ability_mapping !== "unavailable" || typeof card.source_sha256 !== "string" || !SHA256.test(card.source_sha256)
      || !Array.isArray(card.faces) || card.faces.length < 1 || card.faces.length > 8) invalid();
    const faces: StoredReplayFace[] = card.faces.map(face => {
      if (!isRecord(face)) invalid();
      checkKeys(face, FACE_KEYS);
      const imageUrl = face.image_url === null ? null
        : typeof face.image_url === "string" && PRIVATE_GRID.test(face.image_url) ? face.image_url : invalid("External art URLs are not allowed.");
      return {
        face_index: int(face.face_index, 0, 7),
        name: str(face.name, 1, 1024),
        oracle_text: nullableStr(face.oracle_text, 16_384),
        mana_cost: nullableStr(face.mana_cost, 16_384),
        type_line: nullableStr(face.type_line, 16_384),
        image_url: imageUrl,
      };
    });
    return {
      oracle_id: str(card.oracle_id, 1, 128),
      printing_id: str(card.printing_id, 1, 128),
      source_sha256: card.source_sha256,
      ability_mapping: "unavailable",
      faces: faces as StoredReplayCard["faces"],
    };
  });
  return { presentation_version: 1, catalog_sha256: expectedCatalog, cards };
}

function checkIdentity(read: Record<string, unknown>, game: GameRecord): StoredReplayRead {
  checkKeys(read, READ_KEYS);
  const expectedCatalog = game.catalog_sha256 ?? game.identity.catalog_sha256;
  if (read.match_id !== game.id || read.viewer !== 0 || read.profile !== game.identity.profile
    || read.catalog_sha256 !== expectedCatalog || read.engine_build_id !== game.identity.engine_build_id
    || read.server_build_id !== game.identity.server_build_id) invalid("Replay identity does not match this game.");
  const next = typeof read.next === "string" && CURSOR.test(read.next) ? read.next : invalid();
  return {
    match_id: game.id,
    viewer: 0,
    profile: game.identity.profile,
    catalog_sha256: expectedCatalog,
    protocol_version: int(read.protocol_version, 1, 0xffff_ffff),
    engine_build_id: game.identity.engine_build_id,
    server_build_id: game.identity.server_build_id,
    next,
    outcome: checkOutcome(read.outcome, game),
  };
}

export interface ValidatedReplay {
  readonly schemaVersion: number;
  readonly rounds: readonly number[];
  readonly partial: boolean;
  readonly stepCount: number;
  readonly lastCursor: string;
  readonly choicesCount: number;
  readonly payload: Buffer;
}

function parseJsonBody(raw: Buffer, compressed: boolean): unknown {
  if (!raw.length) invalid();
  let expanded: Buffer;
  if (compressed) {
    if (raw.length > MAX_REPLAY_COMPRESSED_BYTES) tooLarge();
    try { expanded = gunzipSync(raw, { maxOutputLength: MAX_REPLAY_EXPANDED_BYTES }); }
    catch (error) {
      if ((error as { code?: string })?.code === "ERR_BUFFER_TOO_LARGE") tooLarge();
      invalid();
    }
  } else {
    if (raw.length > MAX_REPLAY_EXPANDED_BYTES) tooLarge();
    expanded = raw;
  }
  let text: string;
  try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(expanded); }
  catch { invalid(); }
  try { return JSON.parse(text); }
  catch { invalid(); }
}

/** Validate untrusted uploaded replay bytes against the authoritative completed
 * GameRecord, rebuild an allowlisted canonical payload, and gzip it. */
export function validateUploadedReplay(raw: Buffer, compressed: boolean, game: GameRecord): ValidatedReplay {
  const input = parseJsonBody(raw, compressed);
  if (!isRecord(input)) invalid();
  checkKeys(input, TOP_KEYS);
  if (input.schema_version !== REPLAY_SCHEMA_VERSION || typeof input.partial !== "boolean" || !isRecord(input.read)) invalid();
  const read = checkIdentity(input.read, game);
  const metadata = checkMetadata(input.metadata, read.catalog_sha256);
  if (!Array.isArray(input.pool) || input.pool.length > MAX_REPLAY_POOL) invalid();
  const pool: StoredReplayObject[] = input.pool.map(item => {
    if (!isRecord(item) || typeof item.handle !== "string" || !item.handle.length
      || !Number.isSafeInteger(item.owner) || (item.owner as number) < 0 || (item.owner as number) > 3
      || !isRecord(item.zone) || typeof item.zone.zone !== "string") invalid();

    return item as unknown as StoredReplayObject;
  });
  if (!Array.isArray(input.steps) || input.steps.length < 2 || input.steps.length > MAX_REPLAY_STEPS) invalid();
  const seenTokens = new Set<string>();
  const roundsSet = new Set<number>();
  let prevCursor = -1n;
  let weight = 0;
  let partial = input.partial;
  const steps: StoredReplayStep[] = input.steps.map((rawStep, index) => {
    if (!isRecord(rawStep)) invalid();
    checkKeys(rawStep, STEP_KEYS);
    const cursor = typeof rawStep.cursor === "string" && CURSOR.test(rawStep.cursor) ? rawStep.cursor : invalid();
    const cursorBig = BigInt(cursor);
    if (cursorBig <= prevCursor) invalid();
    prevCursor = cursorBig;
    const obs = rawStep.observation;
    if (!isRecord(obs)) invalid();
    checkKeys(obs, OBS_KEYS);
    int(obs.observation_version, 1, 0xffff_ffff);
    if (!isRecord(obs.view) || obs.view.viewer !== 0 || !isRecord(obs.view.turn) || !Array.isArray(obs.view.objects)) invalid();
    const round = obs.view.setup ? 0 : int(obs.view.turn.round, 0, 10_000);
    if (index === 0 && !obs.view.setup) partial = true;
    roundsSet.add(round);
    const objects = obs.view.objects.map(idx => int(idx, 0, pool.length - 1));
    // Check the actual Rust-owned view, decision and event shapes. Validate
    // each pooled object once instead of expanding it at every frame.
    const observation = { ...obs, view: { ...obs.view, objects: index === 0 ? pool : [] } };
    const events = rawStep.events as StoredReplayStep["events"];
    const publication = { kind: "view_replaced", observation, ...(events !== undefined && { events }) };
    try {
      validateStreamPage({ protocol_version: read.protocol_version, entries: [{ cursor, publication }], next: cursor, has_more: false }, "0");
    } catch { invalid(); }
    const decision = obs.decision as StoredReplayStep["observation"]["decision"];
    if (decision) {
      if (decision.player !== 0) invalid();
      seenTokens.add(str(decision.token, 1, 256));
    }
    weight += 40 + objects.length + (decision?.candidates.length ?? 0) + (events?.length ?? 0);
    if (weight > MAX_REPLAY_WEIGHT) tooLarge();
    if (events === undefined && index > 0) partial = true;
    return {
      cursor,
      observation: {
        observation_version: obs.observation_version as number,
        view: { ...(obs.view as StoredReplayStep["observation"]["view"]), objects },
        decision: obs.decision as StoredReplayStep["observation"]["decision"],
        ...(obs.decision_context !== undefined ? { decision_context: obs.decision_context as StoredReplayStep["observation"]["decision_context"] } : {}),
        ...(obs.combat_forecast !== undefined ? { combat_forecast: obs.combat_forecast as StoredReplayStep["observation"]["combat_forecast"] } : {}),
      },
      ...(events !== undefined ? { events } : {}),
    };
  });
  const lastCursor = steps[steps.length - 1]!.cursor;
  if (BigInt(read.next) < BigInt(lastCursor)) invalid();
  if (!Array.isArray(input.choices) || input.choices.length > MAX_REPLAY_STEPS) invalid();
  const seenChoices = new Set<string>();
  const choices: [string, string | null][] = input.choices.map(entry => {
    if (!Array.isArray(entry) || entry.length !== 2) invalid();
    const token = str(entry[0], 1, 256);
    if (!seenTokens.has(token) || seenChoices.has(token)) invalid();
    seenChoices.add(token);
    const summary = entry[1] === null ? null : str(entry[1], 1, MAX_CHOICE_SUMMARY_CHARS);
    return [token, summary];
  });
  const clean: StoredReplay = { schema_version: REPLAY_SCHEMA_VERSION, read, partial, metadata, pool, steps, choices };
  const expanded = Buffer.from(JSON.stringify(clean), "utf8");
  if (expanded.length > MAX_REPLAY_EXPANDED_BYTES) tooLarge();
  const payload = gzipSync(expanded, { level: 6 });
  if (payload.length > MAX_REPLAY_COMPRESSED_BYTES) tooLarge();
  return {
    schemaVersion: REPLAY_SCHEMA_VERSION,
    rounds: [...roundsSet],
    partial,
    stepCount: steps.length,
    lastCursor,
    choicesCount: choices.length,
    payload,
  };
}

export interface ExistingReplayMeta {
  readonly schema_version: number;
  readonly partial: number;
  readonly step_count: number;
  readonly last_cursor: string;
  readonly choices_count: number;
}

/** Reject lossy overwrites (e.g., partial/shorter upload over an existing fuller recording),
 * while allowing late consumed decision confirmations or longer coverage to update cleanly. */
export function isNonLossyReplayUpdate(existing: ExistingReplayMeta | undefined, incoming: ValidatedReplay): boolean {
  if (!existing || existing.schema_version !== incoming.schemaVersion) return true;
  const oldCursor = CURSOR.test(existing.last_cursor) ? BigInt(existing.last_cursor) : -1n;
  const newCursor = BigInt(incoming.lastCursor);
  if (newCursor < oldCursor) return false;
  if (existing.partial === 0 && incoming.partial) return false;
  if (existing.partial === 1 && !incoming.partial) return true;
  if (incoming.stepCount < existing.step_count || incoming.choicesCount < existing.choices_count) return false;
  if (newCursor > oldCursor) return true;
  if (incoming.stepCount > existing.step_count) return true;
  return incoming.stepCount === existing.step_count && incoming.choicesCount > existing.choices_count;
}

/** Re-verify stored replay bytes on read (bounded decompression + game/viewer identity).
 * Returns null if incompatible or corrupted so the caller falls back cleanly. */
export function readVerifiedReplay(row: { schema_version: number; payload: Uint8Array }, game: GameRecord): { gzipped: Buffer; json: string } | null {
  if (row.schema_version !== REPLAY_SCHEMA_VERSION || !(row.payload instanceof Uint8Array) || row.payload.length > MAX_REPLAY_COMPRESSED_BYTES) return null;
  try {
    const expanded = gunzipSync(row.payload, { maxOutputLength: MAX_REPLAY_EXPANDED_BYTES });
    const json = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(expanded);
    const parsed = JSON.parse(json) as unknown;
    if (!isRecord(parsed) || parsed.schema_version !== REPLAY_SCHEMA_VERSION || !isRecord(parsed.read)) return null;
    checkIdentity(parsed.read, game);
    return { gzipped: Buffer.from(row.payload), json };
  } catch {
    return null;
  }
}
