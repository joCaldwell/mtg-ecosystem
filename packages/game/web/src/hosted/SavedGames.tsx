import type { GameBrowserHost, SavedGamesQuery } from "./host.ts";
import { useRef, useState, useEffect, type ReactNode } from "react";
import { openGame } from "../../../shared/open-game.ts";
import { refusalMessage } from "./admission.ts";
import { gameStatus } from "./status.ts";
import styles from "./SavedGames.module.css";

const updatedDate = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

/** Games that have ended. The game in progress shows above as `OpenGame`. */
export function SavedGames({ host, query, decks, decksLoading }: {
  host: GameBrowserHost;
  query: SavedGamesQuery;
  decks?: ReadonlyMap<number, { name: string; thumbnail: ReactNode }> | null;
  decksLoading?: boolean;
}) {
  const { api } = host;
  const { Button, ButtonLink, ErrorLine, ErrorPanel, Loading, ConfirmDialog } = host.ui;
  const [removing, setRemoving] = useState<{ id: string; busy: boolean; error?: string } | null>(null);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  async function remove(id: string) {
    setRemoving({ id, busy: true });
    try { await api.removeGame(id); if (mounted.current) { setRemoving(null); query.reload(); } }
    catch (error) { if (mounted.current) setRemoving({ id, busy: false, error: refusalMessage(error) ?? "Couldn't remove this game. Check your connection and try again." }); }
  }
  const open = query.data ? openGame(query.data.games) : undefined;
  const games = query.data?.games.filter(game => game !== open) ?? [];
  if (!query.error && !games.length) return query.loading ? <Loading /> : null;
  return <section className={styles.saved} aria-labelledby="saved-games-title">
    <h2 id="saved-games-title">Saved games</h2>
    {query.error ? <ErrorPanel title="Couldn't load your saved games" onRetry={query.reload}>{query.error}</ErrorPanel> : decksLoading ? <Loading /> : <ul className={styles.list} role="list">
      {games.map(game => {
        const deck = decks?.get(game.deck.deck_id);
        return <li key={game.id}>
          <div className={styles.deck}>
            {deck?.thumbnail}
            <div>
              <strong>{deck?.name ?? (decks ? "Deleted deck" : "Deck unavailable")}</strong>
              <div className={styles.meta}>
                <span>{gameStatus(game)}{game.bots === null && " · From a playtest"}</span>
                <time dateTime={new Date(game.updated_at).toISOString()}>Updated {updatedDate.format(game.updated_at)}</time>
              </div>
            </div>
          </div>
          <div className={styles.actions}><ButtonLink href={host.gameHref(game.id)}>{game.state === "completed" ? "View result" : "View game"}</ButtonLink>
            <Button disabled={removing !== null} onClick={() => setRemoving({ id: game.id, busy: false })}>Remove</Button></div>
        </li>;
      })}
    </ul>}
    {removing && <ConfirmDialog title="Remove this game?" tone="danger" confirmLabel="Remove game" busy={removing.busy}
      onClose={() => setRemoving(null)} onConfirm={() => void remove(removing.id)}>
      It is deleted from your games and from the machine that hosted it. If you reported a problem with it, that machine keeps a copy.
      {removing.error && <ErrorLine>{removing.error}</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}
