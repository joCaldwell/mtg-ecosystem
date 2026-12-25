import { validateStreamPage, type PrintedCard } from '@multiverse/game-server-sdk';
import { gunzipSync, gzipSync } from "node:zlib";
import { ServiceError } from "@mtg-ecosystem/deck-builder/application";
import type { GameRecord } from "./game-records.ts";
import {
  MAX_CHOICE_SUMMARY_CHARS,
  MAX_REPLAY_COMPRESSED_BYTES,
  MAX_REPLAY_EXPANDED_BYTES,
  MAX_REPLAY_POOL,
  MAX_REPLAY_STEPS,
  MAX_REPLAY_WEIGHT,
  replayStepWeight,
  POOLED_KEYS,
  type ReplayPools,
  REPLAY_SCHEMA_VERSION,
  type StoredReplay,
  type StoredReplayRead,
  type StoredReplayStep,
} from "../web/src/presentation/replay-format.ts";

const CURSOR = /^(0|[1-9]\d{0,19})$/;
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
const TOP_KEYS = new Set(["schema_version", "read", "partial", "cards", "pools", "steps", "choices"]);
const READ_KEYS = new Set(["match_id", "viewer", "profile", "protocol_version", "engine_build_id", "server_build_id", "next", "outcome"]);
const CARD_KEYS = new Set(["oracle_id", "faces"]);
const FACE_KEYS = new Set(["name", "oracle_text", "mana_cost", "type_line", "image_url"]);
const STEP_KEYS = new Set(["cursor", "observation", "looks", "events"]);
const OBS_KEYS = new Set(["observation_version", "view", "decision", "decision_context", "combat_forecast"]);

function checkOutcome(value: unknown, { result }: ReplayOwner): StoredReplayRead["outcome"] {
  // Whoever left before the end recorded none.
  if (value === null) return null;
  // The same answer whatever is claimed: an upload must not ask how a running game stands.
  if (!result) throw new ServiceError("This game is still going on.", 409);
  const { outcome } = result;
  if (!outcome || !isRecord(value)) invalid();
  if (outcome.kind === "draw") {
    checkKeys(value, new Set(["outcome"]));
    if (value.outcome !== "draw") invalid();
    return { outcome: "draw" };
  }
  checkKeys(value, new Set(["outcome", "player"]));
  if (value.outcome !== "win" || value.player !== outcome.winner) invalid();
  return { outcome: "win", player: outcome.winner };
}

function checkCards(value: unknown): PrintedCard[] {
  if (!Array.isArray(value) || value.length > 1000) invalid();
  return value.map(card => {
    if (!isRecord(card)) invalid();
    checkKeys(card, CARD_KEYS);
    if (!Array.isArray(card.faces) || card.faces.length < 1 || card.faces.length > 8) invalid();
    return { oracle_id: str(card.oracle_id, 1, 128), faces: card.faces.map(face => {
      if (!isRecord(face)) invalid();
      checkKeys(face, FACE_KEYS);
      return {
        name: str(face.name, 1, 1024),
        oracle_text: nullableStr(face.oracle_text, 16_384),
        mana_cost: nullableStr(face.mana_cost, 16_384),
        type_line: nullableStr(face.type_line, 16_384),
        image_url: face.image_url === null ? null
          : typeof face.image_url === "string" && PRIVATE_GRID.test(face.image_url) ? face.image_url : invalid("External art URLs are not allowed."),
      };
    }) };
  });
}

