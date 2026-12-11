import { useRef } from "react";
import { Icon, IconButton, Select, Text, TextField } from "../../ui/index.ts";
import type { SortBy } from "../../domain/cards.ts";
import type { GroupBy } from "../../domain/grouping.ts";
import { LIVE_FILTER_LABEL, type LiveFilter } from "../../domain/liveFilter.ts";
import { useSharedDeckView } from "./DeckViewContext.ts";
import { AddBar } from "./AddBar.tsx";
import { DeckTagFilter } from "./DeckTagFilter.tsx";
import { useDeckState } from "./DeckStore.tsx";
import { useDeckUi } from "./DeckUi.tsx";
import styles from "./DeckToolbar.module.css";

const GROUP_OPTIONS: Array<{ value: GroupBy; label: string }> = [
  { value: "slot", label: "Slots" },
  { value: "type", label: "Card type" },
];

const SORT_OPTIONS: Array<{ value: SortBy; label: string; title: string }> = [
  { value: "curve", label: "Mana value", title: "Cheapest to cast first, then by name" },
  { value: "name", label: "Name", title: "A to Z" },
  { value: "price", label: "Price", title: "Most expensive first; cards with no price last" },
];

const LIVE_OPTIONS = (["all", "playable", "unplayable"] as const).map(value => ({ value, label: LIVE_FILTER_LABEL[value] }));

export function DeckToolbar() {
  const ui = useDeckUi();
  const { playable, live } = useSharedDeckView();
  const readOnly = useDeckState().deck.category === "archived";
  const search = useRef<HTMLInputElement>(null);
  return (
    <div className={styles.toolbar}>
      {!readOnly && <div className={styles.add}><AddBar /></div>}
      <div className={styles.view} role="group" aria-label="Deck view controls">
        <div className={styles.filters}>
          <div className={styles.search}>
            <Icon name="search" size={14} />
            <TextField
              ref={search}
              data-deck-filter-input
              type="search"
              aria-label="Search this deck"
              placeholder="Find in this deck…"
              className={styles.searchInput}
              autoComplete="off"
              spellCheck={false}
              autoCapitalize="none"
              autoCorrect="off"
              value={ui.searchTerm}
              onChange={(e) => ui.setSearchTerm(e.target.value)}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
                if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  ui.setSearchTerm("");
                }
              }}
            />
            {ui.searchTerm && (
              <IconButton
                label="Clear deck search"
                onClick={() => {
                  ui.setSearchTerm("");
                  search.current?.focus();
                }}
              >
                <Icon name="close" />
              </IconButton>
            )}
          </div>
          <DeckTagFilter />
        </div>
        <div className={styles.layout}>
          <label className={styles.choice}><Text size="sm" tone="muted">Group</Text>
            <Select fitLabel aria-label="Group the list" options={GROUP_OPTIONS} value={ui.groupBy} onChange={value => ui.setGroupBy(value as GroupBy)} />
          </label>
          <label className={styles.choice}><Text size="sm" tone="muted">Sort</Text>
            <Select fitLabel aria-label="Sort cards in each group" options={SORT_OPTIONS} value={ui.sortBy} onChange={value => ui.setSortBy(value as SortBy)} />
          </label>
          {playable && live && <label className={styles.choice}><Text size="sm" tone="muted">Live games</Text>
            <Select fitLabel filterActive={live.value !== "all"} aria-label="Show cards by whether live games play them now" options={LIVE_OPTIONS} value={live.value} onChange={value => live.set(value as LiveFilter)} />
          </label>}
        </div>
      </div>
    </div>
  );
}
