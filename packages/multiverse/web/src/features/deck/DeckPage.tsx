import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
// The deck view. The list is home: the header, the add bar, the proposal
// banner and the side panel all sit around it and none of them covers it.
// This file only composes — each region is its own component and reads the
// deck through the two stores — and owns the keyboard shortcuts, since they
// cut across regions.

import { useCallback, useEffect, useRef, useState } from "react";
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
import { ProposalBanner } from "./ProposalBanner.tsx";
import { DeckViewProvider } from "./DeckViewContext.ts";
import { useDeckView } from "./useDeckView.ts";
import { useReportFocus } from "../../app/useReportFocus.ts";
import { useReview } from "./useReview.tsx";
import { focusReviewArrival } from "./reviewArrival.ts";
import { firstUnitOf, proposalParam } from "../../domain/reviewStart.ts";
import styles from "./DeckPage.module.css";
import { useDeckHeaderScroll } from "./useDeckHeaderScroll.ts";
import { useScrolledDeckHero } from "./useScrolledDeckHero.ts";
import { DeckScrollHeading } from "./DeckScrollHeading.tsx";

export function DeckPage({ deckId, review = false }: { deckId: number; review?: boolean }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <DeckUiProvider>
        <DeckGate startInReview={review} />
      </DeckUiProvider>
    </DeckProvider>
  );
}

function DeckGate({ startInReview }: { startInReview: boolean }) {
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
  return <DeckScreen startInReview={startInReview} />;
}

// Below this many cards (commanders included) a deck is fresh: it offers other
// players' Public decks with its first commander as a starting point.
const FRESH_DECK = 20;

function DeckScreen({ startInReview }: { startInReview: boolean }) {
  const page = useDeckHeaderScroll();
  const state = useDeckState();
  const ui = useDeckUi();
  const { hero, passed } = useScrolledDeckHero(ui.reviewing);
  useEffect(() => {
    if (new URLSearchParams(location.search).get("import") === "1") {
      ui.openDialog("import");
      navigate({ page: "deck", deckId: state.deck.id }, { replace: true });
    }
  }, [ui.openDialog, state.deck.id]);
  // Only this deck's and the global memories can mark its rows (contract §7).
  const memories = useQuery(() => api.deckMemories(state.deck.id), [state.deck.id], { resources: ["memories"], deckId: state.deck.id });
  const view = useDeckView(memories.data ?? undefined);
  const review = useReview(view.units);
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
        state.cards.find((c) => c.name === name) ??
        state.proposals.flatMap((p) => p.items).find((i) => i.card_name === name);
      if (known) return openCardPanel({ oracleId: known.oracle_id, name }, invoker);
      openCardPanel(lookup(name).then(card => card?.oracle_id ? { oracleId: card.oracle_id, name } : null), invoker);
    },
    [state.cards, state.proposals, lookup, openCardPanel],
  );

  const pending = state.deck.category !== "archived" && view.units.length > 0;

  // Arriving from the inbox: go straight into the review it linked to.
  const { startReview, setCursor } = ui;
  const arriving = useRef(false);
  useEffect(() => {
    if (startInReview && pending) {
      arriving.current = true;
      startReview();
    }
    // Once, on arrival; later decisions must not restart it.
    // (pending is read at mount only.)
  }, [startInReview, startReview]);
  // Cursor changes render the chosen card before the next animation frame.
  // Reveal the list first, then focus the decision without moving its ancestors.
  useEffect(() => {
    if (!ui.reviewing || !arriving.current) return;
    arriving.current = false;
    const index = firstUnitOf(view.units, proposalParam(location.search));
    const unit = view.units[index];
    setCursor(index);
    if (!unit) return;
    let focusFrame = 0;
    const frame = requestAnimationFrame(() => {
      // An inbox handoff explicitly asks for the selected proposal's controls.
      // On tablets this opens the existing sheet after revealing the card.
      window.dispatchEvent(new Event("deck-details"));
      focusFrame = requestAnimationFrame(() => focusReviewArrival(document, unit.key));
    });
    return () => { cancelAnimationFrame(frame); cancelAnimationFrame(focusFrame); };
  }, [ui.reviewing, setCursor]);

  // Review shortcuts act in the list or the Review destination, never from
  // another focused panel view whose visible controls describe another task.
  function canReview(event: KeyboardEvent) {
    const inPanel = event.target instanceof Element && event.target.closest("[data-deck-panel]");
    return ui.reviewing && (!inPanel || (!ui.openCard && ui.tab === "review"));
  }

  // "Accept all left" asks for confirmation in the banner first.
  const [confirmingAll, setConfirmingAll] = useState(false);
  useEffect(() => { if (!ui.reviewing) setConfirmingAll(false); }, [ui.reviewing]);

  useHotkeys({
    // Escape backs out one layer at a time, innermost first.
    escape: (e) => {
      ui.cancelCardLookup();
      if (confirmingAll) setConfirmingAll(false);
      else if (ui.openCard) ui.openCardPanel(null);
      else if (ui.rejecting) ui.setRejecting(null);
      else if (ui.selected.length) {
        if (e.target instanceof Element && e.target.closest("[data-deck-selection]")) {
          page.current?.querySelector<HTMLElement>("[data-deck-list]")?.focus({ preventScroll: true });
        }
        ui.clearSelection();
      } else if (ui.reviewing) ui.stopReview();
    },
    enter: (e) => pending && !ui.reviewing && !pressesFocusedControl(e) && ui.startReview(),
    j: (event) => canReview(event) && ui.setCursor(Math.min(ui.cursor + 1, view.units.length - 1)),
    k: (event) => canReview(event) && ui.setCursor(ui.cursor - 1),
    a: (event) => canReview(event) && review.current && void review.accept(review.current),
    r: (e) => {
      if (!canReview(e) || !review.current) return;
      e.preventDefault(); // or the "r" lands in the reason field it opens
      ui.setRejecting(review.current.key);
    },
    "shift+a": (event) => canReview(event) && setConfirmingAll(true),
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
        <div ref={page} data-deck-page data-scrolled-heading={passed || undefined} data-reviewing={ui.reviewing && view.units.length > 0 || undefined} className={styles.page}>
          <DeckScrollHeading deck={state.deck} shown={passed} />
          {state.deck.category !== "archived" && <ProposalBanner tablet units={view.units} review={review} confirmingAll={confirmingAll} setConfirmingAll={setConfirmingAll} />}
          <div data-deck-compact className={styles.compact}><DeckHeader compact /></div>
          <div ref={hero} data-deck-hero><DeckHeader /></div>
          <div data-deck-workspace className={styles.workspace}>
            <DeckToolbar />
            {state.deck.category !== "archived" && <ProposalBanner units={view.units} review={review} confirmingAll={confirmingAll} setConfirmingAll={setConfirmingAll} />}
            <DeckBody
              list={
                <>
                  <DeckFilterSummary />
                  <DeckList view={view} EditorEffects={DeckListEditorEffects} starter={alone ? undefined : starter}
                    emptyAction={state.deck.category === "archived" ? undefined : <>{importList}{starter}</>} />
                  {state.deck.category !== "archived" && <SelectionBar />}
                </>
              }
              panel={<DeckPanel view={view} review={review} />}
            />
          </div>
          <div className={styles.scrollTail} aria-hidden="true" />
          {review.confirmation}
          <DeckDialogs />
        </div>
      </DeckViewProvider>
    </CardOpenProvider>
  );
}
