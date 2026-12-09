// The line under the toolbar that says changes are waiting on the owner
// (contract §8), and opens their review. Archived decks take no changes.

import { href } from "../../app/routes.ts";
import { changesOf, proposer, waitingProposals } from "../../domain/changeReview.ts";
import { ButtonLink } from "../../ui/index.ts";
import { useDeckState } from "./DeckStore.tsx";
import styles from "./WaitingStrip.module.css";

export function WaitingStrip({ className }: { className?: string }) {
  const { deck, proposals } = useDeckState();
  const waiting = deck.category === "archived" ? [] : waitingProposals(proposals);
  if (!waiting.length) return null;
  const count = waiting.reduce((n, p) => n + changesOf(p).length, 0);
  const names = [...new Set(waiting.map((p) => proposer(p).name))];
  const from = names.length > 2 ? `${names.slice(0, 2).join(", ")} and ${names.length - 2} more` : names.join(" and ");
  return (
    <div className={[styles.strip, className].filter(Boolean).join(" ")} data-waiting-strip>
      <span className={styles.dot} aria-hidden="true" />
      <p><b>{count} {count === 1 ? "change" : "changes"} waiting</b> from {from}</p>
      <ButtonLink size="sm" href={href({ page: "review", deckId: deck.id })}>Review</ButtonLink>
    </div>
  );
}
