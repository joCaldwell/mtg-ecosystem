import { formatOf, playersFit, wrongSize, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { DeckSummary, PreconSummary } from "../api/client.ts";

export type MatchDeck = DeckSummary | PreconSummary;
export type BotSeat = { key: string; locked: boolean };
export type Strength = "relaxed" | "balanced" | "challenging";
export const deckKey = (deck: MatchDeck) => ("revision" in deck ? "deck:" : "precon:") + deck.id;
export const DECK_KEY = /^(deck|precon):[1-9]\d*$/;
/** How many can play one game of the format, you included. */
export const playerCounts = ({ players: { min, max } }: Format) => Array.from({ length: max - min + 1 }, (_, i) => min + i);
/** The bots' seats at a table of `players`: those of `kept` in their order, then open ones.
 * With too few seats for `kept`, locked bots stay before others. */
export function botSeats(players: number, kept: readonly BotSeat[] = []): BotSeat[] {
  const stay = new Set([...kept.filter(bot => bot.locked), ...kept.filter(bot => !bot.locked)].slice(0, players - 1));
  const seats = kept.filter(bot => stay.has(bot));
  while (seats.length < players - 1) seats.push({ key: "", locked: false });
  return seats;
}
/** The bots this browser saved; their number is the table's. Up to four players until one is chosen. */
export function savedBots(saved: unknown, format: Format): BotSeat[] {
  if (!Array.isArray(saved) || !playersFit(format, saved.length + 1)) return botSeats(Math.min(4, format.players.max));
  return botSeats(saved.length + 1, saved.map(bot => typeof bot?.key === "string" && (bot.key === "self" || DECK_KEY.test(bot.key))
    ? { key: bot.key, locked: bot.locked === true } : { key: "", locked: false }));
}
/** What a deck is, in a line under its name: its commanders, or where a format has none its size or what it was sold as. */
export function deckLine(deck: MatchDeck): string {
  if ("revision" in deck && !formatOf(deck.format).commanders) return `${deck.card_count === 1 ? "1 card" : `${deck.card_count} cards`}${deck.side_count ? `, ${deck.side_count} sideboard` : ""}`;
  return ("kind" in deck && deck.kind) || deck.commanders.join(" + ") || "No commander";
}

export function randomDeck<T>(choices: readonly T[]) {
  return choices[Math.floor(Math.random() * choices.length)];
}

/** Deal without replacement. Manual seats, including an intentional mirror, stay put.
 * Brackets guide selection, and among decks without commanders how strong a
 * precon is. The selected host still checks every deck. */
export function dealBots(player: MatchDeck, seats: BotSeat[], library: Map<string, MatchDeck>,
  ratings: Map<number, number>, strength: Strength, shuffle: boolean): BotSeat[] {
  const previous = new Set(seats.map(s => s.key));
  const playerKey = deckKey(player);
  const used = new Set([playerKey]);
  const commanders = new Set(player.commanders);
  const remember = (key: string) => {
    used.add(key);
    library.get(key)?.commanders.forEach(name => commanders.add(name));
  };
  // Reserve every kept seat before filling an earlier empty one.
  const keep = ({ key, locked }: BotSeat) => {
    if (locked) return true;
    if (shuffle || !key || key === playerKey) return false;
    return key === "self" || !library.get(key)?.commanders.some(name => player.commanders.includes(name));
  };
  for (const seat of seats) if (keep(seat)) remember(seat.key);
  const rating = "revision" in player ? ratings.get(player.id) ?? 2 : 2;
  const target = Math.max(1, Math.min(5, rating + (strength === "relaxed" ? -1 : strength === "challenging" ? 1 : 0)));
  const pool = [...library.values()].flatMap(deck => {
    const owned = "revision" in deck;
    if (!owned && deck.commanders_playable === false) return [];
    if (owned && (!ratings.has(deck.id) || wrongSize(deck.format, deck.card_count) || deck.category === "archived")) return [];
    return [{ key: deckKey(deck), deck, distance: Math.abs(target - (owned ? ratings.get(deck.id)! : 2)) + (owned || deck.commanders.length || deck.strong ? 0 : 1) }];
  });
  return seats.map(seat => {
    if (keep(seat)) return seat;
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
