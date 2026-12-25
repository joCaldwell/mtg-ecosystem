import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { api, type DeckCard } from "../../../api/client.ts";
import { ErrorLine, Stepper } from "../../../ui/index.ts";
import { useDeck } from "../DeckStore.tsx";
import styles from "./CopiesControl.module.css";

// A quantity write is one entry in the decisions log and one undo, so a run of
// clicks waits this long, showing its running number, and saves as one write.
const SETTLE_MS = 500;

/** The copies of a card in one pile: the deck, or the sideboard. A pile can go
 *  to none while the other has copies, and both count toward the card's limit. Mount per card (`key`), so a run of clicks
 *  saves to the card it was made on, and is saved if the panel moves on. */
export function CopiesControl({ card, pile = "quantity" }: { card: DeckCard; pile?: "quantity" | "side" }) {
  const count = card[pile], elsewhere = pile === "side" ? card.quantity : card.side;
  const floor = elsewhere > 0 ? 0 : 1;
  const limit = card.copy_limit === null ? null : Math.max(0, card.copy_limit - elsewhere);
  const what = `${pile === "side" ? "sideboard copy" : "copy"} of ${card.name}`;
  const { deckId, run } = useDeck();
  const [draft, setDraft] = useState(String(count));
  const [error, setError] = useState<string | null>(null);
  const errorId = useId();
  const latest = useRef({ draft, count });
  const typing = useRef(false);
  const settling = useRef<ReturnType<typeof setTimeout> | null>(null);
  const writing = useRef(false);
  const queued = useRef<number | null>(null);
  useLayoutEffect(() => {
    latest.current.count = count;
  });

  function show(text: string) {
    latest.current.draft = text;
    setDraft(text);
  }

  function holdFire() {
    if (settling.current !== null) clearTimeout(settling.current);
    settling.current = null;
  }

  // A live refresh mid-run must not overwrite the number being built.
  useEffect(() => {
    if (!typing.current && settling.current === null && !writing.current) show(String(count));
  }, [count]);

  const parsed = (text: string) => {
    const n = Number(text.trim());
    return /^\d+$/.test(text.trim()) && Number.isSafeInteger(n) && n >= floor ? n : null;
  };

  // One at a time, newest wins: each write is the absolute number, and a later
  // one sent early could land first and leave the older number saved.
  async function write(quantity: number) {
    queued.current = quantity;
    if (writing.current) return;
    writing.current = true;
    let saved = true;
    while (saved && queued.current !== null) {
      const next = queued.current;
      queued.current = null;
      saved = (await run(() => api.updateCard(deckId, card.oracle_id, { [pile]: next }))) !== null;
    }
    writing.current = false;
    queued.current = null;
    if (!saved && !typing.current) show(String(latest.current.count));
  }

  function commit() {
    holdFire();
    const n = parsed(latest.current.draft);
    if (n === null) { setError(`Enter a whole number of at least ${floor}.`); return; }
    if (limit !== null && n > limit && n > latest.current.count) {
      setError(`This card allows at most ${card.copy_limit} ${card.copy_limit === 1 ? "copy" : "copies"}${elsewhere ? ", deck and sideboard together" : ""}.`);
      return;
    }
    typing.current = false;
    setError(null);
    show(String(n));
    if (n !== latest.current.count || writing.current) void write(n);
  }

  function settle() {
    holdFire();
    settling.current = setTimeout(commit, SETTLE_MS);
  }

  const proposed = parsed(draft);
  const ceiling = limit === null ? Number.MAX_SAFE_INTEGER : Math.max(limit, count);
  const current = proposed !== null && proposed <= ceiling ? proposed : count;
  const atFloor = current <= floor;
  const atLimit = current >= ceiling;

  function step(delta: 1 | -1) {
    const value = parsed(latest.current.draft);
    const base = value === null || value > ceiling ? latest.current.count : value;
    setError(null);
    show(String(base + delta));
    settle();
  }

  // Leaving with a run unsaved (another card, a closed panel) still saves it.
  useEffect(() => () => {
    if (settling.current !== null) commit();
  }, []);

  return <div className={styles.field}>
    <Stepper
      className={styles.control}
      value={draft}
      invalid={!!error}
      aria-describedby={error ? errorId : undefined}
      aria-label={`${pile === "side" ? "Sideboard copies" : "Copies"} of ${card.name}`}
      upLabel={`Add a ${what}`}
      downLabel={`Remove a ${what}`}
      upDisabled={atLimit}
      downDisabled={atFloor}
      onStepUp={() => step(1)}
      onStepDown={() => step(-1)}
      onChange={(e) => {
        holdFire();
        typing.current = true;
        setError(null);
        show(e.target.value);
      }}
      onFocus={(e) => e.currentTarget.select()}
      onBlur={(e) => {
        // Moving onto an arrow continues the same edit, so it is one write.
        if (e.currentTarget.parentElement?.contains(e.relatedTarget)) settle();
        else commit();
      }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
        if (e.key === "Enter") { e.preventDefault(); commit(); }
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          holdFire();
          typing.current = false;
          setError(null);
          show(String(latest.current.count));
        }
      }}
    />
    {error && <ErrorLine id={errorId}>{error}</ErrorLine>}
  </div>;
}
