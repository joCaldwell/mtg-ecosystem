/** A card that can legally lead a Commander deck, from its exact Scryfall
 *  data: a commander by type or text (CR 903.3) that is legal in the format. */
export function canLeadDeck(card: { is_commander: number | boolean; commander_legality: string }): boolean {
  return !!card.is_commander && card.commander_legality === "legal";
}

// EDHREC uses the front face, e.g. https://edhrec.com/commanders/rune-tail-kitsune-ascendant
export function edhrecCommanderUrl(name: string): string {
  const slug = name.split(" // ")[0].normalize("NFKD").toLowerCase()
    .replace(/æ/g, "ae").replace(/ø/g, "o").replace(/[^a-z0-9 -]/g, "").trim().replace(/[ -]+/g, "-");
  return `https://edhrec.com/commanders/${slug}`;
}
