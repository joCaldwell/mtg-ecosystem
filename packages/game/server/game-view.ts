import type { GameLaunchResult, GameRecord, GameView } from "../shared/contracts.ts";

/** A report keeps the whole game, every hand included, so only a non-practice
 * game whose other seats have no person behind them can be reported. */
export const reportable = (game: Pick<GameRecord, "opponents" | "practice">): boolean =>
  !game.practice && (game.opponents ?? []).every(mode => mode === "bot" || mode === "passive");

/** What a player's browser may know of a game: their own deck, and of the
 * others only how many there are. Every field is named here, so a new field of
 * the record stays private until someone adds it. */
export function gameView(game: GameRecord): GameView {
  const { deck, limit_stop, completed_at, server, absent_since, practice, title } = game;
  return {
    id: game.id, ...(title && { title }),
    deck: "precon" in deck ? { precon: deck.precon, name: deck.name } : { deck_id: deck.deck_id, revision: deck.revision },
    players: 1 + (game.bots ?? game.opponents ?? []).length,
    from_board: game.bots === null,
    state: game.state, pause: game.pause, outcome: game.outcome,
    created_at: game.created_at, updated_at: game.updated_at,
    consumers_stopped: game.consumers_stopped,
    ...(completed_at !== undefined && { completed_at }),
    ...(limit_stop && { limit_stop }),
    ...(server && { server }),
    ...(absent_since != null && { absent_since }),
    ...(practice && { practice }),
    // Never held by its server yet, which is still making room for it: the site keeps trying, so it is opening, not paused.
    starting: game.state === "paused" && game.pause === "native_unavailable" && absent_since != null && game.catalog_sha256 === undefined,
    reportable: reportable(game),
  };
}

export const launchView = <A>({ admission, game, opening }: GameLaunchResult<A, GameRecord>): GameLaunchResult<A> =>
  ({ admission, ...(game && { game: gameView(game) }), ...(opening && { opening }) });
