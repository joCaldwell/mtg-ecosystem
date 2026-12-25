import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { api, type DeckCard } from "../../../api/client.ts";
import { ErrorLine, Stepper } from "../../../ui/index.ts";
import { useDeck, type DeckStore } from "../DeckStore.tsx";
import styles from "./CopiesControl.module.css";

// A quantity write is one entry in the decisions log and one undo, so a run of
// clicks waits this long, showing its running number, and saves as one write.
const SETTLE_MS = 500;

type Pile = "quantity" | "side";
/** The controls on screen, by card and pile: what a pile is saving counts for the other, and a move takes along what is unsaved. */
const controls = new Map<string, { saving(): number; take(): Promise<number>; show(count: number | null): void }>();
const keyOf = (deckId: number, card: DeckCard, pile: Pile) => `${deckId}:${card.oracle_id}:${pile}`;

/** One copy into the deck (`1`) or the sideboard (`-1`), with whatever number the owner was still building. */
export async function moveCopy(deckId: number, card: DeckCard, by: 1 | -1, run: DeckStore["run"]) {
  const deck = controls.get(keyOf(deckId, card, "quantity")), beside = controls.get(keyOf(deckId, card, "side"));
  const [had, hadBeside] = await Promise.all([deck?.take() ?? card.quantity, beside?.take() ?? card.side]);
  const quantity = had + by, side = hadBeside - by;
  const possible = quantity >= 0 && side >= 0;
  if (possible) { deck?.show(quantity); beside?.show(side); }
  if (!possible || await run(() => api.updateCard(deckId, card.oracle_id, { quantity, side })) === null) { deck?.show(null); beside?.show(null); }
}

/** The copies of a card in one pile: the deck, or the sideboard. A pile can go
 *  to none while the other has copies, and both count toward the card's limit. Mount per card (`key`), so a run of clicks
 *  saves to the card it was made on, and is saved if the panel moves on. */
export function CopiesControl({ card, pile = "quantity" }: { card: DeckCard; pile?: Pile }) {
  const count = card[pile], other = pile === "side" ? "quantity" : "side";
  const what = `${pile === "side" ? "sideboard copy" : "copy"} of ${card.name}`;
  const { deckId, run } = useDeck();
  const bounds = (elsewhere: number) => ({ elsewhere, floor: elsewhere > 0 ? 0 : 1, limit: card.copy_limit === null ? null : Math.max(0, card.copy_limit - elsewhere) });
  const { floor, limit } = bounds(card[other]);
  const boundsNow = () => bounds(controls.get(keyOf(deckId, card, other))?.saving() ?? card[other]);
  const [draft, setDraft] = useState(String(count));
  const [error, setError] = useState<string | null>(null);
  const errorId = useId();
  const latest = useRef({ draft, count });
  const typing = useRef(false);
  const settling = useRef<ReturnType<typeof setTimeout> | null>(null);
  const writing = useRef<Promise<void> | null>(null);
  const queued = useRef<number | null>(null);
  const sent = useRef(count);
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

  const parsed = (text: string, floor: number) => {
    const n = Number(text.trim());
    return /^\d+$/.test(text.trim()) && Number.isSafeInteger(n) && n >= floor ? n : null;
  };

  // One at a time, newest wins: each write is the absolute number, and a later
  // one sent early could land first and leave the older number saved.
  function write(quantity: number) {
    queued.current = sent.current = quantity;
    writing.current ??= send();
  }
  async function send() {
    let saved = true;
    while (saved && queued.current !== null) {
      const next = queued.current;
      queued.current = null;
      saved = (await run(() => api.updateCard(deckId, card.oracle_id, { [pile]: next }))) !== null;
    }
    writing.current = null;
    queued.current = null;
    if (!saved && !typing.current) show(String(latest.current.count));
  }

  function commit() {
    holdFire();
    const { elsewhere, floor, limit } = boundsNow();
    const n = parsed(latest.current.draft, floor);
    if (n === null) { setError(`Enter a whole number of at least ${floor}.`); return; }
    if (limit !== null && n > limit && n > latest.current.count) {
      setError(`This card allows at most ${card.copy_limit} ${card.copy_limit === 1 ? "copy" : "copies"}${elsewhere ? ", deck and sideboard together" : ""}.`);
      return;
    }
    typing.current = false;
    setError(null);
    show(String(n));
    if (n !== latest.current.count || writing.current) write(n);
  }

  function settle() {
    holdFire();
    settling.current = setTimeout(commit, SETTLE_MS);
  }

  const proposed = parsed(draft, floor);
  const ceiling = limit === null ? Number.MAX_SAFE_INTEGER : Math.max(limit, count);
  const current = proposed !== null && proposed <= ceiling ? proposed : count;
  const atFloor = current <= floor;
  const atLimit = current >= ceiling;

  function step(delta: 1 | -1) {
    const value = parsed(latest.current.draft, floor);
    const base = value === null || value > ceiling ? latest.current.count : value;
    setError(null);
    show(String(base + delta));
    settle();
  }

  useLayoutEffect(() => {
    const key = keyOf(deckId, card, pile);
    // A typed number the card can't have is not one to act on.
    const shown = () => {
      const n = parsed(latest.current.draft, 0), { count } = latest.current;
      return n === null || card.copy_limit !== null && n > Math.max(card.copy_limit, count) ? count : n;
    };
    const control = {
      saving: () => writing.current ? sent.current : latest.current.count,
      async take() {
        const n = shown();
        holdFire();
        queued.current = null;
        await writing.current;
        return n;
      },
      show(n: number | null) { typing.current = false; setError(null); show(String(n ?? latest.current.count)); },
    };
    controls.set(key, control);
    return () => { if (controls.get(key) === control) controls.delete(key); };
  }, [deckId, card.oracle_id, card.copy_limit, pile]);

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
