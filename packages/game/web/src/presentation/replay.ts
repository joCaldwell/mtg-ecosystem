import { facesOf } from './live-faces.ts';
import { ownOriginImages, textOnlyImages, type Printings } from './live-printings.ts';
import { FIRST_REPLAY_CURSOR, REPLAY_SCHEMA_VERSION, MAX_REPLAY_WEIGHT, MAX_REPLAY_POOL, MAX_CHOICE_SUMMARY_CHARS, replayStepWeight, type StoredReplay as PackedReplay, type StoredReplayStep, type ReplayPools, POOLED_KEYS } from './replay-format.ts';
export type { StoredReplay as PackedReplay } from './replay-format.ts';
import type { Answer, Observation, PrintedCard, SeatResume } from '@multiverse/game-server-sdk';
import { observeLog, type LiveLog, type LogStep } from './live-log.ts';

/** The recap can navigate the recording but never receives private views. */
export interface ReplayLink {
  readonly rounds: readonly number[];
  readonly partial: boolean;
  /** True once saved on the server (or loaded from a saved replay). */
  readonly saved?: boolean;
  watch(round?: number): void;
}

const paymentReasons = new Set(['mana', 'spend_mana', 'mana_ability', 'mana_color', 'order_costs']);

/** Use only labels and faces visible at the decision. Ambiguous choices keep the marker alone. */
function summarizeDecision(observation: Observation, answer: Answer, prints: Printings): string | undefined {
  const { decision, decision_context: context, view } = observation;
  if (!decision) return undefined;
  if (answer.answer === 'number') return decision.reason.reason === 'announce_x' ? `X = ${answer.value}` : String(answer.value);
  if (answer.answer !== 'pick') return undefined;
  const name = (handle: string, back = false) => {
    const obj = view.objects.find(o => o.handle === handle);
    if (!obj || obj.face_down) return undefined;
    const faces = facesOf(obj, prints, textOnlyImages);
    return back ? faces.otherFace?.name : faces.face.name;
  };
  const label = (index: number) => {
    const candidate = decision.candidates[index];
    if (!candidate) return undefined;
    const text = context?.candidates?.[index]?.text?.trim();
    switch (candidate.candidate) {
      case 'player': return candidate.player === view.viewer ? 'You' : `Seat ${candidate.player + 1}`;
      case 'object': return name(candidate.object);
      case 'stack': {
        const entry = view.stack.find(s => s.handle === candidate.stack);
        return entry?.spell ? name(entry.spell) : text;
      }
      case 'action': {
        const a = candidate.action;
        if (a.action === 'pass') return text || 'Pass';
        if (a.action === 'cast_face_down') return 'Cast face down';
        const handle = 'card' in a ? a.card : 'permanent' in a ? a.permanent : a.object;
        const back = a.action === 'play_land_back_face' || a.action === 'cast_back_face' || (a.action === 'cast_granted' && a.face === 'back');
        const card = name(handle, back);
        if (!card) return undefined;
        if (a.action === 'play_land' || a.action === 'play_land_back_face') return `Play ${card}`;
        if (a.action === 'cast' || a.action === 'cast_back_face' || a.action === 'cast_fused' || a.action === 'cast_granted') return `Cast ${card}`;
        if (a.action === 'activate_ability' || a.action === 'activate_mana') return `Activate ${card}`;
        if (a.action === 'exile_from_hand') return `Exile ${card}`;
        return text;
      }
      default: return text;
    }
  };
  if (decision.shape.shape === 'declare') {
    const attack = decision.shape.act === 'attack';
    const chosen = decision.shape.rows.filter((_, i) => answer.picks[i]?.length);
    if (!chosen.length) return context?.empty || (attack ? 'No attacks' : 'No blocks');
    if (chosen.length === 1) {
      const who = label(chosen[0]!.subject);
      if (who) return `${attack ? 'Attack' : 'Block'} with ${who}`;
    }
    return `${chosen.length} ${attack ? 'attacker' : 'blocker'}${chosen.length === 1 ? '' : 's'}`;
  }
  if (decision.shape.shape !== 'pick' || decision.shape.slots.some(s => s.subject != null)) return undefined;
  const picked = answer.picks.flat();
  if (!picked.length) return context?.empty || undefined;
  if (picked.length === 1) return label(picked[0]!);
  if (picked.length === 2) {
    const labels = picked.map(label);
    if (labels.every(Boolean)) return labels.join(', ');
  }
  return `${picked.length} chosen`;
}

