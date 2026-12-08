import { api } from "../../api/client.ts";
import { navigate } from "../../app/routes.ts";

/** Deck names are unique per owner; a name taken from the commander gets the
 *  first free numbered suffix instead of a refusal. */
export async function freeDeckName(name: string): Promise<string> {
  const taken = new Set((await api.listDecks()).map(deck => deck.name.toLocaleLowerCase()));
  let candidate = name, n = 2;
  while (taken.has(candidate.toLocaleLowerCase())) candidate = `${name} ${n++}`;
  return candidate;
}

/** Creates a deck, led by `commander` when given, and opens it. */
export async function startDeck(name: string, commander?: string): Promise<void> {
  const { state } = await api.createDeck(name, undefined, commander);
  navigate({ page: "deck", deckId: state.deck.id });
}