/** Whose recording it must be. The seat is the record's, never the upload's. */
type ReplayOwner = Pick<GameRecord, "game_id" | "seat" | "facts" | "result">;
function checkIdentity(read: Record<string, unknown>, game: ReplayOwner): StoredReplayRead {
  checkKeys(read, READ_KEYS);
  // Start::profile() reports BOARD_PROFILE for a board, even on a dynamic host.
  const { identity } = game.facts, profile = game.facts.board ? "commander-board" : identity.profile;
  if (read.match_id !== game.game_id || read.viewer !== game.seat || read.profile !== profile
    || read.engine_build_id !== identity.engine_build_id
    || read.server_build_id !== identity.server_build_id) invalid("Replay identity does not match this game.");
  const next = typeof read.next === "string" && CURSOR.test(read.next) ? read.next : invalid();
  return {
    match_id: game.game_id,
    viewer: game.seat,
    profile,
    protocol_version: int(read.protocol_version, 1, 0xffff_ffff),
    engine_build_id: identity.engine_build_id,
    server_build_id: identity.server_build_id,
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
  /** Recorded to the result. */
  readonly finished: boolean;
  readonly payload: Buffer;
}

function decodeReplay(raw: Buffer, compressed: boolean): string {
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
  try { return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(expanded); }
  catch { invalid(); }
}

/** Check uploads and archives against the current SDK. Compatible changes
 * keep old replays readable even when the host's schema hash changes. */
function validateReplay(json: string, game: ReplayOwner) {
  let input: unknown;
  try { input = JSON.parse(json); }
  catch { invalid(); }
  if (!isRecord(input)) invalid();
  checkKeys(input, TOP_KEYS);
  if (input.schema_version !== REPLAY_SCHEMA_VERSION || typeof input.partial !== "boolean" || !isRecord(input.read)) invalid();
  const read = checkIdentity(input.read, game);
  const cards = checkCards(input.cards);
  if (!isRecord(input.pools)) invalid();
  checkKeys(input.pools, new Set([...POOLED_KEYS, "looks"]));
  const pools = input.pools as ReplayPools;
  const { looks: _, ...rows } = pools;
  let weight = 0;
  for (const key of POOLED_KEYS) {
    if (!Array.isArray(pools[key]) || pools[key].length > MAX_REPLAY_POOL) invalid();
    weight += pools[key].length;
  }
  if (pools.looks !== undefined) {
    if (!Array.isArray(pools.looks) || pools.looks.length > MAX_REPLAY_POOL) invalid();
    for (const row of pools.looks) {
      if (!Array.isArray(row) || row.length !== 2) invalid();
      str(row[0], 1, 64); str(row[1], 1, 64);
    }
  }
  for (const item of pools.objects) {
    if (!isRecord(item) || typeof item.handle !== "string" || !item.handle.length
      || !Number.isSafeInteger(item.owner) || item.owner < 0 || item.owner >= game.facts.seats.length
      || !isRecord(item.zone) || typeof item.zone.zone !== "string") invalid();
  }
  if (!Array.isArray(input.steps) || input.steps.length < 2 || input.steps.length > MAX_REPLAY_STEPS) invalid();
  const seenTokens = new Set<string>();
  const roundsSet = new Set<number>();
  let prevCursor = -1n;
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
    if (!isRecord(obs.view) || obs.view.viewer !== game.seat || !isRecord(obs.view.turn)) invalid();
    const round = obs.view.setup ? 0 : int(obs.view.turn.round, 0, 10_000);
    if (index === 0 && !obs.view.setup) partial = true;
    roundsSet.add(round);
    const view = obs.view as StoredReplayStep["observation"]["view"];
    for (const key of POOLED_KEYS) {
      if (!Array.isArray(view[key])) invalid();
      for (const idx of view[key]) int(idx, 0, pools[key].length - 1);
    }
    // Validate each pooled row once with the SDK, never expanding repeated references.
    const observation = { ...obs, view: { ...view, ...(index === 0 ? rows : { objects: [], stack: [], players: [], commanders: [] }) } };
    const looks = rawStep.looks as StoredReplayStep["looks"];
    if (looks !== undefined) {
      if (!Array.isArray(looks) || looks.length > view.objects.length) invalid();
      for (const idx of looks) int(idx, 0, (pools.looks?.length ?? 0) - 1);
    }
    const events = rawStep.events as StoredReplayStep["events"];
    const publication = { kind: "view_replaced", observation, ...(events !== undefined && { events }) };
    try {
      validateStreamPage({ protocol_version: read.protocol_version, entries: [{ cursor, publication }], next: cursor, has_more: false }, "0");
    } catch { invalid(); }
    const decision = obs.decision as StoredReplayStep["observation"]["decision"];
    if (decision) {
      if (decision.player !== game.seat) invalid();
      seenTokens.add(str(decision.token, 1, 256));
    }
    weight += replayStepWeight(view, decision?.candidates.length ?? 0, events?.length ?? 0);
    if (weight > MAX_REPLAY_WEIGHT) tooLarge();
    if (events === undefined && index > 0) partial = true;
    return {
      cursor,
      observation: {
        observation_version: obs.observation_version as number,
        view,
        decision: obs.decision as StoredReplayStep["observation"]["decision"],
        ...(obs.decision_context !== undefined ? { decision_context: obs.decision_context as StoredReplayStep["observation"]["decision_context"] } : {}),
        ...(obs.combat_forecast !== undefined ? { combat_forecast: obs.combat_forecast as StoredReplayStep["observation"]["combat_forecast"] } : {}),
      },
      ...(looks !== undefined ? { looks } : {}),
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
  const clean: StoredReplay = { schema_version: REPLAY_SCHEMA_VERSION, read, partial, cards, pools, steps, choices };
  return { clean, rounds: [...roundsSet], lastCursor };
}

/** Store only the validated viewer recording, compressed once on upload. */
export function validateUploadedReplay(raw: Buffer, compressed: boolean, game: ReplayOwner): ValidatedReplay {
  const { clean, rounds, lastCursor } = validateReplay(decodeReplay(raw, compressed), game);
  const expanded = Buffer.from(JSON.stringify(clean), "utf8");
  if (expanded.length > MAX_REPLAY_EXPANDED_BYTES) tooLarge();
  const payload = gzipSync(expanded, { level: 6 });
  if (payload.length > MAX_REPLAY_COMPRESSED_BYTES) tooLarge();
  return {
    schemaVersion: REPLAY_SCHEMA_VERSION,
    rounds,
    partial: clean.partial,
    stepCount: clean.steps.length,
    lastCursor,
    choicesCount: clean.choices.length,
    finished: clean.read.outcome !== null,
    payload,
  };
}

export interface ExistingReplayMeta {
  readonly schema_version: number;
  readonly rounds: string;
  readonly partial: number;
  readonly step_count: number;
  readonly last_cursor: string;
  readonly choices_count: number;
  readonly payload: Uint8Array;
}

function storedHasOutcome(payload: Uint8Array): boolean {
  try {
    const parsed = JSON.parse(gunzipSync(payload, { maxOutputLength: MAX_REPLAY_EXPANDED_BYTES }).toString("utf8")) as { read?: { outcome?: unknown } };
    return parsed.read?.outcome != null;
  } catch { return false; }
}

/** Reject lossy overwrites (e.g., partial/shorter upload over an existing fuller recording),
 * while allowing mid-game checkpoints, reload gaps, quiet-step thinning, and final outcomes
 * to replace earlier snapshots without letting a shorter second tab win. */
export function isNonLossyReplayUpdate(existing: ExistingReplayMeta | undefined, incoming: ValidatedReplay, incomingStoredPartial = incoming.partial): boolean {
  if (!existing || existing.schema_version !== incoming.schemaVersion) return true;
  // A recording that already has the game's outcome is never replaced by one without.
  if (!incoming.finished && storedHasOutcome(existing.payload)) return false;
  const oldCursor = CURSOR.test(existing.last_cursor) ? BigInt(existing.last_cursor) : -1n;
  const newCursor = BigInt(incoming.lastCursor);
  if (newCursor < oldCursor) return false;
  const existingRounds = JSON.parse(existing.rounds) as number[];
  const existingFirst = existingRounds[0] ?? 0, incomingFirst = incoming.rounds[0] ?? 0;
  if (newCursor === oldCursor) {
    if (existing.partial === 0 && incomingStoredPartial) return false;
    if (existing.partial === 1 && !incomingStoredPartial) return true;
    if (incoming.partial && (incomingFirst > existingFirst || incoming.rounds.length < existingRounds.length)) return false;
    if (incoming.stepCount < existing.step_count || incoming.choicesCount < existing.choices_count) return false;
    if (incoming.stepCount > existing.step_count) return true;
    // The same steps, now with how the game ended or a late decision confirmation.
    return incoming.choicesCount > existing.choices_count || incoming.finished && !incoming.payload.equals(existing.payload);
  }
  // Further into the game without any gap or front trim: always fuller, even after quiet-step thinning.
  if (!incoming.partial) return true;
  // Further into the game, but partial: wins only if it starts no later and has no fewer rounds, choices or steps.
  return incomingFirst <= existingFirst
    && incoming.rounds.length >= existingRounds.length
    && incoming.choicesCount >= existing.choices_count
    && incoming.stepCount >= existing.step_count;
}

/** Re-verify stored replay bytes on read (bounded decompression + game/viewer identity).
 * Returns null if incompatible or corrupted so the caller falls back cleanly. */
export function readVerifiedReplay(row: { schema_version: number; payload: Uint8Array }, game: ReplayOwner): { gzipped: Buffer; json: string } | null {
  if (row.schema_version !== REPLAY_SCHEMA_VERSION || !(row.payload instanceof Uint8Array) || row.payload.length > MAX_REPLAY_COMPRESSED_BYTES) return null;
  try {
    const gzipped = Buffer.from(row.payload);
    const json = decodeReplay(gzipped, true);
    validateReplay(json, game);
    return { gzipped, json };
  } catch {
    return null;
  }
}