export function roundOf({ observation: { view } }: LogStep) {
  return view.setup ? 0 : view.turn.round;
}

type Row<T> = { value: T; key: string; refs: number };

/** Unchanged SDK rows share identity. Full views and rebuilt stacks can
 * supply fresh copies, so also share identical content within the recording. */
class ReplayPool<T extends object> {
  private byValue = new Map<string, Row<T>>();
  private byIdentity = new WeakMap<object, Row<T>>();

  get size() { return this.byValue.size; }

  retain(value: T): T {
    let row = this.byIdentity.get(value);
    if (!row?.refs) {
      const key = row?.key ?? JSON.stringify(value);
      row = this.byValue.get(key);
      if (!row) {
        row = { value, key, refs: 0 };
        this.byValue.set(key, row);
      }
      this.byIdentity.set(value, row);
    }
    row.refs++;
    return row.value;
  }

  release(value: object) {
    const row = this.byIdentity.get(value)!;
    if (!--row.refs) this.byValue.delete(row.key);
  }
}

function sameRows(a: readonly object[], b: readonly object[]) {
  return a.length === b.length && a.every((row, i) => row === b[i]);
}

function sameExcept(a: Record<string, unknown>, b: Record<string, unknown>, ignored: string): boolean {
  if (a === b) return true;
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  for (const key of keys) {
    if (key === ignored) continue;
    const av = a[key], bv = b[key];
    if (av !== bv && JSON.stringify(av) !== JSON.stringify(bv)) return false;
  }
  return true;
}

function visibleBase({ view, combat_forecast }: Observation) {
  return JSON.stringify({
    ...view, objects: undefined, stack: undefined, players: undefined, commanders: undefined,
    passed: undefined, priority: undefined, choosing: undefined, turn: { ...view.turn, step: undefined }, combat_forecast,
  });
}

/** A pass or empty phase can change who has priority without changing the
 * table. Keep all events, gaps, combat steps and actual choices. */
function quietStep(before: LogStep, step: LogStep): boolean {
  if (!step.events || step.events.length) return false;
  const { view, decision } = step.observation, previous = before.observation.view;
  if (decision && decision.reason.reason !== 'priority') return false;
  if (view.setup || previous.setup || view.turn.number !== previous.turn.number ||
    (view.combat.length && view.turn.step !== previous.turn.step)) return false;
  if (POOLED_KEYS.some(key => !sameRows(previous[key], view[key]))) return false;
  return visibleBase(before.observation) === visibleBase(step.observation);
}

/** When a long game reaches budget, mana taps, payment prompts and empty
 * priority/phase steps go before any round is cut. Never drops events, gaps,
 * non-tapped object changes, non-mana player changes, combat or stack changes. */
function thinQuietStep(before: LogStep, step: LogStep): boolean {
  if (!step.events || step.events.length) return false;
  const { view, decision } = step.observation, previous = before.observation.view;
  if (decision && decision.reason.reason !== 'priority' && !paymentReasons.has(decision.reason.reason)) return false;
  if (view.setup || previous.setup || view.turn.number !== previous.turn.number ||
    (view.combat.length && view.turn.step !== previous.turn.step)) return false;
  if (!sameRows(previous.stack, view.stack) || !sameRows(previous.commanders, view.commanders)) return false;
  if (previous.objects.length !== view.objects.length || previous.players.length !== view.players.length) return false;
  for (let i = 0; i < view.objects.length; i++) {
    if (!sameExcept(previous.objects[i] as unknown as Record<string, unknown>, view.objects[i] as unknown as Record<string, unknown>, 'tapped')) return false;
  }
  for (let i = 0; i < view.players.length; i++) {
    if (!sameExcept(previous.players[i] as unknown as Record<string, unknown>, view.players[i] as unknown as Record<string, unknown>, 'mana')) return false;
  }
  return visibleBase(before.observation) === visibleBase(step.observation);
}

/** Keep the opening and the latest view intact. Compact quiet intermediate
 * steps before charging the recording budget, including on archived reads. */
