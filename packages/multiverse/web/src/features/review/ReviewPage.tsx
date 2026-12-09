// /deck/:id/review: the changes waiting on one deck, on their own page.

import { href } from "../../app/routes.ts";
import { ButtonLink, EmptyState, ErrorPanel, Loading, Page } from "../../ui/index.ts";
import { DeckProvider, useDeck } from "../deck/index.ts";
import { ChangeReview } from "./ChangeReview.tsx";

export function ReviewPage({ deckId }: { deckId: number }) {
  return (
    <DeckProvider deckId={deckId} key={deckId}>
      <Page><ReviewGate /></Page>
    </DeckProvider>
  );
}

/** The review loaded for one deck, with the deck's own missing, forbidden
 *  and loading states; the Inbox's detail pane shows it too. */
export function ReviewGate({ heading = "h1" }: { heading?: "h1" | "h2" }) {
  const { state, missing, loadError, retry } = useDeck();
  if (missing) return <EmptyState heading={heading} icon="decks" title="This deck does not exist"
    action={<ButtonLink href={href({ page: "decks" })}>Back to all decks</ButtonLink>} />;
  if (!state && loadError) return loadError.status === 403
    ? <ErrorPanel heading={heading} title="This deck belongs to someone else" action={<ButtonLink size="sm" href={href({ page: "decks" })}>Your decks</ButtonLink>} />
    : <ErrorPanel heading={heading} title="Couldn't load this deck" onRetry={retry}>{loadError.message}</ErrorPanel>;
  if (!state) return <Loading />;
  return <ChangeReview heading={heading} />;
}
