// How the deck list is arranged (contract §5). The server hands over every
// number — slot counts, deltas, the unfiled count — and this module only
// decides which cards sit under which heading. Two things are summed here,
// because they follow the grouping and the grouping is chosen on screen: the
// counts of type groups, and what each group costs (contract §4.4).

import { inDeck } from "@mtg-ecosystem/deck-builder/formats";
import type { DeckCard, DeckListState, ProposalItem } from "../api/client.ts";
import { CARD_ORDER, TYPE_GROUPS, byName, byPrice, primaryType, quantityOf, type SortBy } from "./cards.ts";
import { pendingItems } from "./inbox.ts";
import { type GroupCost, costOf } from "./price.ts";

export type GroupBy = "slot" | "type";
export type GroupStatus = "ok" | "under" | "over" | "untargeted";

export interface DeckGroup {
  /** "slot-12", "unslotted", "type-Creature" */
  key: string;
  /** Slot name, "Unfiled", or the type. */
  title: string;
  /** The slot id; null for the unfiled group; undefined for type groups. */
  slotId: number | null | undefined;
  /** Quantity-weighted. */
  count: number;
  /** Formatted target, null when there is none. */
  target: string | null;
  status: GroupStatus;
  /** How far outside the target (negative = under). */
  delta: number;
  /** Role "card", not on the maybe list, in the chosen order. */
  cards: DeckCard[];
  proposedAdds?: ProposalItem[];
  /** Additional contributors, kept separate from the primary list. */
  secondaryCards?: DeckCard[];
  commandZoneCards?: DeckCard[];
  primaryCount?: number;
  secondaryCount?: number;
  /** What the group's cards cost; unchanged when a search hides some of them. */
  cost: GroupCost;
}

export interface DeckLayout {
  commanders: DeckCard[];
  companions: DeckCard[];
  groups: DeckGroup[];
  /** Cards with copies in the sideboard; one with copies in the deck too is in both. Sorted as `maybe`. */
  side: DeckCard[];
  /** Sorted by name, or by price when that is the chosen order. */
  maybe: DeckCard[];
}

export const UNFILED_KEY = "unslotted";

export function formatTarget(min: number | null, max: number | null): string | null {
  if (min != null && max != null) return min === max ? String(min) : `${min}–${max}`;
  if (min != null) return `${min}+`;
  if (max != null) return `up to ${max}`;
  return null;
}

/** Every item still waiting for a decision, across the deck's open proposals. */
export function pendingOf(state: DeckListState): ProposalItem[] {
  return state.proposals.flatMap(pendingItems);
}

export function layoutDeck(state: DeckListState, groupBy: GroupBy, sortBy: SortBy = "curve", additions?: readonly ProposalItem[]): DeckLayout {
  const held = state.cards.filter(inDeck);
  const listed = held.filter((c) => c.role === "card").sort(CARD_ORDER[sortBy]);
  const adds = new Map<string, ProposalItem[]>();
  for (const item of additions ?? []) {
    // The proposal's hydrated slot already accounts for existing copies and deleted slots.
    const key = groupBy === "type" ? `type-${primaryType(item.type_line)}`
      : item.slot_id == null ? UNFILED_KEY : `slot-${item.slot_id}`;
    const group = adds.get(key);
    if (group) group.push(item);
    else adds.set(key, [item]);
  }

  const groups: DeckGroup[] = [];
  if (groupBy === "slot") {
    for (const slot of state.slots) {
      // Empty slots stay so an unmet target still shows. The numbers are the
      // server's; nothing is recounted here.
      const d = state.computed.slot_deltas.find((x) => x.slot_id === slot.id);
      const inSlot = listed.filter((c) => c.slot_id === slot.id);
      groups.push({
        key: `slot-${slot.id}`,
        title: slot.name,
        slotId: slot.id,
        count: d?.count ?? 0,
        target: formatTarget(slot.target_min, slot.target_max),
        status: d?.status ?? "untargeted",
        delta: d?.delta ?? 0,
        cards: inSlot,
        secondaryCards: held.filter(c => c.role !== "companion" && c.secondary_slot_ids.includes(slot.id)).sort(CARD_ORDER[sortBy]),
        commandZoneCards: held.filter(c => c.role === "commander" && c.slot_id === slot.id),
        primaryCount: d?.primary_count ?? 0,
        secondaryCount: d?.secondary_count ?? 0,
        cost: costOf(inSlot),
      });
    }
    const unfiled = listed.filter((c) => c.slot_id == null);
    if (unfiled.length > 0 || adds.has(UNFILED_KEY))
      groups.push({
        key: UNFILED_KEY,
        title: "Unfiled",
        slotId: null,
        count: state.computed.unslotted_count,
        target: null,
        status: "untargeted",
        delta: 0,
        cards: unfiled,
        cost: costOf(unfiled),
      });
  } else {
    for (const type of [...TYPE_GROUPS, "Other"]) {
      const cards = listed.filter((c) => primaryType(c.type_line) === type);
      if (cards.length === 0 && !adds.has(`type-${type}`)) continue;
      groups.push({
        key: `type-${type}`,
        title: type,
        slotId: undefined,
        count: quantityOf(cards),
        target: null,
        status: "untargeted",
        delta: 0,
        cards,
        cost: costOf(cards),
      });
    }
  }

  // Outside the deck there is no curve to read, so that only leaves name order for price.
  const outside = sortBy === "price" ? byPrice : byName;
  for (const group of groups) group.proposedAdds = adds.get(group.key);
  return {
    commanders: held.filter((c) => c.role === "commander"),
    companions: held.filter((c) => c.role === "companion"),
    groups,
    side: state.cards.filter((c) => c.side > 0).sort(outside),
    maybe: state.cards.filter((c) => c.maybe).sort(outside),
  };
}