export class Recording {
  readonly steps: LogStep[] = [];
  private pools = {
    objects: new ReplayPool<ReplayPools['objects'][number]>(),
    stack: new ReplayPool<ReplayPools['stack'][number]>(),
    players: new ReplayPool<ReplayPools['players'][number]>(),
    commanders: new ReplayPool<ReplayPools['commanders'][number]>(),
  };
  private weight = 0;
  private trimmed = false;
  /** Index up to which quiet steps have already been scanned/thinned. */
  private thinnedTo = 1;
  pendingChoice: { commandId: string; token: string; summary: string | null } | null = null;
  private choices = new Map<string, string | undefined>();
  private checkpoints = new Map<string, LiveLog>();
  private revision = 0;

  /** Increments whenever new steps or confirmed choices are added. */
  get version() { return this.revision; }

  /** True if steps were cut from the front or restored from a partial archive. */
  get isTrimmed() { return this.trimmed; }

  /** Copy of all confirmed choice summaries, for merging across restores. */
  choiceEntries(): [string, string | null][] {
    return [...this.choices.entries()].map(([token, summary]) => [token, summary ?? null]);
  }

  private release(step: LogStep) {
    for (const key of POOLED_KEYS) {
      for (const row of step.observation.view[key]) this.pools[key].release(row);
    }
    this.weight -= cost(step);
    this.checkpoints.delete(step.cursor);
  }

  private overBudget() {
    let total = this.weight;
    for (const key of POOLED_KEYS) {
      const size = this.pools[key].size;
      if (size > MAX_REPLAY_POOL) return true;
      total += size;
    }
    return total > MAX_REPLAY_WEIGHT;
  }

  private thinQuiet() {
    if (this.steps.length <= 2 || !this.overBudget()) return;
    const start = Math.max(1, Math.min(this.thinnedTo, this.steps.length - 1));
    const lastIndex = this.steps.length - 1;
    if (start >= lastIndex) return;
    const kept: LogStep[] = this.steps.slice(0, start);
    let dropped = false;
    let nextScan = lastIndex;
    for (let i = start; i < lastIndex; i++) {
      const step = this.steps[i]!;
      const prev = kept[kept.length - 1]!;
      const token = step.observation.decision?.token;
      const pending = token !== undefined && token === this.pendingChoice?.token;
      const keepChoice = pending || (token !== undefined && this.choices.has(token));
      if (!this.overBudget()) {
        nextScan = kept.length;
        kept.push(...this.steps.slice(i, lastIndex));
        break;
      }
      if (!keepChoice && roundOf(step) === roundOf(prev) && thinQuietStep(prev, step)) {
        this.release(step);
        dropped = true;
      } else {
        if (pending && nextScan === lastIndex) nextScan = kept.length;
        kept.push(step);
      }
    }
    kept.push(this.steps[lastIndex]!);
    this.thinnedTo = Math.min(nextScan, kept.length - 1);
    if (dropped) {
      this.steps.length = 0;
      this.steps.push(...kept);
    }
  }

  append(trail: readonly LogStep[]) {
    const last = this.steps.at(-1);
    if (last && last.cursor === trail.at(-1)?.cursor) return;
    let added = false;
    for (const step of trail) {
      if (last && BigInt(step.cursor) <= BigInt(last.cursor)) continue;
      // Wait for the next cursor before folding a step. A submitted decision
      // may still be awaiting confirmation when its successor arrives.
      const prior = this.steps.at(-2), tail = this.steps.at(-1);
      const token = tail?.observation.decision?.token;
      if (prior && tail && (!token || (token !== this.pendingChoice?.token && !this.choices.has(token))) && quietStep(prior, tail)) {
        this.release(this.steps.pop()!);
      }
      const { observation } = step, { view } = observation;
      this.steps.push({ ...step, observation: { ...observation, view: {
        ...view,
        objects: view.objects.map(row => this.pools.objects.retain(row)),
        stack: view.stack.map(row => this.pools.stack.retain(row)),
        players: view.players.map(row => this.pools.players.retain(row)),
        commanders: view.commanders.map(row => this.pools.commanders.retain(row)),
      } } });
      this.weight += cost(step);
      added = true;
    }
    if (this.steps.length > 2 && this.overBudget()) this.thinQuiet();
    while (this.steps.length > 1 && this.overBudget()) {
      const removed = this.steps.shift()!;
      this.trimmed = true;
      this.thinnedTo = Math.max(1, this.thinnedTo - 1);
      this.release(removed);
      const token = removed.observation.decision?.token;
      if (token !== undefined && token !== this.steps[0]!.observation.decision?.token) this.choices.delete(token);
    }
    if (added) this.revision++;
  }

