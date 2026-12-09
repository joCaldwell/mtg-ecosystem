import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
// The deck view. The list is home: the header, the add bar, the line saying
// changes are waiting and the side panel all sit around it and none covers it.
// This file only composes — each region is its own component and reads the
// deck through the two stores — and owns the keyboard shortcuts, since they
// cut across regions.

import { useCallback, useEffect } from "react";
import { href, navigate } from "../../app/routes.ts";
import { CardOpenProvider, useCardLookup } from "../../mtg/index.ts";
import { Button, ButtonLink, EmptyState, ErrorPanel, Loading, Page, pressesFocusedControl, useHotkeys } from "../../ui/index.ts";
import { DeckBody } from "./DeckBody.tsx";
import { DeckDialogs } from "./dialogs/DeckDialogs.tsx";
import { DeckHeader } from "./DeckHeader.tsx";
import { DeckProvider, useDeck, useDeckState } from "./DeckStore.tsx";
import { DeckToolbar } from "./DeckToolbar.tsx";
import { DeckFilterSummary } from "./DeckFilterSummary.tsx";
import { DeckUiProvider, useDeckUi } from "./DeckUi.tsx";
import { DeckList } from "./list/DeckList.tsx";
import { DeckListEditorEffects } from "./list/DeckListEditorEffects.ts";
import { SelectionBar } from "./list/SelectionBar.tsx";
import { DeckPanel } from "./panel/DeckPanel.tsx";
import { WaitingStrip } from "./WaitingStrip.tsx";
import { DeckViewProvider } from "./DeckViewContext.ts";
import { useDeckView } from "./useDeckView.ts";
import { useReportFocus } from "../../app/useReportFocus.ts";
import { changesOf, waitingProposals } from "../../domain/changeReview.ts";
import styles from "./DeckPage.module.css";
import { useDeckHeaderScroll } from "./useDeckHeaderScroll.ts";
import { useScrolledDeckHero } from "./useScrolledDeckHero.ts";
import { DeckScrollHeading } from "./DeckScrollHeading.tsx";

export function DeckPage({ deckId }: { deckId: number }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <DeckUiProvider>
        <DeckGate />
      </DeckUiProvider>
    </DeckProvider>
  );
}

function DeckGate() {
  const { state, missing, loadError, retry } = useDeck();
  if (missing)
    return (
      <Page>
        <EmptyState heading="h1" icon="decks" title="This deck does not exist"
          action={<ButtonLink href={href({ page: "decks" })}>Back to all decks</ButtonLink>} />
      </Page>
    );
  if (!state && loadError) return <Page>{loadError.status === 403
    ? <ErrorPanel heading="h1" title="This deck belongs to someone else" action={<ButtonLink size="sm" href={href({ page: "decks" })}>Your decks</ButtonLink>} />
    : <ErrorPanel heading="h1" title="Couldn't load this deck" onRetry={retry}>{loadError.message}</ErrorPanel>}</Page>;
  if (!state) return <Loading />;
  return <DeckScreen />;
}

// Below this many cards (commanders included) a deck is fresh: it offers other
// players' Public decks with its first commander as a starting point.
const FRESH_DECK = 20;

function DeckScreen() {
  const page = useDeckHeaderScroll();
  const state = useDeckState();
  const ui = useDeckUi();
  const { hero, passed } = useScrolledDeckHero();
  useEffect(() => {
    if (new URLSearchParams(location.search).get("import") === "1") {
      ui.openDialog("import");
      navigate({ page: "deck", deckId: state.deck.id }, { replace: true });
    }
  }, [ui.openDialog, state.deck.id]);
  // Only this deck's and the global memories can mark its rows (contract §7).
  const memories = useQuery(() => api.deckMemories(state.deck.id), [state.deck.id], { resources: ["memories"], deckId: state.deck.id });
  const view = useDeckView(memories.data ?? undefined);
  const { lookup, prime } = useCardLookup();

  useReportFocus(state.deck.id, state.deck.name, ui.selected);

  // The deck's own cards never need a request to show their hover card.
  useEffect(() => prime(state.cards), [prime, state.cards]);

  // Any card named anywhere on this screen opens in the side panel, whether
  // or not it is in the deck.
  const { openCardPanel } = ui;
  const openByName = useCallback(
    (name: string, invoker: HTMLButtonElement) => {
      const known =
        state.cards.find((c) => c.name === name);
      if (known) return openCardPanel({ oracleId: known.oracle_id, name }, invoker);
      openCardPanel(lookup(name).then(card => card?.oracle_id ? { oracleId: card.oracle_id, name } : null), invoker);
    },
    [state.cards, lookup, openCardPanel],
  );

  const pending = state.deck.category !== "archived" && waitingProposals(state.proposals).some((p) => changesOf(p).length > 0);

  useHotkeys({
    // Escape backs out one layer at a time, innermost first.
    escape: (e) => {
      ui.cancelCardLookup();
      if (ui.openCard) ui.openCardPanel(null);
      else if (ui.selected.length) {
        if (e.target instanceof Element && e.target.closest("[data-deck-selection]")) {
          page.current?.querySelector<HTMLElement>("[data-deck-list]")?.focus({ preventScroll: true });
        }
        ui.clearSelection();
      }
    },
    // Enter opens the review of waiting changes.
    enter: (e) => pending && !pressesFocusedControl(e) && navigate({ page: "review", deckId: state.deck.id }),
  });

  const { commanders: [leader], groups, maybe, companions } = view.layout;
  const starter = leader && state.deck.category !== "archived" && state.computed.card_count < FRESH_DECK
    ? <ButtonLink variant="ghost" href={`${href({ page: "browse" })}?commander=${encodeURIComponent(leader.oracle_id)}`}>See public {leader.name} decks</ButtonLink>
    : undefined;
  // Beside Import while the commander is alone (the list's empty state), else under the list.
  const alone = groups.length === 0 && maybe.length === 0 && companions.length === 0;
  const importList = <Button onClick={() => ui.openDialog("import")} aria-haspopup="dialog">Import a list</Button>;

  return (
    <CardOpenProvider onOpen={openByName}>
      <DeckViewProvider value={view}>
        <div ref={page} data-deck-page data-scrolled-heading={passed || undefined} className={styles.page}>
          <DeckScrollHeading deck={state.deck} shown={passed} />
          <div data-deck-compact className={styles.compact}><DeckHeader compact /></div>
          <div ref={hero} data-deck-hero><DeckHeader /></div>
          <div data-deck-workspace className={styles.workspace}>
            <DeckToolbar />
            <WaitingStrip />
            <DeckBody
              list={
                <>
                  <DeckFilterSummary />
                  <DeckList view={view} EditorEffects={DeckListEditorEffects} starter={alone ? undefined : starter}
                    emptyAction={state.deck.category === "archived" ? undefined : <>{importList}{starter}</>} />
                  {state.deck.category !== "archived" && <SelectionBar />}
                </>
              }
              panel={<DeckPanel />}
            />
          </div>
          <div className={styles.scrollTail} aria-hidden="true" />
          <DeckDialogs />
        </div>
      </DeckViewProvider>
    </CardOpenProvider>
  );
}
