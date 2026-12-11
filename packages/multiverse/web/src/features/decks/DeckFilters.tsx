import { useDeckView } from "../../mtg/index.ts";
import { useMemo, useState, type ReactNode } from "react";
import { api, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { familyOrder } from "../../domain/familyOrder.ts";
import { Button, Icon, Select, Text, TextField } from "../../ui/index.ts";
import styles from "./DeckFilters.module.css";

interface DeckFiltersProps {
  switcher: ReactNode;
  search: string; category: string; shown: number; total: number;
  /** null when the site has no playable list: no control. */
  playableOnly: boolean | null;
  onSearch: (value: string) => void; onCategory: (value: string) => void; onPlayableOnly: (value: boolean) => void;
}

/** The roster's filters and the rows they leave, for the desktop and phone rosters. */
export function useRosterFilters(decks: DeckSummary[] | null) {
  const { view, switcher } = useDeckView("decks");
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState("all");
  const [playableOnly, setPlayableOnly] = useState(false);
  const listed = useQuery(() => api.playableDecks(), [], "decks");
  const playable = useMemo(() => listed.data ? new Set(listed.data.deck_ids) : null, [listed.data]);
  const rows = familyOrder(decks ?? []);
  const query = search.trim().toLocaleLowerCase();
  const shown = rows.filter(({ deck }) => (category === "all" || deck.category === category)
    && (!playableOnly || !playable || playable.has(deck.id))
    && (!query || [deck.name, ...deck.commanders].some(name => name.toLocaleLowerCase().includes(query))));
  const filters: DeckFiltersProps = { switcher, search, category, shown: shown.length, total: rows.length, playableOnly: playable && playableOnly,
    onSearch: setSearch, onCategory: setCategory, onPlayableOnly: setPlayableOnly };
  return { view, rows, shown, playable, filters };
}

/** The roster's controls keep their names without a second label row. */
export function DeckFilters({ switcher, search, category, shown, total, playableOnly, onSearch, onCategory, onPlayableOnly }: DeckFiltersProps) {
  const filtered = search.trim() !== "" || category !== "all" || !!playableOnly;
  return <div className={styles.toolbar} role="group" aria-label="Deck filters">
    <div className={styles.search}>
      <Icon name="search" size={16} />
      <TextField type="search" aria-label="Find a deck" value={search}
        onChange={event => onSearch(event.target.value)} placeholder="Deck or commander name" />
    </div>
    <Select fitLabel filterActive={category !== "all"} aria-label="Lifecycle" options={[{ value: "all", label: "All lifecycles" }, ...DECK_CATEGORY_OPTIONS.map(({ value, label }) => ({ value, label }))]} value={category} onChange={onCategory} />
    {playableOnly !== null && <Select fitLabel filterActive={playableOnly} aria-label="Live games" options={[{ value: "all", label: "All decks" }, { value: "playable", label: "Playable now" }]}
      value={playableOnly ? "playable" : "all"} onChange={value => onPlayableOnly(value === "playable")} />}
    <Text className={styles.count} size="sm" tone="muted" role="status">{filtered ? `${shown} of ${total} decks` : `${total} decks`}</Text>
    {filtered && <Button variant="ghost" onClick={() => { onSearch(""); onCategory("all"); onPlayableOnly(false); }}>Clear filters</Button>}
    {switcher}
  </div>;
}
