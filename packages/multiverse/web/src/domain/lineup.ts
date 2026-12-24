import type { DeckSummary, PreconSummary } from "../api/client.ts";

export type MatchDeck = DeckSummary | PreconSummary;
export type BotSeat = { key: string; locked: boolean };
export type Strength = "relaxed" | "balanced" | "challenging";
export const deckKey = (deck: MatchDeck) => ("revision" in deck ? "deck:" : "precon:") + deck.id;
export const commanderNames = (deck: MatchDeck) => deck.commanders.join(" + ") || "No commander";

export function randomDeck<T>(choices: readonly T[]) {
  return choices[Math.floor(Math.random() * choices.length)];
}

/** Deal without replacement. Manual seats, including an intentional mirror, stay put.
 * Brackets guide selection only. The selected host still checks all four decks. */
export function dealBots(player: MatchDeck, seats: BotSeat[], library: Map<string, MatchDeck>,
  ratings: Map<number, number>, strength: Strength, shuffle: boolean): BotSeat[] {
  const previous = new Set(seats.map(s => s.key));
  const used = new Set([deckKey(player)]);
  const commanders = new Set(player.commanders);
  const remember = (key: string) => {
    used.add(key);
    library.get(key)?.commanders.forEach(name => commanders.add(name));
  };
  for (const seat of seats) if (seat.locked) remember(seat.key);
  const rating = "revision" in player ? ratings.get(player.id) ?? 2 : 2;
  const target = Math.max(1, Math.min(5, rating + (strength === "relaxed" ? -1 : strength === "challenging" ? 1 : 0)));
  const pool = [...library.values()].flatMap(deck => {
    const owned = "revision" in deck;
    if (!owned && deck.commanders_playable === false) return [];
    if (owned && (!ratings.has(deck.id) || deck.card_count !== 100 || deck.category === "archived")) return [];
    return [{ key: deckKey(deck), deck, distance: Math.abs(target - (owned ? ratings.get(deck.id)! : 2)) }];
  });
  return seats.map(seat => {
    if (seat.locked || (!shuffle && seat.key === "self")) return seat;
    const current = library.get(seat.key);
    if (!shuffle && current && !used.has(seat.key) && !current.commanders.some(c => commanders.has(c))) {
      remember(seat.key);
      return seat;
    }
    let best = Infinity;
    const candidates: string[] = [];
    for (const { key, deck, distance } of pool) {
      if (used.has(key) || deck.commanders.some(c => commanders.has(c))) continue;
      const score = distance * 3 + (key === seat.key ? 2 : previous.has(key) ? 1 : 0);
      if (score < best) { best = score; candidates.length = 0; }
      if (score === best) candidates.push(key);
    }
    const key = randomDeck(candidates) ?? "";
    remember(key);
    return { key, locked: false };
  });
}
