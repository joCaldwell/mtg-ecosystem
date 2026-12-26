import type { Observation, PrintedCard, RulesResult, VisibleTableEvent } from "@multiverse/game-server-sdk";

/** Archived replay payload version. Breaking observation/envelope changes bump this. */
export const REPLAY_SCHEMA_VERSION = 2;
/** The first publication can already be in play when rules start from a playtest board. */
export const FIRST_REPLAY_CURSOR = '1';
/** Compressed payload cap (768 KiB), safely under deck-builder's 1 MiB request body cap. */
export const MAX_REPLAY_COMPRESSED_BYTES = 768 * 1024;
/** Expanded pooled JSON cap (20 MiB), sized to fit MAX_REPLAY_WEIGHT (~24-26x gzip)
 * so weight stops long recordings rather than upload trimming, while still bounding gunzip. */
export const MAX_REPLAY_EXPANDED_BYTES = 20 * 1024 * 1024;
/** Maximum recorded steps (Recording's weight cap 240,000 / min step cost 40 = 6,000). */
export const MAX_REPLAY_WEIGHT = 240_000;
export const MAX_REPLAY_STEPS = MAX_REPLAY_WEIGHT / 40;
/** Maximum distinct entries in each visible pool. */
export const MAX_REPLAY_POOL = 32_768;
/** Charge each pooled row once, plus one unit per 32 references (roughly
 * 256 bytes of pointers), so even a long static board still has a cost. */
export function replayStepWeight(view: Record<PooledKey, readonly unknown[]>, candidates: number, events: number) {
  const refs = POOLED_KEYS.reduce((sum, key) => sum + view[key].length, 0);
  return 40 + Math.ceil(refs / 32) + candidates + events;
}

export const REPLAY_LIMITS = { compressed: MAX_REPLAY_COMPRESSED_BYTES, expanded: MAX_REPLAY_EXPANDED_BYTES, pool: MAX_REPLAY_POOL };
/** Maximum length of a visible decision choice summary string. */
export const MAX_CHOICE_SUMMARY_CHARS = 256;

export interface StoredReplayRead {
  readonly match_id: string;
  readonly viewer: number;
  readonly profile: string;
  readonly protocol_version: number;
  readonly engine_build_id: string;
  readonly server_build_id: string;
  readonly next: string;
  /** Null when the recording ends before the game did, or it ended without a result. */
  readonly outcome: RulesResult | null;
}

export const POOLED_KEYS = ["objects", "stack", "players", "commanders"] as const;
type PooledKey = typeof POOLED_KEYS[number];
/** `looks`: each card handle with its look, for a match whose cards have any. */
export type ReplayPools = Pick<Observation["view"], PooledKey> & { looks?: (readonly [handle: string, look: string])[] };

export interface StoredReplayStep {
  readonly cursor: string;
  readonly observation: Omit<Observation, "view" | "card_looks"> & {
    readonly view: Omit<Observation["view"], PooledKey> & Record<PooledKey, readonly number[]>;
  };
  /** The observation's `card_looks`, as rows of `pools.looks`. */
  readonly looks?: readonly number[];
  readonly events?: readonly VisibleTableEvent[];
}

/** Private viewer-only archived recording of one's own part of a game. Never grants a seat
 * or carries credentials, raw answers, or another seat's observations. */
export interface StoredReplay {
  readonly schema_version: typeof REPLAY_SCHEMA_VERSION;
  readonly read: StoredReplayRead;
  readonly partial: boolean;
  /** The cards the viewer had seen, with the site's own image paths. */
  readonly cards: readonly PrintedCard[];
  readonly pools: ReplayPools;
  readonly steps: readonly StoredReplayStep[];
  readonly choices: readonly (readonly [string, string | null])[];
}
