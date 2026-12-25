import { errorWords, type LeanPlaytest, type Mode, type PlaytestAction, type PlaytestReply, type PlaytestUiPatch, type PlaytestView } from "../../api/client.ts";
import { isStale, mergeUi, prunedUi, tableUi, UI_FIELDS, type TableUi, type UiField } from "./uiSync.ts";

type Draft = TableUi["draft"];
type Build = (latest: PlaytestView) => PlaytestAction | null;
type Held = { id: string; version: number };
/** The server and browser the table syncs with, injected so tests control
 * every response and timer. */
export interface SyncIO {
  /** Given the table this tab holds, the server may answer that it is unchanged. */
  get(held?: Held): Promise<{ playtest: PlaytestView | null } | { playtest_held: Held }>;
  saveUi(sessionId: string, version: number, patch: PlaytestUiPatch): Promise<PlaytestReply>;
  act(sessionId: string, version: number, action: PlaytestAction): Promise<PlaytestReply>;
  start(mode: Mode, prior: PlaytestView | undefined, replace: boolean): Promise<{ playtest: PlaytestView }>;
  observe(draft: Draft & { session_id: string }): Promise<unknown>;
  /** The table the server will save for an action, or null when only the
   * server can work it out (the backend's shared reducer). */
  predict(held: PlaytestView, action: PlaytestAction): PlaytestView | null;
  /** The whole table a lean reply describes, from the table the write was
   * sent against; throws when that is not the table (the backend's). */
  expand(held: PlaytestView, reply: LeanPlaytest): PlaytestView;
  /** Optional draft recovery: a scratch copy of the draft per session. */
  scratch: { read(key: string): string | null; write(key: string, value: string): void; remove(key: string): void };
  uuid(): string;
  later(run: () => void, ms: number): unknown;
  cancel(handle: unknown): void;
}
export interface SyncState {
  view: PlaytestView | null;
  ui: TableUi;
  loading: boolean;
  error: string | null;
  status: "saved" | "saving" | "failed";
  pending: number;
  /** Queued table changes the shown table does not include yet: a new game,
   * an action only the server can work out, and every change after one. */
  behind: number;
  /** The last change the server refused after the table showed it, a new
   * object each time. */
  rollback: { error: string } | null;
  /** What failed: UI fields, which a retry can safely send again, or a table
   * action or new game, which only a reread can settle. */
  failure: "ui" | "action" | null;
  /** After a reread settles a failed action: whether it had landed. */
  landed: boolean | null;
}
const EMPTY_UI: TableUi = { selected: [], pinned: null, draft: { text: "", oracle_id: null, request_id: "" } };
/** A table change waiting in the queue: an action (known, or built when its
 * turn comes), or a new game. `sent` is the table it was sent against. */
interface Change {
  action: PlaytestAction | null; build: Build | null; start: boolean; dropped: boolean; shown?: boolean;
  sent?: { id: string; version: number };
}
/** A job that found its change dropped: it leaves the save state alone. */
const SKIPPED = Symbol("skipped");
/** The same table by content, so a confirmed prediction keeps the object the
 * page already shows and nothing re-renders or moves. The frame and UI are
 * compared whole; the rest by size, since the server bumps the version with
 * every saved change. */
function sameTable(a: PlaytestView, b: PlaytestView): boolean {
  const x = a.session, y = b.session;
  return x.id === y.id && x.version === y.version && x.past.length === y.past.length && x.future.length === y.future.length
    && x.log.length === y.log.length && Object.keys(x.cards).length === Object.keys(y.cards).length
    && JSON.stringify(x.frame) === JSON.stringify(y.frame) && JSON.stringify(x.ui) === JSON.stringify(y.ui);
}
const SAVE_AFTER = 200;
const zero = (): Record<UiField, number> => ({ selected: 0, pinned: 0, draft: 0, rules: 0 });

/** The playtest table's server state and the browser's table UI (selection,
 * pinned card, observation draft, rules choices). Writes run one at a time against the
 * latest version. Each UI field counts its local edits and the edits the
 * server acknowledged: a write sends only fields with unacknowledged edits,
 * and a reread takes the saved value of every other field. So one tab never
 * writes back a field it did not change over another tab's save, and an
 * edit stays local until its own write lands. Neither an acknowledgement nor
 * a reread ever moves the held version backwards.
 *
 * Table changes are optimistic: the shown table is the server's last table
 * with each queued action applied by the backend's own reducer, so a card
 * lands at once. Changes are sent in order against the server's version; a
 * refused one takes the table back to the server's, with every later queued
 * action. An action only the server can work out (chance, a token's card, a
 * new game) shows when it lands, and so do the changes queued after it. */
