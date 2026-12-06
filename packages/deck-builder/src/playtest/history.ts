// Undo history as steps: each frame before or after the current one is kept
// as its change from its neighbour toward the current frame, so a long game
// stores one table and a hundred small changes instead of a hundred tables.
// Restoring a step gives back the frame's exact JSON, key order included.
// Browser-safe: no server-only import.
import { z } from "zod";
import type { Frame, PlaytestSession, PlaytestView } from "./model.ts";

type Json = unknown;
type Obj = Record<string, Json>;
/** How to make a value from its neighbour: the value itself (`v`); an
 * object's changed keys, each [key, change] or [key] when removed, with its
 * key order (`k`) when that is not the kept keys, then the new ones (`o`); an
 * array spliced at `s[0]`, `s[1]` items replaced by `s[2]`; or, for an array
 * of the same length, changes to the elements at these indexes (`e`). */
export type HistoryStep =
  | { v: Json }
  | { o: ([string] | [string, HistoryStep])[]; k?: string[] }
  | { s: [number, number, Json[]] }
  | { e: [number, HistoryStep][] };

const isObj = (v: Json): v is Obj => !!v && typeof v === "object" && !Array.isArray(v);
// JSON leaves out undefined values, so a key holding one is absent.
const keysOf = (o: Obj) => Object.keys(o).filter((k) => o[k] !== undefined);
const define = (o: Obj, k: string, value: Json) =>
  Object.defineProperty(o, k, { value, enumerable: true, writable: true, configurable: true });

/** The same JSON, key order included. */
function same(a: Json, b: Json): boolean {
  if (a === b) return true;
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((x, i) => same(x, b[i]));
  if (!isObj(a) || !isObj(b)) return false;
  const ak = keysOf(a), bk = keysOf(b);
  return ak.length === bk.length && ak.every((k, i) => k === bk[i] && same(a[k], b[k]));
}

/** How to make `b` from `a`, or null when their JSON is the same. */
function change(a: Json, b: Json): HistoryStep | null {
  if (a === b) return null;
  if (Array.isArray(a) && Array.isArray(b)) {
    let p = 0, s = 0;
    while (p < a.length && p < b.length && same(a[p], b[p])) p++;
    while (s < a.length - p && s < b.length - p && same(a[a.length - 1 - s], b[b.length - 1 - s])) s++;
    const removed = a.length - p - s, added = b.length - p - s;
    if (!removed && !added) return null;
    // Changed objects in place, such as one opponent's life, keep their other fields.
    if (removed === added && b.slice(p, p + added).every((x, i) => isObj(x) && isObj(a[p + i]))) {
      const e: [number, HistoryStep][] = [];
      for (let i = p; i < p + added; i++) {
        const c = change(a[i], b[i]);
        if (c) e.push([i, c]);
      }
      return { e };
    }
    return { s: [p, removed, b.slice(p, p + added)] };
  }
  if (!isObj(a) || !isObj(b)) return same(a, b) ? null : { v: b };
  const ak = keysOf(a), bk = keysOf(b), inB = new Set(bk), inA = new Set(ak);
  const kept = ak.filter((k) => inB.has(k)), added = bk.filter((k) => !inA.has(k));
  // Mostly new keys, such as a new game's objects: the value is shorter.
  if (kept.length < added.length + ak.length - kept.length) return { v: b };
  const o: ([string] | [string, HistoryStep])[] = [];
  for (const k of kept) {
    const c = change(a[k], b[k]);
    if (c) o.push([k, c]);
  }
  for (const k of added) o.push([k, { v: b[k] }]);
  for (const k of ak) if (!inB.has(k)) o.push([k]);
  const order = [...kept, ...added];
  const moved = order.some((k, i) => k !== bk[i]);
  if (!o.length && !moved) return null;
  return moved ? { o, k: bk } : { o };
}

/** The value a step makes from its neighbour. Unchanged parts are shared
 * with `a` and the step's own values are copied, so the result must be
 * copied before it is changed in place. */
