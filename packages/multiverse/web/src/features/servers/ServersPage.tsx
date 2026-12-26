import { useFolders } from "../../app/Folders.tsx";
import { useState } from "react";
import { api, errorWords, type DeckSummary, type GameView, type GameServerView } from "../../api/client.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { gameBrowserHost } from "../../app/game-host.ts";
import { type PlaySelection, href, navigate } from "../../app/routes.ts";
import { ago } from "../../domain/time.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { seatNames } from "../play/index.ts";
import { Button, ButtonLink, ConfirmDialog, Dialog, Dot, EmptyState, ErrorLine, ErrorPanel, Field, Icon, Loading, Menu, Page, PageHeader, TextField, useToast } from "../../ui/index.ts";
import styles from "./ServersPage.module.css";

const live = (game: GameView) => game.state === "active" || game.state === "provisioning";
const ended = (game: GameView) => game.state === "completed" || game.state === "interrupted";

function gameState(game: GameView, names: readonly (string | null)[]): string {
  if (game.outcome?.kind === "draw") return "Draw";
  if (game.outcome?.kind === "win") {
    const winner = game.outcome.winner, seat = game.seats[winner];
    if (seat?.played_by === "bot" || (winner === game.viewer && game.left)) {
      return winner === game.viewer ? "A bot won with your deck"
        : seat?.handle ? `A bot won with ${seat.handle}’s deck` : `${names[winner] ?? `Seat ${winner + 1}`} won`;
    }
    return winner === game.viewer ? "You won" : `${names[winner] ?? `Seat ${winner + 1}`} won`;
  }
  if (game.pause === "owner_ended") return "Ended by you";
  if (game.pause === "person_gone") return "No players left";
  if (game.pause === "human_timeout" && game.shared) return "The last player timed out";
  if (game.state === "completed") return "Complete";
  if (game.state === "interrupted") return "Interrupted";
  if (game.state === "active") return game.limit_stop === "stopped" ? "Stopped" : game.limit_stop === "paused" ? "Paused" : "In progress";
  if (game.state === "provisioning") return "Starting";
  if (game.pause === "owner_paused") return "Paused by you";
  if (game.pause === "rule_fault") return "Stopped · rules error";
  if (game.pause === "native_unavailable" && game.absent_since != null) return "Waiting for the server";
  return "Paused";
}

