import type { GameView, MatchView } from "../../../shared/contracts.ts";
import { opened } from "../../../shared/open-game.ts";
import { matchGame, matchScore } from "../../../shared/match.ts";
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
  const { match } = game, number = match?.games.find(({ id }) => id === game.id)?.number;
  const inMatch = match && number !== undefined ? `${matchGame(match.length, number)}, ` : "";
  const status = inMatch + (game.state === "active" && !game.limit_stop ? inMatch ? "in progress" : "Game in progress" : gameStatus(game));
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
    {ending && <ConfirmDialog title={game.practice ? "End this practice game?" : match ? "End this match?" : "End this game?"} tone="danger" confirmLabel={game.practice ? "End practice" : match ? "End match" : "End game"} busy={ending.busy}
      onClose={() => setEnding(null)} onConfirm={() => void end()}>
      {game.practice ? "It ends with no result. The original game is unchanged." : match ? "This game and its match stop with no result, and you can start another." : game.shared ? "This ends the game for everyone without a result." : "It stops with no result, and you can start another."}
      {ending.error && <ErrorLine>{ending.error}</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}

/** The owner's match while no game of it runs: its first, whose start they
 * choose, or the next one. In place of Start, as an open game is. */
export function OpenMatch({ host, match, deckName, onContinue, onChanged }: {
  host: GameBrowserHost;
  match: MatchView & { next: NonNullable<MatchView["next"]> };
  deckName?: string | undefined;
  onContinue(): void;
  onChanged(): void;
}) {
  const { Button, Toolbar, ErrorLine, ConfirmDialog } = host.ui;
  const [ending, setEnding] = useState<{ busy: boolean; error?: string } | null>(null);
  const [you, they] = matchScore(match).wins, { number } = match.next;
  async function end() {
    setEnding({ busy: true });
    try { await host.api.endMatch(match.id); setEnding(null); onChanged(); }
    catch (failure) { setEnding({ busy: false, error: refusalMessage(failure) ?? "Couldn't end this match. Check your connection and try again." }); }
  }
  return <section className={styles.game} aria-labelledby="open-match-title">
    <div className={styles.text}>
      <h2 id="open-match-title">{match.title || deckName || "Your match"}</h2>
      <p>{matchGame(match.length, number)}{number > 1 ? `, ${you}–${they}` : ", you choose who goes first"}</p>
    </div>
    <Toolbar label="Current match">
      <Button variant="primary" onClick={onContinue}>Continue</Button>
      <Button variant="ghost" disabled={ending !== null} onClick={() => setEnding({ busy: false })}>End</Button>
    </Toolbar>
    {ending && <ConfirmDialog title="End this match?" tone="danger" confirmLabel="End match" busy={ending.busy} onClose={() => setEnding(null)} onConfirm={() => void end()}>
      It stops without a winner, and you can start another.
      {ending.error && <ErrorLine>{ending.error}</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}
