import type { Mode, PlaytestAction, PlaytestUiPatch, PlaytestView } from "../../api/client.ts";
import { isStale, mergeUi, prunedUi, tableUi, UI_FIELDS, type TableUi, type UiField } from "./uiSync.ts";

type Draft = TableUi["draft"];
/** The server and browser the table syncs with, injected so tests control
 * every response and timer. */
export interface SyncIO {
  get(): Promise<{ playtest: PlaytestView | null }>;
  saveUi(sessionId: string, version: number, patch: PlaytestUiPatch): Promise<{ playtest: PlaytestView }>;
  act(sessionId: string, version: number, action: PlaytestAction): Promise<{ playtest: PlaytestView }>;
  start(mode: Mode, prior: PlaytestView | undefined, replace: boolean): Promise<{ playtest: PlaytestView }>;
  observe(draft: Draft & { session_id: string }): Promise<unknown>;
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
  /** What failed: UI fields, which a retry can safely send again, or a table
   * action or new game, which only a reread can settle. */
  failure: "ui" | "action" | null;
  /** After a reread settles a failed action: whether it had landed. */
  landed: boolean | null;
}
const EMPTY_UI: TableUi = { selected: [], pinned: null, draft: { text: "", oracle_id: null, request_id: "" } };
const SAVE_AFTER = 200;
const zero = (): Record<UiField, number> => ({ selected: 0, pinned: 0, draft: 0 });

/** The playtest table's server state and the browser's table UI (selection,
 * pinned card, observation draft). Writes run one at a time against the
 * latest version. Each UI field counts its local edits and the edits the
 * server acknowledged: a write sends only fields with unacknowledged edits,
 * and a reread takes the saved value of every other field. So one tab never
 * writes back a field it did not change over another tab's save, and an
 * edit stays local until its own write lands. Neither an acknowledgement nor
 * a reread ever moves the held version backwards. */
export class PlaytestSync {
  state: SyncState = { view: null, ui: EMPTY_UI, loading: true, error: null, status: "saved", pending: 0, failure: null, landed: null };
  private readonly listeners = new Set<() => void>();
  private queue: Promise<unknown> = Promise.resolve();
  private timer: unknown = null;
  private generation = 0;
  private open = false;
  /** The table a failed action or new game was sent against, until a reread
   * shows whether it landed. */
  private uncertain: { id: string; version: number } | null = null;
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
  private stash(view: PlaytestView, draft: Draft) {
    try {
      this.io.scratch.write(this.scratchKey(view.session.id), JSON.stringify({ draft, version: view.session.version }));
    } catch {
      /* Optional draft recovery only. */
    }
  }
  /** Holds a table the server returned, unless it is older than the one held. */
  private apply(v: PlaytestView) {
    const held = this.state.view?.session ?? null;
    if (isStale(held, v.session)) return false;
    this.set({ view: v });
    this.stash(v, held?.id === v.session.id ? this.state.ui.draft : v.session.ui.draft);
    return true;
  }
  private resetEdits() {
    this.edited = zero();
    this.sent = zero();
    this.acked = zero();
  }

  private enqueue(job: () => Promise<void>): Promise<boolean> {
    this.set({ pending: this.state.pending + 1, status: "saving" });
    const result = this.queue.then(async () => {
      try {
        await job();
        // An unsettled action keeps the table unsaved until a reread settles it.
        this.set(this.uncertain ? { status: "failed" } : { status: "saved", error: null, failure: null });
        return true;
      } catch (e) {
        this.set({ error: e instanceof Error ? e.message : String(e), status: "failed", failure: this.uncertain ? "action" : "ui" });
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
    const s = this.state.view?.session;
    if (!s) return;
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
    this.apply(r.playtest);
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
    if (view) this.stash(view, next.draft);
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
      const r = await this.io.get();
      if (!this.open || generation !== this.generation) return;
      const read = r.playtest;
      const held = this.state.view?.session ?? null;
      if (read && isStale(held, read.session)) return;
      const sameSession = !!read && held?.id === read.session.id;
      const carried = this.dirty("draft") && preserveDraft ? this.state.ui.draft : null;
      if (!sameSession) this.resetEdits();
      this.state = { ...this.state, view: read };
      if (read) {
        const saved = tableUi(read.session.ui);
        let next = sameSession
          ? mergeUi(this.state.ui, saved, this.dirty, read.session.frame.objects)
          : prunedUi(saved, read.session.frame.objects);
        // A first read, or another session, may recover this browser's newer draft.
        const draft = sameSession ? next.draft : carried ?? this.recovered(read, next.draft);
        if (draft !== next.draft) {
          next = { ...next, draft };
          this.edited.draft++;
        }
        this.setUi(next);
      }
      if (this.uncertain) {
        // The server bumps the version with every saved change, so a newer
        // table means the action landed and an unchanged one means it did not.
        const was = this.uncertain;
        this.uncertain = null;
        this.set({ landed: !!read && read.session.id === was.id && read.session.version > was.version });
      }
      this.set({ error: null, failure: null });
      if (read && UI_FIELDS.some(this.unsent) && this.timer === null) void this.flush();
      else this.set({ status: "saved" });
    } catch (e) {
      if (!this.open || generation !== this.generation) return;
      this.set({ error: e instanceof Error ? e.message : String(e), status: "failed" });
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

  start = (mode: Mode, replace = false) =>
    this.enqueue(async () => {
      if (this.timer !== null) {
        this.io.cancel(this.timer);
        this.timer = null;
      }
      const old = this.state.view?.session;
      if (old && this.state.ui.draft.text) await this.sendUi(["draft"]);
      this.uncertain = old ? { id: old.id, version: old.version } : null;
      this.set({ landed: null });
      const r = await this.io.start(mode, this.state.view ?? undefined, replace);
      this.uncertain = null;
      this.resetEdits();
      this.state = { ...this.state, view: null };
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

  /** Resolves to the table the action produced, or null if it failed or the
   * builder found nothing to do. A builder runs when the action's turn in the
   * queue comes, against the latest table. */
  act = async (action: PlaytestAction | ((latest: PlaytestView) => PlaytestAction | null)) => {
    let applied: PlaytestView | null = null;
    const ok = await this.enqueue(async () => {
      const latest = this.state.view, s = latest?.session;
      if (!latest || !s) return;
      const resolved = typeof action === "function" ? action(latest) : action;
      if (!resolved) return;
      this.uncertain = { id: s.id, version: s.version };
      this.set({ landed: null });
      applied = (await this.io.act(s.id, s.version, resolved)).playtest;
      this.uncertain = null;
      this.apply(applied);
      this.setUi(prunedUi(this.state.ui, this.state.view!.session.frame.objects));
    });
    return ok ? (applied as PlaytestView | null) : null;
  };

  saveObservation = async () => {
    const s = this.state.view?.session;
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
