// A seat's stream sends its full view at a turn's start and otherwise only
// what changed since its previous view, plus the full view's digest
// (game-server/src/protocol.rs `Publication::ViewChanged`). These rebuild
// the full view and check it; a mismatch means "read a full view".
import type { Observation, StreamEntry, StreamPage, ViewChanges, VisibleObject, VisibleTableEvent } from '../generated/protocol-types.js';
import { ProtocolError } from './validation.ts';

/** The consumer's view does not lead to the host's: read a full view (resume). */
export class ViewMismatch extends ProtocolError {}

/** Each list entry's canonical text. A view shares every unchanged row with
 * the view before it, and a page can bring dozens of views, so a row is
 * written out once. Views are never edited in place. */
const written = new WeakMap<object, string>();

function entryJSON(entry: unknown): string {
  if (entry === null || typeof entry !== 'object') return canonicalJSON(entry);
  let text = written.get(entry);
  if (text === undefined) written.set(entry, text = canonicalJSON(entry));
  return text;
}

/** JSON as the host hashes it: serde_json's compact form with sorted keys. */
export function canonicalJSON(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(entryJSON).join(',')}]`;
  if (value !== null && typeof value === 'object') {
    const fields = Object.entries(value).filter(([, child]) => child !== undefined).sort(([a], [b]) => a < b ? -1 : 1);
    return `{${fields.map(([key, child]) => `${JSON.stringify(key)}:${canonicalJSON(child)}`).join(',')}}`;
  }
  return JSON.stringify(value);
}

/** SHA-256 hex of the view's canonical JSON, as the stream's `digest`. */
export async function viewDigest(observation: Observation): Promise<string> {
  const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(canonicalJSON(observation)));
  return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** The view `changes` describe from `base`; `base` is left unchanged. */
export function applyViewChanges(base: Observation, changes: ViewChanges): Observation {
  const top: Record<string, unknown> = { ...base };
  for (const key of changes.remove ?? []) delete top[key];
  Object.assign(top, changes.set);
  const view: Record<string, unknown> = { ...(top['view'] as object) };
  for (const key of changes.view_remove ?? []) delete view[key];
  Object.assign(view, changes.view_set);
  const removed = new Set(changes.removed_objects ?? []);
  const rows = (view['objects'] as VisibleObject[]).filter((row) => !removed.has(row.handle));
  const at = new Map(rows.map((row, index) => [row.handle, index]));
  for (const row of changes.objects ?? []) {
    const index = at.get(row.handle);
    if (index === undefined) at.set(row.handle, rows.push(row) - 1);
    else rows[index] = row;
  }
  const order = changes.object_order;
  view['objects'] = order ? order.map((handle) => rows[at.get(handle) ?? -1]) : rows;
  top['view'] = view;
  return top as unknown as Observation;
}

/** A live view's events, from its delta or full form; a resume read has none.
 * They never enter the base view. */
export type ResolvedEntry = StreamEntry & { readonly events?: readonly VisibleTableEvent[] };
export type ResolvedPage = Omit<StreamPage, 'entries'> & { entries: ResolvedEntry[] };

/** `page` with each `view_changed` entry replaced by the full view it
 * describes, starting from `base`, the consumer's view before the page.
 * Throws ViewMismatch without a base or when a digest differs. */
export async function resolvePage(base: Observation | null, page: StreamPage): Promise<ResolvedPage> {
  let view = base;
  const entries: ResolvedEntry[] = [];
  for (const entry of page.entries) {
    const publication = entry.publication;
    if (publication.kind === 'view_changed') {
      if (!view) throw new ViewMismatch('View changes without a base view');
      view = applyViewChanges(view, publication.changes);
      if (await viewDigest(view) !== publication.digest) throw new ViewMismatch('View changes do not match their digest');
    } else if (publication.kind === 'view_replaced') view = publication.observation;
    else {
      entries.push(entry);
      continue;
    }
    entries.push({ cursor: entry.cursor, publication: { kind: 'view_replaced', observation: view },
      ...(publication.events ? { events: publication.events } : {}) });
  }
  return { ...page, entries };
}