export class PlaytestSync {
  state: SyncState = { view: null, ui: EMPTY_UI, loading: true, error: null, status: "saved", pending: 0, behind: 0, rollback: null, failure: null, landed: null };
  /** The last table the server saved and sent. */
  private server: PlaytestView | null = null;
  private changes: Change[] = [];
  private readonly listeners = new Set<() => void>();
  private queue: Promise<unknown> = Promise.resolve();
  private timer: unknown = null;
  private generation = 0;
  private open = false;
  /** The table a failed action or new game was sent against, until a reread
   * shows whether it landed. */
  private uncertain: { id: string; version: number; refused?: boolean } | null = null;
  private edited = zero();
  private sent = zero();
  private acked = zero();
  private readonly deckId: number;
  private readonly io: SyncIO;

  constructor(deckId: number, io: SyncIO) {
    this.deckId = deckId;
    this.io = io;
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };
  private set(patch: Partial<SyncState>) {
    this.state = { ...this.state, ...patch };
    if (this.open) for (const listener of this.listeners) listener();
  }
  private setUi(ui: TableUi) {
    this.set({ ui });
  }
  private dirty = (field: UiField) => this.edited[field] > this.acked[field];
  /** An edit no write in flight carries. */
  private unsent = (field: UiField) => this.edited[field] > this.sent[field];

  /** Starts syncing: reads the saved table. */
  mount() {
    this.open = true;
    void this.reload(false);
  }
  /** Stops syncing; an edit still waiting for its save is sent now. */
  unmount() {
    if (this.timer !== null) {
      this.io.cancel(this.timer);
      this.timer = null;
      void this.flush();
    }
    this.open = false;
  }

  private scratchKey = (sessionId: string) => `playtest.draft.${this.deckId}.${sessionId}`;
  private stash(draft: Draft) {
    const view = this.server;
    if (!view) return;
    try {
      this.io.scratch.write(this.scratchKey(view.session.id), JSON.stringify({ draft, version: view.session.version }));
    } catch {
      /* Optional draft recovery only. */
    }
  }
  /** Holds a table the server returned, unless it is older than the one held. */
  private apply(v: PlaytestView) {
    const held = this.server?.session ?? null;
    if (isStale(held, v.session)) return false;
    this.server = v;
    this.show();
    this.stash(held?.id === v.session.id ? this.state.ui.draft : v.session.ui.draft);
    return true;
  }
  /** Shows the server's table with each queued action it can predict, in
   * order, up to the first it cannot. An action the server's table already
   * includes (a reread that overtook its answer) is not applied again. */
  private show() {
    let view = this.server, behind = 0;
    const saved = this.server?.session;
    for (const change of this.changes) {
      if (change.sent && saved && (saved.id !== change.sent.id || saved.version > change.sent.version)) continue;
      const next = !behind && view && change.action ? this.io.predict(view, change.action) : null;
      change.shown = !!next;
      if (next) view = next;
      else behind++;
    }
    const held = this.state.view;
    if (held && view && sameTable(held, view)) view = held;
    this.set({ view, behind });
    if (view) this.setUi(prunedUi(this.state.ui, view.session.frame));
  }
  private settle(change: Change) {
    this.changes = this.changes.filter((c) => c !== change);
  }
  /** A refused change goes, with every action queued after it up to the next
   * new game, which were built on its result; the table shows the server's
   * again. */
  private refuse(change: Change, error: unknown) {
    const at = this.changes.indexOf(change), gone = [change];
    for (const later of this.changes.slice(at + 1)) {
      if (later.start) break;
      gone.push(Object.assign(later, { dropped: true }));
    }
    this.changes = this.changes.filter((c) => !gone.includes(c));
    this.show();
    if (gone.some((c) => c.shown)) this.set({ rollback: { error: errorWords(error) } });
  }
  private resetEdits() {
    this.edited = zero();
    this.sent = zero();
    this.acked = zero();
  }
  /** The whole saved table. */
  private async read(): Promise<PlaytestView | null> {
    const r = await this.io.get();
    if (!("playtest" in r)) throw new Error("The server did not send the table");
    return r.playtest;
  }
  /** The whole table a write's reply describes. A lean reply expands from the
   * table the write was sent against; one that does not fit it is never
   * guessed at: the table is read again instead. */
  private async whole(base: PlaytestView, reply: PlaytestReply): Promise<PlaytestView> {
    if ("playtest" in reply) return reply.playtest;
    try {
      return this.io.expand(base, reply.playtest_lean);
    } catch {
      const read = await this.read();
      if (!read) throw new Error("The playtest was replaced. Reload the saved session.");
      return read;
    }
  }

