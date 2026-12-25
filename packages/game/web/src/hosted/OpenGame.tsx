import type { GameView } from "../../../shared/contracts.ts";
import { opened } from "../../../shared/open-game.ts";
import type { GameBrowserHost } from "./host.ts";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { refusalMessage, resumeMessage } from "./admission.ts";
import { gameStatus } from "./status.ts";
import styles from "./OpenGame.module.css";

/** The owner's game in progress, in place of Start: another game cannot start
 * while it is open, so the Play page offers Resume and End instead of an error.
 * `onChanged` reloads the saved games after the game ends. */
export function OpenGame({ host, game, deckName, rename, onChanged }: {
  host: GameBrowserHost;
  game: GameView;
  rename?: ReactNode;
  /** Undefined while the decks load; null once the deck is gone. */
  deckName?: string | null;
  onChanged(): void;
}) {
  const { api } = host;
  const { Button, Toolbar, ErrorLine, ConfirmDialog } = host.ui;
  const failed = host.ui.useErrorToast(4_000);
  const [resuming, setResuming] = useState(false);
  const [ending, setEnding] = useState<{ busy: boolean; error?: string } | null>(null);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  // An ended game whose automated seats are still stopping blocks a new one briefly.
  const stopping = game.state === "completed" || game.state === "interrupted";
  const retry = { label: "Try again", onAction: () => { if (mounted.current) void resume(); } };
  async function resume() {
    if (resuming) return;
    // Only the host's server is told to go on; anyone else goes back to their seat.
    if (!game.owner) { host.navigateGame(game.id); return; }
    setResuming(true);
    try {
      const result = await api.resumeGame(game.id);
      if (!mounted.current) return;
      const started = opened(result);
      if (started && (game.left || started.left)) { onChanged(); return; }
      if (started) { host.navigateGame(started.id, result.opening, started); return; }
      failed(resumeMessage(result), retry);
      onChanged();
    } catch (failure) {
      if (mounted.current) failed(refusalMessage(failure) ?? "Couldn't reach your game. Check your connection and try again.", retry);
    } finally { if (mounted.current) setResuming(false); }
  }
  async function end() {
    setEnding({ busy: true });
    try { await api.endGame(game.id); if (mounted.current) { setEnding(null); onChanged(); } }
    catch (failure) { if (mounted.current) setEnding({ busy: false, error: refusalMessage(failure) ?? "Couldn't end this game. Check your connection and try again." }); }
  }
  const status = game.state === "active" && !game.limit_stop ? "Game in progress" : gameStatus(game);
  return <section className={styles.game} aria-labelledby="open-game-title">
    <div className={styles.text}>
      <h2 id="open-game-title">{stopping ? "Your last game is still stopping" : game.title || (deckName ?? status)}</h2>
      {stopping ? <p>You can start a new game in a moment.</p> :
        game.left ? <p>{(game.title || deckName) && `${status} · `}You left the table. Your server is still hosting the game.</p> :
        deckName !== undefined && <p>{deckName === null ? "Deck unavailable" : game.title ? `${deckName}, ${status}` : status}{game.practice ? " · Practice from replay" : game.from_board && " · From a playtest"}</p>}
    </div>
    <Toolbar label="Current game">
      {stopping ? <Button onClick={onChanged}>Check again</Button> : <>
        {(!game.left || game.state === "paused") && <Button variant="primary" disabled={resuming} onClick={() => void resume()}>
          {resuming ? "Resuming…" : game.left ? "Resume for others" : "Resume"}
        </Button>}
        {game.owner && rename}
        {game.owner && <Button variant="ghost" disabled={ending !== null || resuming} onClick={() => setEnding({ busy: false })}>End</Button>}
      </>}
    </Toolbar>
    {ending && <ConfirmDialog title={game.practice ? "End this practice game?" : "End this game?"} tone="danger" confirmLabel={game.practice ? "End practice" : "End game"} busy={ending.busy}
      onClose={() => setEnding(null)} onConfirm={() => void end()}>
      {game.practice ? "It ends with no result. The original game is unchanged." : game.shared ? "This ends the game for everyone without a result." : "It stops with no result, and you can start another."}
      {ending.error && <ErrorLine>{ending.error}</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}
