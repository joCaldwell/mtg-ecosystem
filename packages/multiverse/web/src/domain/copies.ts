export interface Copies { quantity: number; side: number }
export type CopyPile = keyof Copies;
/** Counts as the server told them at a revision of the deck. */
export interface SavedCopies extends Copies { revision: number }
/** Saves the counts that changed at the revision they were based on, and answers with the card's own, or null when that failed. */
export type SaveCopies = (change: Partial<Copies> & { expected_revision: number }) => Promise<SavedCopies | null>;

// A write is one entry in the decisions log and one undo, so a run of clicks
// waits this long and saves as one.
const SETTLE_MS = 500;
const PILES = ["quantity", "side"] as const;

/** The copies of one card in both piles, as its owner is changing them. Every
 * control of the card shows and changes these counts, so a limit holds over
 * both piles, and writes go one at a time: each sends the newest counts once
 * the one before it has answered, and only of the piles the owner touched. */
export class CopyEdit {
  save: SaveCopies | null = null;
  #saved: SavedCopies;
  #wanted: Partial<Copies> = {};
  #sent: Partial<Copies> = {};
  /** Revision the current `#wanted` counts were computed from, or null when idle. */
  #basedOn: number | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #busy = false;
  #writing: Promise<void> = Promise.resolve();
  #listeners = new Set<() => void>();
  #limit: number | null;
  constructor(saved: SavedCopies, limit: number | null) { this.#saved = saved; this.#limit = limit; }

  get limit(): number | null { return this.#limit; }
  get revision(): number { return this.#saved.revision; }
  shown(pile: CopyPile): number { return this.#wanted[pile] ?? this.#saved[pile]; }
  get idle(): boolean { return !PILES.some(pile => pile in this.#wanted) && !this.#busy && !this.#listeners.size; }
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }
  /** The deck as the server tells it. An answer older than one already heard changes nothing. */
  sync(saved: SavedCopies, limit: number | null = this.#limit): void {
    if (saved.revision < this.#saved.revision) return;
    const touchedChanged = PILES.some(pile => pile in this.#wanted && saved[pile] !== this.#saved[pile]);
    this.#saved = saved;
    this.#limit = limit;
    if (!this.#busy && !touchedChanged && this.#basedOn !== null) this.#basedOn = saved.revision;
    this.#tell();
  }

  /** The fewest and the most copies a pile may be given now. A card over its limit may stay, never grow. */
  range(pile: CopyPile): { min: number; max: number } {
    const here = this.shown(pile), beside = this.shown(pile === "side" ? "quantity" : "side");
    return { min: beside > 0 ? 0 : 1, max: this.#limit === null ? Number.MAX_SAFE_INTEGER : Math.max(this.#limit - beside, here) };
  }
  /** False, and nothing changes, when the pile can't have that many. */
  set(pile: CopyPile, count: number): boolean {
    const { min, max } = this.range(pile);
    if (count < min || count > max) return false;
    this.#want({ [pile]: count });
    return true;
  }
  /** One copy into the deck (`1`) or the sideboard (`-1`), saved at once. */
  move(by: 1 | -1): void {
    const quantity = this.shown("quantity"), side = this.shown("side");
    if (by > 0 ? !side : !quantity) return;
    this.#want({ quantity: quantity + by, side: side - by });
    void this.flush();
  }
  /** Forgets what has not been sent. */
  cancel(): void {
    this.#hold();
    this.#wanted = { ...this.#sent };
    if (!PILES.some(pile => pile in this.#wanted)) this.#basedOn = null;
    this.#tell();
  }
  /** Saves what is wanted now; settles once nothing is left to save. */
  flush(): Promise<void> {
    this.#hold();
    if (!this.#busy) this.#writing = this.#write();
    return this.#writing;
  }

  #want(copies: Partial<Copies>): void {
    if (this.#basedOn === null) this.#basedOn = this.#saved.revision;
    this.#wanted = { ...this.#wanted, ...copies };
    this.#hold();
    this.#timer = setTimeout(() => void this.flush(), SETTLE_MS);
    this.#tell();
  }
  async #write(): Promise<void> {
    this.#busy = true;
    for (;;) {
      // What the server already has needs no write.
      for (const pile of PILES) if (this.#wanted[pile] === this.#saved[pile]) delete this.#wanted[pile];
      // Someone else's change to the other pile may have left no room for this one.
      const total = this.shown("quantity") + this.shown("side");
      if (!total || this.#limit !== null && total > this.#limit && total > this.#saved.quantity + this.#saved.side) this.#wanted = {};
      if (!PILES.some(pile => pile in this.#wanted)) { this.#basedOn = null; break; }
      const sent = this.#sent = { ...this.#wanted };
      const expected = this.#basedOn ?? this.#saved.revision;
      const saved = await this.save!({ ...sent, expected_revision: expected }).catch(() => null);
      this.#sent = {};
      if (!saved) { this.#hold(); this.#wanted = {}; this.#basedOn = null; break; }
      for (const pile of PILES) if (this.#wanted[pile] === sent[pile]) delete this.#wanted[pile];
      // Queued counts were computed on top of `sent`, so they advance only to `saved.revision`,
      // never to a newer concurrent revision that arrived via `sync`.
      this.#basedOn = PILES.some(pile => pile in this.#wanted) ? saved.revision : null;
      this.sync(saved);
    }
    // In the same step as the last look, so nothing wanted can come between and wait unseen.
    this.#busy = false;
    this.#tell();
  }
  #hold(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }
  #tell(): void { for (const listener of this.#listeners) listener(); }
}