  private enqueue(job: () => Promise<void | typeof SKIPPED>): Promise<boolean> {
    this.set({ pending: this.state.pending + 1, status: "saving" });
    const result = this.queue.then(async () => {
      try {
        if (await job() === SKIPPED) return false;
        // An unsettled action keeps the table unsaved until a reread settles it.
        this.set(this.uncertain ? { status: "failed" } : { status: "saved", error: null, failure: null });
        return true;
      } catch (e) {
        this.set({ error: errorWords(e), status: "failed", failure: this.uncertain ? "action" : "ui" });
        return false;
      } finally {
        this.set({ pending: this.state.pending - 1 });
      }
    });
    this.queue = result;
    return result;
  }
  /** Inside a queued job: sends the fields with unacknowledged edits (or
   * those of `only`) and marks the sent edits acknowledged once saved. */
  private async sendUi(only?: readonly UiField[]) {
    const base = this.server, s = base?.session;
    if (!base || !s) return;
    const fields = UI_FIELDS.filter((f) => this.dirty(f) && (!only || only.includes(f)));
    if (!fields.length) return;
    const marks = { ...this.edited };
    const ui = this.state.ui;
    const patch: PlaytestUiPatch = Object.fromEntries(fields.map((f) => [f, ui[f]]));
    for (const f of fields) this.sent[f] = Math.max(this.sent[f], marks[f]);
    let r;
    try {
      r = await this.io.saveUi(s.id, s.version, patch);
    } catch (e) {
      // Unacknowledged again: the reread that follows another tab's save sends them.
      for (const f of fields) this.sent[f] = this.acked[f];
      throw e;
    }
    for (const f of fields) this.acked[f] = Math.max(this.acked[f], marks[f]);
    // The server took a write against the table a failed action was sent
    // against, so that action never landed.
    if (this.uncertain?.id === s.id && this.uncertain.version === s.version) {
      this.uncertain = null;
      this.set({ landed: false });
    }
    this.apply(await this.whole(base, r));
  }
  private flush = () => this.enqueue(() => this.sendUi());

  editUi = (patch: PlaytestUiPatch) => {
    const before = this.state.ui;
    const next: TableUi = { ...before, ...patch } as TableUi;
    const view = this.state.view;
    if (patch.draft && !before.draft.text && view)
      next.draft = { ...next.draft, deck_revision: view.session.deck_revision };
    if (patch.draft && before.draft.text !== patch.draft.text)
      next.draft = { ...next.draft, request_id: this.io.uuid() };
    for (const f of UI_FIELDS) if (f in patch) this.edited[f]++;
    this.setUi(next);
    this.stash(next.draft);
    if (this.timer !== null) this.io.cancel(this.timer);
    this.timer = this.io.later(() => {
      this.timer = null;
      void this.flush();
    }, SAVE_AFTER);
  };

  /** Rereads the saved table. A table older than the one held is ignored;
   * fields with unacknowledged local edits keep them and are sent again. */
  reload = async (preserveDraft = true) => {
    const generation = ++this.generation;
    await this.queue;
    if (!this.open || generation !== this.generation) return;
    this.set({ loading: true });
    try {
      // The table held when the reread was sent: an answer that it is
      // unchanged means that one, whatever lands meanwhile.
      const holding = this.server, uncertain = this.uncertain;
      const r = await this.io.get(holding ? { id: holding.session.id, version: holding.session.version } : undefined);
      if (!this.open || generation !== this.generation) return;
      const read = !("playtest_held" in r) ? r.playtest
        : holding && r.playtest_held.id === holding.session.id && r.playtest_held.version === holding.session.version ? holding
        : await this.read();
      if (!this.open || generation !== this.generation) return;
      const held = this.server?.session ?? null;
      if (read && isStale(held, read.session)) return;
      const sameSession = !!read && held?.id === read.session.id;
      const carried = this.dirty("draft") && preserveDraft ? this.state.ui.draft : null;
      if (!sameSession) this.resetEdits();
      this.server = read;
      if (read) {
        const saved = tableUi(read.session.ui);
        let next = sameSession
          ? mergeUi(this.state.ui, saved, this.dirty, read.session.frame)
          : prunedUi(saved, read.session.frame);
        // A first read, or another session, may recover this browser's newer draft.
        const draft = sameSession ? next.draft : carried ?? this.recovered(read, next.draft);
        if (draft !== next.draft) {
          next = { ...next, draft };
          this.edited.draft++;
        }
        this.setUi(next);
      }
      this.show();
      // A read begun before the next action cannot say whether it saved.
      if (this.uncertain && this.uncertain !== uncertain) return;
      if (this.uncertain) {
        // The server bumps the version with every saved change, so a newer
        // table means the action landed and an unchanged one means it did not.
        const was = this.uncertain;
        this.uncertain = null;
        this.set({ landed: !was.refused && !!read && read.session.id === was.id && read.session.version > was.version });
      }
      this.set({ error: null, failure: null });
      if (read && UI_FIELDS.some(this.unsent) && this.timer === null) void this.flush();
      else this.set({ status: "saved" });
    } catch (e) {
      if (!this.open || generation !== this.generation) return;
      this.set({ error: errorWords(e), status: "failed" });
    } finally {
      if (this.open && generation === this.generation) this.set({ loading: false });
    }
  };
  /** A newer draft this browser kept for the session than the saved one. */
  private recovered(read: PlaytestView, draft: Draft): Draft {
    try {
      const raw = this.io.scratch.read(this.scratchKey(read.session.id));
      if (!raw) return draft;
      const saved = JSON.parse(raw), d = saved.draft;
      if (saved.version >= read.session.version && d && typeof d.text === "string" && typeof d.request_id === "string"
        && /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(d.request_id) && (d.oracle_id === null || read.session.cards[d.oracle_id])
        && JSON.stringify(d) !== JSON.stringify(draft))
        return d;
    } catch {
      /* A malformed scratch copy must not replace the saved table. */
    }
    return draft;
  }

