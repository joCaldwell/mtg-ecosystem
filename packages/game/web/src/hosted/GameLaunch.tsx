import type { GameAdmission, GameRecord } from "../../../shared/contracts.ts";
import type { GameBrowserHost } from "./host.ts";
import { useEffect, useRef, useState } from "react";
import styles from "./GameLaunch.module.css";

import { admissionMessage, refusalMessage } from "./admission.ts";

/** Keyed by deck/revision/server; obsolete responses cannot authorize a new
 * selection. Retry keeps the same key after an uncertain launch, never mints
 * another game. `server` is one of the owner's servers; omitted, the site's host.
 * `onLaunching` is true from a launch request until its answer arrives (through
 * failed attempts), so the page keeps this mounted on the same host meanwhile. */
export function GameLaunch({ deckId, revision, server, host, onLaunching }: { deckId: number; revision: number; server?: string; host: GameBrowserHost; onLaunching?(launching: boolean): void }) {
  const { api } = host;
  const { Button, ErrorNote, ConfirmDialog } = host.ui;
  const [admission, setAdmission] = useState<GameAdmission>({ state: "not_checked" });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [game, setGame] = useState<GameRecord | null>(null);
  const [launching, setLaunching] = useState(false);
  // Another open game refused this launch; the owner can end it and retry.
  const [blocking, setBlocking] = useState<{ id: string; confirming: boolean; busy: boolean; error?: string } | null>(null);
  const mounted = useRef(true), requestId = useRef<string | null>(null), report = useRef(onLaunching);
  report.current = onLaunching;
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; report.current?.(false); }; }, []);
  useEffect(() => { report.current?.(launching); }, [launching]);
  async function perform(launch: boolean) {
    if (busy) return;
    setBusy(true); setError(""); setBlocking(null);
    if (!launch) setAdmission({ state: "checking" });
    try {
      if (launch) { requestId.current ??= crypto.randomUUID(); setLaunching(true); }
      const result: { admission: GameAdmission; game?: GameRecord } = launch ? await api.launchGame(deckId, revision, requestId.current!, server) : await api.gameAdmission(deckId, revision, server);
      if (!mounted.current) return;
      setAdmission(result.admission); setLaunching(false);
      if ("game" in result && result.game) {
        setGame(result.game);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game.state === "active") host.navigateGame(result.game.id);
      }
    } catch (failure) {
      if (!mounted.current) return;
      const refusal = refusalMessage(failure);
      if (refusal !== null) setLaunching(false);
      const open = launch && (failure as { status?: unknown }).status === 409 ? await openGame() : null;
      if (!mounted.current) return;
      if (open) { setBlocking({ id: open, confirming: false, busy: false }); return; }
      setError(refusal ?? (launch ? "The launch outcome is unknown. Retry uses the same game request." : "Could not check compatibility. Try again."));
      if (!launch) setAdmission({ state: "unavailable", reason: "native_unavailable" });
    }
    finally { if (mounted.current) setBusy(false); }
  }
  /** The owner's game that is not ended, if any. */
  async function openGame(): Promise<string | null> {
    try { return (await api.listGames()).games.find(game => game.state !== "completed" && game.state !== "interrupted")?.id ?? null; }
    catch { return null; }
  }
  async function endAndStart(id: string) {
    setBlocking({ id, confirming: true, busy: true });
    try { await api.endGame(id); }
    catch (failure) {
      if (mounted.current) setBlocking({ id, confirming: true, busy: false, error: failure instanceof Error ? failure.message : "Could not end that game." });
      return;
    }
    if (!mounted.current) return;
    setBlocking(null);
    await perform(true);
  }
  const ready = admission.state === "supported" && admission.launch_ready && !game;
  return <section className={styles.launch} aria-label="Game launch" aria-busy={busy}>
    <p id="game-admission" aria-live="polite">{admissionMessage(admission)}</p>
    {error && <ErrorNote>{error}</ErrorNote>}
    {blocking && <div className={styles.notice} role="status">
      <span>Another game is still open. End it to start this one.</span>
      <Button disabled={busy} onClick={() => setBlocking({ ...blocking, confirming: true })}>End it and start</Button>
    </div>}
    <div className={styles.actions}>
      <Button {...(ready ? {} : { variant: "primary" as const })} disabled={busy} onClick={() => void perform(false)}>Check compatibility</Button>
      <Button variant="primary" disabled={busy || !ready} aria-describedby="game-admission" onClick={() => void perform(true)}>Start game</Button>
    </div>
    {blocking?.confirming && <ConfirmDialog title="End your open game?" tone="danger" confirmLabel="End game" busy={blocking.busy}
      onClose={() => setBlocking({ id: blocking.id, confirming: false, busy: false })} onConfirm={() => void endAndStart(blocking.id)}>
      It stops with no result, then this game starts.
      {blocking.error && <ErrorNote>{blocking.error}</ErrorNote>}
    </ConfirmDialog>}
    {game && <p role="status">{game.state === "active" ? "Your game is ready." : game.state === "completed" ? "Your game is complete." : "Your game is saved. Its session is currently paused."}</p>}
  </section>;
}
