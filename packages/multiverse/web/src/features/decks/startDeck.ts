import { api } from "../../api/client.ts";
import { navigate } from "../../app/routes.ts";

/** The owner's deck names, lower-cased: names are unique per owner. */
export async function takenDeckNames(): Promise<Set<string>> {
  return new Set((await api.listDecks()).map(deck => deck.name.toLocaleLowerCase()));
}

/** `name`, or its first free numbered suffix instead of a refusal. */
export function nextFreeName(name: string, taken: ReadonlySet<string>): string {
  let candidate = name, n = 2;
  while (taken.has(candidate.toLocaleLowerCase())) candidate = `${name} ${n++}`;
  return candidate;
}

export async function freeDeckName(name: string): Promise<string> {
  return nextFreeName(name, await takenDeckNames());
}

/** Creates a deck in the format, led by `commander` when given, and opens it. */
export async function startDeck(name: string, format: string, commander?: string, file?: (id: number) => Promise<void>): Promise<void> {
  const { state } = await api.createDeck(name, format, undefined, commander);
  await file?.(state.deck.id);
  navigate({ page: "deck", deckId: state.deck.id });
}
