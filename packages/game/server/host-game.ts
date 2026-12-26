import type { HostGame, HostGameRef, SeatCall, StoredGame } from "../shared/contracts.ts";

/** What a host is told of a game. Every field is named here, so a new field of
 * the site's record stays with the site until someone adds it. */
export const hostRef = ({ id, identity, catalog_sha256 }: HostGameRef): HostGameRef =>
  structuredClone({ id, identity, ...(catalog_sha256 && { catalog_sha256 }) });

export const hostGame = (game: StoredGame): HostGame => ({
  ...hostRef(game),
  ...structuredClone({
    format: game.format,
    modes: game.modes,
    decks: game.others && [game.deck, ...game.others].map(deck => ({ cards: deck.cards, ...("deck_looks" in deck && deck.deck_looks && { looks: deck.deck_looks }) })),
    deck_sha256: game.deck.sha256,
    ...(game.board_looks && { board_looks: game.board_looks }),
    ...(game.starting_player !== undefined && { starting_player: game.starting_player }),
    ...(game.practice && { practice: true as const }),
  }),
});

export const seatCall = (game: HostGameRef, seat: number): SeatCall => ({ ...hostRef(game), seat });
