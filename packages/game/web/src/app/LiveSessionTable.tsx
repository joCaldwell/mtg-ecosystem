import { useEffect, useMemo, useState, type ReactNode } from 'react';
import type { ReadSession, ReadSnapshot } from '../session/controller.ts';
import { livePlayModel, printedSources, publicZoneImages, type CardImages } from '../presentation/live-play.ts';
import { SessionStatus } from '../features/table/SessionStatus.tsx';
import { GameSurface } from '@multiverse/game-ui';
import { LivePlayTable } from '../features/live/LivePlayTable.tsx';
import type { LiveDecisionDraft } from '../session/live-decision.ts';
import { CommandStatus } from '../features/opening/CommandStatus.tsx';
import { loadStops, saveStops } from '../session/effects/priority-stops.ts';
import { loadEffectMarks, loadEffectsPanel, saveEffectMarks, saveEffectsPanel } from '../session/effects/table-display.ts';
import { observeCoins, type CoinFeed } from '../presentation/coin-feed.ts';
import styles from './LiveSessionTable.module.css';

/** Shared standalone/product composition. Host owns routing; one session owns
 * all authorization, reads, discovery, journal and command effects. */
export function LiveSessionTable({ session, snapshot, headingLevel = 1, emptyActions, diagnostics = false, interactive = true, images = publicZoneImages, account }: {
  readonly session: ReadSession<File>; readonly snapshot: ReadSnapshot;
  readonly headingLevel?: 1 | 2; readonly emptyActions?: ReactNode; readonly diagnostics?: boolean;
  readonly interactive?: boolean;
  /** Where card images come from: the product's own origin, or public zones only. */
  readonly images?: CardImages;
  /** The product account whose phase stops, Effects panel and effect marks
   * choices are kept; without one, every stop holds, the panel starts open
   * and marks start off, and changes last for this page only. */
  readonly account?: string;
}) {
  const Heading = headingLevel === 1 ? 'h1' : 'h2';
  const currentContext = session.commandContext();
  const observation = snapshot.read?.state.status === 'available' ? snapshot.read.state.observation : null;
  const request = observation?.decision ?? null;
  const coinPrompt = observation && request?.player === observation.view.viewer ? request.token : null;
  const [coinFeed, setCoinFeed] = useState<CoinFeed | null>(null);
  const coinScope = snapshot.read && observation ? JSON.stringify([snapshot.read.match_id, observation.view.viewer]) : null;
  useEffect(() => {
    setCoinFeed((feed) => coinScope && observation
      ? observeCoins(feed, coinScope, observation.view.random_outcomes ?? [], coinPrompt)
      : feed?.queue.length ? { ...feed, queue: [] } : feed);
  }, [observation, coinScope, coinPrompt]);
  const coin = coinFeed?.scope === coinScope ? coinFeed.queue[0] : undefined;
  function dismissCoin(id: number) {
    setCoinFeed((feed) => feed?.queue[0]?.outcome.id === id ? { ...feed, queue: feed.queue.slice(1) } : feed);
  }
  const [captured, setCaptured] = useState<LiveDecisionDraft | null>(null);
  const [stops, setStops] = useState(() => loadStops(account));
  const [effectsOpen] = useState(() => loadEffectsPanel(account));
  const [effectMarks, setEffectMarks] = useState(() => loadEffectMarks(account));
  // Capture on draft creation, including build/catalog/schema and incarnation.
  // Never reconstruct context in a completion callback. Keep the disabled draft
  // across transient reads; identity changes reset DecisionPanel synchronously.
  let draft = captured;
  if (!snapshot.binding && captured) { draft = null; setCaptured(null); }
  else if (currentContext && request && JSON.stringify(currentContext) !== JSON.stringify(captured?.context)) {
    draft = { context: currentContext, request, explanation: observation?.decision_context ?? null }; setCaptured(draft);
  }
  const openingEnabled = interactive && currentContext !== null && JSON.stringify(currentContext) === JSON.stringify(draft?.context);
  const model = useMemo(() => snapshot.read ? livePlayModel(snapshot.read, snapshot.metadata, images) : null, [snapshot.read, snapshot.metadata, images]);
  const printed = useMemo(() => printedSources(snapshot.metadata, images), [snapshot.metadata, images]);
  const coinSources = useMemo(() => coin ? printedSources(snapshot.metadata, images, 'battlefield') : undefined,
    [coin, snapshot.metadata, images]);
  const command = <CommandStatus command={snapshot.command} connected={interactive && snapshot.connection === 'ready'} onRetry={() => { if (interactive) void session.retryCommand(); }} />;
  return <GameSurface className={styles.liveSurface}><SessionStatus diagnostics={diagnostics} snapshot={snapshot} onStop={session.stop} />{model && observation
    ? <div className={styles.table}><LivePlayTable model={model} view={observation.view} draft={draft} request={request} enabled={openingEnabled}
        status={command} command={snapshot.command} printed={printed}
        coin={coin} coinSources={coinSources} onCoinDone={dismissCoin} onIntent={intent => { void session.submitIntent(intent); }}
        stops={stops} onStopsChange={(next) => { setStops(next); saveStops(account, next); }}
        effectsOpen={effectsOpen} onEffectsOpenChange={(open) => saveEffectsPanel(account, open)}
        effectMarks={effectMarks} onEffectMarksChange={(on) => { setEffectMarks(on); saveEffectMarks(account, on); }}
        advise={interactive ? session.paymentAdvice : undefined} /></div>
    : <section className={styles.page}><Heading>Live table</Heading><p>{snapshot.connection === 'pending' ? 'Waiting for the first committed observation.' : 'Import a single-seat file to open your permitted view.'}</p>{command}{emptyActions}</section>}</GameSurface>;
}
