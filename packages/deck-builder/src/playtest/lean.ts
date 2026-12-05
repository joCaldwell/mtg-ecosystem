// A lean reply: a saved table sent as its change from the table the request
// was sent against, which the browser already holds. Undo history makes a
// whole table mostly history the browser has; a reply sends a frame or
// history step only by its index in the held table when its JSON is the same,
// so the expanded table is the full reply's JSON exactly. Browser-safe: no
// server-only import.
import type { FramedSession, FramedView, HistoryStep } from "./history.ts";
import type { Frame, PlaytestLogEntry, PlaytestSession, PlaytestView } from "./model.ts";

type Json = unknown;
type Record_ = Record<string, Json>;
/** A change to a JSON object: values replaced (`set`), changed one level down
 * (`patch`) or removed (`unset`). Kept keys keep their order; new keys follow
 * in the saved order, as JSON.stringify writes them. */
export interface Patch { set?: Record_; patch?: Record<string, Patch>; unset?: string[] }
/** A frame, or a history step for a client that takes steps: the held
 * table's at that index (past, current, future), that one changed, or whole. */
type Entry = Frame | HistoryStep;
export type LeanFrame = { at: number } | { like: number; patch: Patch } | { frame: Entry };
export interface LeanPlaytest {
  /** The table the request was sent against. */
  base: { id: string; version: number };
  /** The session other than its frames and log. */
  session: Patch;
  /** Past, current, future, in order. */
  frames: LeanFrame[];
  past: number;
  /** The held log's entries [from, from + keep), then `add`. */
  log: { from: number; keep: number; add: PlaytestLogEntry[] };
  computed: PlaytestView["computed"];
}
/** The table before a write, as the server read it. */
export interface Held {
  id: string;
  version: number;
  keys: string[];
  rest: Record_;
  frames: string[];
  /** The held current frame's index: the past's length. */
  past: number;
  index: Map<string, number>;
  objects: Map<object, number>;
  log: string[];
}

const HISTORY = new Set(["frame", "past", "future", "log"]);
const isRecord = (v: Json): v is Record_ => !!v && typeof v === "object" && !Array.isArray(v);
// JSON leaves out undefined values, so a key holding one is absent.
const keysOf = (o: Record_) => Object.keys(o).filter((k) => o[k] !== undefined);
type Session = PlaytestSession | FramedSession;
const restOf = (s: Session): Record_ =>
  Object.fromEntries(Object.entries(s).filter(([k]) => !HISTORY.has(k)));
const framesOf = (s: Session): Entry[] => [...s.past, s.frame, ...s.future];

/** Notes the table before a write, as the client holds it. */
export function hold(s: Session): Held {
  const all = framesOf(s), frames = all.map((f) => JSON.stringify(f)), index = new Map<string, number>();
  frames.forEach((json, i) => { if (!index.has(json)) index.set(json, i); });
  return {
    id: s.id, version: s.version, keys: keysOf(s as unknown as Record_), rest: JSON.parse(JSON.stringify(restOf(s))),
    frames, past: s.past.length, index, objects: new Map(all.map((f, i) => [f, i])), log: s.log.map((e) => JSON.stringify(e)),
  };
}

/** How `b` differs from `a`, `depth` levels down; null when `b` must replace
 * `a` whole (not both objects, or the kept keys moved). */
function diff(a: Json, b: Json, depth: number): Patch | null {
  if (!isRecord(a) || !isRecord(b)) return null;
  const ak = keysOf(a), bk = keysOf(b), kept = ak.filter((k) => Object.hasOwn(b, k) && b[k] !== undefined);
  if (kept.some((k, i) => bk[i] !== k)) return null;
  const p: Patch = {};
  for (const k of bk) {
    if (k === "__proto__") return null;
    const had = Object.hasOwn(a, k) && a[k] !== undefined;
    if (had && a[k] === b[k] && (a[k] === null || typeof a[k] !== "object")) continue;
    if (had && JSON.stringify(a[k]) === JSON.stringify(b[k])) continue;
    const sub = had && depth > 1 ? diff(a[k], b[k], depth - 1) : null;
    if (sub) (p.patch ??= {})[k] = sub;
    else (p.set ??= {})[k] = b[k];
  }
  const gone = ak.filter((k) => !kept.includes(k));
  if (gone.length) p.unset = gone;
  return p;
}
const define = (o: Record_, k: string, value: Json) =>
  Object.defineProperty(o, k, { value, enumerable: true, writable: true, configurable: true });
