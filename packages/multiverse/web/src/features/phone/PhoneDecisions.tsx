import { useVoice } from "../../app/Preferences.tsx";
// Decision on a phone (contract §8, §11): each decision — an add, a cut, a swap
// or a group — with Accept and Reject. Bulk decisions live in a disclosure. Each takes
// the optional reason, which the agent reads at its next session. The changes
// themselves are drawn into the list below, as on desktop, and the decision
// last touched is the one outlined there. The decisions go through the same
// useReview the desktop uses, so staleness, undo and the inbox behave alike.

import { useState } from "react";
import type { ReviewUnit } from "../../domain/review.ts";
import { changesSince, staleNote } from "../../domain/staleChanges.ts";
import { ago } from "../../domain/time.ts";
import { InlineText } from "../../mtg/index.ts";
import { Button, Byline, Eyebrow, Icon, IconButton, Text, TextField } from "../../ui/index.ts";
import { ReviewItemLine, useDeckState, useReview, type Review } from "../deck/index.ts";
import styles from "./PhoneDecisions.module.css";

const KIND: Record<ReviewUnit["kind"], string> = {
  swap: "Swap · decided together",
  add: "Add",
  cut: "Cut",
  group: "Group · decided together",
};

export function PhoneDecisions({ view, proposalId }: { view: { units: ReviewUnit[] }; proposalId?: number }) {
  const state = useDeckState();
  const review = useReview(view.units, { sheet: true });
  const [reason, setReason] = useState("");
  if (!view.units.length) return null;
  if (state.deck.category === "archived")
    return <p className={styles.legacy}>This archived deck has {view.units.length} pending decisions, kept until you switch it to Paper or Theorycrafted on a larger screen.</p>;
  // Start with the inbox selection, then advance directly when it is resolved.
  const activeProposalId = proposalId == null ? undefined
    : view.units.some(u => u.proposalId === proposalId) ? proposalId : view.units[0]?.proposalId;
  const selected = activeProposalId == null ? view.units : view.units.filter(u => u.proposalId === activeProposalId);
  const remaining = activeProposalId == null ? [] : view.units.filter(u => u.proposalId !== activeProposalId);
  const open = state.proposals.filter((p) => view.units.some((u) => u.proposalId === p.id)).length;
  return (
    <section className={styles.decisions} aria-label="Waiting on you">
      <Eyebrow as="h2">{activeProposalId != null ? `Proposal ${activeProposalId}` : "Waiting on you"}</Eyebrow>
      <ol className={styles.units}>
        {selected.map(unit => <Unit key={unit.key} unit={unit} index={view.units.indexOf(unit)} review={review} />)}
      </ol>
      <details className={styles.reviewAll}>
        <summary>Review all decisions · {view.units.length}</summary>
        <div className={styles.all}>
          <Eyebrow as="h3">Waiting on you · {view.units.length} decision{view.units.length === 1 ? "" : "s"}</Eyebrow>
          <Text size="sm" tone="muted" as="p">Decide everything{open > 1 ? ` in all ${open} proposals` : ""} at once.</Text>
          <TextField className={styles.reason} value={reason} onChange={(e) => setReason(e.target.value)} maxLength={500}
            placeholder="Reason for everything, optional" aria-label="Reason for accepting or rejecting everything, optional" />
          <div className={styles.buttons}>
            <Button size="touch" tone="add" icon={<Icon name="check" />} onClick={() => void review.acceptAll(reason, () => setReason(""))}>
              Accept all
            </Button>
            <Button size="touch" tone="cut" icon={<Icon name="close" />} onClick={() => void review.rejectAll(reason, () => setReason(""))}>
              Reject all
            </Button>
          </div>
        </div>
        <ol className={styles.units}>
          {remaining.map(unit => <Unit key={unit.key} unit={unit} index={view.units.indexOf(unit)} review={review} />)}
        </ol>
      </details>
      {review.confirmation}
    </section>
  );
}

function Unit({ unit, index, review }: { unit: ReviewUnit; index: number; review: Review }) {
  const voice = useVoice();
  const state = useDeckState();
  const [reason, setReason] = useState("");
  const proposal = state.proposals.find((p) => p.id === unit.proposalId);
  return (
    <li className={styles.unit} aria-label={`Decision ${index + 1}: ${KIND[unit.kind]}`}>
      <div className={styles.unitHead}>
        <span className={styles.kind}>{KIND[unit.kind]}</span>
        {proposal && <Text size="xs" tone="muted"><Byline agent>{proposal.author_display ?? proposal.author}</Byline> · {ago(proposal.created_at)}</Text>}
      </div>
      {proposal?.summary && <Text size="sm" tone="soft" as="p"><InlineText text={proposal.summary} /></Text>}
      {proposal?.stale && <Text size="sm" tone="warn" as="p">{staleNote(changesSince(state.log, proposal.base_revision))}</Text>}
      <div className={styles.items}>
        {unit.items.map((item) => <ReviewItemLine key={item.id} item={item} />)}
      </div>
      <TextField className={styles.reason} value={reason} onChange={(e) => setReason(e.target.value)} maxLength={500}
        placeholder={voice("Reason, optional. Kept with your decision.", "Why? Optional. The agent reads this next session.")} aria-label={`Reason for decision ${index + 1}, optional`} />
      <div className={styles.buttons}>
        <IconButton shape="round" size="touch" tone="add" label="Accept" onClick={() => void review.accept(unit, reason)}><Icon name="check" /></IconButton>
        <IconButton shape="round" size="touch" tone="cut" label="Reject" onClick={() => void review.reject(unit, reason)}><Icon name="close" /></IconButton>
      </div>
    </li>
  );
}
