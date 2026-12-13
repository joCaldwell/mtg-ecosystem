import type { GameAdmission, GameOpening, GameRecord, SeatChoice } from "../../../shared/contracts.ts";
import type { GameBrowserHost } from "./host.ts";
import { useEffect, useRef, useState } from "react";
import styles from "./GameLaunch.module.css";

import { openGame } from "../../../shared/open-game.ts";
import { admissionMessage, refusalMessage } from "./admission.ts";

/** Keyed by deck/revision/server; obsolete responses cannot authorize a new
 * selection. Retry keeps the same key after an uncertain launch, never mints
 * another game. `server` is one of the owner's servers; omitted, the site's host.
 * `onLaunching` is true from a launch request until its answer arrives (through
 * failed attempts), so the page keeps this mounted on the same host meanwhile.
 * The page shows `OpenGame` instead of this while a game is open; a launch that
 * still meets one (opened elsewhere), or that leaves its game paused, calls
 * `onConflict` so the page shows it. */
export function GameLaunch({ seats, server, host, onLaunching, onConflict }: {
  seats: SeatChoice[]; server?: string; host: GameBrowserHost;
  onLaunching?(launching: boolean): void; onConflict?(): void;
}) {
  const { api } = host;
  const { Button } = host.ui;
  const failed = host.ui.useErrorToast();
  const [admission, setAdmission] = useState<GameAdmission>({ state: "not_checked" });
  const [busy, setBusy] = useState(false);
  const [game, setGame] = useState<GameRecord | null>(null);
  const [launching, setLaunching] = useState(false);
  const mounted = useRef(true), requestId = useRef<string | null>(null), report = useRef(onLaunching);
  report.current = onLaunching;
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; report.current?.(false); }; }, []);
  useEffect(() => { report.current?.(launching); }, [launching]);
  async function perform(launch: boolean) {
    if (busy) return;
    setBusy(true);
    if (!launch) setAdmission({ state: "checking" });
    try {
      if (launch) { requestId.current ??= crypto.randomUUID(); setLaunching(true); }
      const result: { admission: GameAdmission; game?: GameRecord; opening?: GameOpening } = launch ? await api.launchGame(seats, requestId.current!, server) : await api.gameAdmission(seats, server);
      if (!mounted.current) return;
      setAdmission(result.admission); setLaunching(false);
      if ("game" in result && result.game) {
        setGame(result.game);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game.state === "active") host.navigateGame(result.game.id, result.opening);
        else if (launch) onConflict?.();
      }
    } catch (failure) {
      if (!mounted.current) return;
      const refusal = refusalMessage(failure);
      const retry = { label: "Try again", onAction: () => { if (mounted.current) void perform(launch); } };
      if (!launch) { setAdmission({ state: "not_checked" }); failed(refusal ?? "Couldn't check this deck. Check your connection and try again.", retry); }
      else if (refusal === null) failed("We couldn't tell whether your game started.", retry);
      else {
        setLaunching(false);
        const open = (failure as { status?: unknown }).status === 409 && onConflict
          ? await api.listGames().then(({ games }) => openGame(games) !== undefined, () => false) : false;
        if (!mounted.current) return;
        if (open) onConflict!();
        else failed(refusal, retry);
      }
    }
    finally { if (mounted.current) setBusy(false); }
  }
  const ready = admission.state === "supported" && admission.launch_ready && !game;
  return <section className={styles.launch} aria-label="Game launch" aria-busy={busy}>
    <p id="game-admission" aria-live="polite">{admissionMessage(admission)}</p>
    {admission.state === "unsupported" && !!admission.unplayable?.length && <ul className={styles.unplayable} aria-label="Cards not playable yet">
      {admission.unplayable.map(card => <li key={card.oracle_id}>{card.name ?? card.oracle_id} <span>{card.reasons.join(", ")}</span></li>)}
    </ul>}
    <div className={styles.actions}>
      <Button {...(ready ? {} : { variant: "primary" as const })} disabled={busy} onClick={() => void perform(false)}>Check compatibility</Button>
      <Button variant="primary" disabled={busy || !ready} aria-describedby="game-admission" onClick={() => void perform(true)}>Start game</Button>
    </div>
    {game && <p role="status">{game.state === "active" ? "Your game is ready." : game.state === "completed" ? "Your game is complete." : "Your game is saved. Its session is currently paused."}</p>}
  </section>;
}
