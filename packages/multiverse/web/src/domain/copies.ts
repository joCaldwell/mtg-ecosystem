export interface Copies { quantity: number; side: number }
export type CopyPile = keyof Copies;
/** Saves the counts that changed and answers with the card's own, or null when that failed. */
export type SaveCopies = (change: Partial<Copies>) => Promise<Copies | null>;

// A write is one entry in the decisions log and one undo, so a run of clicks
// waits this long and saves as one.
const SETTLE_MS = 500;

/** The copies of one card in both piles, as its owner is changing them. Every
 * control of the card shows and changes these counts, so a limit holds over
 * both piles, and writes go one at a time: each sends the newest counts once
 * the one before it has answered. */
export class CopyEdit {
  save: SaveCopies | null = null;
  #saved: Copies;
  #wanted: Copies | null = null;
  #sent: Copies | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #writing: Promise<void> | null = null;
  #listeners = new Set<() => void>();
  readonly limit: number | null;
  constructor(saved: Copies, limit: number | null) { this.#saved = saved; this.limit = limit; }

  get shown(): Copies { return this.#wanted ?? this.#saved; }
  get idle(): boolean { return !this.#wanted && !this.#writing && !this.#listeners.size; }
  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }
  /** The deck as the server last told it. */
  sync(saved: Copies): void {
    if (saved.quantity === this.#saved.quantity && saved.side === this.#saved.side) return;
    this.#saved = saved;
    this.#tell();
  }

  /** The fewest and the most copies a pile may be given now. A card over its limit may stay, never grow. */
  range(pile: CopyPile): { min: number; max: number } {
    const { [pile]: here, [pile === "side" ? "quantity" : "side"]: beside } = this.shown;
    return { min: beside > 0 ? 0 : 1, max: this.limit === null ? Number.MAX_SAFE_INTEGER : Math.max(this.limit - beside, here) };
  }
  /** False, and nothing changes, when the pile can't have that many. */
  set(pile: CopyPile, count: number): boolean {
    const { min, max } = this.range(pile);
    if (count < min || count > max) return false;
    this.#want({ ...this.shown, [pile]: count });
    return true;
  }
  /** One copy into the deck (`1`) or the sideboard (`-1`), saved at once. */
  move(by: 1 | -1): void {
    const { quantity, side } = this.shown;
    if (by > 0 ? !side : !quantity) return;
    this.#want({ quantity: quantity + by, side: side - by });
    void this.flush();
  }
  /** Forgets what has not been sent. */
  cancel(): void {
    this.#hold();
    this.#wanted = this.#sent;
    this.#tell();
  }
  /** Saves what is wanted now; settles once nothing is left to save. */
  flush(): Promise<void> {
    this.#hold();
    if (!this.#wanted) return Promise.resolve();
    return this.#writing ??= this.#write().finally(() => { this.#writing = null; this.#tell(); });
  }

  #want(copies: Copies): void {
    this.#wanted = copies;
    this.#hold();
    this.#timer = setTimeout(() => void this.flush(), SETTLE_MS);
    this.#tell();
  }
  async #write(): Promise<void> {
    while (this.#wanted) {
      const sending = this.#wanted, change: Partial<Copies> = {};
      for (const pile of ["quantity", "side"] as const) if (sending[pile] !== this.#saved[pile]) change[pile] = sending[pile];
      if (Object.keys(change).length) {
        this.#sent = sending;
        const saved = await this.save!(change).catch(() => null);
        this.#sent = null;
        if (!saved) { this.#hold(); this.#wanted = null; return; }
        this.#saved = saved;
      }
      if (this.#wanted === sending) this.#wanted = null;
      this.#tell();
    }
  }
  #hold(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }
  #tell(): void { for (const listener of this.#listeners) listener(); }
}
