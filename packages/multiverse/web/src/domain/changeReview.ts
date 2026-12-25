// Reviewing the changes waiting on a deck (contract §8). Every proposal's
// pending items become changes: a swap (one cut, one add proposed together)
// is one change, as is each lone add, cut or move to Maybe. The owner keeps
// or skips each change; nothing is sent until Apply, which sends every
// decision at once. Pure, so the review screen, the Inbox and History word
// the same changes the same way.

import type { Format } from "@mtg-ecosystem/deck-builder/formats";
import type { DeckState, Proposal, ProposalItem } from "../api/client.ts";
import { pendingItems } from "./inbox.ts";

export type Verdict = "keep" | "skip";

export interface Change {
  /** Stable: `${proposalId}:${group_id}` or `${proposalId}:item-${itemId}`. */
  key: string;
  proposalId: number;
  /** swap = exactly one cut and one add proposed together; group = any other set. */
  kind: "printing" | "swap" | "add" | "cut" | "group";
  adds: ProposalItem[];
  cuts: ProposalItem[];
  /** Every pending item, cuts first. */
  items: ProposalItem[];
  /** The proposer's reason, once even when every item repeats it. */
  /** Each distinct reason, cut's first. */
  why: string[];
}

/** Proposals with something still waiting, oldest first. */
export function waitingProposals(proposals: readonly Proposal[]): Proposal[] {
  return proposals.filter((p) => pendingItems(p).length > 0).sort((a, b) => a.id - b.id);
}

export function waitingDeckChanges({ deck, proposals }: Pick<DeckState, "deck" | "proposals">): Change[] {
  return deck.category === "archived" ? [] : waitingProposals(proposals).flatMap(changesOf);
}

/** A proposal's pending items as changes, in the order the proposer gave them. */
export function changesOf(proposal: Proposal): Change[] {
  const byKey = new Map<string, ProposalItem[]>();
  for (const item of pendingItems(proposal)) {
    const key = `${proposal.id}:${item.group_id ?? `item-${item.id}`}`;
    byKey.set(key, [...(byKey.get(key) ?? []), item]);
  }
  return [...byKey].map(([key, items]) => {
    const adds = items.filter((i) => i.action === "add");
    const cuts = items.filter((i) => i.action === "cut");
    const ordered = [...cuts, ...adds, ...items.filter(i => i.action === "printing")];
    const kind = items.length === 1 ? items[0].action : adds.length === 1 && cuts.length === 1 ? "swap" : "group";
    return { key, proposalId: proposal.id, kind, adds, cuts, items: ordered, why: [...new Set(ordered.map((i) => i.reason.trim()).filter(Boolean))] };
  });
}

/** How many cards the change moves into (+) or out of (−) the deck: an add is
 *  one copy, a cut one copy, a cut to Maybe every copy (the server's rule). */
export function changeDelta(change: Change, copies: (oracleId: string) => number): number {
  return change.adds.filter((add) => !add.side).length
    - change.cuts.reduce((n, cut) => n + (cut.side ? 0 : cut.to_maybe ? Math.max(1, copies(cut.oracle_id)) : 1), 0);
}

export interface Tally {
  kept: number;
  skipped: number;
  open: number;
  /** The deck's card count once the kept changes apply. */
  after: number;
}

export function tally(changes: readonly Change[], verdicts: ReadonlyMap<string, Verdict>, before: number, copies: (oracleId: string) => number): Tally {
  let kept = 0, skipped = 0, after = before;
  for (const change of changes) {
    const verdict = verdicts.get(change.key);
    if (verdict === "keep") { kept++; after += changeDelta(change, copies); }
    else if (verdict === "skip") skipped++;
  }
  return { kept, skipped, open: changes.length - kept - skipped, after };
}

const words = (n: number) => (n === 1 ? "One" : String(n));

/** What the count after applying means against the format's size. Amber (`warn`) when the
 *  kept changes push the deck over it or pull it under; a deck still being
 *  built that stays under is only told how far it has to go. */