function restore(a: Json, step: HistoryStep): Json {
  if ("v" in step) return structuredClone(step.v);
  if ("s" in step) {
    if (!Array.isArray(a)) throw new Error("An undo step changes a list the table lacks");
    const [at, removed, items] = step.s;
    if (at + removed > a.length) throw new Error("An undo step changes a list the table lacks");
    return [...a.slice(0, at), ...structuredClone(items), ...a.slice(at + removed)];
  }
  if ("e" in step) {
    if (!Array.isArray(a)) throw new Error("An undo step changes a list the table lacks");
    const out = [...a];
    for (const [i, c] of step.e) {
      if (i >= out.length) throw new Error("An undo step changes a list the table lacks");
      out[i] = restore(out[i], c);
    }
    return out;
  }
  if (!isObj(a)) throw new Error("An undo step changes a value the table lacks");
  const changed = new Map<string, HistoryStep | null>(step.o.map(([k, c]) => [k, c ?? null]));
  const order = step.k ?? [...keysOf(a).filter((k) => changed.get(k) !== null),
    ...step.o.flatMap(([k, c]) => (c && !(Object.hasOwn(a, k) && a[k] !== undefined) ? [k] : []))];
  const out: Obj = {};
  for (const k of order) {
    const c = changed.get(k);
    const had = Object.hasOwn(a, k) && a[k] !== undefined;
    if (c === null || (!c && !had)) throw new Error("An undo step names a value the table lacks");
    define(out, k, c ? restore(had ? a[k] : undefined, c) : a[k]);
  }
  return out;
}

/** The step that makes `to` from `from`. */
export function stepTo(from: Frame, to: Frame): HistoryStep {
  // Frames always differ by their step; an empty change still makes a new frame object.
  return change(from, to) ?? { o: [] };
}
/** The frame a step makes from its neighbour, as a fresh copy. */
export function restoreFrame(from: Frame, step: HistoryStep): Frame {
  return structuredClone(restore(from, step)) as Frame;
}
/** The frames before and after the current one, oldest first and last.
 * They share unchanged parts with each other and the current frame, so they
 * are for reading only. */
export function framesOf(s: Pick<PlaytestSession, "frame" | "past" | "future">): { past: Frame[]; future: Frame[] } {
  const walk = (steps: HistoryStep[]) => {
    const out: Frame[] = [];
    let at = s.frame;
    for (let i = steps.length - 1; i >= 0; i--) out.push(at = restore(at, steps[i]!) as Frame);
    return out.reverse();
  };
  return { past: walk(s.past), future: walk(s.future) };
}
/** Steps for frames, the stored order of `past` and `future`: each from its
 * neighbour toward the current frame. */
export function stepsOf(frame: Frame, frames: Frame[]): HistoryStep[] {
  return frames.map((f, i) => stepTo(frames[i + 1] ?? frame, f));
}

/** A table with its history as whole frames: the shape every client before
 * history steps reads, still sent to a client that does not ask for steps. */
export type FramedSession = Omit<PlaytestSession, "past" | "future"> & { past: Frame[]; future: Frame[] };
export interface FramedView { session: FramedSession; computed: PlaytestView["computed"] }
export function framedSession(s: PlaytestSession): FramedSession {
  // Keys keep their places: the JSON is the whole-frame table's.
  return { ...s, ...framesOf(s) };
}
export const framedView = (v: PlaytestView): FramedView => ({ session: framedSession(v.session), computed: v.computed });

export const historyStepSchema: z.ZodType<HistoryStep> = z.lazy(() => z.union([
  z.object({ v: z.unknown() }).strict().refine((x) => "v" in x),
  z.object({ o: z.array(z.union([z.tuple([z.string()]), z.tuple([z.string(), historyStepSchema])])), k: z.array(z.string()).optional() }).strict(),
  z.object({ s: z.tuple([z.number().int().min(0), z.number().int().min(0), z.array(z.unknown())]) }).strict(),
  z.object({ e: z.array(z.tuple([z.number().int().min(0), historyStepSchema])) }).strict(),
])) as z.ZodType<HistoryStep>;
