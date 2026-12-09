import { ColorIdentity, CardRef, DeckArt } from "../../mtg/index.ts";
// A deck on a phone (contract §11): the same read-only composition as a shared
// page, fed by the owner's own deck. Waiting changes open their review page,
// which is the only place a phone writes to a deck. The deck store refetches
// on the live stream, so an agent's new proposal appears without a reload.

import { useMemo } from "react";
import { href, useScrollRestore } from "../../app/routes.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import { fromOwner } from "../../domain/readOnlyDeck.ts";
import { DeckProvider, ReadOnlyDeck, useDeck, useDeckView, DeckScrollHeading, useScrolledDeckHero, WaitingStrip } from "../deck/index.ts";
import { Banner, ButtonLink, Chip, EmptyState, ErrorPanel, Icon, Loading } from "../../ui/index.ts";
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
  const model = useMemo(() => fromOwner(state!), [state]);
  const deck = state!.deck;
  const edits = state!.document_edits.filter((e) => e.group_id == null || e.group_id === e.id).length;
  return (
    <ReadOnlyDeck
      model={model}
      useView={useDeckView}
      header={<>
        <DeckScrollHeading deck={deck} shown={passed} />
        <div ref={hero}>
        <DeckArt cards={state!.cards.filter(c => c.role === "commander" && !c.maybe)} identity={deck.color_identity} variant="banner" priority="auto"><header className={styles.head}>
          <div className={styles.navigation}>
            <a className={styles.back} href={href({ page: "decks" })}><Icon name="back" /> Decks</a>
            {deck.category === "archived" && <p className={styles.archiveNotice}>Read-only. Switch to Paper or Theorycrafted, or fork to edit.</p>}
          </div>
          <div className={styles.top}>
            <h1 className={styles.title}>{deck.name}</h1>
             <Chip className={styles.lifecycle}>{DECK_CATEGORY_LABELS[deck.category]}</Chip>
          </div>
          <div className={styles.commanders}>
            {state!.cards.filter(c => c.role === "commander" && !c.maybe).map(c => <CardRef key={c.oracle_id} name={c.name} card={c} />)}
            <ColorIdentity colors={deck.color_identity} />
          </div>
          <a className={styles.readDeck} href="#deck-list">Read deck · {model.list.computed.card_count} cards</a>
          {deck.visibility !== "private" && deck.slug && <div className={styles.meta}>
            <a href={href({ page: "shared", slug: deck.slug })}><Icon name={VISIBILITY_ICON[deck.visibility]} /> {VISIBILITY_LABEL[deck.visibility]} page</a>
          </div>}
        </header></DeckArt>
        </div>
        {edits > 0 && (
          <Banner tone="neutral" actions={<a className={styles.reviewInbox} href={href({ page: "inbox" })}>Review in inbox</a>}>
            {edits} proposed brief {edits === 1 ? "edit waits" : "edits wait"} for you.
          </Banner>
        )}
      </>}
      notice={<WaitingStrip className={styles.waiting} />}
    />
  );
}