  /** Merge restored/backfilled earlier steps and choices into an active recording
   * without losing steps or decisions already observed since mount. When a cursor
   * appears in both, prefer the copy that carries `events` (bridging a resume). */
  merge(earlier: readonly LogStep[], choices: readonly (readonly [string, string | null])[], partial: boolean): boolean {
    if (!earlier.length && !choices.length && !partial) return false;
    const byCursor = new Map<bigint, LogStep>();
    for (const step of earlier) byCursor.set(BigInt(step.cursor), step);
    for (const step of this.steps) {
      const key = BigInt(step.cursor);
      const prev = byCursor.get(key);
      if (!prev || (step.events !== undefined && prev.events === undefined)) byCursor.set(key, step);
    }
    const merged = [...byCursor.entries()].sort((a, b) => a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0).map(([, step]) => step);
    let changed = merged.length !== this.steps.length || (partial && !this.trimmed);
    if (!changed) {
      for (let i = 0; i < merged.length; i++) {
        if (merged[i]!.cursor !== this.steps[i]!.cursor || (merged[i]!.events !== undefined) !== (this.steps[i]!.events !== undefined)) {
          changed = true;
          break;
        }
      }
    }
    for (const [token, summary] of choices) {
      if (!this.choices.has(token)) {
        this.choices.set(token, summary ?? undefined);
        changed = true;
      }
    }
    if (!changed) return false;
    const wasTrimmed = this.trimmed || partial;
    this.steps.length = 0;
    this.pools = {
      objects: new ReplayPool<ReplayPools['objects'][number]>(),
      stack: new ReplayPool<ReplayPools['stack'][number]>(),
      players: new ReplayPool<ReplayPools['players'][number]>(),
      commanders: new ReplayPool<ReplayPools['commanders'][number]>(),
    };
    this.weight = 0;
    this.trimmed = false;
    this.thinnedTo = 1;
    this.checkpoints.clear();
    this.append(merged);
    this.trimmed ||= wasTrimmed;
    return true;
  }

  /** Once ring backfill proves every entry through `cursor` arrived without eviction,
   * a resumed step at a non-view cursor (e.g. lifecycle hand-over) has no missing plays. */
  resolveGap(cursor: string): boolean {
    const step = this.steps.find(s => s.cursor === cursor);
    if (!step || step.events !== undefined) return false;
    return this.merge([{ ...step, events: [] }], [], false);
  }

  /** Keep just the visible caption until this exact command is consumed, even across a reload. */
  submitChoice(commandId: string, observation: Observation, answer: Answer, prints: Printings) {
    const decision = observation.decision;
    if (!decision || decision.shape.shape === 'pay' || paymentReasons.has(decision.reason.reason)
      || answer.answer === 'pay' || answer.answer === 'back' || answer.answer === 'cancel') return;
    const summary = summarizeDecision(observation, answer, prints)?.trim().slice(0, MAX_CHOICE_SUMMARY_CHARS) || null;
    this.pendingChoice = { commandId, token: decision.token, summary };
  }

  settleChoice(consumedId: string | null) {
    const pending = this.pendingChoice;
    this.pendingChoice = null;
    if (!pending || pending.commandId !== consumedId) return;
    this.choices.set(pending.token, pending.summary ?? undefined);
    this.revision++;
  }