export function countNote({ deck: { min, max = Infinity } }: Format, before: number, after: number): { text: string; warn: boolean } | null {
  if (after >= min && after <= max) return null;
  if (after > max) {
    const n = after - max;
    return { text: `${words(n)} over. Skip ${n === 1 ? "a card" : "cards"} or cut ${n === 1 ? "one" : n} more.`, warn: true };
  }
  const n = min - after;
  return after < before
    ? { text: `${words(n)} under. Keep an add or skip a cut.`, warn: true }
    : { text: `${n} to go.`, warn: false };
}

export interface ReviewDecision {
  item_id: number;
  keep: boolean;
  reason?: string;
}

/** The decided changes, one entry per item, as the server takes them. */
export function reviewDecisions(changes: readonly Change[], verdicts: ReadonlyMap<string, Verdict>, reasons: ReadonlyMap<string, string>): ReviewDecision[] {
  return changes.flatMap((change) => {
    const verdict = verdicts.get(change.key);
    if (!verdict) return [];
    const reason = reasons.get(change.key)?.trim();
    return change.items.map((item) => ({ item_id: item.id, keep: verdict === "keep", ...(reason ? { reason } : {}) }));
  });
}

/** One change as the cards it moves: what comes in, what goes out (and
 *  whether to Maybe). A swap is the only phrase that joins an add and a cut. */
export interface ChangePhrase {
  printing?: string;
  add?: string;
  cut?: string;
  maybe?: boolean;
}

interface PhraseCard { card_name: string; action: "add" | "cut" | "role" | "printing"; group_id: string | null; to_maybe: number }

/** Phrases for a decision's cards: cards that shared one proposed swap read
 *  "+ A for B"; every other card reads alone, so nothing that was proposed
 *  separately is ever worded as a swap. */
export function changePhrases(cards: readonly PhraseCard[]): ChangePhrase[] {
  const groups = new Map<string, PhraseCard[]>();
  const out: Array<ChangePhrase | PhraseCard[]> = [];
  for (const card of cards) {
    if (card.action === "role") continue;
    if (card.action === "printing") { out.push([{ ...card, group_id: null }]); continue; }
    if (!card.group_id) { out.push([card]); continue; }
    const group = groups.get(card.group_id);
    if (group) group.push(card);
    else { const fresh = [card]; groups.set(card.group_id, fresh); out.push(fresh); }
  }
  return out.flatMap((group): ChangePhrase[] => {
    const parts = group as PhraseCard[];
    if (parts[0].action === "printing") return [{ printing: parts[0].card_name }];
    const adds = parts.filter((c) => c.action === "add"), cuts = parts.filter((c) => c.action === "cut");
    if (adds.length === 1 && cuts.length === 1) return [{ add: adds[0].card_name, cut: cuts[0].card_name, maybe: !!cuts[0].to_maybe }];
    return parts.map((c) => (c.action === "add" ? { add: c.card_name } : { cut: c.card_name, maybe: !!c.to_maybe }));
  });
}

/** The phrases of review changes (not yet applied). */
export function phrasesOf(changes: readonly Change[]): ChangePhrase[] {
  return changePhrases(changes.flatMap((c) => c.items.map((i) => ({ card_name: i.card_name, action: i.action, group_id: c.kind === "add" || c.kind === "cut" ? null : c.key, to_maybe: i.to_maybe }))));
}

/** "+ A for B", "+ A", "− B", "− B to Maybe". */
export function phraseText(p: ChangePhrase): string {
  if (p.printing) return `Printing for ${p.printing}`;
  if (p.add && p.cut) return `+ ${p.add} for ${p.cut}${p.maybe ? " (to Maybe)" : ""}`;
  if (p.add) return `+ ${p.add}`;
  return `− ${p.cut}${p.maybe ? " to Maybe" : ""}`;
}

/** Who proposed it, in words: an agent is its client name working for the
 *  owner whose credential it holds ("deckhelper for rowan"); a person is
 *  their handle. */
export function proposer(p: Pick<Proposal, "author_via" | "author_label" | "author" | "author_display">): { name: string; agent: boolean; on: string | null } {
  const display = p.author_display ?? p.author;
  if (p.author_via === "agent") return { name: p.author_label, agent: true, on: display.includes(" via ") ? display.split(" via ")[0] : null };
  return { name: display, agent: false, on: null };
}
