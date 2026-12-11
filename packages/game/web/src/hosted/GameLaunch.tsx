import type { GameAdmission, GameRecord, PreconSummary, SeatChoice } from "../../../shared/contracts.ts";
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
 * `onConflict` so the page shows it. Each opponent plays the human's deck
 * unless given another of `decks` (the owner's) or a precon. */
export function GameLaunch({ deckId, revision, decks, server, host, onLaunching, onConflict }: { deckId: number; revision: number; decks: ReadonlyArray<{ id: number; name: string; revision: number }>; server?: string; host: GameBrowserHost; onLaunching?(launching: boolean): void; onConflict?(): void }) {
  const { api } = host;
  const { Button, Select } = host.ui;
  const failed = host.ui.useErrorToast();
  const [admission, setAdmission] = useState<GameAdmission>({ state: "not_checked" });
  const [busy, setBusy] = useState(false);
  const [game, setGame] = useState<GameRecord | null>(null);
  const [launching, setLaunching] = useState(false);
  const mounted = useRef(true), requestId = useRef<string | null>(null), report = useRef(onLaunching);
  report.current = onLaunching;
  const [precons, setPrecons] = useState<PreconSummary[]>([]);
  const [opponents, setOpponents] = useState(["self", "self", "self"]);
  useEffect(() => { api.listPrecons().then(r => { if (mounted.current) setPrecons(r.precons); }, () => {}); }, [api]);
  const choice = (value: string): SeatChoice => {
    const [kind, id] = value.split(":");
    const deck = kind === "deck" ? decks.find(d => d.id === Number(id)) : undefined;
    return kind === "precon" ? { precon: Number(id) } : deck ? { deck_id: deck.id, revision: deck.revision } : { deck_id: deckId, revision };
  };
  const options = [{ value: "self", label: "Your deck" }, ...decks.filter(d => d.id !== deckId).map(d => ({ value: `deck:${d.id}`, label: d.name })),
    ...precons.map(p => ({ value: `precon:${p.id}`, label: `${p.name} · precon` }))];
  // A choice whose deck is gone shows and plays as the human's deck.
  const shown = opponents.map(v => options.some(o => o.value === v) ? v : "self");
  const seats = [{ deck_id: deckId, revision }, ...shown.map(choice)];
  // New seat decks or revisions are a new launch: their own check and request key.
  const seatKey = JSON.stringify(seats);
  useEffect(() => { requestId.current = null; setAdmission({ state: "not_checked" }); }, [seatKey]);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; report.current?.(false); }; }, []);
  useEffect(() => { report.current?.(launching); }, [launching]);
  async function perform(launch: boolean) {
    if (busy) return;
    setBusy(true);
    if (!launch) setAdmission({ state: "checking" });
    try {
      if (launch) { requestId.current ??= crypto.randomUUID(); setLaunching(true); }
      const result: { admission: GameAdmission; game?: GameRecord } = launch ? await api.launchGame(seats, requestId.current!, server) : await api.gameAdmission(seats, server);
      if (!mounted.current) return;
      setAdmission(result.admission); setLaunching(false);
      if ("game" in result && result.game) {
        setGame(result.game);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game.state === "active") host.navigateGame(result.game.id);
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
    <div className={styles.seats}>{shown.map((value, i) => <div key={i} className={styles.seat}>
      <label id={`opponent-${i + 1}`}>Opponent {i + 1}</label>
      <Select aria-labelledby={`opponent-${i + 1}`} value={value} options={options} disabled={busy || !!game}
        onChange={next => setOpponents(shown.map((v, j) => j === i ? next : v))} />
    </div>)}</div>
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
