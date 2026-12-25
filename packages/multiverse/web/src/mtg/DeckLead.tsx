import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import type { ReactNode } from "react";
import { Text } from "../ui/index.ts";

/** The line under a deck's name in a list: its commanders, or the format where a deck has none. */
export function DeckLead({ format: id, children }: { format: string; children?: ReactNode }) {
  const format = formatOf(id);
  return !format.commanders ? format.name : children || <Text tone="faint">No commander yet</Text>;
}
