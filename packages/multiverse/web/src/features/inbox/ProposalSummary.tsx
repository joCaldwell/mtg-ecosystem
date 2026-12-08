import { api, type Proposal } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href } from "../../app/routes.ts";
import { reviewUnits } from "../../domain/review.ts";
import { changesSince, staleNote, staleTouches } from "../../domain/staleChanges.ts";
import { InlineText } from "../../mtg/index.ts";
import { ButtonLink, ErrorPanel, Kbd, Loading, Section, Stack, Text } from "../../ui/index.ts";
import { ProposalEyebrow } from "../decisions/index.ts";
import { ChangeUnit } from "./ChangeUnit.tsx";
import { DeckProjection } from "./DeckProjection.tsx";
import { DeckProjectionSummary } from "./DeckProjectionSummary.tsx";
import { ProposalDecision } from "./ProposalDecision.tsx";
import styles from "./ProposalSummary.module.css";

/**
 * The selected proposal, with a whole-proposal decision and a link to review
 * individual changes in the deck.
 */
export function ProposalSummary({ proposal }: { proposal: Proposal }) {
  const deck = useQuery(() => api.getDeck(proposal.deck_id), [proposal.deck_id], { resources: ["deck"], deckId: proposal.deck_id });
  const units = reviewUnits([proposal]);
  const state = deck.data?.state ?? null;

  return (
    <>
      <Stack gap={2}>
        <ProposalEyebrow proposal={proposal} deck={proposal.deck_name} />
        <div className={styles.title}>
          {proposal.summary ? <InlineText text={proposal.summary} /> : "No summary given"}
        </div>
      </Stack>

      {/* Amber only when the changes since touch a card this proposal adds or cuts. */}
      {proposal.stale && (state || deck.error) && <Text tone={!state || staleTouches(state.log, proposal.base_revision, proposal.items.map((i) => i.oracle_id)) ? "warn" : "muted"}>
        {staleNote(state ? changesSince(state.log, proposal.base_revision) : null)}
      </Text>}
      {deck.error && <ErrorPanel title="Couldn't load this deck" onRetry={deck.reload}>{deck.error}</ErrorPanel>}
      {!state && !deck.error && <Loading />}

      <Section title="Changes in this proposal">
        <Stack gap={3}>
          {units.map((unit) => (
            <ChangeUnit key={unit.key} unit={unit} state={state} />
          ))}
        </Stack>
      </Section>
      {state && state.proposals.length > 0 && (state.proposals.length > 1
        ? <details className={styles.projection}>
            <summary>
              <span>Deck impact if all {state.proposals.length} pending proposals are accepted</span>
              <span className={styles.closedOnly}><DeckProjectionSummary state={state} /></span>
            </summary>
            <DeckProjection state={state} heading={false} />
          </details>
        : <DeckProjection state={state} />)}
      {state && <ProposalDecision proposal={proposal} state={state} onDecided={deck.reload} />}
      <div className={styles.action}>
        <ButtonLink tone="agent" className={styles.review} href={href({ page: "deck", deckId: proposal.deck_id, review: true, proposal: proposal.id })}>
          Review in the list <Kbd>↵</Kbd>
        </ButtonLink>
      </div>
    </>
  );
}
