// Undo history as steps: each frame before or after the current one is kept
// as its change from its neighbour toward the current frame, so a long game
// stores one table and a hundred small changes instead of a hundred tables.
// Restoring a step gives back the frame's exact JSON, key order included.
// Browser-safe: no server-only import.
import { z } from "zod";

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
const define = (o: Obj, k: string, value: Json) => {
  if (k === "__proto__") Object.defineProperty(o, k, { value, enumerable: true, writable: true, configurable: true });
  else o[k] = value;
};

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

/** The value a step makes from its neighbour. Unchanged parts and the step's
 * own values are shared, so the result is for reading only unless copied
 * (as `restoreFrame` does). */
function restore(a: Json, step: HistoryStep): Json {
  if ("v" in step) return step.v;
  if ("s" in step) {
    if (!Array.isArray(a)) throw new Error("An undo step changes a list the table lacks");
    const [at, removed, items] = step.s;
    if (at + removed > a.length) throw new Error("An undo step changes a list the table lacks");
    return [...a.slice(0, at), ...items, ...a.slice(at + removed)];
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
  const out: Obj = {};
  if (!step.k && step.o.length <= 2) {
    // Fast path for the common 0-2 key object diff without Map or intermediate arrays.
    const o = step.o;
    const e0 = o[0], e1 = o[1];
    const k0 = e0?.[0], k1 = e1?.[0];
    let seen0 = false, seen1 = false;
    for (const k of Object.keys(a)) {
      const val = a[k];
      if (val === undefined) continue;
      if (k === k0) {
        seen0 = true;
        if (e0!.length === 2) define(out, k, restore(val, e0![1]));
      } else if (k === k1) {
        seen1 = true;
        if (e1!.length === 2) define(out, k, restore(val, e1![1]));
      } else {
        define(out, k, val);
      }
    }
    if (e0 && !seen0 && e0.length === 2) define(out, k0!, restore(undefined, e0[1]));
    if (e1 && !seen1 && e1.length === 2) define(out, k1!, restore(undefined, e1[1]));
    return out;
  }
  const changed = new Map<string, HistoryStep | null>();
  for (let i = 0; i < step.o.length; i++) {
    const entry = step.o[i]!;
    changed.set(entry[0], entry.length === 2 ? entry[1] : null);
  }
  if (step.k) {
    for (let i = 0; i < step.k.length; i++) {
      const k = step.k[i]!;
      const c = changed.get(k);
      const had = Object.hasOwn(a, k) && a[k] !== undefined;
      if (c === null || (!c && !had)) throw new Error("An undo step names a value the table lacks");
      define(out, k, c ? restore(had ? a[k] : undefined, c) : a[k]);
    }
    return out;
  }
  for (const k of Object.keys(a)) {
    const val = a[k];
    if (val === undefined) continue;
    const c = changed.get(k);
    if (c === null) continue;
    define(out, k, c ? restore(val, c) : val);
  }
  for (let i = 0; i < step.o.length; i++) {
    const entry = step.o[i]!;
    const k = entry[0];
    if (entry.length === 1 || (Object.hasOwn(a, k) && a[k] !== undefined)) continue;
    define(out, k, restore(undefined, entry[1]));
  }
  return out;
}

/** The step that makes `to` from `from`. */
export function stepTo<F>(from: F, to: F): HistoryStep {
  // Frames always differ by their step; an empty change still makes a new frame object.
  return change(from, to) ?? { o: [] };
}
/** The frame a step makes from its neighbour, as a fresh copy. */
export function restoreFrame<F>(from: F, step: HistoryStep): F {
  return structuredClone(restore(from, step)) as F;
}
/** The frames before and after the current one, oldest first and last.
 * They share unchanged parts with each other and the current frame, so they
 * are for reading only. */
export function framesOf<F>(s: { frame: F; past: HistoryStep[]; future: HistoryStep[] }): { past: F[]; future: F[] } {
  const walk = (steps: HistoryStep[]) => {
    const out: F[] = [];
    let at = s.frame;
    for (let i = steps.length - 1; i >= 0; i--) out.push(at = restore(at, steps[i]!) as F);
    return out.reverse();
  };
  return { past: walk(s.past), future: walk(s.future) };
}
/** Steps for frames, the stored order of `past` and `future`: each from its
 * neighbour toward the current frame. */
export function stepsOf<F>(frame: F, frames: F[]): HistoryStep[] {
  return frames.map((f, i) => stepTo(frames[i + 1] ?? frame, f));
}

const isNonNegInt = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;

function isHistoryStep(value: unknown): value is HistoryStep {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const o = value as Record<string, unknown>;
  const keys = Object.keys(o);
  if (keys.length === 1 && keys[0] === "v") return true;
  if (keys.length === 1 && keys[0] === "s") {
    const s = o.s;
    return Array.isArray(s) && s.length === 3 && isNonNegInt(s[0]) && isNonNegInt(s[1]) && Array.isArray(s[2]);
  }
  if (keys.length === 1 && keys[0] === "e") {
    const e = o.e;
    if (!Array.isArray(e)) return false;
    for (let i = 0; i < e.length; i++) {
      const entry = e[i];
      if (!Array.isArray(entry) || entry.length !== 2 || !isNonNegInt(entry[0]) || !isHistoryStep(entry[1])) return false;
    }
    return true;
  }
  if ((keys.length === 1 && keys[0] === "o") || (keys.length === 2 && Object.hasOwn(o, "o") && Object.hasOwn(o, "k"))) {
    const entries = o.o;
    if (!Array.isArray(entries)) return false;
    for (let i = 0; i < entries.length; i++) {
      const entry = entries[i];
      if (!Array.isArray(entry) || (entry.length !== 1 && entry.length !== 2) || typeof entry[0] !== "string") return false;
      if (entry.length === 2 && !isHistoryStep(entry[1])) return false;
    }
    if (keys.length === 2) {
      const k = o.k;
      if (k !== undefined && (!Array.isArray(k) || !k.every((item) => typeof item === "string"))) return false;
    }
    return true;
  }
  return false;
}

export const historyStepSchema: z.ZodType<HistoryStep> = z.custom<HistoryStep>(isHistoryStep, { message: "Invalid history step" });