export function ServersPage({ deckId, precon, format, server }: PlaySelection) {
  const servers = useGameServers();
  const { decks } = useFolders();
  const phone = useIsPhone();
  const { toast } = useToast();
  const [renaming, setRenaming] = useState<GameServerView | null>(null);
  const [removing, setRemoving] = useState<GameServerView | null>(null);
  // One game the owner is ending or removing, with its server.
  const [gameAction, setGameAction] = useState<{ kind: "end" | "remove"; game: GameView; server: GameServerView } | null>(null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);

  /** A page action reports failure as a toast with Try again; a dialog action
   * reports it inside the dialog, which covers the toast. */
  async function act(work: () => Promise<unknown>, failed: string, done?: string, retry?: () => void) {
    setBusy(true); setError(null);
    try { await work(); servers.reload(); if (done) toast(done); return true; }
    catch (e) {
      const message = `${failed} ${errorWords(e)}`;
      if (retry) toast(message, { tone: "error", action: { label: "Try again", onAction: retry } });
      else setError(message);
      return false;
    }
    finally { setBusy(false); }
  }
  async function resume(game: GameView) {
    await act(async () => {
      const result = await api.resumeGame(game.id);
      if (result.game?.state === "active" && !game.left && !result.game.left) gameBrowserHost.navigateGame(game.id, result.opening, result.game);
    }, "Couldn't resume this game.", undefined, () => void resume(game));
  }
  const pause = (server: GameServerView): void => void act(() => api.pauseServer(server.id), `Couldn't pause games on ${server.name}.`, `Paused games on ${server.name}`, () => pause(server));
  const restart = (server: GameServerView): void => void act(() => api.restartServer(server.id), `Couldn't restart ${server.name}.`, `Restarting ${server.name}`, () => restart(server));
  const close = () => { setRenaming(null); setRemoving(null); setGameAction(null); setError(null); };
  const list = servers.data?.servers;
  const deckById = new Map((decks.data ?? []).map(deck => [deck.id, deck] as const));

  const connect = href({ page: "server-connect", deckId, precon, format, server });
  return <Page width="md" header={<PageHeader title="Servers"
    meta={<ButtonLink variant="ghost" size="sm" href={href({ page: "play", deckId, precon, format, server })} icon={<Icon name="back" />}>Back to Play</ButtonLink>}
    actions={
    <ButtonLink href={connect}><Icon name="plus" size={14} aria-hidden="true" />Add server</ButtonLink>} />}>
    <div className={styles.list}>
      {servers.error && !list ? <ErrorPanel title="Couldn't load your servers" onRetry={servers.reload}>{servers.error}</ErrorPanel> : servers.loading && !list ? <Loading /> : !list?.length
        ? <EmptyState icon="globe" title="No servers yet" action={<ButtonLink variant="primary" href={connect}>Add server</ButtonLink>} />
        : list.map(server => <ServerRow key={server.id} server={server} decks={deckById} busy={busy}
          onStart={() => navigate({ page: "play", deckId, precon, format, server: server.id })}
          onRename={() => { setName(server.name); setRenaming(server); }}
          onPause={() => pause(server)}
          onRestart={() => restart(server)}
          onRemove={() => setRemoving(server)}
          onResume={game => void resume(game)}
          onEndGame={game => setGameAction({ kind: "end", game, server })}
          onRemoveGame={game => setGameAction({ kind: "remove", game, server })} />)}
    </div>
    {renaming && <Dialog title="Rename server" onClose={close} busy={busy} placement={phone ? "sheet" : "center"} footer={<>
      <Button variant="ghost" size={phone ? "touch" : "md"} onClick={close} disabled={busy}>Cancel</Button>
      <Button variant="primary" size={phone ? "touch" : "md"} type="submit" form="rename-server" disabled={busy || !name.trim()}>Save</Button>
    </>}>
      <form id="rename-server" onSubmit={e => { e.preventDefault(); void act(() => api.renameServer(renaming.id, name), "Couldn't rename this server.").then(ok => { if (ok) close(); }); }}>
        <Field label="Name"><TextField value={name} onChange={e => setName(e.target.value)} maxLength={60} required autoFocus disabled={busy} /></Field>
        {error && <ErrorLine>{error}</ErrorLine>}
      </form>
    </Dialog>}
    {removing && <ConfirmDialog title={`Remove ${removing.name}?`} tone="danger" confirmLabel="Remove server" cancelLabel="Keep server" busy={busy} sheet={phone} onClose={close}
      onConfirm={() => void act(() => api.removeServer(removing.id), `Couldn't remove ${removing.name}.`, `Removed ${removing.name}`).then(ok => { if (ok) close(); })}>
      {removing.games.some(game => !ended(game)) ? "Its games end without a result, and it disconnects." : "It disconnects from your account."}
      {error && <ErrorLine>{error}</ErrorLine>}
    </ConfirmDialog>}
    {gameAction && (() => {
      const { kind, game, server } = gameAction, deck = "precon" in game.deck ? game.deck.name : deckById.get(game.deck.deck_id)?.name ?? "this game";
      return kind === "end"
        ? <ConfirmDialog title="End this game?" tone="danger" confirmLabel="End game" busy={busy} sheet={phone} onClose={close}
          onConfirm={() => void act(() => api.endGame(game.id), "Couldn't end this game.", "Game ended").then(ok => { if (ok) close(); })}>
          {game.shared ? "This ends the game for everyone without a result." : `${deck} ends without a result.`}
          {error && <ErrorLine>{error}</ErrorLine>}
        </ConfirmDialog>
        : <ConfirmDialog title="Remove this game?" tone="danger" confirmLabel="Remove game" busy={busy} sheet={phone} onClose={close}
          onConfirm={() => void act(() => api.removeGame(game.id), "Couldn't remove this game.", "Game removed").then(ok => { if (ok) close(); })}>
          It is deleted from your games and from {server.name}. If you reported a problem with it, that machine keeps a copy.
          {error && <ErrorLine>{error}</ErrorLine>}
        </ConfirmDialog>;
    })()}
  </Page>;
}

