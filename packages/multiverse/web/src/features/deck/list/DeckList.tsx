// The deck as a list (contract §5): commanders first, then the groups in columns,
// then the sideboard, the maybe list and the tokens the deck makes. A find query or tag
// filter hides the rows, groups,
// sideboard and maybe cards that do not match, and the tokens no matching card makes;
// totals elsewhere keep describing the whole deck.

import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useMemo, useRef, type ComponentType, type ReactNode } from "react";
import { matchCount, noMatchesLine } from "../../../domain/deckSearch.ts";
import { costOf } from "../../../domain/price.ts";
import { EmptyState, Text } from "../../../ui/index.ts";
import { useDeckList } from "../DeckListStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import type { DeckViewModel } from "../useDeckView.ts";
import type { DeckListEditorEffectsProps } from "./DeckListEditorEffects.ts";
import { GroupBlock } from "./GroupBlock.tsx";
import { markLabel, Mark, type MarkKind } from "./Mark.tsx";
import { MaybeList } from "./MaybeList.tsx";
import { Sideboard } from "./Sideboard.tsx";
import { TokenList } from "./TokenList.tsx";
import { useContinuedGroups } from "./useContinuedGroups.ts";
import styles from "./DeckList.module.css";

const LEGEND: MarkKind[] = ["illegal", "unplayable", "memory"];


export function DeckList({ view, emptyAction, starter, EditorEffects }: {
  view: DeckViewModel;
  emptyAction?: ReactNode;
  /** A fresh deck's quiet way to other players' decks, under the list. */
  starter?: ReactNode;
  EditorEffects?: ComponentType<DeckListEditorEffectsProps>;
}) {
  const { state, readOnly, viewer } = useDeckList();
  const ui = useDeckUi();
  const scroll = useRef<HTMLDivElement>(null);
  const [cols, continued] = useContinuedGroups();
  const { layout, marks, matches } = view;
  const filter = matches.active ? matches : undefined;

  // Totals always describe the full deck, independent of the filter.
  const commanderCost = useMemo(() => costOf(view.layout.commanders), [view.layout.commanders]);
  const companionCost = useMemo(() => costOf(view.layout.companions), [view.layout.companions]);

  // The legend names only the markers drawn on the rows now in the list.
  const legend = useMemo(() => {
    const ids = new Set<string>();
    const card = (id: string) => { if (!filter || filter.cardIds.has(id)) ids.add(id); };
    for (const c of [...layout.commanders, ...layout.companions, ...layout.side]) card(c.oracle_id);
    for (const g of layout.groups) {
      for (const c of g.cards) card(c.oracle_id);
      if (!filter) for (const c of [...(g.secondaryCards ?? []), ...(g.commandZoneCards ?? [])]) ids.add(c.oracle_id);
    }
    const shown = [...ids].map((id) => marks.get(id));
    return LEGEND.filter((kind) => shown.some((m) => kind === "memory" ? m?.memories : m?.[kind]));
  }, [layout, filter, marks]);

  const nothingToShow = state.cards.length === 0 && !layout.groups.some(group => group.proposedAdds?.length);
  const nothingMatches = !!filter && matchCount(filter) === 0;

  const commanderOnly = !filter && layout.groups.length === 0 && layout.side.length === 0 && layout.maybe.length === 0 && layout.companions.length === 0;
  const start = emptyAction && (nothingToShow || commanderOnly) && (
    <section className={styles.start}>
      <h2>{nothingToShow ? "Start your deck" : `Fill the other ${Math.max(0, formatOf(state.deck.format).deck.min - layout.commanders.length)}`}</h2>
      <div className={styles.actions}>{emptyAction}</div>
    </section>
  );
  const markerKey = !viewer && legend.length > 0 && <p className={styles.legend}>
    {legend.map((kind) => (
      <Text key={kind} tone="faint" size="xs" className={styles.legendItem}>
        <Mark kind={kind} decorative /> {markLabel(kind, state.deck.format)}
      </Text>
    ))}
  </p>;

  return <>
    <div
      ref={scroll}
      data-deck-list={!readOnly ? "true" : undefined}
      role={readOnly ? undefined : "region"}
      aria-label={readOnly ? undefined : "Deck list"}
      tabIndex={readOnly ? undefined : -1}
      className={readOnly ? styles.flow : styles.scroll}
    >
      <div data-deck-list-content data-starting={start ? "" : undefined} className={styles.content}>
        {nothingToShow ? (
          start || <EmptyState icon="decks" title="No cards yet" />
        ) : nothingMatches ? (
          <p className={styles.noMatches}>{noMatchesLine(ui.searchTerm, ui.tagIds.length > 0 || (!!view.live && view.live.value !== "all"))}</p>
        ) : (
          <>
            <div className={styles.frame}>
              <div ref={cols} data-card-list className={styles.cols}>
                {(formatOf(state.deck.format).commanders || layout.commanders.length > 0) && <GroupBlock
                  filter={filter}
                  title="Commander"
                  cost={commanderCost}
                  cards={layout.commanders}
                  marks={marks}
                  bold
                  empty={
                    <p className={styles.hint}>
                      No commander yet.
                    </p>
                  }
                />}
                {layout.groups.map((g) => (
                  <GroupBlock
                    filter={filter}
                    key={g.key}
                    title={g.title}
                    count={g.count}
                    target={g.target}
                    status={g.status}
                    delta={g.delta}
                    cost={g.cost}
                    cards={g.cards}
                    proposedAdds={g.proposedAdds}
                    secondaryCards={g.secondaryCards}
                    commandZoneCards={g.commandZoneCards}
                    primaryCount={g.primaryCount}
                    secondaryCount={g.secondaryCount}
                    marks={marks}
                    empty={<p className={styles.hint}>Nothing filed here.</p>}
                  />
                ))}
                {layout.companions.length > 0 && (
                  <GroupBlock
                    filter={filter}
                    title="Companion"
                    cost={companionCost}
                    cards={layout.companions}
                    marks={marks}
                  />
                )}
              </div>
              {/* A long group's name at the top of each column it continues into.
                  Not a heading: the group already has one in the outline. */}
              {continued.map((c) => (
                <div key={c.key} className={styles.continued} style={{ top: c.top, left: c.left, width: c.width }} aria-hidden="true">
                  <span className={styles.continuedTitle}>{c.title}, continued</span>
                </div>
              ))}
            </div>
            {start && markerKey}
            {start || (starter && !filter && <div className={styles.starter}>{starter}</div>)}
            <Sideboard cards={layout.side} marks={marks} filter={filter} />
            <MaybeList cards={layout.maybe} filter={filter} />
            <TokenList filter={filter} />
            {!start && markerKey}
          </>
        )}
      </div>
    </div>
    {EditorEffects && <EditorEffects scroll={scroll} filterActive={matches.active} />}
  </>;
}
