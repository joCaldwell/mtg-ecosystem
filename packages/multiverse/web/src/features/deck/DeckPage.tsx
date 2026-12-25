import { GuestRecovery } from "./GuestSave.tsx";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
// The deck view. The list stays in place beside the side panel, including
// while the owner reviews proposals.
// This file only composes — each region is its own component and reads the
// deck through the two stores — and owns the keyboard shortcuts, since they
// cut across regions.

import { lazy, Suspense, useCallback, useEffect, useMemo } from "react";
import { href, navigate } from "../../app/routes.ts";
import { CardOpenProvider, useCardLookup } from "../../mtg/index.ts";
import { Button, ButtonLink, EmptyState, ErrorPanel, Icon, Loading, Page, pressesFocusedControl, useHotkeys } from "../../ui/index.ts";
import { DeckBody } from "./DeckBody.tsx";
const DeckDialogs = lazy(() => import("./dialogs/DeckDialogs.tsx").then(m => ({ default: m.DeckDialogs })));
import { DeckHeader } from "./DeckHeader.tsx";
import { DeckProvider, useDeck, useDeckState } from "./DeckStore.tsx";
import { DeckToolbar } from "./DeckToolbar.tsx";
import { DeckFilterSummary } from "./DeckFilterSummary.tsx";
import { DeckUiProvider, useDeckUi } from "./DeckUi.tsx";
import { DeckList } from "./list/DeckList.tsx";
import { DeckListEditorEffects } from "./list/DeckListEditorEffects.ts";
import { SelectionBar } from "./list/SelectionBar.tsx";
import { DeckPanel } from "./panel/DeckPanel.tsx";
import { DeckReviewAction } from "./DeckReviewAction.tsx";
import { deckEdits } from "../../domain/inbox.ts";
import { DeckViewProvider } from "./DeckViewContext.ts";
import { useDeckView } from "./useDeckView.ts";
import { useReportFocus } from "../../app/useReportFocus.ts";
import { edhrecCommanderUrl } from "../../domain/commander.ts";
import { waitingDeckChanges } from "../../domain/changeReview.ts";
import styles from "./DeckPage.module.css";
import { useDeckHeaderScroll } from "./useDeckHeaderScroll.ts";
import { useScrolledDeckHero } from "./useScrolledDeckHero.ts";
import { DeckScrollHeading } from "./DeckScrollHeading.tsx";

export function DeckPage({ deckId }: { deckId: number }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <DeckGate />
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
  const edits = deckEdits(state.document_edits);
  const initialTab = edits.brief.length ? "brief" : edits.power.length ? "power" : undefined;
  return <DeckUiProvider list={state} initialTab={initialTab}><DeckScreen edits={edits} /></DeckUiProvider>;
}

// Below this many cards (commanders included) a deck is fresh: it offers other
// players' Public decks with its first commander as a starting point.
const FRESH_DECK = 20;

function DeckScreen({ edits }: { edits: ReturnType<typeof deckEdits> }) {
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
  const memories = useQuery(() => state.deck.id < 0 ? Promise.resolve(null) : api.deckMemories(state.deck.id), [state.deck.id], { resources: ["memories"], deckId: state.deck.id });
  const waitingChanges = useMemo(() => waitingDeckChanges(state), [state]);
  const reviewAdds = useMemo(() => ui.reviewing ? waitingChanges.flatMap(change => change.adds) : undefined, [ui.reviewing, waitingChanges]);
  const reviewCuts = useMemo(() => ui.reviewing
    ? new Set(waitingChanges.flatMap(change => change.cuts.map(item => item.oracle_id)))
    : undefined, [ui.reviewing, waitingChanges]);
  const view = useDeckView(memories.data ?? undefined, reviewAdds);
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

  const review = <DeckReviewAction count={waitingChanges.length} onOpen={ui.openReview} />;

  useHotkeys({
    // Escape backs out one layer at a time, innermost first.
    escape: (e) => {
      ui.cancelCardLookup();
      if (ui.openCard) ui.openCardPanel(null);
      else if (ui.reviewing) ui.closeReview();
      else if (ui.selected.length) {
        if (e.target instanceof Element && e.target.closest("[data-deck-selection]")) {
          page.current?.querySelector<HTMLElement>("[data-deck-list]")?.focus({ preventScroll: true });
        }
        ui.clearSelection();
      }
    },
    // Enter opens the review of waiting changes.
    enter: (e) => {
      if (!ui.reviewing && waitingChanges.length && !pressesFocusedControl(e)) {
        e.preventDefault();
        ui.openReview();
      }
    },
  });

  const [leader] = view.layout.commanders;
  const editable = state.deck.category !== "archived";
  const browse = leader && editable && state.computed.card_count < FRESH_DECK
    ? `${href({ page: "browse" })}?commander=${encodeURIComponent(leader.oracle_id)}`
    : undefined;

  return (
    <CardOpenProvider onOpen={openByName}>
      <DeckViewProvider value={{ ...view, reviewCuts }}>
        <div ref={page} data-deck-page data-scrolled-heading={passed || undefined} className={styles.page}>
          <DeckScrollHeading deck={state.deck} shown={passed} review={review} />
          <div data-deck-compact className={styles.compact}><DeckHeader compact review={review} /></div>
          <div ref={hero} data-deck-hero><DeckHeader review={review} /></div>
          <div data-deck-workspace className={styles.workspace}>
            {state.deck.id < 0 && <GuestRecovery />}
            <DeckBody
              toolbar={<DeckToolbar />}
              list={
                <>
                  <DeckFilterSummary />
                  <DeckList view={view} EditorEffects={DeckListEditorEffects}
                    starter={browse && <ButtonLink variant="ghost" href={browse}>See public {leader.name} decks</ButtonLink>}
                    emptyAction={editable && <>
                      <Button icon={<Icon name="import" />} onClick={() => ui.openDialog("import")} aria-haspopup="dialog">Import a list</Button>
                      {browse && <>
                        <ButtonLink icon={<Icon name="globe" />} href={browse}
                          aria-label={`Browse public decks with ${leader.name}`}>Browse public decks</ButtonLink>
                        <ButtonLink icon={<Icon name="arrowUp" className={styles.external} />} href={edhrecCommanderUrl(leader.name)}
                          target="_blank" rel="noopener noreferrer" aria-label={`View on EDHREC for ${leader.name} (opens in a new tab)`}>
                          View on EDHREC
                        </ButtonLink>
                        {state.deck.id > 0 && <ButtonLink icon={<Icon name="bot" />} href={`${href({ page: "settings" })}#connections`}>Work with an AI agent</ButtonLink>}
                      </>}
                    </>} />
                  {editable && <SelectionBar />}
                </>
              }
              panel={<DeckPanel edits={edits} />}
            />
          </div>
          <div className={styles.scrollTail} aria-hidden="true" />
          {ui.dialog && <Suspense fallback={null}><DeckDialogs /></Suspense>}
        </div>
      </DeckViewProvider>
    </CardOpenProvider>
  );
}
