import type { RulesChoices } from "../../api/client.ts";
import { dealtCards, NO_CHOICES, type BoardChoices, type Deal, type Frame } from "./boardStart.ts";

// What the player settled in "Play on with rules", as the playtest keeps it:
// a dealt deck by its id and the cards left out of it, so each game shuffles it anew.

/** The panel's choices, from the saved ones and the decks dealt since it opened. */
export function recalled(f: Frame, rules: RulesChoices | undefined, deals: BoardChoices["deals"]): BoardChoices {
  const { removed = [], adventure = {}, remembered = {}, exile_answers: exiledWith = {}, seats = {} } = rules ?? {};
  const all = new Set(removed), modes: Record<number, "bot" | "passive"> = {};
  for (const [seat, { mode, deck, out }] of Object.entries(seats)) {
    // A bot whose own deck was taken off the table has nothing to play.
    if (mode === "passive" || deck || f.opponents[Number(seat) - 1]?.deck) modes[Number(seat)] = mode;
    const left = [...out], deal = deals[Number(seat)];
    // Of alike cards, the deepest in the library goes, so a hand changes last.
    for (const card of deal ? dealtCards(deal).reverse() : []) {
      const at = left.indexOf(card.oracle_id);
      if (at >= 0) { left.splice(at, 1); all.add(card.handle); }
    }
  }
  return { ...NO_CHOICES, removed: all, adventure, remembered, exiledWith, modes, deals };
}

/** The panel's choices as the playtest saves them. A deck not dealt here keeps what `was` saved. */
export function toRemember(f: Frame, choices: BoardChoices, was: RulesChoices | undefined): RulesChoices {
  const out = (deal: Deal) => dealtCards(deal).filter((card) => choices.removed.has(card.handle)).map((card) => card.oracle_id);
  return {
    game: f.game?.step ?? 0, removed: [...choices.removed].filter((id) => f.objects[id]),
    adventure: choices.adventure, remembered: choices.remembered, exile_answers: choices.exiledWith,
    exile: f.zones.exile.filter((id) => !f.objects[id]!.foretold),
    seats: Object.fromEntries(Object.entries(choices.modes).map(([seat, mode]) => {
      const deal = choices.deals[Number(seat)], held = was?.seats[seat], deck = deal?.deck ?? held?.deck;
      return [seat, { mode, ...(deck ? { deck } : {}), out: deal ? out(deal) : held?.out ?? [] }];
    })),
  };
}
