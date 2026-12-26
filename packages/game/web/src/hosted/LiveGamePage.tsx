import { FinalGameTable, forgetFinalGame, GameSession, keepFinal, loadFinalGame, LiveTableShell, nameSeats, setTable, ReportForm, unpackReplay, useReport } from "../app/session.ts";
import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import type { GameOpeningReads, GameView, TablePhrase, TableSignal } from "../../../shared/contracts.ts";
import type { GameBrowserHost, ReplayLink, StartingLaunch, StashedLaunch } from "./host.ts";
import { type ComponentType, type ReactNode, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { opened, openGame, REPORT_NOTE_MAX } from "../../../shared/open-game.ts";
import { matchGame, matchScore } from "../../../shared/match.ts";
import { admissionMessage, refusalMessage, resumeMessage } from "./admission.ts";
import { replayEnd, savedStatus, seatNames, stoppedLabel } from "./status.ts";
import styles from "./LiveGamePage.module.css";

export { forgetRecording, REPLAY_LIMITS } from "../app/session.ts";

type Grant = { gameId: string; attempt: number; deckId?: number; file?: File; opening?: GameOpeningReads; hand?: StashedLaunch['hand']; error?: string };
type Saved = { gameId: string; attempt: number; game?: GameView; at?: number; error?: string; denied?: boolean };
/** Seat requests refused while the site calls the game live, one a status read, before the page says so. */
const REFUSALS = 12;

// While the server is preparing the game only status is retried. Refused
// seat requests once active still count at the normal five-second cadence.
const statusDelay = (game: GameView) => game.state === "provisioning" || game.starting ? 700 : 5_000;
/** Waits a moment for a save before going on. A slow one lands by itself later. */
export async function briefly(work: Promise<unknown> | undefined, limit = 1_500): Promise<void> {
  if (!work) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  await Promise.race([work.catch(() => {}), new Promise<void>(resolve => { timer = setTimeout(resolve, limit); })]);
  clearTimeout(timer);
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
        } else if (result.match) {
          latest.current.host.navigateMatch(result.match);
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
    if (!host.beginLaunch?.({ ...launch, requestId: nextRequestId }, launch.onCreated)) onBack();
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
  const { Button, ErrorLine, ErrorPanel, ConfirmDialog } = host.ui;
  const [attempt, setAttempt] = useState(0);
  const [ending, setEnding] = useState<{ busy: boolean; error?: string; rulesOff?: boolean; replayBack?: boolean; leave?: boolean } | null>(null);
  const [branching, setBranching] = useState(false);
  const [keeping, setKeeping] = useState(false);
  const [resuming, setResuming] = useState<{ busy: boolean; error?: string } | null>(null);
  const [grant, setGrant] = useState<Grant | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [archived, setArchived] = useState<{ gameId: string; attempt: number; status: "loading" | "ready" | "missing"; replay?: NonNullable<ReturnType<typeof unpackReplay>> } | null>(null);
  const resumedLaunch = useRef<StashedLaunch | null>(null);
  const seenSignals = useRef<{ gameId: string; ids: Set<string> }>({ gameId, ids: new Set() });
  if (seenSignals.current.gameId !== gameId) seenSignals.current = { gameId, ids: new Set() };
  const branchRequest = useRef<{ key: string; id: string } | null>(null);
  const branchInFlight = useRef(false);
  const failed = host.ui.useErrorToast();
  useEffect(() => host.startRequestBudget?.(), [gameId, host.startRequestBudget]);
  // Who had played this seat until the page took it back, for the log.
  const [tookBack, setTookBack] = useState<{ from: "passive" | "bot"; id: string } | undefined>();
  /** Takes the seat back, once the page runs; set beside its requests. */
  const sitDown = useRef<() => void>(() => {});
  /** The table's way to save what it saw, which outlives the table. */
  const keep = useMemo<{ current: (() => Promise<unknown> | undefined) | undefined; restoring?: Promise<void> | undefined }>(() => ({ current: undefined }), [gameId]);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; resumedLaunch.current = null; }; }, []);
  // The tab keeps a finished game's final table only while it stays on that game.
  const kept = useMemo(() => loadFinalGame(gameId, host.account), [gameId, host.account]);
  // Put back on mount, so a remount of the same game (StrictMode, lazy swap) keeps it.
  useEffect(() => { if (kept) keepFinal(gameId, host.account, kept); return () => forgetFinalGame(gameId, host.account); }, [gameId, host.account, kept]);
  useEffect(() => {
    let current = true, shared = false, grantAllowed = true, revoked = false, refusals = 0, over = false, waiting = false, asking = false, changes: number | undefined, bearer: string | undefined;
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
        // One's own record of a game has it when the game is gone, or runs on without them.
        const { game } = await (initialReplay === undefined ? api.getGame(gameId, request.signal) : api.recap(gameId, request.signal));
        if (!current || request.signal.aborted) return;
        if (game.id !== gameId) throw new ApiError(403, "Game identity differs");
        // A finished game that still answers gives its last views to whoever has no end of it yet.
        grantAllowed = game.state === "active" || !!game.readable;
        setSaved({ gameId, attempt, game, at: Date.now() });
        shared = game.shared; over = game.state === "completed" || game.state === "interrupted";
        const own = game.shared ? game.seats[game.viewer] : undefined;
        // Handed over since the last read, by a press or in another tab, the seat may answer to a new
        // bearer. From the table it comes back by itself; from a bot, once the player does something.
        const handed = own?.played_by === "passive" || !own?.played_by && changes !== undefined && (own?.changes ?? 0) !== changes;
        changes = own?.changes ?? 0;
        if (grantAllowed && !own?.gone && (waiting || handed || game.readable && bearer === undefined)) void takeSeat();
        again = statusDelay(game);
        if (initialReplay !== undefined) again = 0;
        else if (over) {
          const endAt = game.completed_at ?? game.updated_at;
          again = game.readable || bearer !== undefined && game.shared && !game.left && endAt !== undefined && Date.now() - endAt < 2 * 60_000 ? 5_000 : 0;
        }
      } catch (error) {
        if (!current) return;
        // A finished practice game is deleted once its host is let go: what the page shows of it stays.
        if ((over || loadFinalGame(gameId, host.account)) && error instanceof ApiError && error.status === 404) {
          grantAllowed = false; again = 0;
          setSaved(was => { if (!was?.game) return was; const { readable: _, ...game } = was.game; return { gameId, attempt, game: { ...game, state: game.state === "interrupted" ? game.state : "completed" } }; });
          return;
        }
        const denied = error instanceof ApiError && [401, 403, 404].includes(error.status);
        // Out of a game with others: what was seen until now stays theirs.
        if (denied && shared) void keep.current?.();
        if (denied) { revoked = true; grantAllowed = false; seatRequest?.abort(); setGrant(null); again = 0; }
        else again = 5_000;
        setSaved(previous => ({ ...(previous?.gameId === gameId && previous.attempt === attempt && !denied ? previous : {}), gameId, attempt, denied,
          error: denied ? "denied" : "unreachable" }));
      } finally { clearTimeout(deadline); }
      if (current && again) nextStatus = setTimeout(() => { void refreshStatus(); }, again);
    }
    /** The server refuses a seat until the game runs: the next status read that says it does asks again. */
    async function takeSeat() {
      if (asking || revoked) return;
      asking = true;
      const controller = new AbortController(); seatRequest = controller; waiting = false;
      const timer = setTimeout(() => controller.abort(), 10_000);
      let again = false;
      try {
        const result = await api.humanGameSeat(gameId, controller.signal);
        if (!current || revoked) return;
        controller.signal.throwIfAborted();
        if (!grantAllowed) { waiting = true; return; }
        if (typeof result.bootstrap_file !== "string" || new TextEncoder().encode(result.bootstrap_file).length > 4096 || !result.bootstrap_file.length) throw new Error("Invalid human grant");
        if (result.back_from) { setTookBack({ from: result.back_from, id: `back:${Date.now()}` }); again = true; }
        // The seat this page already holds stays as it is.
        if (bearer === result.bootstrap_file) return;
        bearer = result.bootstrap_file;
        // No blob URL, storage, broadcast or download: the public session performs
        // generated-schema and logical-origin/match/build checks on this File.
        const file = new File([result.bootstrap_file], "human-seat.json", { type: "application/json" });
        setGrant({ gameId, attempt, ...(result.deck_id !== undefined ? { deckId: result.deck_id } : {}), file, hand: stashed?.hand, ...(result.opening ? { opening: result.opening } : {}) });
      } catch (error) {
        if (!current || revoked) return;
        // With a seat in hand the next status read asks again.
        if (bearer !== undefined) { waiting = true; return; }
        const refused = error instanceof ApiError && error.status >= 500;
        if (refused && ++refusals <= REFUSALS) waiting = true;
        else setGrant({ gameId, attempt, error: refused ? "The game server isn’t answering. Try again in a minute." : "Check your connection and try again." });
      } finally {
        clearTimeout(timer); asking = false;
        // What the page knows of the seat is from before it came back.
        if (again && current) { clearTimeout(nextStatus); void refreshStatus(); }
      }
    }
    sitDown.current = () => void takeSeat();
    const stashed = initialReplay === undefined ? resumedLaunch.current ?? (attempt === 0 ? host.takeLaunch?.(gameId) : undefined) : undefined;
    resumedLaunch.current = null;
    if (stashed?.game && stashed.game.id === gameId) {
      grantAllowed = stashed.game.state === "active";
      setSaved({ gameId, attempt, game: stashed.game, at: Date.now() });
      if (stashed.game.state !== "completed" && stashed.game.state !== "interrupted") {
        nextStatus = setTimeout(() => { void refreshStatus(); }, statusDelay(stashed.game));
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
      bearer = stashedOpening.bootstrap_file;
      const file = new File([stashedOpening.bootstrap_file], "human-seat.json", { type: "application/json" });
      const opening: GameOpeningReads = { client_config: stashedOpening.client_config, resume: stashedOpening.resume };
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
  // The table opens once the page knows whose seat it is and who sits in the others.
  const seated = game ? current : null;
  nameSeats(game ? seatNames(game) : []);
  const company = useMemo(() => {
    if (initialReplay !== undefined || !seated?.file || !game?.shared || game.left || record?.denied) return undefined;
    const active = game.state === "active", isOver = game.state === "completed" || game.state === "interrupted";
    const endAt = isOver ? game.completed_at ?? game.updated_at : undefined;
    const sayUntil = endAt !== undefined ? endAt + 2 * 60_000 : undefined;
    const canSay = !isOver || (sayUntil !== undefined && Date.now() < sayUntil);
    const viewerOut = game.seats.some(({ seat, outcome }) => seat === game.viewer && outcome === "lost");
    return {
      at: record?.at ?? Date.now(), back: tookBack,
      ...(active ? { pass: passFor } : {}),
      ...(active && !viewerOut ? { nudge: () => sendSay("nudge") } : {}),
      ...(canSay ? { say: (phrase: TablePhrase) => sendSay(phrase), ...(sayUntil !== undefined ? { sayUntil } : {}) } : {}),
      ...(game.signals?.length ? { signals: game.signals } : {}),
      seen: seenSignals.current.ids,
      people: active ? game.seats.flatMap(({ seat, handle, online, waited_ms, away_ms, can_pass, played_by, changes, gone, outcome }) =>
        seat !== game.viewer && handle !== null && outcome === null ? [{ seat, online: online !== false, waited_ms, away_ms, can_pass, played_by, changes, gone }] : []) : [],
    };
  }, [initialReplay, seated?.file, game, record?.at, record?.denied, tookBack]);
  async function sendSay(say: TableSignal): Promise<boolean> {
    try { return (await api.say(gameId, { say })).sent; }
    catch { return false; }
  }
  /** Has the table pass for someone away; the record that comes back says who plays now. */
  async function passFor(seat: number): Promise<boolean> {
    try {
      const answer = await api.passFor(gameId, { seat, changes: game?.seats[seat]?.changes ?? 0 });
      if (mounted.current) setSaved(was => was?.gameId === gameId && was.attempt === attempt && !was.denied ? { gameId, attempt, game: answer.game, at: Date.now() } : was);
      return answer.passed;
    } catch (error) {
      if (mounted.current) failed(refusalMessage(error) ?? "Couldn't pass for them. Check your connection and try again.");
      return false;
    }
  }
  // Back after a bot took over, the player says so by doing anything at all.
  const botPlays = !!game?.shared && game.state === "active" && game.seats[game.viewer]?.played_by === "bot" && !game.seats[game.viewer]?.gone && !game.left;
  useEffect(() => {
    if (!botPlays) return;
    const act = () => sitDown.current();
    addEventListener("pointerdown", act); addEventListener("keydown", act);
    return () => { removeEventListener("pointerdown", act); removeEventListener("keydown", act); };
  }, [botPlays]);
  // Out of a game the others play on: there is nothing left to leave.
  const out = !!game?.shared && game.seats.some(({ seat, outcome }) => seat === game.viewer && outcome === "lost");
  // Whether leaving leaves nobody to play on: a game is played by at least one person.
  const leaveWords = game?.seats.some(({ seat, handle, outcome, played_by, gone }) => seat !== game.viewer && handle !== null && outcome === null && !played_by && !gone)
    ? "A bot plays on in your place. You can’t come back to this game." : "Nobody else is left to play, so the game ends without a result.";
  setTable(game?.seats.map(({ deck_name }) => deck_name ?? null) ?? [], game ? formatOf(game.format).life : null);
  // People who wait for each other are told why, and may leave.
  const ended = !!game && (game.state === "completed" || game.state === "interrupted");
  const waitingStart = !!game && game.starting && !game.shared, inactive = !!game && game.state !== "active" && !waitingStart;
  const replaying = !!game && initialReplay !== undefined, endable = !!game && !ended && !replaying;
  const denied = record?.denied === true;
  const seating = !!game?.readable && !replaying && !current?.file, joining = seating && !kept;
  const wantArchived = !current?.file && !seating && !denied && (replaying || game?.state === "completed") && !game?.practice && typeof api.getReplay === "function";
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
        const unpacked = unpackReplay(raw, game?.state === "completed");
        setArchived(unpacked && unpacked.read.match_id === gameId
          ? { gameId, attempt, status: "ready", replay: unpacked }
          : { gameId, attempt, status: "missing" });
      }
    ).catch(() => { if (active) setArchived({ gameId, attempt, status: "missing" }); }).finally(() => clearTimeout(timer));
    return () => { active = false; clearTimeout(timer); controller.abort(); };
  }, [wantArchived, gameId, attempt, api.getReplay, game?.state]);
  const stored = archived?.gameId === gameId && archived.attempt === attempt ? archived : null;
  // Wait for an archived replay before leaving a completed game, unless this tab already holds its final board.
  const hasKept = initialReplay === undefined && kept?.read?.viewer === game?.viewer;
  // One without the end never replaces a kept board that has it.
  const archivedReplay = stored?.status === "ready" && (!hasKept || stored.replay?.read.outcome) ? stored.replay : undefined;
  const loadingReplay = wantArchived && !hasKept && (!stored || stored.status === "loading");
  const retry = () => setAttempt(value => value + 1);
  // Same as Resume on the Play page; a fresh attempt then reopens the table.
  async function resume() {
    setResuming({ busy: true });
    await briefly(keep.current?.());
    if (!mounted.current) return;
    try {
      const result = await api.resumeGame(gameId);
      if (result.admission.state === "supported" && result.admission.launch_ready && result.game?.state === "active") {
        resumedLaunch.current = { game: result.game, opening: result.opening };
        setResuming(null); retry(); return;
      }
      if (result.game) setSaved({ gameId, attempt, game: result.game, at: Date.now() });
      setResuming({ busy: false, error: resumeMessage(result) });
    } catch (error) { setResuming({ busy: false, error: refusalMessage(error) ?? "Couldn't reach your game. Check your connection and try again." }); }
  }
  const { onRecap } = host;
  const practice = game?.practice;
  // A game begun from a playtest's board leads back to it, which starting left as it was.
  const deckId = game ? ("deck_id" in game.deck ? game.deck.deck_id : undefined) : current?.deckId;
  const warms = !!current?.file && endable ? game && "precon" in game.deck ? `precon:${game.deck.precon}` as const : deckId : undefined;
  useEffect(() => warms === undefined ? undefined : host.warmDeck?.(warms), [warms, host.warmDeck]);
  const playtest = game && !practice && game.from_board && deckId !== undefined ? () => host.navigatePlaytest(deckId) : undefined;
  const rulesOff = playtest && endable ? () => setEnding({ busy: false, rulesOff: true }) : undefined;
  const fault = game?.pause === "rule_fault";
  const keepBoard = rulesOff && deckId !== undefined ? { notNow: () => host.keepBoard.notNow(gameId, fault), kept: () => host.keepBoard.kept(gameId, deckId), ask: () => setKeeping(true) } : undefined;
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
  /** Ends the game, or gives up the seat in it, and saves what this tab saw between that and whatever comes next. */
  async function finish(ask: (id: string) => Promise<{ game: GameView }>): Promise<GameView | null> {
    const ended = await ask(gameId).then(({ game }) => game, (error: unknown) => {
      // Already over, however it came.
      if (error instanceof ApiError && error.status === 409) return null;
      throw error;
    });
    await briefly(keep.current?.());
    return ended;
  }
  async function end() {
    const leave = ending?.rulesOff ? playtest : ending?.replayBack ? returnToReplay : undefined;
    // Over behind the question: ending it now would replace a result the host has yet to record.
    if (leave && loadFinalGame(gameId, host.account)) return leave();
    setEnding({ ...ending, busy: true });
    try {
      const ended = await finish(ending?.leave ? api.leaveGame : api.endGame);
      if (!mounted.current) return;
      if (leave) return leave();
      if (!ending?.leave && !game?.shared && !practice) return host.navigateRecap(gameId, { replace: true });
      if (ended) setSaved({ gameId, attempt, game: ended, at: Date.now() });
      setEnding(null);
    } catch (error) {
      if (!mounted.current) return;
      setEnding({ ...ending, busy: false, error: refusalMessage(error) ?? `Couldn't ${ending?.leave ? "leave" : "end"} this game. Check your connection and try again.` });
    }
  }
  /** Leaves from the table; there is no way back to it, so the page goes too. */
  async function leaveForGood(): Promise<string | null> {
    try {
      // Over behind the question: the table shows how.
      if (await finish(api.leaveGame) && mounted.current) backToPlay.go();
      return null;
    } catch (error) {
      return refusalMessage(error) ?? "Couldn't leave this game. Check your connection and try again.";
    }
  }
  const reporting = useReport(gameId, REPORT_NOTE_MAX, api.reportGame);
  const report = game && !denied && game.reportable ? reporting : undefined;
  // Both rematch exits can race a recording still being restored at the end.
  const beforeRematch = async () => {
    // The session can still be filling a gap from the host for up to ten seconds.
    if (keep.restoring) await briefly(keep.restoring, 10_000);
    await briefly(keep.current?.());
  };
  function recap(result: number | "draw" | undefined, replay?: ReplayLink) {
    onRecap?.(game?.state === "interrupted" || result === undefined ? null : result === "draw" ? { kind: "draw" } : { kind: "win", winner: result }, replay, beforeRematch);
  }
  // The score before this game: the table adds its result once it has shown it.
  const played = game?.match, place = played?.games.findIndex(({ id }) => id === gameId) ?? -1;
  const { onSideboard } = host;
  const match = played && place >= 0 ? {
    title: matchGame(played.length, played.games[place]!.number), number: played.games[place]!.number, length: played.length, wins: matchScore({ ...played, games: played.games.slice(0, place) }).wins,
    ...(!played.closed && place === played.games.length - 1 && onSideboard ? { sideboard: () => onSideboard(played.id) } : {}),
  } : undefined;
  const canBranch = !!api.branchGame && game?.state === "completed" && game.reportable && !denied;
  const backToPlay = host.useBackToPlay(game?.lobby_id, ended && !replaying && !denied ? gameId : undefined, beforeRematch);
  const finalBack = practice && leavePractice
    ? { label: "Back to replay", go: leavePractice, practice: true, replayBack: !endable ? returnToReplay : undefined,
        holdDecisionToken: practice.decision_token }
    : { ...backToPlay,
        ...(onRecap && !denied && !practice ? { recap } : {}), playtest, report, match,
        ...(canBranch ? { playFromHere, playFromHereBusy: branching } : {}) };
  const loadReplay = useMemo(() => {
    if (!onRecap || denied || practice || typeof api.getReplay !== "function" || game?.viewer === undefined) return undefined;
    const viewer = game.viewer;
    return (signal: AbortSignal) => api.getReplay!(gameId, signal).then(
      raw => {
        const unpacked = unpackReplay(raw);
        return unpacked && unpacked.read.match_id === gameId && unpacked.read.viewer === viewer ? unpacked : null;
      },
      (error: unknown) => {
        if (error instanceof ApiError && "shown" in error) (error as { shown?: boolean }).shown = true;
        return null;
      },
    );
  }, [onRecap, denied, practice, api.getReplay, gameId, game?.viewer, ApiError]);
  const back = { ...finalBack,
    ...(game?.owner && !practice && endable && !denied && host.onRename ? { rename: host.onRename } : {}),
    ...(onRecap && !denied && !practice ? { record: host.recordRounds, saveReplay: host.saveReplay, ...(loadReplay ? { loadReplay } : {}), keep } : {}),
    ...(endable && game.owner ? { end: () => setEnding({ busy: false }) } : {}), rulesOff, keepBoard,
    ...(endable && game.shared && !game.left && !out && !denied ? { leave: { words: leaveWords, go: leaveForGood } } : {}) };
  // A reload or revisit after the end shows the server-archived replay or tab-kept final board, read-only.
  const finalData = archivedReplay ? { read: archivedReplay.read, cards: archivedReplay.cards } : hasKept ? kept : null;
  const final = !!finalData && !loadingReplay && !seated?.file && (replaying || game?.state === "completed");
  const hasTable = !!seated?.file || final;
  const overNoTable = (ended || replaying) && !hasTable && !loadingReplay && !joining && !denied;
  const showShell = (!seated?.file && !inactive && !game?.left && !denied && !current?.error && !(initialReplay !== undefined && game)) || loadingReplay || joining || overNoTable;
  const redirected = useRef<string | null>(null);
  useEffect(() => {
    if (!overNoTable || !game) return;
    const key = `${gameId}:${attempt}`;
    if (redirected.current === key) return;
    redirected.current = key;
    if (game.practice && host.navigateReplay) host.navigateReplay(game.practice.game_id, game.practice.cursor, { replace: true });
    else host.navigateRecap(gameId, { replace: true, ...(initialReplay !== undefined ? { noReplay: true } : {}) });
  }, [overNoTable, game, gameId, attempt, initialReplay]);
  const shellActions = inactive && game && <div className={styles.actions}>
    {game.owner && game.state === "paused" && game.pause !== "rule_fault" && <Button variant="primary" disabled={resuming?.busy === true} onClick={() => void resume()}>{resuming?.busy ? "Resuming…" : game.left ? "Resume for others" : "Resume"}</Button>}
    {keepBoard && game.pause === "rule_fault" && <Button variant="primary" onClick={() => keepBoard.ask()}>Switch rules off, keep this board</Button>}
    {!seated?.file && game.owner && endable && <Button disabled={resuming?.busy === true} onClick={() => setEnding({ busy: false })}>End game</Button>}
    {!game.owner && !out && game.state === "paused" && <Button onClick={() => setEnding({ busy: false, leave: true })}>Leave game</Button>}
    {rulesOff && <Button disabled={resuming?.busy === true} onClick={rulesOff}>Switch rules off, go back</Button>}
    {!hasTable && report && <Button variant="ghost" onClick={report.open}>Report a problem</Button>}
  </div>;
  return <TableAppearance deckId={deckId}><div className={styles.page}>
    <h1 className={styles.hidden}>Game</h1>
    {/* The table announces its own result and end bar. Paused tables keep resume/leave controls above it. */}
    {hasTable && inactive && !loadingReplay && !ended && <section className={styles.notice} aria-labelledby="saved-game-status"><h2 id="saved-game-status">{game.state === "provisioning" ? "Preparing game" : game.pause === "rule_fault" ? "Game stopped" : "Game paused"}</h2><p role="status">{savedStatus(game)}</p>
      {game.state === "paused" && shellActions}
      {resuming?.error && <ErrorLine>{resuming.error}</ErrorLine>}</section>}
    {/* An open table says itself that it is reconnecting. */}
    {record?.error && (denied ? seated?.file || inactive : !seated?.file) && <div className={styles.notice}>
      <ErrorPanel title={denied ? "This game is no longer available" : "Lost touch with this game"}>{denied ? "It may have been removed from your account." : "Trying again every few seconds."}</ErrorPanel>
    </div>}
    {seated?.file ? <div className={styles.workspace}><GameSession retryAction={<Button onClick={retry}>Try again</Button>} gameId={gameId} viewer={game!.viewer} company={company} bootstrapFile={seated.file} {...(seated.opening ? { opening: seated.opening } : {})} startHand={seated.hand} headingLevel={2} over={!!game && !endable} readable={game?.readable === true} onShutOut={() => setGrant(null)} result={game?.outcome} stopped={denied ? "Unavailable" : botPlays ? "A bot plays for you. Click to take over" : inactive ? stoppedLabel(game!) : undefined} endNote={game?.state === "interrupted" ? savedStatus(game) || "The game ended without a result." : undefined}
      {...(host.requestFetch ? { requestFetch: host.requestFetch } : {})} {...(host.cardImages ? { cardImages: host.cardImages } : {})} {...(host.tokenPrintings ? { tokenPrintings: host.tokenPrintings } : {})} {...(host.account ? { account: host.account } : {})} back={back} /></div>
      : showShell ? <div className={styles.workspace}><LiveTableShell account={host.account} back={back} status={loadingReplay ? (initialReplay !== undefined ? "Opening replay" : "Opening game") : overNoTable ? "Opening recap" : waitingStart ? "Waiting for the game server" : "Opening game"} busy /></div>
      : final ? <div className={styles.workspace}><FinalGameTable key={archivedReplay ? "archive" : "kept"} final={finalData} {...(archivedReplay ? { recording: archivedReplay.recording } : {})} {...(archivedReplay && initialReplay !== undefined ? { initialReplay } : {})} stopped={ended ? stoppedLabel(game) : "Replay"} endNote={replayEnd(game)} result={replayEnd(game) ? undefined : game.outcome}
        {...(host.requestFetch ? { requestFetch: host.requestFetch } : {})} {...(host.cardImages ? { cardImages: host.cardImages } : {})} {...(host.tokenPrintings ? { tokenPrintings: host.tokenPrintings } : {})} {...(host.account ? { account: host.account } : {})} back={finalBack} /></div>
      : inactive ? <div className={styles.workspace}><LiveTableShell account={host.account} back={back} status={stoppedLabel(game)} busy={game.state === "provisioning"} body={<>
        <h2 id="saved-game-status">{game.state === "provisioning" ? "Preparing game" : game.pause === "rule_fault" ? "Game stopped" : "Game paused"}</h2>
        {savedStatus(game) && <p role="status">{savedStatus(game)}</p>}
        {shellActions}
        {report?.form && <div className={styles.report}><ReportForm report={report} /></div>}
        {resuming?.error && <ErrorLine>{resuming.error}</ErrorLine>}
      </>} /></div>
      : game?.left ? <div className={styles.workspace}><LiveTableShell account={host.account} back={back} status="You left" busy={false} body={<>
        <h2 id="left-game">You left this game</h2>
        <p>A bot plays on in your place. The game still runs on your computer.</p>
        <div className={styles.actions}><Button onClick={() => setEnding({ busy: false })}>End game</Button></div>
      </>} /></div>
      : <div className={styles.workspace}><LiveTableShell account={host.account} back={back} status={denied ? "Unavailable" : "Couldn’t open"} busy={false} body={
        denied ? <ErrorPanel title="This game is no longer available" onRetry={retry}>It may have been removed from your account.</ErrorPanel>
          : <ErrorPanel title={initialReplay !== undefined ? "Replay unavailable" : "Couldn't open this game"} onRetry={retry}>{current?.error}</ErrorPanel>
      } /></div>}
    {keeping && game && playtest && deckId !== undefined && <Suspense fallback={null}><host.keepBoard.Dialog gameId={gameId} deckId={deckId} fault={fault} end={async () => { if (!loadFinalGame(gameId, host.account)) await finish(api.endGame); }} onDone={playtest} onClose={() => setKeeping(false)} /></Suspense>}
    {ending && <ConfirmDialog title={ending.rulesOff ? "Switch the rules off?" : ending.replayBack ? "End this practice game?" : ending.leave ? "Leave this game?" : played ? "End this match?" : "End this game?"} tone="danger" confirmLabel={ending.rulesOff ? "End game, go back" : ending.replayBack ? "End practice, back to replay" : ending.leave ? "Leave game" : played ? "End match" : "End game"} busy={ending.busy} onClose={() => setEnding(null)} onConfirm={() => void end()}>
      {ending.rulesOff ? "This game ends and can't be resumed. Your playtest opens as you left it."
        : ending.replayBack ? "You’ll return to this decision in the original replay. Your practice moves won’t be saved."
        : ending.leave ? leaveWords
        : played ? "This game and its match end without a result." : "It ends without a result."}
      {ending.error && <ErrorLine>{ending.error}</ErrorLine>}
    </ConfirmDialog>}
  </div></TableAppearance>;
}