function ServerRow({ server, decks, busy, onStart, onRename, onPause, onRestart, onRemove, onResume, onEndGame, onRemoveGame }: {
  server: GameServerView; decks: ReadonlyMap<number, DeckSummary>; busy: boolean;
  onStart(): void; onRename(): void; onPause(): void; onRestart(): void; onRemove(): void; onResume(game: GameView): void;
  onEndGame(game: GameView): void; onRemoveGame(game: GameView): void;
}) {
  const update = server.status === "update_required", offline = server.status === "offline";
  const running = server.games.filter(live).length;
  return <section className={styles.server} aria-label={server.name}>
    <Dot className={styles.dot} tone={offline ? "neutral" : update ? "warn" : "add"} pulse={!offline && !update} aria-hidden="true" />
    <div className={styles.who}>
      <h2 className={styles.name}>{server.name}</h2>
      <div className={styles.meta}>
        {update ? <span className={styles.warn}>Update required</span> : <span>{offline ? "Offline" : "Online"}</span>}
        {offline && server.last_seen_at && <span>Last seen {ago(server.last_seen_at)}</span>}
        <span>{server.platform}</span>
        <span>{server.version}{server.needed_version && ` → ${server.needed_version}`}</span>
        {update && server.engine_build_id && <span>engine {server.engine_build_id.slice(0, 7)}</span>}
        {update && <span>Online</span>}
        {!offline && !update && <span>{running === 1 ? "1 game" : `${running} games`}</span>}
      </div>
    </div>
    <div className={styles.actions}>
      {server.status === "online" && <Button size="sm" onClick={onStart}>Start game</Button>}
      <Menu label="Actions" icon="more" ariaLabel={`Actions for ${server.name}`} size="sm" align="end" items={[
        { id: "rename", label: "Rename", disabled: busy, onSelect: onRename },
        { id: "pause", label: "Pause all games", disabled: busy || !server.games.some(game => live(game) || game.pause === "native_unavailable" && game.absent_since != null), onSelect: onPause },
        { id: "restart", label: "Restart", disabled: busy || offline, onSelect: onRestart },
        { id: "remove", label: "Remove server", tone: "cut", separated: true, disabled: busy, onSelect: onRemove },
      ]} />
    </div>
    {server.games.length > 0 && <ul className={styles.games} role="list" aria-label={`Games on ${server.name}`}>
      {server.games.map(game => {
        const deck = "deck_id" in game.deck ? decks.get(game.deck.deck_id) : undefined;
        const labels = seatNames(game);
        const names = game.seats.map((s, i) => s.played_by === "bot" ? (s.handle ? "Bot" : labels[i] ?? "Bot") : s.seat === game.viewer ? "You" : labels[i] ?? "Bot");
        return <li key={game.id} className={styles.game}>
          <DeckThumbnail cards={deck?.commander_art ?? game.seats[game.viewer]?.art} className={styles.art} />
          <span className={styles.seats} aria-label={names.join(", ")}>
            {names.map((name, i) => <span key={i} title={name} className={i === game.viewer ? `${styles.seat} ${styles.you}` : styles.seat} aria-hidden="true">
              {name[0]?.toUpperCase()}
            </span>)}
          </span>
          <span className={styles.gameText}>
            <span className={styles.deck}>{"precon" in game.deck ? game.deck.name : deck?.name ?? "Deck"}</span>
            <span className={styles.state}>{gameState(game, labels)}{game.left && !ended(game) && " · You left"}</span>
          </span>
          {game.state === "paused" && (game.left || game.pause === "owner_paused")
            ? <Button size="sm" variant="ghost" disabled={busy || server.status !== "online"} onClick={() => onResume(game)}>{game.left ? "Resume for others" : "Resume"}</Button>
            : !game.left && <ButtonLink size="sm" variant="ghost" href={href({ page: "live-game", gameId: game.id })}>Open</ButtonLink>}
          {game.left && !ended(game)
            ? <Button size="sm" variant="ghost" disabled={busy} onClick={() => onEndGame(game)}>End game</Button>
            : <Menu label="Game actions" icon="more" ariaLabel={`Actions for ${deck?.name ?? "this game"}`} size="sm" align="end" items={[ended(game)
              ? { id: "remove", label: "Remove game", tone: "cut", disabled: busy || !game.consumers_stopped && game.state !== "completed", onSelect: () => onRemoveGame(game) }
              : { id: "end", label: "End game", tone: "cut", disabled: busy, onSelect: () => onEndGame(game) }]} />}
        </li>;
      })}
    </ul>}
  </section>;
}
