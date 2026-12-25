import type { GameAdmission, GameView, SeatChoice } from "../../../shared/contracts.ts";
import type { GameBrowserHost } from "./host.ts";
import { type ReactNode, useEffect, useRef, useState } from "react";
import styles from "./GameLaunch.module.css";

import { opened, openGame } from "../../../shared/open-game.ts";
import { admissionNotice, refusalMessage } from "./admission.ts";

const ADMISSION_DEBOUNCE_MS = 250;
const CHECK_FAILED = "Couldn't check these decks. Check your connection and try again.";

/** Automatically checks deck/server compatibility after a short debounce;
 * stale responses are aborted and fenced so they cannot authorize a newer
 * selection. Retry keeps the same key after an uncertain launch, never mints
 * another game. `server` is one of the owner's servers; omitted, the site's
 * host. `onLaunching` is true from a launch request until its answer arrives
 * (through failed attempts), so the page keeps this mounted on the same host
 * meanwhile. The page shows `OpenGame` instead of this while a game is open; a
 * launch that still meets one (opened elsewhere), or that leaves its game
 * paused, calls `onConflict` so the page shows it. */
export function GameLaunch({ format, seats, length, server, title, onCreated, options, host, onLaunching, onConflict }: {
  title?: string; onCreated?(): void; options?: ReactNode; format: string; seats: SeatChoice[]; length: number; server?: string; host: GameBrowserHost;
  onLaunching?(launching: boolean): void; onConflict?(): void;
}) {
  const { api } = host;
  const { Button, ErrorLine } = host.ui;
  const failed = host.ui.useErrorToast();
  const [admission, setAdmission] = useState<GameAdmission>({ state: "checking" });
  const [checkError, setCheckError] = useState<string | null>(null);
  const [checkRetry, setCheckRetry] = useState<{ key: string; n: number } | null>(null);
  const [launchBusy, setLaunchBusy] = useState(false);
  const [game, setGame] = useState<GameView | null>(null);
  const [launching, setLaunching] = useState(false);
  const selectionKey = JSON.stringify([server ?? null, format, seats]);
  const mounted = useRef(true), requestId = useRef<string | null>(null), launchInFlight = useRef(false);
  const launchingRef = useRef(false);
  const latest = useRef({ api, format, seats, server, onLaunching });
  launchingRef.current = launching;
  latest.current = { api, format, seats, server, onLaunching };

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; latest.current.onLaunching?.(false); };
  }, []);
  useEffect(() => { latest.current.onLaunching?.(launching); }, [launching]);

  useEffect(() => {
    if (launchingRef.current) return;
    requestId.current = null;
    setGame(null);
    setCheckError(null);
    setAdmission({ state: "checking" });
    let cancelled = false;
    const controller = new AbortController();
    const delay = checkRetry?.key === selectionKey ? 0 : ADMISSION_DEBOUNCE_MS;
    const timer = setTimeout(() => {
      void latest.current.api.gameAdmission(latest.current.format, latest.current.seats, latest.current.server, controller.signal).then(
        result => {
          if (cancelled || !mounted.current) return;
          setCheckError(null);
          setAdmission(result.admission);
        },
        failure => {
          if (cancelled || !mounted.current || controller.signal.aborted || (failure instanceof Error && failure.name === "AbortError")) return;
          setCheckError(refusalMessage(failure) ?? CHECK_FAILED);
        },
      );
    }, delay);
    return () => { cancelled = true; clearTimeout(timer); controller.abort(); };
  }, [selectionKey, checkRetry]);

  async function start() {
    if (launchInFlight.current) return;
    requestId.current ??= crypto.randomUUID();
    const launch = { format, seats, length, requestId: requestId.current, server, title };
    if (host.beginLaunch?.(launch, onCreated)) return;
    launchInFlight.current = true;
    setLaunchBusy(true);
    try {
      launchingRef.current = true;
      setLaunching(true);
      const result = await api.launchGame(launch);
      if (result.game || result.match) onCreated?.();
      if (!mounted.current) return;
      setCheckError(null);
      setAdmission(result.admission);
      launchingRef.current = false;
      setLaunching(false);
      if (result.game) {
        setGame(result.game);
        if (opened(result)) host.navigateGame(result.game.id, result.opening, result.game);
        else onConflict?.();
      } else if (result.match) {
        host.navigateMatch(result.match);
      } else {
        requestId.current = null;
      }
    } catch (failure) {
      if (!mounted.current) return;
      const refusal = refusalMessage(failure);
      const retry = { label: "Try again", onAction: () => { if (mounted.current) void start(); } };
      if (refusal === null) failed("We couldn't tell whether your game started.", retry);
      else {
        requestId.current = null;
        launchingRef.current = false;
        setLaunching(false);
        const open = (failure as { status?: unknown }).status === 409 && onConflict
          ? await api.listGames().then(({ games }) => openGame(games) !== undefined, () => false) : false;
        if (!mounted.current) return;
        if (open) onConflict!();
        else failed(refusal, retry);
      }
    } finally {
      launchInFlight.current = false;
      if (mounted.current) setLaunchBusy(false);
    }
  }

  const retryCheck = () => setCheckRetry(prev => ({ key: selectionKey, n: (prev?.key === selectionKey ? prev.n : 0) + 1 }));
  const checking = !checkError && admission.state === "checking";
  const { message, cards } = admissionNotice(admission);
  const ready = !checkError && admission.state === "supported" && admission.launch_ready && !game;

  return <section className={styles.launch} aria-label="Game launch" aria-busy={checking || launchBusy}>
    <div className={styles.actions}>
      {game ? <p id="game-admission" role="status" className={styles.status}>
          {game.state === "active" ? game.limit_stop === "stopped" ? "Your game has stopped at a limit." : game.limit_stop ? "Your game is paused at a limit." : "Your game is ready." : game.state === "completed" ? "Your game is complete." : "Your game is saved. Its session is currently paused."}
        </p>
        : checkError ? <ErrorLine id="game-admission" action={{ label: "Try again", onAction: retryCheck }}>{checkError}</ErrorLine>
        : <p id="game-admission" className={styles.status} aria-live="polite">{message}</p>}
      {options}
      <Button variant="primary" disabled={launchBusy || !ready} aria-describedby="game-admission" onClick={() => void start()}>Start game</Button>
    </div>
    {cards.length > 0 && <ul className={styles.unplayable} aria-label="Deck issues">
      {cards.map(card => <li key={card.id}>{card.name} <span>{card.reason}</span></li>)}
    </ul>}
  </section>;
}