  start = (mode: Mode, replace = false) => {
    const change: Change = { action: null, build: null, start: true, dropped: false };
    this.changes.push(change);
    this.show();
    return this.enqueue(async () => {
      if (this.timer !== null) {
        this.io.cancel(this.timer);
        this.timer = null;
      }
      const old = this.server?.session;
      let r;
      try {
        if (old && this.state.ui.draft.text) await this.sendUi(["draft"]);
        this.uncertain = old ? { id: old.id, version: old.version } : null;
        this.set({ landed: null });
        r = await this.io.start(mode, this.server ?? undefined, replace);
      } finally {
        this.settle(change);
        this.show();
      }
      this.uncertain = null;
      this.resetEdits();
      this.server = null;
      this.apply(r.playtest);
      this.setUi(tableUi(r.playtest.session.ui));
      if (old && old.id !== r.playtest.session.id) {
        try {
          this.io.scratch.remove(this.scratchKey(old.id));
        } catch {
          /* Optional scratch cleanup. */
        }
      }
    });
  };

  /** Resolves to the table the server saved for the action, or null if it
   * failed, was dropped or the builder found nothing to do. A builder runs
   * against the latest table: the shown one when it shows every queued
   * change, otherwise when the action's turn in the queue comes. */
  act = async (action: PlaytestAction | Build) => {
    let applied: PlaytestView | null = null;
    const change: Change = { action: null, build: null, start: false, dropped: false };
    if (typeof action !== "function") change.action = action;
    else if (this.state.view && !this.state.behind) {
      change.action = action(this.state.view);
      if (!change.action) return null;
    } else change.build = action;
    this.changes.push(change);
    this.show();
    const ok = await this.enqueue(async () => {
      if (change.dropped) return SKIPPED;
      const latest = this.server, s = latest?.session;
      if (!latest || !s || !(change.action ??= change.build!(latest))) {
        this.settle(change);
        this.show();
        return;
      }
      if (change.build) this.show();
      this.uncertain = change.sent = { id: s.id, version: s.version };
      this.set({ landed: null });
      let reply: PlaytestReply;
      try {
        reply = await this.io.act(s.id, s.version, change.action);
      } catch (e) {
        // A 4xx answer saved nothing, even if another tab's save follows.
        const status = (e as { status?: unknown }).status;
        if (typeof status === "number" && status >= 400 && status < 500) this.uncertain = { ...this.uncertain, refused: true };
        this.refuse(change, e);
        throw e;
      }
      try {
        applied = await this.whole(latest, reply);
      } catch (e) {
        // It landed, but the table it left is unknown until a reread.
        this.settle(change);
        this.show();
        throw e;
      }
      this.uncertain = null;
      this.settle(change);
      this.apply(applied);
    });
    return ok ? (applied as PlaytestView | null) : null;
  };

  /** Resolves once the shown table has the last change made so far, or it is refused; undefined when it already does. */
  settled = (): Promise<void> | undefined => {
    const last = this.changes.at(-1), waits = () => !!last && !last.shown && this.changes.includes(last);
    return waits() ? new Promise((resolve) => {
      const stop = this.subscribe(() => { if (!waits()) { stop(); resolve(); } });
    }) : undefined;
  };

  saveObservation = async () => {
    const s = this.server?.session;
    if (!s) return false;
    const draft = { ...this.state.ui.draft };
    return this.enqueue(async () => {
      await this.sendUi(["draft"]);
      await this.io.observe({ ...draft, session_id: s.id });
      const now = this.state.ui.draft;
      if (now.request_id === draft.request_id && now.text === draft.text)
        this.editUi({ draft: { ...draft, text: "", request_id: this.io.uuid() } });
    });
  };

  /** Sends the UI fields that are still unsaved, or rereads the table when
   * nothing is. A failed action is never sent again: reload settles it. */
  retrySave = () => (this.state.failure === "ui" && UI_FIELDS.some(this.dirty) ? this.flush() : this.reload());
}
