import type { DocumentEdit, Inbox, Proposal, ProposalItem } from "../api/client.ts";
import { changesOf } from "./changeReview.ts";

/** The items of a proposal the owner has not ruled on yet. */
export function pendingItems(proposal: Proposal): ProposalItem[] {
  return proposal.status !== "open" || proposal.disposition !== "current" ? [] : proposal.items.filter((i) => i.status === "pending");
}

/** Each pending group is one decision. Its first edit owns the Inbox link. */
export function pendingEdits(edits: DocumentEdit[]) {
  const groups = new Map<number, DocumentEdit>();
  for (const edit of edits) {
    if (edit.status !== "pending" || edit.read_only) continue;
    const key = edit.group_id ?? edit.id;
    if (edit.id === key || !groups.has(key)) groups.set(key, edit);
  }
  return [...groups.values()];
}

/** Mixed groups stay together under Brief, even if their first edit is a power target. */
export function deckEdits(edits: DocumentEdit[]) {
  const brief: DocumentEdit[] = [], power: DocumentEdit[] = [];
  for (const edit of pendingEdits(edits)) {
    if (edit.kind === "power_target" && !edit.group_edits.some(e => e.kind !== "power_target")) power.push(edit);
    else if (edit.kind !== "profile") brief.push(edit);
  }
  return { brief, power };
}

/** waitingCount per deck, for the sidebar's deck rows; profile edits belong to no deck. */
export function waitingByDeck(inbox: Inbox): Map<number, number> {
  const counts = new Map<number, number>();
  const add = (deckId: number | null, n = 1) => { if (deckId != null && n > 0) counts.set(deckId, (counts.get(deckId) ?? 0) + n); };
  for (const p of inbox.proposals) add(p.deck_id, changesOf(p).length);
  for (const edit of pendingEdits(inbox.document_edits)) add(edit.deck_id);
  return counts;
}

/** What is waiting on the owner: each proposed change still open (a swap is
 * one), document edits, playgroup invites, unread mentions and unread comments. */
export function waitingCount(inbox: Inbox): number {
  return (
    inbox.playgroups.invites.length + inbox.playgroups.mentions.length + inbox.comments.length +
    inbox.proposals.reduce((n, p) => n + changesOf(p).length, 0) +
    pendingEdits(inbox.document_edits).length
  );
}

/**
 * A summary as plain text, for a place that is one button and so cannot hold
 * the card references and emphasis a summary renders elsewhere.
 */
export function plainText(markdown: string): string {
  return markdown.replace(/\[\[([^\]]+)\]\]/g, "$1").replace(/\*\*|`/g, "");
}