  /** Pack this recording into a viewer-only, object-pooled payload for server storage.
   * Rewrites card art to own-origin paths and preserves original cursors and decision tokens. */
  pack(read: SeatResume, cards: readonly PrintedCard[], startIndex = 0): PackedReplay | null {
    // A table still watched has gone on since this read.
    const end = this.steps.findLastIndex((step) => BigInt(step.cursor) <= BigInt(read.next)) + 1;
    const slice = this.steps.slice(startIndex, end);
    if (slice.length < 2) return null;
    const pools: ReplayPools = { objects: [], stack: [], players: [], commanders: [] };
    const objectId = indexRows(pools.objects), stackId = indexRows(pools.stack);
    const playerId = indexRows(pools.players), commanderId = indexRows(pools.commanders);
    const lookId = indexRows<readonly [string, string]>(pools.looks = [], row => row.join(' '));
    const seenTokens = new Set<string>();
    const steps: StoredReplayStep[] = [];
    for (const step of slice) {
      if (step.observation.view.viewer !== read.viewer) return null;
      if (step.observation.decision && step.observation.decision.player !== read.viewer) return null;
      if (step.observation.decision) seenTokens.add(step.observation.decision.token);
      const { card_looks, ...observation } = step.observation, { view } = observation;
      steps.push({
        cursor: step.cursor,
        observation: {
          ...observation,
          view: { ...view, objects: view.objects.map(objectId), stack: view.stack.map(stackId),
            players: view.players.map(playerId), commanders: view.commanders.map(commanderId) },
        },
        ...(card_looks ? { looks: Object.entries(card_looks).map(lookId) } : {}),
        ...(step.events ? { events: step.events } : {}),
      });
    }
    if (!pools.looks?.length) delete pools.looks;
    const choices: [string, string | null][] = [];
    for (const [token, summary] of this.choices) {
      if (seenTokens.has(token)) choices.push([token, summary?.trim().slice(0, MAX_CHOICE_SUMMARY_CHARS) || null]);
    }
    const ownImage = ownOriginImages('/api/card-images');
    return {
      schema_version: REPLAY_SCHEMA_VERSION,
      read: {
        match_id: read.match_id,
        viewer: read.viewer,
        profile: read.profile,
        protocol_version: read.protocol_version,
        engine_build_id: read.engine_build_id,
        server_build_id: read.server_build_id,
        next: read.next,
        outcome: read.outcome,
      },
      partial: this.trimmed || startIndex > 0,
      cards: cards.map((card) => ({ ...card, faces: card.faces.map((face) => ({ ...face, image_url: face.image_url && ownImage(face.image_url, 'hand') })) as typeof card.faces })),
      pools,
      steps,
      choices,
    };
  }

  /** Hydrate a validated archived recording into an in-memory read-only Recording. */
  static restore(steps: readonly LogStep[], choices: readonly (readonly [string, string | null])[], partial: boolean): Recording {
    const recording = new Recording();
    for (const [token, summary] of choices) recording.choices.set(token, summary ?? undefined);
    recording.append(steps);
    // Keep `trimmed` only when `partial` isn't already explained by an in-band gap/missing opening,
    // so bridging a gap from the host ring clears `partial` while incomplete archives stay partial.
    const hasOwnGap = steps[0]?.cursor !== FIRST_REPLAY_CURSOR || steps.some((s, i) => i > 0 && s.events === undefined);
    recording.trimmed ||= partial && !hasOwnGap;
    return recording;
  }

  /** Reuse occasional live log snapshots. Seeking never runs the log forward
   * from the final board or writes a viewed round back to game history. */
  remember(log: LiveLog) {
    if (log.cursor && log.cursor === this.steps.at(-1)?.cursor && !this.steps.slice(-64).some(s => this.checkpoints.has(s.cursor))) {
      this.checkpoints.set(log.cursor, log);
    }
  }

  at(index: number) {
    let start = index;
    while (start >= 0 && !this.checkpoints.has(this.steps[start]!.cursor)) start--;
    const checkpoint = start < 0 ? null : this.checkpoints.get(this.steps[start]!.cursor)!;
    let log = checkpoint;
    // Build missing checkpoints lazily so repeated seeks through an archive
    // only reconstruct the log from the previous block.
    while (start + 64 <= index) {
      log = observeLog(log, log?.scope ?? 'replay', this.steps.slice(start + 1, start + 65));
      start += 64;
      this.checkpoints.set(this.steps[start]!.cursor, log);
    }
    if (start < index || !log) log = observeLog(log, log?.scope ?? 'replay', this.steps.slice(start + 1, index + 1));
    return { step: this.steps[index]!, log };
  }

  timeline() {
    const decisions: number[] = [], rounds = new Map<number, number>(), summaries = new Map<number, string>();
    let partial = this.trimmed || this.steps[0]?.cursor !== FIRST_REPLAY_CURSOR;
    this.steps.forEach((step, index) => {
      const round = roundOf(step);
      if (!rounds.has(round)) rounds.set(round, index);
      if (index && !step.events) partial = true;
      const choice = step.observation.decision;
      if (choice && this.choices.has(choice.token) && this.steps[index + 1]?.observation.decision?.token !== choice.token) {
        decisions.push(index);
        const summary = this.choices.get(choice.token);
        if (summary) summaries.set(index, summary);
      }
    });
    return { decisions, rounds, partial, summaries };
  }
}

