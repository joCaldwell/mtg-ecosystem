import { seatLines, type Company } from '../features/live/company.ts';
import { seatName } from '../presentation/seat-names.ts';
import { nothingToChoose } from '../features/live/live-table-model.ts';
import { Recording, roundOf } from '../presentation/replay.ts';
import { ReplayTable } from '../features/live/ReplayTable.tsx';
import { useLayoutEffect, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { PlayCard, PlayEffect } from '@multiverse/game-ui';
import type { PrintedCard } from '@multiverse/game-server-sdk';
import { withCards, type TrailStep } from '../session/read-state.ts';
import type { ReadSession, ReadSnapshot } from '../session/controller.ts';
import { departedCandidate, faceOf } from '../presentation/live-faces.ts';
import { livePlayModel, liveStackCards } from '../presentation/live-play.ts';
import { cardsNamed } from '../presentation/live-names.ts';
import { departedSource, printedCards, printedSources, seatHandle, textOnlyImages, type CardImages, type NamedSource } from '../presentation/live-printings.ts';
import { SessionStatus } from '../features/table/SessionStatus.tsx';
import { galleryDisplay, GameSurface, TableAction, TableActionNote, TableMinWidth } from '@multiverse/game-ui';
import { LivePlayTable } from '../features/live/LivePlayTable.tsx';
import { LimitPause } from '../features/live/LimitPause.tsx';
import { ConcedeDialog, LeaveDialog } from '../features/live/ConcedeDialog.tsx';
import { PassFor } from '../features/live/WaitingBar.tsx';
import { usePlayback } from './use-playback.ts';
import { useCasts } from './use-casts.ts';
import { useTokenPrintings } from './use-token-printings.ts';
import { LiveStartingBar, type LiveBack } from '../features/live/LiveBar.tsx';
import { connectionLabel, waitingMessage } from '../session/status.ts';
import type { LiveDecisionDraft } from '../session/live-decision.ts';
import { CommandStatus, commandMessage } from '../features/opening/CommandStatus.tsx';
import { loadRules, loadStops, saveRules, saveStops, type PassRules } from '../session/effects/priority-stops.ts';
import { keepHand, keepLog, keepPasses, takeCards, takeHand, takeLog, takePasses, type HeldPasses } from '../session/effects/kept-table.ts';
import { loadManaWarning, saveManaWarning, loadCardMarks, loadEffectMarks, loadEffectsPanel, loadMoveSound, loadMats, saveMats, loadRows, loadTextCards, saveCardMarks, saveEffectMarks, saveEffectsPanel, saveMoveSound, saveRows, saveTextCards, loadResolutionSpeed, saveResolutionSpeed, loadGallery, saveGallery } from '../session/effects/table-display.ts';
import { observeCoins, type CoinFeed } from '../presentation/coin-feed.ts';
import { turnOf, ZONE_NAMES } from '../presentation/live-log-drafts.ts';
import { liveLogPanel, oracleCard } from '../presentation/live-log-panel.ts';
import { observeLog, type LiveLog } from '../presentation/live-log.ts';
import { isType, wonBy } from '../presentation/log-lines.ts';
import { dismissReveal, observeReveals, revealPace, type RevealFeed } from '../presentation/reveal-feed.ts';

/** Connection states worth a line on a table that is already showing. */
const TROUBLE = new Set(['retrying', 'rate-limited', 'unavailable', 'disconnected', 'unauthorized', 'incompatible', 'blocked', 'locks-unavailable']);
/** Periodic mid-game replay checkpoint intervals (the host's 8 MiB ring covers ~29+ min). */
const ROUND_SAVE_INTERVAL_MS = 15 * 60_000;
const HIDDEN_SAVE_INTERVAL_MS = 5 * 60_000;
import styles from './LiveSessionTable.module.css';
const NO_EFFECTS: readonly PlayEffect[] = [];

/** Fixed-layout felt surface and top bar shown immediately on Start click and
 * while opening a live game before the first observation arrives. */
export function LiveTableShell({ account, back, status = 'Starting game', busy = true, starting = false, body }: {
  readonly account?: string | undefined;
  readonly back?: LiveBack | undefined;
  readonly status?: ReactNode;
  readonly busy?: boolean | undefined;
  readonly starting?: boolean | undefined;
  readonly body?: ReactNode;
}) {
  const [stops] = useState(() => loadStops(account));
  return <TableMinWidth back={leave(back)}><GameSurface className={styles.liveSurface}>
    <LiveStartingBar stops={stops} status={status} busy={busy} starting={starting} back={back} />
    <section className={styles.waiting} role="status" aria-live="polite" data-busy={busy || undefined}>{body}</section>
  </GameSurface></TableMinWidth>;
}

/** The narrow-window message's way out, the bar's own. */
const leave = (back: LiveBack | undefined) => back && { label: back.label, href: back.href, onClick: back.go };

/** Shared standalone/product composition. Host owns routing; one session owns
 * all authorization, reads, discovery, journal and command effects. */
export function LiveSessionTable({ session, snapshot, headingLevel = 1, emptyActions, diagnostics = false, stopped, endNote, closed = false, company, images = textOnlyImages, tokenPrintings, requestFetch, account, back: way, startHand, savedRecording, initialReplay }: {
  readonly session: ReadSession<File>; readonly snapshot: ReadSnapshot;
  readonly headingLevel?: 1 | 2; readonly emptyActions?: ReactNode; readonly diagnostics?: boolean;
  /** The host's word for a game that is not live ("Paused", "Seat 4 wins"):
   * input is off and the bar says it. A rules outcome the session read wins. */
  readonly stopped?: string | undefined;
  /** Why an interrupted game ended, shown in the table's end bar. */
  readonly endNote?: string | undefined;
  /** The host ended the game for good: a question left open is not asked. */
  readonly closed?: boolean;
  /** The other people of a shared game. */
  readonly company?: Company | undefined;
  /** Where card images come from: the product's own origin, or text only. */
  readonly images?: CardImages;
  /** Same-origin token printings route; without it tokens stay bare. */
  readonly tokenPrintings?: string | undefined;
  /** The host's budgeted same-origin transport for those reads. */
  readonly requestFetch?: ((input: RequestInfo | URL, init?: RequestInit) => Promise<Response>) | undefined;
  /** The product account whose phase stops and table settings are kept;
   * without one, every stop holds, Effects opens by itself, marks start off
   * and changes last for this page only. */
  readonly account?: string;
  /** The way out of the game, at the start of the table's bar. */
  readonly back?: LiveBack | undefined;
  readonly startHand?: readonly string[] | undefined;
  /** Archived read-only recording loaded from the server for a finished game. */
  readonly savedRecording?: Recording | undefined;
  /** Initial replay position when opened from Play history/recap. */
  readonly initialReplay?: number | string | undefined;
}) {
  const Heading = headingLevel === 1 ? 'h1' : 'h2';
  const interactive = stopped === undefined;
  const currentContext = session.commandContext();
  const observation = snapshot.read?.state.status === 'available' ? snapshot.read.state.observation : null;
  // A limit holds the game, or the host is making room past it: its bar
  // stands in for every question until the game moves on.
  const outcome = snapshot.read?.outcome;
  const limit = interactive && !outcome ? snapshot.read?.stop ?? null : null;
  const request = closed || limit ? null : observation?.decision ?? null;
  const coinPrompt = observation && request?.player === observation.view.viewer ? request.token : null;
  const [coinFeed, setCoinFeed] = useState<CoinFeed | null>(null);
  const coinScope = snapshot.read && observation ? JSON.stringify([account ?? null, snapshot.read.match_id, observation.view.viewer]) : null;
  const coin = coinFeed?.scope === coinScope ? coinFeed.queue[0] : undefined;
  // The log reads every committed view since this tab opened the table.
  const [log, setLog] = useState<LiveLog | null>(null);
  // A product tab keeps it, and the passes held, across a reload or Resume.
  const kept = useRef<{ readonly scope: string; readonly log: LiveLog | null; readonly passes: HeldPasses | null; readonly cards: readonly PrintedCard[] } | null>(null);
  if (!savedRecording && account && coinScope && kept.current?.scope !== coinScope) kept.current = { scope: coinScope, log: takeLog(coinScope), passes: takePasses(coinScope), cards: takeCards(coinScope) };
  // Cards seen during this session and cards restored in the background from a saved replay or host-ring backfill.
  const [restoredCards, setRestoredCards] = useState<{ readonly scope: string; readonly cards: readonly PrintedCard[] } | null>(null);
  const seenCards = useRef<{ readonly scope: string; cards: readonly PrintedCard[] } | null>(null);
  if (coinScope && seenCards.current?.scope !== coinScope) seenCards.current = { scope: coinScope, cards: [] };
  if (coinScope && snapshot.cards.length && seenCards.current) seenCards.current.cards = withCards(seenCards.current.cards, snapshot.cards);
  // The log a reload kept can name a card that has left; its card was kept with it.
  const cards = useMemo(() => withCards(withCards(restoredCards?.scope === coinScope ? restoredCards.cards : [], kept.current?.cards ?? []), seenCards.current?.scope === coinScope ? seenCards.current.cards : snapshot.cards), [coinScope, restoredCards, snapshot.cards]);
  // Every tab keeps the order its hand was dragged into.
  const keptHand = useRef<{ readonly scope: string; readonly order: readonly string[] | null } | null>(null);
  if (!savedRecording && coinScope && keptHand.current?.scope !== coinScope) keptHand.current = { scope: coinScope, order: takeHand(coinScope) };
  // Keep the live recording across a brief session restart (e.g. Resume after host restart or seat handback)
  // when coinScope temporarily clears and returns for the same game and seat.
  const liveRecording = useRef<{ readonly scope: string; readonly recording: Recording } | null>(null);
  if (!savedRecording && coinScope && way?.recap) {
    if (liveRecording.current?.scope !== coinScope) liveRecording.current = { scope: coinScope, recording: new Recording() };
  } else if (savedRecording || !way?.recap) {
    liveRecording.current = null;
  }
  const recording = savedRecording ?? (coinScope && liveRecording.current?.scope === coinScope ? liveRecording.current.recording : null);
  const [review, setReview] = useState<{ recording: Recording; position: number } | null>(() => {
    if (!savedRecording || initialReplay === undefined) return null;
    const position = initialReplay === 'start' ? 0
      : typeof initialReplay === 'number' ? savedRecording.timeline().rounds.get(initialReplay)
      : savedRecording.steps.findIndex(step => step.cursor === initialReplay);
    return position === undefined || position < 0 ? null : { recording: savedRecording, position };
  });
  if (review && review.recording !== recording) setReview(null);
  const position = recording && review?.recording === recording ? review.position : null;
  const seek = useCallback((position: number) => {
    if (recording) setReview({ recording, position });
  }, [recording]);
  // Commit a submitted human decision to the replay only once the host
  // consumes it: rejected, cancelled or abandoned moves are never marked.
  const pendingChoice = useRef<{ recording: Recording; token: string; confirm(): void } | null>(null);
  const [replaySaved, setReplaySaved] = useState(Boolean(savedRecording));
  const [restoreTick, setRestoreTick] = useState(0);
  const restore = useRef<{ readonly scope: string; done: boolean; readonly promise: Promise<void> } | null>(null);
  const triedGaps = useRef<{ scope: string | null; settled: Set<string>; aborted: Set<string> }>({ scope: null, settled: new Set(), aborted: new Set() });
  if (coinScope && triedGaps.current.scope !== coinScope) triedGaps.current = { scope: coinScope, settled: new Set(), aborted: new Set() };
  const sessionOnline = snapshot.connection === 'ready' || snapshot.connection === 'ended';
  const wasOnlineRef = useRef(false);
  if (!sessionOnline && wasOnlineRef.current) {
    // A session restart (e.g. bearer rotation after being passed for) or reconnect can retry
    // any backfill that was aborted mid-transition, while settled gaps stay settled.
    triedGaps.current.aborted.clear();
  }
  wasOnlineRef.current = sessionOnline;
  useLayoutEffect(() => {
    const pending = pendingChoice.current;
    if (!savedRecording) recording?.append(snapshot.trail, pending?.token);
    if (pending && (pending.recording !== recording || snapshot.command.phase === 'ready')) {
      pendingChoice.current = null;
      if (pending.recording === recording && snapshot.command.disposition === 'consumed') pending.confirm();
    }
  }, [savedRecording, recording, snapshot.trail, snapshot.command]);
  // One bridge path for both reload/new browser (index 0 with cursor > 1) and lost connection
  // or seat handback (a resumed step after an earlier cursor, missing `events`): restore any
  // stored checkpoint if starting mid-game, then page missed steps from the host's recent ring
  // in the background — never blocking the live table or a decision.
  const pendingGap = useMemo(() => {
    if (savedRecording || !recording || !coinScope || !recording.steps.length) return null;
    for (let i = recording.steps.length - 1; i >= 0; i--) {
      const step = recording.steps[i]!;
      if (step.events !== undefined || triedGaps.current.settled.has(step.cursor) || triedGaps.current.aborted.has(step.cursor)) continue;
      if (i === 0 && BigInt(step.cursor) <= 1n) continue;
      return { index: i, cursor: step.cursor };
    }
    return null;
  }, [savedRecording, recording, coinScope, snapshot.trail, restoreTick, sessionOnline]);
  const bridge = useRef<{ readonly scope: string; cancel(): void } | null>(null);
  useEffect(() => () => { bridge.current?.cancel(); bridge.current = null; }, [coinScope, recording]);
  useEffect(() => {
    if (savedRecording || !recording || !coinScope) return;
    if (!pendingGap) {
      if (restore.current?.scope !== coinScope && recording.steps.length > 0) {
        restore.current = { scope: coinScope, done: true, promise: Promise.resolve() };
      }
      return;
    }
    if (!sessionOnline || bridge.current?.scope === coinScope) return;
    triedGaps.current.aborted.add(pendingGap.cursor);
    let active = true;
    let cancelBackfill: (() => void) | undefined;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 10_000);
    const scope = coinScope;
    const viewer = snapshot.read?.viewer ?? observation?.view.viewer;
    const isInitial = pendingGap.index === 0;
    const until = pendingGap.cursor;
    const prevStep = isInitial ? null : recording.steps[pendingGap.index - 1] ?? null;
    const load = isInitial ? way?.loadReplay : undefined;
    const releaseHold = session.holdForBackfill();
    const cancel = () => {
      active = false;
      clearTimeout(timer);
      controller.abort();
      cancelBackfill?.();
      releaseHold();
    };
    const job = { scope, cancel };
    bridge.current = job;
    const mergeCards = (added: readonly PrintedCard[]) => {
      if (!added.length || !active) return;
      setRestoredCards(was => ({ scope, cards: withCards(was?.scope === scope ? was.cards : [], added) }));
    };
    const promise = (async () => {
      let didMerge = false;
      try {
        let fromCursor = prevStep?.cursor ?? '0';
        let fromObs: typeof snapshot.trail[number]['observation'] | null = prevStep?.observation ?? null;
        if (load) {
          const loaded = await load(controller.signal).catch(() => null);
          if (!active || controller.signal.aborted) return;
          if (loaded && loaded.recording.steps.length && (viewer === undefined || loaded.read.viewer === viewer)) {
            mergeCards(loaded.cards);
            if (recording.merge(loaded.recording.steps, loaded.recording.choiceEntries(), loaded.recording.isTrimmed, pendingChoice.current?.token)) didMerge = true;
            const tail = loaded.recording.steps[loaded.recording.steps.length - 1]!;
            fromCursor = tail.cursor;
            fromObs = tail.observation;
          }
        }
        if (BigInt(fromCursor) < BigInt(until) && active) {
          await new Promise<void>(resolve => {
            cancelBackfill = session.backfill({
              after: fromCursor,
              base: fromObs,
              until,
              onPage(steps, pageCards) {
                if (!active) return;
                mergeCards(pageCards);
                if (recording.merge(steps, [], false, pendingChoice.current?.token)) didMerge = true;
              },
              onDone(outcome) {
                if (active) {
                  if (outcome === 'complete' && recording.resolveGap(until, pendingChoice.current?.token)) didMerge = true;
                  if (outcome !== 'aborted') {
                    triedGaps.current.aborted.delete(until);
                    triedGaps.current.settled.add(until);
                  }
                }
                resolve();
              },
            });
          });
        }
        if (active && didMerge && recording.steps.length) {
          setLog(was => {
            if (was && was.scope !== scope) return was;
            const upTo = was?.cursor ? recording.steps.findLastIndex(s => BigInt(s.cursor) <= BigInt(was.cursor!)) : recording.steps.length - 1;
            if (upTo < 0) return was;
            const rebuilt = { ...recording.at(upTo).log, scope };
            const seatEntries = (was?.entries ?? []).filter(e => e.key.startsWith('seat:') && !rebuilt.entries.some(r => r.key === e.key));
            if (!seatEntries.length) return rebuilt;
            const entries = [...rebuilt.entries];
            for (const entry of seatEntries) {
              const at = entries.findLastIndex(e => e.turn <= entry.turn);
              entries.splice(at + 1, 0, entry);
            }
            return { ...rebuilt, entries };
          });
        }
      } finally {
        clearTimeout(timer);
        releaseHold();
        if (bridge.current === job) bridge.current = null;
        if (restore.current?.scope === scope) restore.current.done = true;
        if (active) setRestoreTick(t => t + 1);
      }
    })();
    restore.current = { scope, done: false, promise };
  }, [savedRecording, recording, coinScope, pendingGap, sessionOnline, session, way?.loadReplay]);
  useEffect(() => { if (!savedRecording && log?.scope === coinScope) recording?.remember(log); }, [savedRecording, recording, log, coinScope]);
  function openRecap() {
    setReview(null);
    const result = winner ?? (outcome ? 'draw' : undefined);
    if (!recording || recording.steps.length < 2) return way?.recap?.(result);
    const { rounds, partial } = recording.timeline();
    way?.recap?.(result, { rounds: [...rounds.keys()], partial, saved: Boolean(savedRecording || replaySaved), watch: (round) => seek(round === undefined ? 0 : rounds.get(round) ?? 0) });
  }
  const watching = useRef(false), keepOwn = useRef<() => Promise<unknown> | undefined>(() => undefined);
  const latestLog = useRef<(() => { log: LiveLog; cards: readonly PrintedCard[] }) | null>(null);
  useEffect(() => {
    const save = () => {
      const latest = latestLog.current?.(); if (latest) keepLog(latest.log, latest.cards);
      if (watching.current) void keepOwn.current();
    };
    addEventListener('pagehide', save);
    return () => { removeEventListener('pagehide', save); save(); };
  }, []);
  const holdPasses = useCallback((passes: HeldPasses) => {
    if (!account || !coinScope || !kept.current) return;
    kept.current = { ...kept.current, passes };
    keepPasses(coinScope, passes);
  }, [account, coinScope]);
  // Reveals read the same steps' events; the table shows the oldest for a beat.
  const [revealFeed, setRevealFeed] = useState<RevealFeed | null>(null);
  const view = observation?.view;
  // The host's passes name tokens that can have left before this page's first view.
  const [passed, setPassed] = useState<readonly NamedSource[]>([]);
  // The host's word on the open decision: whether it answers for the viewer.
  const [judged, setJudged] = useState<{ readonly token: string; readonly host: boolean } | null>(null);
  const pilot = useCallback<typeof session.autopilot>(async (ask, signal) => {
    const result = await session.autopilot(ask, signal);
    const open = result?.status?.open;
    if (open) setJudged((was) => { const host = open.verdict.verdict === 'pass'; return was?.token === open.token && was.host === host ? was : { token: open.token, host }; });
    const named = result?.status?.passed.flatMap((pass) => [pass.named, pass.until].flatMap((n) => n?.creator_oracle_id ? [n] : []));
    if (named?.length) setPassed(named);
    return result;
  }, [session]);
  const candidates = observation?.decision_context?.candidates;
  const cause = limit?.cause;
  const creators = useMemo(() => [...passed, ...(cause?.creator_oracle_id ? [cause] : []), ...(candidates ?? []).flatMap((label) =>
    label.departed_creator_oracle_id ? [{ creator_oracle_id: label.departed_creator_oracle_id, source_name: label.text }] : [])],
    [passed, cause, candidates]);
  const tokens = useTokenPrintings(tokenPrintings, savedRecording ? savedRecording.steps : snapshot.trail, creators, requestFetch);
  const winner = outcome?.outcome === 'win' ? outcome.player : undefined;
  const shownLog = useMemo(() => savedRecording ? savedRecording.at(savedRecording.steps.length - 1).log : log?.scope === coinScope ? log : null,
    [savedRecording, log, coinScope]);
  const logPanel = useMemo(() => {
    if (!view || position !== null) return null;
    return liveLogPanel(shownLog, view, cards, images, tokens, winner, observation?.card_looks);
  }, [shownLog, position === null, view, cards, images, tokens, winner, observation?.card_looks]);
  function dismissCoin(id: number) {
    setCoinFeed((feed) => feed?.queue[0]?.outcome.id === id ? { ...feed, queue: feed.queue.slice(1) } : feed);
  }
  const [captured, setCaptured] = useState<LiveDecisionDraft | null>(null);
  // Concede… asks first, then concedes at the latest read.
  // An open concession: the command state it was sent from, and the host's
  // refusal. It stays open until the host answers, so no refusal is silent.
  const [conceding, setConceding] = useState<{ readonly from: ReadSnapshot['command'] | null; readonly refused: string | null } | null>(null);
  const concedable = interactive && !limit && session.concedeAt() !== null;
  const sent = conceding?.from ? snapshot.command !== conceding.from && snapshot.command.phase === 'ready' ? snapshot.command : null : undefined;
  useEffect(() => {
    if (!sent) return;
    setConceding(sent.disposition !== 'rejected' ? null : { from: null, refused: sent.rejection === 'stale_revision' ? 'The game moved on first. Try again.'
      : sent.rejection === 'resource_paused' ? 'The game is paused.' : sent.rejection === 'already_finished' ? 'The game is already over.' : 'The host refused it.' });
  }, [sent]);
  const [leaving, setLeaving] = useState<{ readonly busy: boolean; readonly refused: string | null } | null>(null);
  const [stops, setStops] = useState(() => loadStops(account));
  const [effectsAuto, setEffectsAuto] = useState(() => loadEffectsPanel(account));
  const [effectMarks, setEffectMarks] = useState(() => loadEffectMarks(account));
  const [manaWarning, setManaWarning] = useState(() => loadManaWarning(account));
  const [moveSound, setMoveSound] = useState(() => loadMoveSound(account));
  const [mats, setMats] = useState(() => loadMats(account));
  const [rows, setRows] = useState(() => loadRows(account));
  const [cardMarks, setCardMarks] = useState(() => loadCardMarks(account));
  const [textCards, setTextCards] = useState(() => loadTextCards(account));
  const [gallery, setGallery] = useState(() => galleryDisplay(loadGallery(account)));
  const [speed, setSpeed] = useState(() => loadResolutionSpeed(account));
  // Always pass rules: every game's, and this game's by its match id. A
  // game that has an outcome drops its own rules from storage.
  const game = snapshot.read?.match_id ?? null;
  const ended = !!snapshot.read?.outcome;
  const [rules, setRules] = useState<{ readonly game: string | null; readonly rules: PassRules }>(() => ({ game, rules: loadRules(account, game) }));
  if (rules.game !== game) setRules({ game, rules: loadRules(account, game) });
  useEffect(() => { if (ended) saveRules(account, game, rules.rules, true); }, [ended, account, game]);
  // The hand's order goes once the game is over.
  const holdHand = useCallback((order: readonly string[]) => {
    if (!coinScope) return;
    keptHand.current = { scope: coinScope, order };
    keepHand(coinScope, ended || closed ? [] : order);
  }, [coinScope, ended, closed]);
  // Capture on draft creation, including build/schema and incarnation.
  // Never reconstruct context in a completion callback. Keep the disabled draft
  // across transient reads; identity changes reset the table's draft synchronously.
  // A seat that has left, or a game with an outcome, asks nothing more.
  const gone = ended || closed || !!limit || view?.players.some((p) => p.player === view.viewer && p.status === 'left');
  // Out of the game, nothing is left to concede. A concession that ended the
  // game stops the session, so its command never reads as answered.
  if (gone && conceding) setConceding(null);
  let draft = captured;
  if ((!snapshot.binding || gone) && captured) { draft = null; setCaptured(null); }
  else if (!gone && currentContext && request && JSON.stringify(currentContext) !== JSON.stringify(captured?.context)) {
    draft = { context: currentContext, request, explanation: observation?.decision_context ?? null }; setCaptured(draft);
  }
  const openingEnabled = interactive && currentContext !== null && JSON.stringify(currentContext) === JSON.stringify(draft?.context);
  const prints = useMemo(() => printedCards(cards, tokens), [cards, tokens]);
  const warmAttack = useMemo(() => {
    const loads = new WeakMap<TrailStep, Promise<void>>();
    return (step: TrailStep) => {
      const cached = loads.get(step);
      if (cached) return cached;
      const { view } = step.observation;
      const urls = new Set<string>();
      if (!textCards) for (const { attacker, defender } of view.combat) {
        if (defender !== view.viewer) continue;
        const src = faceOf(view.objects.find(o => o.handle === attacker), { ...prints, looks: step.observation.card_looks }, images).image;
        if (src) urls.add(src);
      }
      const ready = Promise.allSettled([...urls].map(src => {
        const image = new Image();
        image.fetchPriority = 'high';
        image.referrerPolicy = 'no-referrer';
        image.src = src;
        return image.decode();
      })).then(() => {});
      loads.set(step, ready);
      return ready;
    };
  }, [prints, images, textCards]);
  // Boards the table doesn't show load their creatures' faces before they
  // attack: on a first game the attack's own wait is too short for that.
  const faced = useRef(new Set<string>());
  useEffect(() => {
    if (!textCards) for (const o of view?.objects ?? []) {
      if (o.zone.zone !== 'battlefield' || o.controller === view?.viewer || !isType(o, 'creature') || faced.current.has(o.handle)) continue;
      const src = faceOf(o, { ...prints, looks: observation?.card_looks }, images).image;
      if (!src) continue;
      faced.current.add(o.handle);
      const image = new Image();
      image.referrerPolicy = 'no-referrer';
      image.src = src;
    }
  }, [view, prints, images, textCards, observation?.card_looks]);
  // What put the viewer out, ended the game or stopped it at a limit still shows before that does.
  const playback = usePlayback(snapshot.trail, speed, !observation || (!ended && (!interactive || closed || snapshot.connection !== 'ready')),
    limit ? 'limit' : !request || request.player !== view?.viewer ? 'none' : judged?.token !== request.token ? 'unjudged' : judged.host ? 'host' : 'viewer', warmAttack);
  const frame = playback.step;
  // The log follows the step on screen, never ahead of it.
  useEffect(() => { if (!savedRecording && coinScope) setLog((was) => observeLog(was?.scope === coinScope ? was : kept.current?.log ?? null, coinScope, playback.past)); }, [savedRecording, snapshot.trail, frame?.cursor, coinScope]);
  // Who plays a person's seat is the site's to tell, not the game's own events.
  const knownChanges = useRef<ReadonlyMap<number, number>>(new Map());
  useEffect(() => {
    if (!company || !view || savedRecording || log?.scope !== coinScope) return;
    const known = knownChanges.current;
    knownChanges.current = new Map(company.people.map(({ seat, changes = 0 }) => [seat, changes]));
    setLog((was) => {
      const lines = was && seatLines((key) => was.entries.some((entry) => entry.key === key), company, view.viewer, known);
      return lines?.length ? { ...was!, entries: [...was!.entries, ...lines.map((line) => ({ ...line, turn: turnOf(view) }))] } : was;
    });
  }, [company, log === null, coinScope]);
  const done = !!outcome || closed;
  /** Out of a game the others play on: what this tab saw is the viewer's to keep, to where they stop watching. */
  const outOfIt = !done && !!company && !!view?.players.some((p) => p.player === view.viewer && p.status === 'left');
  const recorded = useRef<string | null>(null);
  /** Sends the rounds not sent yet, the open one too once nobody plays or watches it further. */
  function recordRounds(whole: boolean): boolean {
    if (savedRecording || !way?.record || !log || log.scope !== coinScope) return false;
    // A finished game is whole at once, whatever the table still has to show.
    const { rounds, cursor } = whole ? observeLog(log, coinScope, playback.all) : log;
    if (!rounds) return false;
    // Flush closed rounds together, including the last only once its view
    // has reached the log. A resume may bring several in a single paint.
    const end = whole && cursor === snapshot.trail.at(-1)?.cursor ? rounds.length : rounds.length - 1;
    const head = rounds[end - 1];
    if (!head || recorded.current === head.cursor) return false;
    const start = rounds.findIndex(r => r.cursor === recorded.current) + 1;
    const batch = rounds.slice(start, end);
    if (outcome && end === rounds.length) batch[batch.length - 1] = { ...head, final: true };
    way.record(batch);
    recorded.current = head.cursor;
    return true;
  }
  const archived = useRef<{ version: string; work: Promise<unknown> } | null>(null);
  const saveTrack = useRef<{ scope: string | null; lastSavedAt: number; lastRound: number | null; wasReady: boolean; hostWasAway: boolean }>({
    scope: null, lastSavedAt: Date.now(), lastRound: null, wasReady: false, hostWasAway: false,
  });
  if (coinScope && saveTrack.current.scope !== coinScope) {
    saveTrack.current = { scope: coinScope, lastSavedAt: Date.now(), lastRound: null, wasReady: false, hostWasAway: false };
    archived.current = null;
  }
  useEffect(() => {
    if (savedRecording || !coinScope) return;
    const t = saveTrack.current;
    if (snapshot.connection === 'ready' && stopped === undefined) t.wasReady = true;
    else if (t.wasReady && (snapshot.connection === 'unavailable' || snapshot.connection === 'disconnected' || snapshot.connection === 'retrying' || stopped !== undefined)) {
      t.hostWasAway = true;
    }
  }, [savedRecording, coinScope, snapshot.connection, stopped]);
  /** Archives the recording on the server, again whenever it holds more. */
  function archive(final = true): Promise<unknown> | undefined {
    const read = snapshot.read;
    if (savedRecording || !read || !recording || !way?.saveReplay || recording.steps.length < 2) return;
    if (!final && (pendingGap || (restore.current?.scope === coinScope && !restore.current.done))) return;
    const version = `${recording.version}:${!!outcome}:${final}`;
    if (archived.current?.version === version) return archived.current.work;
    const work = way.saveReplay((startIndex = 0) => recording.pack(read, cards, startIndex), { final }).then((ok) => {
      if (ok) {
        saveTrack.current.lastSavedAt = Date.now();
        saveTrack.current.hostWasAway = false;
        if (final && archived.current?.version === version) setReplaySaved(true);
      } else if (archived.current?.version === version) {
        archived.current = null;
      }
    }, () => {
      if (archived.current?.version === version) archived.current = null;
    });
    archived.current = { version, work };
    return work;
  }
  // At once when the game is over (even if recap never opens), when a late final decision confirms,
  // for whoever is out on each round they watch, and during play at a round's end if 15 min passed
  // or the host was away.
  useEffect(() => {
    const more = recordRounds(done);
    const latestStep = recording?.steps.at(-1);
    const round = latestStep ? roundOf(latestStep) : null;
    const roundEnded = round !== null && saveTrack.current.lastRound !== null && round > saveTrack.current.lastRound;
    if (round !== null) saveTrack.current.lastRound = round;
    const restoreSettled = !restore.current || restore.current.scope !== coinScope || restore.current.done;
    if (done && restoreSettled) void archive(true);
    else if (outOfIt && more) void archive(true);
    else if (!done && !outOfIt && roundEnded && (saveTrack.current.hostWasAway || Date.now() - saveTrack.current.lastSavedAt >= ROUND_SAVE_INTERVAL_MS)) {
      void archive(false);
    }
  }, [savedRecording, log, coinScope, done, outOfIt, outcome, recording, snapshot.read, cards, snapshot.trail, snapshot.command, restoreTick, way?.record, way?.saveReplay]);
  useEffect(() => { if (outOfIt) void archive(true); }, [outOfIt]);
  const onHide = useRef<() => void>(() => {});
  onHide.current = () => {
    if (document.visibilityState === 'hidden' && !done && !outOfIt && !savedRecording && Date.now() - saveTrack.current.lastSavedAt >= HIDDEN_SAVE_INTERVAL_MS) {
      void archive(false);
    }
  };
  useEffect(() => {
    const listener = () => onHide.current();
    document.addEventListener('visibilitychange', listener);
    return () => document.removeEventListener('visibilitychange', listener);
  }, []);
  // Closing the table keeps the rest of what they watched. The page does the same when it ends the game
  // or gives up the seat, by when the session may have dropped its view: the last one seen stands.
  useEffect(() => {
    watching.current = outOfIt;
    if (!coinScope || savedRecording) return;
    keepOwn.current = () => {
      recordRounds(true);
      const pending = restore.current?.scope === coinScope && !restore.current.done ? restore.current.promise : null;
      return pending ? Promise.race([pending, new Promise<void>(resolve => setTimeout(resolve, 800))]).then(() => archive(true)) : archive(true);
    };
    if (way?.keep) way.keep.current = keepOwn.current;
  });
  // Set once shown: a kept log that cannot be drawn is not kept again.
  // It is kept whole, whatever the table still has to show.
  useEffect(() => { latestLog.current = !savedRecording && account && coinScope && log?.scope === coinScope ? () => ({ log: observeLog(log, coinScope, playback.all), cards }) : null; });
  // The table reads the outcome before the host's record says so: nothing is
  // left to end then, and what is left to end keeps its question. The way
  // back to the playtest comes once the end itself shows.
  const back = way && { ...way, ...(way.recap && { recap: openRecap }), ...(ended || closed ? { end: undefined, rulesOff: undefined, keepBoard: undefined } : {}), ...((!ended && !closed) || frame ? { playtest: undefined } : {}) };
  const displayed = frame?.observation ?? observation;
  const model = useMemo(() => {
    const read = snapshot.read;
    if (!read) return null;
    return livePlayModel(frame ? { ...read, outcome: null, next: frame.cursor, state: { status: 'available', observation: frame.observation } } : read,
      cards, images, tokens);
  }, [snapshot.read, frame, cards, images, tokens]);
  // An effect joins its panel once the spell that made it has played.
  const effects = useRef<{ readonly cursor?: string | undefined; readonly now?: readonly PlayEffect[] | undefined; readonly was?: readonly PlayEffect[] | undefined }>({});
  if (effects.current.cursor !== frame?.cursor || effects.current.now !== model?.effects) effects.current = { cursor: frame?.cursor, now: model?.effects,
    was: effects.current.cursor === frame?.cursor ? effects.current.was : effects.current.now };
  const heldEffects = playback.stack ? effects.current.was ?? NO_EFFECTS : model?.effects;
  const shown = useMemo(() => model && heldEffects !== model.effects ? { ...model, effects: heldEffects ?? NO_EFFECTS } : model, [model, heldEffects]);
  const printed = useMemo(() => printedSources(cards, images), [cards, images]);
  const findNames = useMemo(() => cardsNamed(session.cardNames, images), [session, images]);
  const emblems = view?.emblems;
  const passedSource = useCallback((named: NamedSource) => departedSource(named, prints, images, emblems), [prints, images, emblems]);
  // Each committed view's stack zone, once per view, for the resolution beats.
  const stackAt = useMemo(() => {
    const stacks = new WeakMap<TrailStep, readonly PlayCard[] | null>();
    return (step: TrailStep) => {
      if (!stacks.has(step)) {
        let cards: readonly PlayCard[] | null = null;
        try { cards = liveStackCards(step.observation.view, step.cursor, { ...prints, looks: step.observation.card_looks }, images); } catch { /* snaps */ }
        stacks.set(step, cards);
      }
      return stacks.get(step)!;
    };
  }, [prints, images]);
  const beats = useMemo(() => ({ trail: playback.trail, recent: snapshot.trail, until: playback.until, onStackIdle: playback.onStackIdle, brief: playback.brief, liveDuringCombat: frame ? observation : null, stackAt, speed, onSpeedChange: (next: typeof speed) => { setSpeed(next); saveResolutionSpeed(account, next); } }),
    [playback.trail.at(-1), snapshot.trail, playback.until, playback.onStackIdle, playback.brief, frame, observation, stackAt, speed, account]);
  const { casts, clear: clearCasts } = useCasts(snapshot.trail, coinScope, playback, stackAt, speed, textCards);
  const shownReveal = revealFeed?.scope === coinScope ? revealFeed.queue[0] : undefined;
  // A question about more than priority may need the cards its own step revealed.
  const asked = !frame && request?.player === view?.viewer && request?.reason.reason !== 'priority' ? snapshot.trail.at(-1)?.cursor ?? null : null;
  const pace = shownReveal && revealPace(revealFeed!, asked);
  const reveal = useMemo(() => {
    if (!shownReveal) return undefined;
    const { id, player, looked, from, cards, source, vote } = shownReveal, faces = cards.map((oracle) => oracleCard(prints, images, oracle));
    return { id, player, looked, pace, zone: ZONE_NAMES[from], source: vote ? faces[0]?.name : source && faceOf(source, prints, images).name, cards: faces, ...(vote && { vote }) };
  },
    [shownReveal, pace, prints, images]);
  const departed = useCallback((handle: string, oracle?: string | null, name?: string) => departedCandidate(prints, images, handle, oracle, name), [prints, images]);
  // Rolls and reveals come with the step that made them.
  useEffect(() => {
    setCoinFeed((feed) => coinScope && displayed
      ? observeCoins(feed, coinScope, displayed.view.random_outcomes ?? [], frame ? null : coinPrompt)
      : feed?.queue.length ? { ...feed, queue: [] } : feed);
  }, [displayed, coinScope, coinPrompt, frame]);
  useEffect(() => {
    if (coinScope) setRevealFeed((was) => observeReveals(was, coinScope, playback.past));
  }, [snapshot.trail, frame?.cursor, coinScope]);
  const coinSources = useMemo(() => coin ? printedSources(cards, images, 'battlefield') : undefined,
    [coin, cards, images]);
  const connected = interactive && snapshot.connection === 'ready';
  const onRetry = () => { if (interactive) void session.retryCommand(); };
  // An ended game says who won in the bar; a stale connection line or seat
  // still "deciding" would only mislead.
  const won = shownLog?.won;
  const by = outcome?.outcome !== 'win' || !view ? null : won && won.player === outcome.player ? won.oracle_id ?? 'an effect' : wonBy(view, outcome.player);
  const how = by && ` by ${prints.cards.get(by)?.faces[0]?.name ?? 'an effect'}`;
  const over = outcome ? outcome.outcome === 'draw' ? 'Draw' : `${outcome.player === (snapshot.binding?.viewer ?? view?.viewer) ? 'You win' : `${seatName(outcome.player)} wins`}${how ?? ''}`
    : stopped ?? (limit ? limit.go_on ? 'Paused' : 'Stopped' : null);
  // Before a table shows: still on the way to one, or stopped (a game that ended says who won).
  const waiting: ReturnType<typeof waitingMessage> = stopped ? { title: stopped, busy: false } : waitingMessage(snapshot);
  // The row above the hand says what needs saying: a connection that is not
  // ready, the rules outcome and the choice status. The rest sits under Connection.
  const notes = [
    // Only a connection problem shows on a table: the brief re-verify after
    // each choice ('authenticating', 'pending') would blink on every move.
    (over === null || limit) && (snapshot.retry > 0 || TROUBLE.has(snapshot.connection)) && <TableActionNote key="connection" className={styles.note}><b>{connectionLabel(snapshot)}</b>{waiting.canRetry && emptyActions}</TableActionNote>,
    // A refused choice shows on the table itself, in its bar's prompt.
    !limit && snapshot.command.phase !== 'ready' && commandMessage(snapshot.command, connected, true) !== null && <CommandStatus key="command" table command={snapshot.command} connected={connected} onRetry={onRetry} />,
  ].filter(Boolean);
  const menuNote = <>
    {connectionLabel(snapshot)}
    {diagnostics && snapshot.read?.lifecycle && <>, host status: {snapshot.read.lifecycle.status.replaceAll('_', ' ')}</>}
    
  </>;
  const display = {
    stops, onStopsChange: (next) => { setStops(next); saveStops(account, next); },
    // Between people it always asks, as their host does: not asking would tell.
    manaWarning: manaWarning || company !== undefined, onManaWarningChange: company ? undefined : (on: boolean) => { setManaWarning(on); saveManaWarning(account, on); },
    moveSound, onMoveSoundChange: (on: boolean) => { setMoveSound(on); saveMoveSound(account, on); },
    effectsAuto, onEffectsAutoChange: (on: boolean) => { setEffectsAuto(on); saveEffectsPanel(account, on); },
    effectMarks, onEffectMarksChange: (on: boolean) => { setEffectMarks(on); saveEffectMarks(account, on); },
    mats, onMatsChange: (count) => { setMats(count); saveMats(account, count); },
    rows, onRowsChange: (next) => { setRows(next); saveRows(account, next); },
    cardMarks, onCardMarksChange: (next) => { setCardMarks(next); saveCardMarks(account, next); },
    textCards, onTextCardsChange: (next) => { setTextCards(next); saveTextCards(account, next); },
    gallery, onGalleryChange: (next) => { setGallery(next); saveGallery(account, next); },
  } satisfies Partial<React.ComponentProps<typeof LivePlayTable>>;
  // A replay has no session actions, pass pilot, command binding or live draft.
  const past = useMemo(() => (done || savedRecording) && position !== null ? recording?.at(position) : null, [done, savedRecording, recording, position]);
  if (past && recording && position !== null && snapshot.read) {
    const { cursor, observation } = past.step;
    const historical = livePlayModel({ ...snapshot.read, next: cursor, outcome: null, state: { status: 'available', observation } }, cards, images, tokens)!;
    const panel = liveLogPanel(past.log, observation.view, cards, images, tokens, position === recording.steps.length - 1 ? winner : undefined, observation.card_looks);
    const exit = { label: 'Back to recap', go: openRecap };
    return <TableMinWidth back={leave(exit)}><GameSurface className={styles.liveSurface}><div className={styles.table}>
      <ReplayTable {...display} stackAt={stackAt} model={historical} view={observation.view} forecast={observation.combat_forecast}
        log={panel} printed={printed}
        endNote={outcome ? undefined : endNote} recording={recording} index={position} seek={seek} exit={openRecap}
        playFromHere={way?.playFromHere} playFromHereBusy={way?.playFromHereBusy} />
    </div></GameSurface></TableMinWidth>;
  }
  const submitIntent = (intent: Parameters<typeof session.submitIntent>[0]) => {
    const before = session.getSnapshot().command;
    void session.submitIntent(intent);
    const after = session.getSnapshot().command;
    // Submission synchronously enters sending. Dropped or stale intents leave the command untouched.
    if (after === before || after.phase !== 'sending') return;
    pendingChoice.current = recording && observation?.decision?.token === intent.context.token && !nothingToChoose(observation.decision)
      ? { recording, token: intent.context.token, confirm: () => recording.mark(observation, intent.response, prints) } : null;
  };
  return <TableMinWidth back={leave(back)}><GameSurface className={styles.liveSurface}>{shown && displayed && logPanel
    ? <div className={styles.table}>
      {/* The host can finish before playback. The bar announces the result once it reaches the final view. */}
      {!ended && over === null && <div className={styles.hidden} role="status" aria-live="polite"><h2>{connectionLabel(snapshot)}</h2></div>}
      <LivePlayTable key={coinScope} model={shown} view={displayed.view} forecast={displayed.combat_forecast} startHand={startHand} keptHand={keptHand.current?.order} onHandOrder={holdHand} draft={frame ? null : draft} request={frame ? null : request} enabled={!frame && openingEnabled}
        limit={frame || !limit ? null : ((flushStops) => <LimitPause stop={limit} running={snapshot.read?.lifecycle?.status === 'running'} card={cause ? passedSource(cause)?.name ?? null : null}
          owner={!limit.go_on || limit.go_on.player === displayed.view.viewer} waiting={shown.opponents?.find((seat) => seat.id === seatHandle(limit.go_on?.player ?? -1))?.name ?? seatName(limit.go_on?.player ?? 0)}
          passFor={company?.people.some(({ seat, can_pass }) => can_pass && seat === limit.go_on?.player) && <PassFor seat={limit.go_on!.player} company={company} />}
          back={back} onGoOn={async (to) => { await flushStops(); return session.goOn(to); }} />)}
        status={notes.length ? notes : null} command={snapshot.command} printed={printed} passedSource={passedSource}
        coin={coin} coinSources={coinSources} onCoinDone={dismissCoin}
        reveal={reveal} onRevealDone={(id) => setRevealFeed((feed) => feed && dismissReveal(feed, id))} onIntent={submitIntent}
        held={kept.current?.passes ?? null} onHeldChange={holdPasses}
        rules={rules.rules} onRulesChange={(next) => { setRules({ game, rules: next }); saveRules(account, game, next, ended); }}
        {...display} log={logPanel}
        checkDraft={session.checkDraft} findNames={findNames} advise={interactive && !limit ? session.paymentAdvice : undefined} pilot={interactive ? pilot : undefined} back={back} over={frame ? null : over} endNote={frame ? null : endNote ?? null} company={company} cursor={snapshot.read?.next} ended={!frame && ended} winner={frame ? undefined : winner}
        beats={beats} departed={departed} casts={casts} onCastsSeen={clearCasts}
        // The session, not the shown snapshot: a kept final table has no running seat to release.
        menu={[
          { kind: 'disclosure', id: 'connection', label: 'Connection', items: [
            { kind: 'text', id: 'status', label: menuNote },
            ...(session.getSnapshot().connection === 'idle' ? [] : [
              { kind: 'action', id: 'release', label: 'Release seat and clear view', onSelect: session.stop } as const,
            ]),
          ] },
          ...(concedable ? [{ kind: 'action', id: 'concede', label: 'Concede…', onSelect: () => setConceding({ from: null, refused: null }) } as const] : []),
          ...(way?.leave ? [{ kind: 'action', id: 'leave', label: 'Leave game…', onSelect: () => setLeaving({ busy: false, refused: null }) } as const] : []),
        ]} />
        {leaving && way?.leave && <LeaveDialog body={way.leave.words} busy={leaving.busy} refused={leaving.refused} onClose={() => setLeaving(null)}
          onConfirm={() => { setLeaving({ busy: true, refused: null });
            void way.leave!.go().then((refused) => setLeaving((open) => open && refused !== null ? { busy: false, refused } : null)); }} />}
        {conceding && <ConcedeDialog busy={sent === null} refused={conceding.refused} onClose={() => setConceding(null)}
          onConfirm={() => { const at = session.concedeAt();
            if (at === null) { setConceding({ from: null, refused: 'A move is on its way. Try again.' }); return; }
            setConceding({ from: snapshot.command, refused: null }); void session.concede(at); }} />}</div>
    : diagnostics
      // The operator's harness keeps the session's own terms.
      ? <><SessionStatus diagnostics snapshot={snapshot} onStop={session.stop} /><section className={styles.page}><Heading>Live table</Heading><p>{snapshot.connection === 'pending' ? 'Waiting for the first committed observation.' : 'Import a single-seat file to open your permitted view.'}</p><CommandStatus command={snapshot.command} connected={connected} onRetry={onRetry} />{emptyActions}</section></>
      : <><LiveStartingBar stops={stops} status={waiting.title.replace(/…$/, '')} busy={waiting.busy} back={back} /><section className={styles.waiting} role="status" aria-live="polite" data-busy={waiting.busy || undefined}>
          {!waiting.busy && <Heading>{waiting.title}</Heading>}
          {waiting.detail && <p>{waiting.detail}</p>}
          {waiting.httpStatus && <small>HTTP {waiting.httpStatus}</small>}
          {waiting.canRetry && emptyActions}
          {back?.playtest && <TableAction onClick={back.playtest}>Back to playtest</TableAction>}
        </section></>}</GameSurface></TableMinWidth>;
}