function apply(a: Json, p: Patch): Record_ {
  if (!isRecord(a)) throw new Error("A lean reply changes a value the held table lacks");
  const out: Record_ = {}, unset = new Set(p.unset ?? []), set = p.set ?? {}, patch = p.patch ?? {};
  for (const k of keysOf(a))
    if (!unset.has(k)) define(out, k, Object.hasOwn(patch, k) ? apply(a[k], patch[k]!) : Object.hasOwn(set, k) ? set[k] : a[k]);
  for (const k of Object.keys(set)) if (!Object.hasOwn(out, k)) define(out, k, set[k]);
  return out;
}

/** The saved table as a change from the held one, or null when only a full
 * reply says it exactly. */
export function lean(held: Held, saved: PlaytestView | FramedView): LeanPlaytest | null {
  const s = saved.session;
  if (keysOf(s as unknown as Record_).join() !== held.keys.join()) return null;
  const session = diff(held.rest, restOf(s), 2);
  if (!session) return null;
  const current = s.past.length;
  const frames = framesOf(s).map((f): LeanFrame => {
    const json = JSON.stringify(f), at = held.index.get(json);
    if (at !== undefined) return { at };
    // The same frame changed in place, or else the held current frame.
    const base = held.objects.get(f) ?? held.past;
    const patch = diff(JSON.parse(held.frames[base]!), f, 2);
    return patch && JSON.stringify(patch).length < json.length ? { like: base, patch } : { frame: f };
  });
  const log = s.log.map((e) => JSON.stringify(e));
  let best = { from: 0, keep: 0 };
  for (let from = 0, tries = 0; log.length && from < held.log.length && tries < 8; from++) {
    if (held.log[from] !== log[0]) continue;
    tries++;
    let keep = 0;
    while (keep < log.length && from + keep < held.log.length && held.log[from + keep] === log[keep]) keep++;
    if (keep > best.keep) best = { from, keep };
    if (from + keep === held.log.length) break;
  }
  return { base: { id: held.id, version: held.version }, session, frames, past: current,
    log: { ...best, add: s.log.slice(best.keep) }, computed: saved.computed };
}

/** The full table a lean reply describes, from the table the request was
 * sent against. Throws when that is not the held table, so the caller
 * rereads instead of showing a wrong one. */
export function expandView(held: PlaytestView, reply: LeanPlaytest): PlaytestView {
  const s = held.session;
  if (s.id !== reply.base.id || s.version !== reply.base.version) throw new Error("A lean reply for another table");
  const all = framesOf(s);
  const frame = (f: LeanFrame): Entry => {
    if ("frame" in f) return f.frame;
    const base = all["at" in f ? f.at : f.like];
    if (!base) throw new Error("A lean reply names a frame the held table lacks");
    return "at" in f ? base : apply(base, f.patch) as unknown as Entry;
  };
  const frames = reply.frames.map(frame);
  const { from, keep, add } = reply.log;
  if (from + keep > s.log.length || reply.past >= frames.length) throw new Error("A lean reply outside the held table");
  const rest = apply(restOf(s), reply.session), session: Record_ = {};
  // The session's keys stay in place: the server refuses a lean reply that moves one.
  for (const k of keysOf(s as unknown as Record_)) {
    const value = k === "frame" ? frames[reply.past] : k === "past" ? frames.slice(0, reply.past)
      : k === "future" ? frames.slice(reply.past + 1) : k === "log" ? [...s.log.slice(from, from + keep), ...add] : rest[k];
    if (value !== undefined) define(session, k, value);
  }
  return { session: session as unknown as PlaytestSession, computed: reply.computed };
}
