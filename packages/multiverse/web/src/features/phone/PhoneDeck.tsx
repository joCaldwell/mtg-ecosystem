import { ColorIdentity, CardRef, DeckArt } from "../../mtg/index.ts";
// A deck on a phone (contract §11): the same read-only composition as a shared
// page, fed by the owner's own deck, with its pending proposals drawn in place
// and ruled on here. Accept and reject are the only writes a phone makes.
// The deck store refetches on the live stream, so an agent's new proposal
// appears without a reload.

import { useMemo } from "react";
import { href, useScrollRestore } from "../../app/routes.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import { pendingItems } from "../../domain/inbox.ts";
import { fromOwner } from "../../domain/readOnlyDeck.ts";
import { DeckProvider, ReadOnlyDeck, useDeck, useDeckView, DeckScrollHeading, useScrolledDeckHero } from "../deck/index.ts";
import { Banner, Button, ButtonLink, Chip, EmptyState, Icon, Loading } from "../../ui/index.ts";
import { PhoneDecisions } from "./PhoneDecisions.tsx";
import styles from "./PhoneDeck.module.css";

export function PhoneDeck({ deckId, proposalId }: { deckId: number; proposalId?: number }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <Gate proposalId={proposalId} />
    </DeckProvider>
  );
}

function Gate({ proposalId }: { proposalId?: number }) {
  const { state, missing, loadError, retry } = useDeck();
  if (missing)
    return <EmptyState heading="h1" icon="decks" title="This deck does not exist" action={<ButtonLink href={href({ page: "decks" })}>Back to your decks</ButtonLink>} />;
  if (!state && loadError)
    return <EmptyState heading="h1" icon="warning" title="This deck could not be loaded" action={<Button variant="primary" size="touch" onClick={retry}>Try again</Button>} />;
  if (!state) return <Loading />;
  return <Deck proposalId={proposalId} />;
}

function Deck({ proposalId }: { proposalId?: number }) {
  const { state, error, clearError } = useDeck();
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
        <DeckArt cards={proposalId ? [] : state!.cards.filter(c => c.role === "commander" && !c.maybe)} identity={deck.color_identity} variant="banner" priority="auto"><header className={styles.head}>
          <div className={styles.navigation}>
            <a className={styles.back} href={href({ page: proposalId ? "inbox" : "decks" })}><Icon name="back" /> {proposalId ? "Inbox" : "Decks"}</a>
            {deck.category === "archived" && <p className={styles.archiveNotice}>Read-only. Switch to Paper or Theorycrafted, or fork to edit.</p>}
          </div>
          <div className={styles.top}>
            <h1 className={styles.title}>{deck.name}</h1>
            {!proposalId && <> <Chip className={styles.lifecycle}>{DECK_CATEGORY_LABELS[deck.category]}</Chip></>}
          </div>
          {!proposalId && <div className={styles.commanders}>
            {state!.cards.filter(c => c.role === "commander" && !c.maybe).map(c => <CardRef key={c.oracle_id} name={c.name} card={c} />)}
            <ColorIdentity colors={deck.color_identity} />
          </div>}
          {!proposalId && <a className={styles.readDeck} href="#deck-list">Read deck · {model.list.computed.card_count} cards</a>}
          {!proposalId && deck.visibility !== "private" && deck.slug && <div className={styles.meta}>
            <a href={href({ page: "shared", slug: deck.slug })}><Icon name={deck.visibility === "public" ? "globe" : "link"} /> {deck.visibility === "public" ? "Public" : "Unlisted"} page</a>
          </div>}
        </header></DeckArt>
        </div>
        {error && <Banner tone="error" actions={<Button size="touch" variant="ghost" onClick={clearError}>Dismiss</Button>}>{error}</Banner>}
        {edits > 0 && !proposalId && (
          <Banner tone="agent" actions={<a className={styles.reviewInbox} href={href({ page: "inbox" })}>Review in inbox</a>}>
            {edits} proposed brief {edits === 1 ? "edit waits" : "edits wait"} for you.
          </Banner>
        )}
      </>}
      decisions={(view) => view.units.length > 0 && <section id="deck-proposals" className={styles.proposals} aria-label="Proposals" tabIndex={-1}>
        <PhoneDecisions view={view} proposalId={proposalId} />
      </section>}
      listNavigation={model.list.proposals.some(p => pendingItems(p).length > 0) && <a className={styles.jump} href="#deck-proposals">Review proposals</a>}
    />
  );
}
