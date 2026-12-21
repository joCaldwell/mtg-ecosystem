import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { TableActionStepper } from "@multiverse/game-ui";
import type { CardData } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { CardResult, ColorIdentity } from "../../mtg/index.ts";
import { ErrorLine, Text } from "../../ui/index.ts";
import styles from "./TokenSearch.module.css";

/** Finds a card, token or emblem by name or Scryfall syntax (the deck
 * builder's search, tokens first) and makes a token of it for one seat, in a
 * dropdown of fixed width under that seat's token button, so typing,
 * loading and hovering never move it: the arrows move through the
 * results, Enter or a click creates the token for that seat (who owns and
 * controls it, CR 111.2), as many as the count beside the field (1–20,
 * one step). Keys typed here stay here; Escape and a press
 * outside close it, except on a seat's token button, which toggles it. */
export function TokenSearch({ label, onCreate, onClose }: {
  label: string;
  onCreate: (oracleId: string, count: number) => void;
  onClose: (escaped: boolean) => void;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [count, setCount] = useState(1);
  const { results, error, loading } = useCardSearch(query, { filterIdentity: false, tokens: true, debounceMs: 200 });
  const rows = results ?? [];
  const highlighted = Math.min(index, Math.max(rows.length - 1, 0));
  const root = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const listId = useId();
  // Only a keyboard move scrolls the results: a row the pointer highlights
  // is already in view, and scrolling under the pointer would move it.
  const keyed = useRef(false);
  useEffect(() => { keyed.current = false; setIndex(0); }, [results]);
  useEffect(() => {
    const outside = (e: PointerEvent) => {
      const target = e.target as Element;
      if (root.current?.contains(target) || target.closest?.("[data-play-add]")) return;
      close.current(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, []);
  // Only the results scroll to keep the highlighted row in view.
  useEffect(() => {
    const row = list.current?.querySelector('[aria-selected="true"]');
    if (!keyed.current || !list.current || !row) return;
    keyed.current = false;
    const r = row.getBoundingClientRect(), c = list.current.getBoundingClientRect();
    if (r.top < c.top) list.current.scrollTop -= c.top - r.top;
    else if (r.bottom > c.bottom) list.current.scrollTop += r.bottom - c.bottom;
  }, [highlighted, rows]);
  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229 || !rows.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      keyed.current = true;
      setIndex((highlighted + (e.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      onCreate(rows[highlighted]!.oracle_id, count);
    }
  }
  const pt = (card: CardData) => card.power != null && card.toughness != null
    ? <span className={styles.pt}>{card.power}/{card.toughness}</span> : null;
  const open = rows.length > 0;
  return (
    <div ref={root} className={styles.drop} role="dialog" aria-label={label}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape" && !e.nativeEvent.isComposing) { e.preventDefault(); onClose(true); }
      }}>
      <div className={styles.field}>
      <input className={styles.input} autoFocus value={query} placeholder="Card or token, or Scryfall syntax"
        autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false} enterKeyHint="go"
        role="combobox" aria-label="Find a card or token" aria-autocomplete="list" aria-expanded={open}
        aria-controls={open ? listId : undefined} aria-activedescendant={open ? `${listId}-${highlighted}` : undefined}
        onChange={(e) => setQuery(e.target.value)} onKeyDown={onKeyDown} />
      <TableActionStepper label="How many" value={String(count)} min="1" max="20" onChange={(n) => setCount(Number(n))}>×</TableActionStepper>
      </div>
      {(loading || error || results) && <div ref={list} id={listId} className={styles.results} role={open ? "listbox" : undefined}
        aria-label={open ? "Cards and tokens" : undefined}
        // A press on a result must not pull focus out of the field.
        onMouseDown={(e) => e.preventDefault()}>
        {loading && !open ? <Text role="status" tone="muted" as="div" className={styles.none}>Searching…</Text>
          : error ? <ErrorLine className={styles.none}>Couldn't search cards. {error}</ErrorLine>
          : !open ? <Text role="status" tone="muted" as="div" className={styles.none}>No cards or tokens match.</Text>
          : rows.map((card, i) => <CardResult key={card.oracle_id} id={`${listId}-${i}`} card={card} compact
            highlighted={i === highlighted} onHighlight={() => setIndex(i)} onPick={() => onCreate(card.oracle_id, count)}
            end={<>{card.token && <ColorIdentity colors={card.color_identity} label="Colour" />}{pt(card)}</>} />)}
      </div>}
    </div>
  );
}
