// The line under the toolbar that says changes are waiting on the owner
// (contract §8), and opens their review. Archived decks take no changes.

import { href } from "../../app/routes.ts";
import { changesOf, proposer, waitingProposals } from "../../domain/changeReview.ts";
import { Fragment } from "react";
import { Byline, ButtonLink } from "../../ui/index.ts";
import { useDeckState } from "./DeckStore.tsx";
import styles from "./WaitingStrip.module.css";

export function WaitingStrip({ className }: { className?: string }) {
  const { deck, proposals } = useDeckState();
  const waiting = deck.category === "archived" ? [] : waitingProposals(proposals);
  if (!waiting.length) return null;
  const count = waiting.reduce((n, p) => n + changesOf(p).length, 0);
  const people = [...new Map(waiting.map((p) => proposer(p)).map((who) => [who.name, who])).values()];
  const shown = people.slice(0, 2);
  const from = shown.map((who, i) => <Fragment key={who.name}>
    {i > 0 && " and "}<Byline agent={who.agent}>{who.name}</Byline>
  </Fragment>);
  return (
    <div className={[styles.strip, className].filter(Boolean).join(" ")} data-waiting-strip>
      <p><b>{count} {count === 1 ? "change" : "changes"} waiting</b> from {from}{people.length > 2 && ` and ${people.length - 2} more`}</p>
      <ButtonLink size="sm" href={href({ page: "review", deckId: deck.id })}>Review</ButtonLink>
    </div>
  );
}
