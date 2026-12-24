import { FinalGameTable, forgetFinalGame, GameSession, keepFinal, loadFinalGame, LiveTableShell, ReportForm, unpackReplay, useReport } from "../app/session.ts";
import type { GameOpeningReads, GameRecord } from "../../../shared/contracts.ts";
import type { GameBrowserHost, ReplayLink, StartingLaunch, StashedLaunch } from "./host.ts";
import { type ComponentType, type ReactNode, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { opened, openGame, REPORT_NOTE_MAX, reportable, starting } from "../../../shared/open-game.ts";
import { admissionMessage, refusalMessage, resumeMessage } from "./admission.ts";
import styles from "./LiveGamePage.module.css";

export { REPLAY_LIMITS } from "../app/session.ts";

type Grant = { gameId: string; attempt: number; deckId?: number; file?: File; opening?: GameOpeningReads; hand?: StashedLaunch['hand']; error?: string };
type Saved = { gameId: string; attempt: number; game?: GameRecord; error?: string; denied?: boolean };
function savedStatus(game: GameRecord): string {
  if (game.state === "completed") return game.outcome?.kind === "draw" ? "The game ended in a draw."
    : game.outcome?.kind === "win" ? game.outcome.winner === 0 ? "You won." : `Seat ${game.outcome.winner + 1} won.` : "The game is complete.";
  if (game.state === "provisioning") return "";
  if (game.pause === "human_timeout") return "The game stopped after the human decision time limit.";
  if (game.pause === "lifetime_exceeded") return "The game stopped after the game time limit.";
  if (game.pause === "owner_ended") return "You ended this game.";
  if (game.pause === "owner_paused") return "You paused games on this server.";
  if (game.pause === "consumer_failed") return "An automated opponent stopped running.";
  if (game.pause === "rule_fault") return "The game hit a rules error and can’t continue.";
  if (game.pause === "identity_mismatch") return "The server’s game data didn’t match the saved table.";
  if (game.pause === "native_unavailable") {
    if (game.state === "interrupted") return "The server hosting this game is no longer available.";
    return game.absent_since != null ? "Lost contact with the game server. Waiting for it to reconnect." : "The server couldn’t keep this game running.";
  }
  return "";
}
/** Seat requests refused while the site calls the game live, one a status read, before the page says so. */
const REFUSALS = 12;
/** The table bar's word for a game that is not live. */
function stoppedLabel(game: GameRecord): string {
  if (game.state === "completed") return game.outcome?.kind === "draw" ? "Draw"
    : game.outcome?.kind === "win" ? game.outcome.winner === 0 ? "You win" : `Seat ${game.outcome.winner + 1} wins` : "Game over";
  return game.state === "provisioning" ? "Starting" : game.pause === "rule_fault" ? "Stopped" : game.state === "paused" ? "Paused" : "Ended";
}
/** Immediate fixed-layout table shell shown the moment Start is clicked, while
 * `POST /api/games` runs. Preserves `requestId` on uncertain transport errors
 * so retry never mints a duplicate game, and returns cleanly to Play on back
 * or open-game conflicts. */
export function LiveGameStarting({ launch, host, onBack, onConflict }: {
  launch: StartingLaunch;
  host: GameBrowserHost;
  onBack: () => void;
  onConflict: () => void;
}) {
  const { Button, ErrorPanel } = host.ui;
  const [error, setError] = useState<{ message: string; retryable: boolean; keepRequestId: boolean } | null>(null);
  const latest = useRef({ host, onBack, onConflict });
  latest.current = { host, onBack, onConflict };
  useEffect(() => {
    let active = true;
    setError(null);
    void launch.promise.then(
      result => {
        if (!active) return;
        if (result.game) {
          if (opened(result)) {
            latest.current.host.navigateGame(result.game.id, result.opening, result.game);
          } else {
            latest.current.onConflict();
          }
        } else {
          setError({ message: admissionMessage(result.admission), retryable: false, keepRequestId: false });
        }
      },
      async failure => {
        if (!active) return;
        const refusal = refusalMessage(failure);
        if (refusal === null) {
          setError({ message: "We couldn't tell whether your game started.", retryable: true, keepRequestId: true });
          return;
        }
        const open = (failure as { status?: unknown }).status === 409
          ? await latest.current.host.api.listGames().then(({ games }) => openGame(games) !== undefined, () => false)
          : false;
        if (!active) return;
        if (open) { latest.current.onConflict(); return; }
        setError({ message: refusal, retryable: true, keepRequestId: false });
      },
    );
    return () => { active = false; };
  }, [launch]);
  const retry = () => {
    const nextRequestId = error?.keepRequestId ? launch.requestId : crypto.randomUUID();
    if (!host.beginLaunch?.(launch.seats, nextRequestId, launch.server, launch.title, launch.onCreated)) onBack();
  };
  return <div className={styles.page}>
    <h1 className={styles.hidden}>Game</h1>
    <div className={styles.workspace}>
      <LiveTableShell account={host.account} back={{ label: "Back to Play", go: onBack }}
        status={error ? "Couldn’t start" : "Starting game"} busy={!error} starting
        body={error ? <ErrorPanel title="Couldn't start this game"
          {...(error.retryable ? { onRetry: retry } : {})}
          action={<Button variant="ghost" onClick={onBack}>Back to Play</Button>}>{error.message}</ErrorPanel> : undefined} />
    </div>
  </div>;
}

/** The route selects the match endpoint; imported bytes can never choose it.
 * Seat capabilities live only in this mounted grant/File and session memory. */
export function LiveGamePage({ gameId, host, TableAppearance, initialReplay }: {
  gameId: string; host: GameBrowserHost;
  TableAppearance: ComponentType<{ deckId: number | undefined; children: ReactNode }>;
  /** Start, a numeric round, or the decimal cursor string of a practice decision. */
  initialReplay?: number | string;
}) {
  const { api, ApiError } = host;
  const { Button, ButtonLink, ErrorLine, ErrorPanel, ConfirmDialog } = host.ui;
  const [attempt, setAttempt] = useState(0);
  const [ending, setEnding] = useState<{ busy: boolean; error?: string; rulesOff?: boolean; replayBack?: boolean } | null>(null);
  const [branching, setBranching] = useState(false);
  const [keeping, setKeeping] = useState<{ round: () => number | null } | null>(null);
  const [resuming, setResuming] = useState<{ busy: boolean; error?: string } | null>(null);
  const [grant, setGrant] = useState<Grant | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [archived, setArchived] = useState<{ gameId: string; attempt: number; status: "loading" | "ready" | "missing"; replay?: NonNullable<ReturnType<typeof unpackReplay>> } | null>(null);
  const resumedLaunch = useRef<StashedLaunch | null>(null);
  const branchRequest = useRef<{ key: string; id: string } | null>(null);
  const branchInFlight = useRef(false);
  const failed = host.ui.useErrorToast();
  useEffect(() => host.startRequestBudget?.(), [gameId, host.startRequestBudget]);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; resumedLaunch.current = null; }; }, []);
  // The tab keeps a finished game's final table only while it stays on that game.
  const kept = useMemo(() => loadFinalGame(gameId), [gameId]);
  // Put back on mount, so a remount of the same game (StrictMode, lazy swap) keeps it.
  useEffect(() => { if (kept) keepFinal(gameId, kept); return () => forgetFinalGame(gameId); }, [gameId, kept]);
  useEffect(() => {
    let current = true, grantAllowed = true, revoked = false, refusals = 0, waiting = false;
    let seatRequest: AbortController | undefined;
    let statusRequest: AbortController | undefined;
    let nextStatus: ReturnType<typeof setTimeout> | undefined;
    setGrant(null); setSaved(null);
    // The owner record survives native shutdown. It is result/pause authority,
    // never evidence that an uncertain command was consumed or cancelled.
    async function refreshStatus() {
      const request = new AbortController(); statusRequest = request;
      const deadline = setTimeout(() => request.abort(), 10_000);
      let again = 5_000;
      try {
        const { game } = await api.getGame(gameId, request.signal);
        if (!current || request.signal.aborted) return;
        if (game.id !== gameId) throw new ApiError(403, "Game identity differs");
        grantAllowed = game.state === "active";
        setSaved({ gameId, attempt, game });
        if (waiting && grantAllowed) void takeSeat();
        if (game.state === "completed" || game.state === "interrupted") again = 0;
      } catch (error) {
        if (!current) return;
        const denied = error instanceof ApiError && [401, 403, 404].includes(error.status);
        if (denied) { revoked = true; grantAllowed = false; seatRequest?.abort(); setGrant(null); again = 0; }
        else again = 5_000;
        setSaved(previous => ({ ...(previous?.gameId === gameId && previous.attempt === attempt && !denied ? previous : {}), gameId, attempt, denied,
          error: denied ? "denied" : "unreachable" }));
      } finally { clearTimeout(deadline); }
      if (current && again) nextStatus = setTimeout(() => { void refreshStatus(); }, again);
    }
    /** The server refuses a seat until the game runs: the next status read that says it does asks again. */
    async function takeSeat() {
      const controller = new AbortController(); seatRequest = controller; waiting = false;
      const timer = setTimeout(() => controller.abort(), 10_000);
      try {
        const result = await api.humanGameSeat(gameId, controller.signal);
        if (!current || controller.signal.aborted || revoked) return;
        if (!grantAllowed) { waiting = true; return; }
        if (typeof result.bootstrap_file !== "string" || new TextEncoder().encode(result.bootstrap_file).length > 4096 || !result.bootstrap_file.length) throw new Error("Invalid human grant");
        // No blob URL, storage, broadcast or download: the public session performs
        // generated-schema and logical-origin/match/build checks on this File.
        const file = new File([result.bootstrap_file], "human-seat.json", { type: "application/json" });
        setGrant({ gameId, attempt, ...(result.deck_id !== undefined ? { deckId: result.deck_id } : {}), file, hand: stashed?.hand, ...(result.opening ? { opening: result.opening } : {}) });
      } catch (error) {
        if (!current || revoked) return;
        const refused = error instanceof ApiError && error.status >= 500;
        if (refused && ++refusals <= REFUSALS) waiting = true;
        else setGrant({ gameId, attempt, error: refused ? "The game server isn’t answering. Try again in a minute." : "Check your connection and try again." });
      } finally { clearTimeout(timer); }
    }
    const stashed = initialReplay === undefined ? resumedLaunch.current ?? (attempt === 0 ? host.takeLaunch?.(gameId) : undefined) : undefined;
    resumedLaunch.current = null;
    if (stashed?.game && stashed.game.id === gameId) {
      grantAllowed = stashed.game.state === "active";
      setSaved({ gameId, attempt, game: stashed.game });
      if (stashed.game.state !== "completed" && stashed.game.state !== "interrupted") {
        nextStatus = setTimeout(() => { void refreshStatus(); }, 5_000);
      }
    } else {
      void refreshStatus();
    }
    const stashedOpening = stashed?.opening;
    // Replay links never need a live grant. For a kept final board wait
    // for the owner record to confirm the game is still active first.
    if (initialReplay !== undefined || kept) {
      waiting = initialReplay === undefined;
    } else if (stashedOpening && typeof stashedOpening.bootstrap_file === "string" && new TextEncoder().encode(stashedOpening.bootstrap_file).length <= 4096 && stashedOpening.bootstrap_file.length > 0) {
      const file = new File([stashedOpening.bootstrap_file], "human-seat.json", { type: "application/json" });
      const opening: GameOpeningReads = { client_config: stashedOpening.client_config, resume: stashedOpening.resume, presentation_descriptor: stashedOpening.presentation_descriptor, presentation_body: stashedOpening.presentation_body };
      setGrant({ gameId, attempt, file, opening, hand: stashed?.hand });
    } else {
      void takeSeat();
    }
    return () => {
      current = false;
      clearTimeout(nextStatus);
      seatRequest?.abort(); statusRequest?.abort();
    };
  }, [gameId, attempt, initialReplay, kept]);
  const current = grant?.gameId === gameId && grant.attempt === attempt ? grant : null;
  const record = saved?.gameId === gameId && saved.attempt === attempt ? saved : null;
  const game = record?.game;
  const waitingStart = !!game && starting(game), inactive = !!game && game.state !== "active" && !waitingStart;
  const endable = !!game && game.state !== "completed" && game.state !== "interrupted";
  const denied = record?.denied === true;
  const wantArchived = !current?.file && !denied && game?.state === "completed" && !game.practice && typeof api.getReplay === "function";
  useEffect(() => {
    if (!wantArchived) { setArchived(null); return; }
    let active = true;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      controller.abort();
      if (active) setArchived({ gameId, attempt, status: "missing" });
    }, 15_000);
    setArchived({ gameId, attempt, status: "loading" });
    void api.getReplay!(gameId, controller.signal).then(
      raw => {
        if (!active || controller.signal.aborted) return;
        const unpacked = unpackReplay(raw);
        setArchived(unpacked && unpacked.read.match_id === gameId
          ? { gameId, attempt, status: "ready", replay: unpacked }
          : { gameId, attempt, status: "missing" });
      }
    ).catch(() => { if (active) setArchived({ gameId, attempt, status: "missing" }); }).finally(() => clearTimeout(timer));
    return () => { active = false; clearTimeout(timer); controller.abort(); };
  }, [wantArchived, gameId, attempt, api.getReplay]);
  const stored = archived?.gameId === gameId && archived.attempt === attempt ? archived : null;
  const archivedReplay = stored?.status === "ready" ? stored.replay : undefined;
  const loadingReplay = wantArchived && initialReplay !== undefined && (!stored || stored.status === "loading");
  const retry = () => setAttempt(value => value + 1);
  // Same as Resume on the Play page; a fresh attempt then reopens the table.
  async function resume() {
    setResuming({ busy: true });
    try {
      const result = await api.resumeGame(gameId);
      if (result.admission.state === "supported" && result.admission.launch_ready && result.game?.state === "active") {
        resumedLaunch.current = { game: result.game, opening: result.opening };
        setResuming(null); retry(); return;
      }
      if (result.game) setSaved({ gameId, attempt, game: result.game });
      setResuming({ busy: false, error: resumeMessage(result) });
    } catch (error) { setResuming({ busy: false, error: refusalMessage(error) ?? "Couldn't reach your game. Check your connection and try again." }); }
  }
  const practice = game?.practice;
  // A game begun from a playtest's board leads back to it, which starting left as it was.
  const deckId = game ? ("deck_id" in game.deck ? game.deck.deck_id : undefined) : current?.deckId;
  const playtest = game && !practice && game.bots === null && deckId !== undefined ? () => host.navigatePlaytest(deckId) : undefined;
  const rulesOff = playtest && endable ? () => setEnding({ busy: false, rulesOff: true }) : undefined;
  const fault = game?.pause === "rule_fault";
  const keepBoard = rulesOff && deckId !== undefined ? { notNow: () => host.keepBoard.notNow(gameId, fault), kept: () => host.keepBoard.kept(gameId, deckId), ask: (round: () => number | null) => setKeeping({ round }) } : undefined;
  const returnToReplay = practice && host.navigateReplay ? () => host.navigateReplay!(practice.game_id, practice.cursor) : undefined;
  const leavePractice = returnToReplay && endable ? () => setEnding({ busy: false, replayBack: true }) : returnToReplay;
  async function playFromHere(cursor: string, decisionToken: string) {
    if (!api.branchGame || branchInFlight.current) return;
    const key = `${gameId}:${cursor}:${decisionToken}`;
    if (branchRequest.current?.key !== key) branchRequest.current = { key, id: crypto.randomUUID() };
    branchInFlight.current = true;
    setBranching(true);
    try {
      // An in-tab recording may include early steps trimmed from the archive.
      // Leave this replay only if we can return to the same decision.
      if (!archivedReplay && api.getReplay) {
        const saved = await api.getReplay(gameId, AbortSignal.timeout(15_000)).then(unpackReplay, error => {
          refusalMessage(error);
          return null;
        });
        if (!mounted.current) return;
        if (!saved?.recording.steps.some(step => step.cursor === cursor && step.observation.decision?.token === decisionToken)) {
          failed("This decision isn’t in the saved replay. Try again once the replay has saved.");
          return;
        }
      }
      const result = await api.branchGame(gameId, cursor, decisionToken, branchRequest.current.id);
      if (!mounted.current) return;
      const next = opened(result);
      if (next) {
        branchRequest.current = null;
        host.navigateGame(next.id, result.opening, next);
        return;
      }
      branchRequest.current = null;
      failed(resumeMessage(result));
    } catch (failure) {
      if (!mounted.current) return;
      const refusal = refusalMessage(failure);
      if (refusal === null) {
        failed("We couldn't tell whether your practice game started.", { label: "Try again", onAction: () => { if (mounted.current) void playFromHere(cursor, decisionToken); } });
      } else {
        branchRequest.current = null;
        failed(refusal);
      }
    } finally {
      branchInFlight.current = false;
      if (mounted.current) setBranching(false);
    }
  }
  /** Ends the game whose board the playtest has taken; one already over is left as it is. */
  async function endKept() {
    if (loadFinalGame(gameId)) return;
    await api.endGame(gameId).catch((error: unknown) => { if (!(error instanceof ApiError && error.status === 409)) throw error; });
  }
  async function end() {
    const leave = ending?.rulesOff ? playtest : ending?.replayBack ? returnToReplay : undefined;
    // Over behind the question: ending it now would replace a result the host has yet to record.
    if (leave && loadFinalGame(gameId)) return leave();
    setEnding({ busy: true, rulesOff: !!ending?.rulesOff, replayBack: !!ending?.replayBack });
    try {
      const { game: ended } = await api.endGame(gameId);
      if (!mounted.current) return;
      if (leave) return leave();
      setSaved({ gameId, attempt, game: ended }); setEnding(null);
    } catch (error) {
      if (!mounted.current) return;
      // Refused because it is already over: nothing is left open behind the player.
      if (leave && error instanceof ApiError && error.status === 409) return leave();
      setEnding({ busy: false, rulesOff: !!ending?.rulesOff, replayBack: !!ending?.replayBack, error: refusalMessage(error) ?? "Couldn't end this game. Check your connection and try again." });
    }
  }
  const reporting = useReport(gameId, REPORT_NOTE_MAX, api.reportGame);
  const report = game && !denied && reportable(game) ? reporting : undefined;
  function recap(winner: number | undefined, replay?: ReplayLink) {
    if (winner === undefined) host.onRecap?.({ kind: "draw" }, replay);
    else if (winner === 0 || winner === 1 || winner === 2 || winner === 3) host.onRecap?.({ kind: "win", winner }, replay);
    else host.onRecap?.(null);
  }
  const canBranch = !!api.branchGame && game?.state === "completed" && reportable(game) && !denied;
  const finalBack = practice && leavePractice
    ? { label: "Back to replay", go: leavePractice, practice: true, replayBack: !endable ? returnToReplay : undefined,
        holdDecisionToken: practice.decision_token }
    : { label: "Back to Play", href: host.backHref, go: () => host.navigateBack ? host.navigateBack() : location.assign(host.backHref),
        ...(host.onRecap && !denied && !practice ? { recap } : {}), playtest, report,
        ...(canBranch ? { playFromHere, playFromHereBusy: branching } : {}) };
  const back = { ...finalBack,
    ...(game && !practice && endable && !denied && host.onRename ? { rename: host.onRename } : {}),
    ...(host.onRecap && !denied && !practice ? { record: host.recordRounds, saveReplay: host.saveReplay } : {}),
    ...(endable ? { end: () => setEnding({ busy: false }) } : {}), rulesOff, keepBoard };
  const showShell = (!current?.file && !inactive && !denied && !current?.error && !(initialReplay !== undefined && game)) || loadingReplay;
  // A reload or revisit after the end shows the server-archived replay or tab-kept final board, read-only.
  const finalData = archivedReplay ? { read: archivedReplay.read, metadata: archivedReplay.metadata } : kept;
  const final = !!finalData && !loadingReplay && !current?.file && game?.state === "completed";
  return <TableAppearance deckId={deckId}><div className={styles.page}>
    {current?.file || showShell || final ? <h1 className={styles.hidden}>Game</h1>
      : <header className={styles.header}><h1>Game</h1><ButtonLink href={host.backHref}>Back to Play</ButtonLink></header>}
    {/* Over a table that shows, its bar already says who won: a notice would only push the board down. */}
    {inactive && !loadingReplay && <section className={!current?.file && !final ? styles.summary : game.state === "completed" ? styles.hidden : styles.notice} aria-labelledby="saved-game-status"><h2 id="saved-game-status">{game.state === "completed" ? "Game complete" : game.state === "provisioning" ? "Preparing game" : game.pause === "rule_fault" ? "Game stopped" : game.state === "paused" ? "Game paused" : "Game interrupted"}</h2><p className={styles.stateDetail} role="status">{savedStatus(game)}</p>
      {initialReplay !== undefined && stored?.status === "missing" && !final && <p className={styles.stateDetail}>A replay isn’t available for this game.</p>}
      {(game.state === "paused" || !current?.file && !final && (endable || playtest || report || host.onRecap)) && <div className={styles.actions}>
        {game.state === "paused" && game.pause !== "rule_fault" && <Button variant="primary" disabled={resuming?.busy === true} onClick={() => void resume()}>{resuming?.busy ? "Resuming…" : "Resume"}</Button>}
        {keepBoard && game.pause === "rule_fault" && <Button variant="primary" onClick={() => keepBoard.ask(() => null)}>Switch rules off, keep this board</Button>}
        {!current?.file && endable && <Button disabled={resuming?.busy === true} onClick={() => setEnding({ busy: false })}>End game</Button>}
        {rulesOff ? <Button disabled={resuming?.busy === true} onClick={rulesOff}>Switch rules off, go back</Button>
          : playtest && <Button onClick={playtest}>Back to playtest</Button>}
        {!current?.file && !final && host.onRecap && !practice && (game.state === "completed" || game.state === "interrupted") &&
          <Button variant="primary" onClick={() => host.onRecap?.(null)}>View recap</Button>}
        {!current?.file && !final && practice && leavePractice &&
          <Button variant="primary" onClick={leavePractice}>Back to replay</Button>}
        {!current?.file && !final && report && <Button variant="ghost" onClick={report.open}>Report a problem</Button>}
      </div>}
      {!current?.file && !final && report?.form && <div className={styles.report}><ReportForm report={report} /></div>}
      {resuming?.error && <ErrorLine>{resuming.error}</ErrorLine>}</section>}
    {/* An open table says itself that it is reconnecting. */}
    {record?.error && (denied ? current?.file || inactive : !current?.file) && <div className={styles.notice}>
      <ErrorPanel title={denied ? "This game is no longer available" : "Lost touch with this game"}>{denied ? "It may have been removed from your account." : "Trying again every few seconds."}</ErrorPanel>
    </div>}
    {current?.file ? <div className={styles.workspace}><GameSession retryAction={<Button onClick={retry}>Try again</Button>} gameId={gameId} bootstrapFile={current.file} {...(current.opening ? { opening: current.opening } : {})} startHand={current.hand} headingLevel={2} over={!!game && !endable} stopped={denied ? "Unavailable" : inactive ? stoppedLabel(game) : undefined}
      {...(host.requestFetch ? { requestFetch: host.requestFetch } : {})} {...(host.cardImages ? { cardImages: host.cardImages } : {})} {...(host.tokenPrintings ? { tokenPrintings: host.tokenPrintings } : {})} {...(host.account ? { account: host.account } : {})} back={back} /></div>
      : showShell ? <div className={styles.workspace}><LiveTableShell account={host.account} back={back} status={loadingReplay ? "Opening replay" : waitingStart ? "Waiting for the game server" : "Opening game"} busy /></div>
      : final ? <div className={styles.workspace}><FinalGameTable key={archivedReplay ? "archive" : "kept"} final={finalData} {...(archivedReplay ? { recording: archivedReplay.recording } : {})} {...(archivedReplay && initialReplay !== undefined ? { initialReplay } : {})} stopped={stoppedLabel(game)}
        {...(host.requestFetch ? { requestFetch: host.requestFetch } : {})} {...(host.cardImages ? { cardImages: host.cardImages } : {})} {...(host.tokenPrintings ? { tokenPrintings: host.tokenPrintings } : {})} {...(host.account ? { account: host.account } : {})} back={finalBack} /></div>
      : inactive ? null
      : <div className={styles.notice}>
        {denied ? <ErrorPanel title="This game is no longer available" onRetry={retry}>It may have been removed from your account.</ErrorPanel>
          : <ErrorPanel title={initialReplay !== undefined ? "Replay unavailable" : "Couldn't open this game"} onRetry={retry}>{current?.error}</ErrorPanel>}
      </div>}
    {keeping && game && playtest && deckId !== undefined && <Suspense fallback={null}><host.keepBoard.Dialog gameId={gameId} deckId={deckId} fault={fault} round={keeping.round} end={endKept} onDone={playtest} onClose={() => setKeeping(null)} /></Suspense>}
    {ending && <ConfirmDialog title={ending.rulesOff ? "Switch the rules off?" : ending.replayBack ? "End this practice game?" : "End this game?"} tone="danger" confirmLabel={ending.rulesOff ? "End game, go back" : ending.replayBack ? "End practice, back to replay" : "End game"} busy={ending.busy} onClose={() => setEnding(null)} onConfirm={() => void end()}>
      {ending.rulesOff ? "This game ends and can't be resumed. Your playtest opens as you left it."
        : ending.replayBack ? "You’ll return to this decision in the original replay. Your practice moves won’t be saved."
        : "It ends without a result."}
      {ending.error && <ErrorLine>{ending.error}</ErrorLine>}
    </ConfirmDialog>}
  </div></TableAppearance>;
}
