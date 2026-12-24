/** How long after the table acted by itself a Space still means what the player saw before. */
const LATE_MS = 1000;

/** Keeps a Space from pressing what has just come up in place of what it was meant for. When every way to pay is
 * the same a click pays by itself: one Space, during the payment or just after it, is its Pay and never a pass. When
 * the table leaves a main phase by itself, a Space just after is no "No attacks". Any answer by the player ends both. */
export function lateSpace() {
  let paid: { readonly key: string; readonly until: number } | null = null, left: number | null = null;
  let attack: { readonly key: string; readonly until: number } | null = null;
  return {
    payBegan(key: string) { paid = { key, until: Infinity }; },
    payDone(now: number) { if (paid?.until === Infinity) paid = { ...paid, until: now + LATE_MS }; },
    /** The rest is the player's to pay. */
    payStopped() { paid = null; },
    /** The player answered; `leaving` is the turn whose main phase their pass leaves, so that its attack is of their asking. */
    acted(leaving: number | null) { paid = null; left = leaving; },
    /** The attack question shows, with a creature that can attack. */
    attackShown(key: string, turn: number, now: number) {
      if (attack?.key === key) return;
      attack = { key, until: left === turn ? -Infinity : now + LATE_MS };
      left = null;
    },
    /** Whether a Space now is a payment's; another payment open (`open`) takes its own. */
    awaitsPay(open: string | null, now: number) { return !!paid && now <= paid.until && (open === null || open === paid.key); },
    /** Takes a Space that is late; `declines` is the question it would give up. */
    takes(open: string | null, declines: string | null, now: number) {
      const pays = this.awaitsPay(open, now);
      paid = null;
      return pays || !!attack && attack.key === declines && now <= attack.until;
    },
  };
}
export type LateSpace = ReturnType<typeof lateSpace>;
