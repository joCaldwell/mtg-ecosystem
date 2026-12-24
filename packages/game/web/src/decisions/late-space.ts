/** How long after a payment that ran by itself a Space still means its Pay. */
const LATE_MS = 1000;

/** Keeps a Space from pressing what has just come up in place of what it was meant for. When every way to pay is
 * the same a click pays by itself: one Space, during the payment or just after it, is its Pay and never a pass. Any
 * answer by the player ends it. */
export function lateSpace() {
  let paid: { readonly key: string; readonly until: number } | null = null;
  return {
    payBegan(key: string) { paid = { key, until: Infinity }; },
    payDone(now: number) { if (paid?.until === Infinity) paid = { ...paid, until: now + LATE_MS }; },
    /** The rest is the player's to pay. */
    payStopped() { paid = null; },
    /** The player answered. */
    acted() { paid = null; },
    /** Whether a Space now is a payment's; another payment open (`open`) takes its own. */
    awaitsPay(open: string | null, now: number) { return !!paid && now <= paid.until && (open === null || open === paid.key); },
    /** Takes a Space that is late. */
    takes(open: string | null, now: number) {
      const pays = this.awaitsPay(open, now);
      paid = null;
      return pays;
    },
  };
}
export type LateSpace = ReturnType<typeof lateSpace>;
