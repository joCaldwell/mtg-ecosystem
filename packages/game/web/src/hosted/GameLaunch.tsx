import type { GameAdmission, GameOpening, GameRecord, SeatChoice } from "../../../shared/contracts.ts";
import type { GameBrowserHost } from "./host.ts";
import { useEffect, useRef, useState } from "react";
import styles from "./GameLaunch.module.css";

import { openGame } from "../../../shared/open-game.ts";
import { admissionMessage, refusalMessage } from "./admission.ts";

const ADMISSION_DEBOUNCE_MS = 150;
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
export function GameLaunch({ seats, server, host, onLaunching, onConflict }: {
  seats: SeatChoice[]; server?: string; host: GameBrowserHost;
  onLaunching?(launching: boolean): void; onConflict?(): void;
}) {
  const { api } = host;
  const { Button, ErrorLine } = host.ui;
  const failed = host.ui.useErrorToast();
  const [admission, setAdmission] = useState<GameAdmission>({ state: "checking" });
  const [checkError, setCheckError] = useState<string | null>(null);
  const [checkRetry, setCheckRetry] = useState<{ key: string; n: number } | null>(null);
  const [launchBusy, setLaunchBusy] = useState(false);
  const [game, setGame] = useState<GameRecord | null>(null);
  const [launching, setLaunching] = useState(false);
  const selectionKey = JSON.stringify([server ?? null, seats]);
  const mounted = useRef(true), requestId = useRef<string | null>(null), launchInFlight = useRef(false);
  const launchingRef = useRef(false), selectionKeyRef = useRef(selectionKey);
  const latest = useRef({ api, seats, server, onLaunching });
  launchingRef.current = launching;
  selectionKeyRef.current = selectionKey;
  latest.current = { api, seats, server, onLaunching };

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
      void latest.current.api.gameAdmission(latest.current.seats, latest.current.server, controller.signal).then(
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
    const startedKey = selectionKeyRef.current;
    launchInFlight.current = true;
    setLaunchBusy(true);
    try {
      requestId.current ??= crypto.randomUUID();
      launchingRef.current = true;
      setLaunching(true);
      const result: { admission: GameAdmission; game?: GameRecord; opening?: GameOpening } = await api.launchGame(seats, requestId.current, server);
      if (!mounted.current || selectionKeyRef.current !== startedKey) return;
      setCheckError(null);
      setAdmission(result.admission);
      launchingRef.current = false;
      setLaunching(false);
      if (result.game) {
        setGame(result.game);
        if (result.admission.state === "supported" && result.admission.launch_ready && result.game.state === "active") host.navigateGame(result.game.id, result.opening);
        else onConflict?.();
      } else {
        requestId.current = null;
      }
    } catch (failure) {
      if (!mounted.current || selectionKeyRef.current !== startedKey) return;
      const refusal = refusalMessage(failure);
      const retry = { label: "Try again", onAction: () => { if (mounted.current && selectionKeyRef.current === startedKey) void start(); } };
      if (refusal === null) failed("We couldn't tell whether your game started.", retry);
      else {
        requestId.current = null;
        launchingRef.current = false;
        setLaunching(false);
        const open = (failure as { status?: unknown }).status === 409 && onConflict
          ? await api.listGames().then(({ games }) => openGame(games) !== undefined, () => false) : false;
        if (!mounted.current || selectionKeyRef.current !== startedKey) return;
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
  const ready = !checkError && admission.state === "supported" && admission.launch_ready && !game;
  const refused = !checkError && !checking && !ready && !game;

  return <section className={styles.launch} aria-label="Game launch" aria-busy={checking || launchBusy}>
    <div className={styles.actions}>
      {game ? <p id="game-admission" role="status" className={styles.status}>
          {game.state === "active" ? "Your game is ready." : game.state === "completed" ? "Your game is complete." : "Your game is saved. Its session is currently paused."}
        </p>
        : checkError ? <ErrorLine id="game-admission" action={{ label: "Try again", onAction: retryCheck }}>{checkError}</ErrorLine>
        : refused ? <ErrorLine id="game-admission" {...(admission.state === "unavailable" ? { action: { label: "Try again", onAction: retryCheck } } : {})}>{admissionMessage(admission)}</ErrorLine>
        : <p id="game-admission" className={styles.status} aria-live="polite">{admissionMessage(admission)}</p>}
      <Button variant="primary" disabled={launchBusy || !ready} aria-describedby="game-admission" onClick={() => void start()}>Start game</Button>
    </div>
    {admission.state === "unsupported" && !!admission.unplayable?.length && <ul className={styles.unplayable} aria-label="Cards not playable yet">
      {admission.unplayable.map(card => <li key={card.oracle_id}>{card.name ?? card.oracle_id} <span>{card.reasons.join(", ")}</span></li>)}
    </ul>}
  </section>;
}
