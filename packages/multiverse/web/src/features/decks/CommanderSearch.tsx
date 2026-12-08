import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { CardData } from "../../api/client.ts";
import { useCardSearch } from "../../api/useCardSearch.ts";
import { canLeadDeck } from "../../domain/commander.ts";
import { CardResult, ColorIdentity } from "../../mtg/index.ts";
import { ErrorLine, Icon, Text } from "../../ui/index.ts";
import styles from "./CommanderSearch.module.css";

/** Finds a card that can lead a deck (or, with `anyCard`, any card), by name
 *  or Scryfall syntax. Arrows move through the results; Enter or a click picks
 *  one. Only exact card data decides who leads (`is:commander f:commander`,
 *  then canLeadDeck). */
export function CommanderSearch({ onPick, autoFocus = false, disabled = false, label = "Search for a commander", anyCard = false }: {
  onPick: (card: CardData) => void; autoFocus?: boolean; disabled?: boolean; label?: string; anyCard?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const q = query.trim();
  const search = useCardSearch(q ? (anyCard ? q : `is:commander f:commander ${q}`) : "", { filterIdentity: false, debounceMs: 200 });
  const rows = (search.results ?? []).filter(c => anyCard || canLeadDeck(c)).slice(0, 8);
  const noun = anyCard ? "card" : "commander";
  const highlighted = Math.min(index, Math.max(rows.length - 1, 0));
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  const keyed = useRef(false);
  useEffect(() => { keyed.current = false; setIndex(0); }, [search.results]);
  useEffect(() => {
    const row = list.current?.querySelector('[aria-selected="true"]');
    if (!keyed.current || !list.current || !row) return;
    keyed.current = false;
    row.scrollIntoView({ block: "nearest" });
  }, [highlighted, rows.length]);
  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (e.key === "Escape" && query) { e.preventDefault(); e.stopPropagation(); setQuery(""); return; }
    if (!rows.length) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      keyed.current = true;
      setIndex((highlighted + (e.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (!disabled) onPick(rows[highlighted]!);
    }
  }
  const open = rows.length > 0;
  return <div className={styles.search}>
    <div className={styles.field}>
      <Icon name="search" size={16} />
      <input className={styles.input} value={query} placeholder={`Search for a ${noun}…`} autoFocus={autoFocus} data-autofocus={autoFocus || undefined}
        autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false} enterKeyHint="go" disabled={disabled}
        role="combobox" aria-label={label} aria-autocomplete="list" aria-expanded={open}
        aria-controls={open ? listId : undefined} aria-activedescendant={open ? `${listId}-${highlighted}` : undefined}
        onChange={e => setQuery(e.target.value)} onKeyDown={onKeyDown} />
    </div>
    {q && <div ref={list} id={listId} className={styles.results} role={open ? "listbox" : undefined} aria-label={open ? (anyCard ? "Cards" : "Commanders") : undefined}
      // A press on a result must not pull focus out of the field.
      onMouseDown={e => e.preventDefault()}>
      {search.loading && !open ? <Text role="status" tone="muted" as="div" className={styles.none}>Searching…</Text>
        : search.error ? <ErrorLine className={styles.none}>Couldn't search {noun}s. {search.error}</ErrorLine>
        : !open ? <Text role="status" tone="muted" as="div" className={styles.none}>No {noun} matches.</Text>
        : rows.map((card, i) => <CardResult key={card.oracle_id} id={`${listId}-${i}`} card={card} compact
          highlighted={i === highlighted} onHighlight={() => setIndex(i)} onPick={() => { if (!disabled) onPick(card); }}
          end={anyCard ? undefined : <ColorIdentity colors={card.color_identity} label="Colour identity" />} />)}
    </div>}
  </div>;
}