/** Rebuild compact indices for just the retained slice on each upload attempt. */
function indexRows<T>(pool: T[], key: (value: T) => unknown = value => value) {
  const ids = new Map<unknown, number>();
  return (value: T) => {
    let id = ids.get(key(value));
    if (id === undefined) { id = pool.length; ids.set(key(value), id); pool.push(value); }
    return id;
  };
}

function cost({ observation, events }: LogStep) {
  return replayStepWeight(observation.view, observation.decision?.candidates.length ?? 0, events?.length ?? 0);
}

function rows<T>(pool: readonly T[], indices: readonly number[]): T[] | null {
  if (!Array.isArray(indices)) return null;
  const result: T[] = [];
  for (const idx of indices) {
    if (!Number.isSafeInteger(idx) || idx < 0 || idx >= pool.length) return null;
    result.push(pool[idx]!);
  }
  return result;
}

/** Validate and unpack an archived replay payload into a read-only Recording
 * and final committed SeatResume with the cards seen. Returns null if incompatible.
 * `incomplete` marks a recording that stopped before a completed game ended. */
export function unpackReplay(raw: unknown, incomplete = false): { readonly recording: Recording; readonly read: SeatResume; readonly cards: readonly PrintedCard[] } | null {
  if (!raw || typeof raw !== 'object') return null;
  const data = raw as Partial<PackedReplay>;
  if (data.schema_version !== REPLAY_SCHEMA_VERSION || !data.read || data.read.outcome === undefined
    || !data.pools || !Array.isArray(data.steps) || data.steps.length < 2 || !Array.isArray(data.choices)) return null;
  const { read, pools } = data;
  if (POOLED_KEYS.some(key => !Array.isArray(pools[key]))) return null;
  if (typeof read.match_id !== 'string' || !read.match_id || typeof read.viewer !== 'number' || !Array.isArray(data.cards)) return null;
  let prev = -1n;
  const steps: LogStep[] = [];
  for (const packed of data.steps) {
    if (!packed || typeof packed.cursor !== 'string' || !/^(0|[1-9]\d{0,19})$/.test(packed.cursor) || !packed.observation?.view) return null;
    const cursor = BigInt(packed.cursor);
    if (cursor <= prev) return null;
    prev = cursor;
    const view = packed.observation.view;
    if (view.viewer !== read.viewer || !Array.isArray(view.objects)) return null;
    if (packed.observation.decision && packed.observation.decision.player !== read.viewer) return null;
    const objects = rows(pools.objects, view.objects), stack = rows(pools.stack, view.stack);
    const players = rows(pools.players, view.players), commanders = rows(pools.commanders, view.commanders);
    const looks = packed.looks && rows(pools.looks ?? [], packed.looks);
    if (!objects || !stack || !players || !commanders || looks === null) return null;
    const observation: Observation = { ...packed.observation, ...(looks && { card_looks: Object.fromEntries(looks) }), view: { ...view, objects, stack, players, commanders } };
    steps.push({ cursor: packed.cursor, observation, ...(packed.events ? { events: packed.events } : {}) });
  }
  const choices: [string, string | null][] = [];
  for (const entry of data.choices) {
    if (!Array.isArray(entry) || entry.length !== 2 || typeof entry[0] !== 'string') return null;
    if (entry[1] !== null && typeof entry[1] !== 'string') return null;
    choices.push([entry[0], entry[1]]);
  }
  const lastStep = steps[steps.length - 1]!;
  const finalRead: SeatResume = {
    protocol_version: read.protocol_version,
    match_id: read.match_id,
    viewer: read.viewer,
    engine_build_id: read.engine_build_id,
    server_build_id: read.server_build_id,
    profile: read.profile,
    next: read.next,
    state: { status: 'available', observation: lastStep.observation },
    lifecycle: null,
    outcome: read.outcome,
  };
  return {
    recording: Recording.restore(steps, choices, Boolean(data.partial) || (incomplete && read.outcome === null)),
    read: finalRead,
    cards: data.cards,
  };
}
