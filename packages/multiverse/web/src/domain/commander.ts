/** A card that can legally lead a Commander deck, from its exact Scryfall
 *  data: a commander by type or text (CR 903.3) that is legal in the format. */
export function canLeadDeck(card: { is_commander: number | boolean; commander_legality: string }): boolean {
  return !!card.is_commander && card.commander_legality === "legal";
}
