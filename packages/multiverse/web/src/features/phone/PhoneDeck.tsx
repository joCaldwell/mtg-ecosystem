import { deckFace } from "../../domain/commander.ts";
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useFolders } from "../../app/Folders.tsx";
import { ColorIdentity, CardRef, DeckPlate } from "../../mtg/index.ts";
// A deck on a phone (contract §11): the same read-only composition as a shared
// page, fed by the owner's own deck. Waiting changes open their review page,
// and printing choices open from a card. The deck store refetches
// on the live stream, so an agent's new proposal appears without a reload.

import { useMemo } from "react";
import { href, useScrollRestore } from "../../app/routes.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import { waitingDeckChanges } from "../../domain/changeReview.ts";
import { fromOwner } from "../../domain/readOnlyDeck.ts";
import { EditCount } from "../../app/Inbox.tsx";
import { deckEdits } from "../../domain/inbox.ts";
import { OwnerPrinting, PriceLink, DeckProvider, ReadOnlyDeck, useDeck, useDeckView, DeckScrollHeading, useScrolledDeckHero, DeckReviewAction } from "../deck/index.ts";
import { Button, ButtonLink, Chip, EmptyState, ErrorPanel, Icon, Loading } from "../../ui/index.ts";
import styles from "./PhoneDeck.module.css";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../../domain/visibility.ts";

export function PhoneDeck({ deckId }: { deckId: number }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <Gate />
    </DeckProvider>
  );
}

function Gate() {
  const { state, missing, loadError, retry } = useDeck();
  if (missing)
    return <EmptyState heading="h1" icon="decks" title="This deck does not exist" action={<ButtonLink href={href({ page: "decks" })}>Back to your decks</ButtonLink>} />;
  if (!state && loadError)
    return <ErrorPanel heading="h1" title="Couldn't load this deck" onRetry={retry}>{loadError.message}</ErrorPanel>;
  if (!state) return <Loading />;
  return <Deck />;
}

function Deck() {
  const { state } = useDeck();
  const { hero, passed } = useScrolledDeckHero();
  useScrollRestore(true);
  const { folderOf, layout, edit } = useFolders();
  const model = useMemo(() => fromOwner(state!), [state]);
  const deck = state!.deck;
  const commanders = state!.cards.filter(c => c.role === "commander" && !c.maybe);
  const { brief, power } = deckEdits(state!.document_edits);
  const review = <>
    {brief.length > 0 && <a className={styles.edit} href={href({ page: "inbox", entry: `edit-${brief[0].id}` })}>Brief <EditCount count={brief.length} /></a>}
    {power.length > 0 && <a className={styles.edit} href={href({ page: "inbox", entry: `edit-${power[0].id}` })}>Power <EditCount count={power.length} /></a>}
    <DeckReviewAction count={waitingDeckChanges(state!).length} href={href({ page: "review", deckId: deck.id })} />
  </>;
  return (
    <ReadOnlyDeck
      model={model}
      printingAction={card => <OwnerPrinting card={card} editable={deck.category !== "archived"} />}
      useView={useDeckView}
      header={<>
        <DeckScrollHeading deck={deck} shown={passed} review={review} />
        <div ref={hero}><header className={styles.head}>
          <div className={styles.navigation}>
            <a className={styles.back} href={href({ page: "decks" })}><Icon name="back" /> Decks</a>
            {deck.category === "archived" && <p className={styles.archiveNotice}>Read-only. Switch to Paper or Theorycrafted, or fork to edit.</p>}
            {review}
          </div>
          <div className={styles.lead}>
            <DeckPlate cards={deckFace(deck, state!.cards)} identity={deck.color_identity} priority="high" />
            <div className={styles.named}>
              <h1 className={styles.title}>{deck.name}</h1>
              {commanders.length > 0 && <p className={styles.commanders}>
                {commanders.map((c, i) => <span key={c.oracle_id}>{i > 0 && " and "}<CardRef name={c.name} card={c} /></span>)}
              </p>}
              <Chip>{DECK_CATEGORY_LABELS[deck.category]}</Chip><Chip>{formatOf(deck.format).name}</Chip>
              {layout.folders.length > 0 && <Button size="sm" variant="ghost" icon={<Icon name="folder" />} onClick={() => edit({ kind: "move", deck: deck.id })}>
                {folderOf(deck.id)?.name ?? "Unfiled"}
              </Button>}
            </div>
          </div>
          <p className={styles.facts}>
            <ColorIdentity colors={deck.color_identity} />
            <a href="#deck-list">{model.list.computed.card_count} of {formatOf(deck.format).deck.min} cards{model.list.computed.side_count > 0 && `, ${model.list.computed.side_count} sideboard`}</a>
            {deck.visibility !== "private" && deck.slug && <a href={href({ page: "shared", slug: deck.slug })}><Icon name={VISIBILITY_ICON[deck.visibility]} /> {VISIBILITY_LABEL[deck.visibility]} page</a>}
          </p>
          {state!.computed.chosen && <PriceLink state={state!} />}
        </header></div>
      </>}
    />
  );
}
