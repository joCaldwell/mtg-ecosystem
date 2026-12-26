import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { usePreferences } from "../../../app/Preferences.tsx";
import { Loading } from "../../../ui/index.ts";
import { useDeckState } from "../DeckStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import type { deckEdits } from "../../../domain/inbox.ts";
import { EditCount } from "../../../app/Inbox.tsx";
import { PANEL_VIEWS, panelViewLabel } from "../panelViews.ts";
import { BriefPanel } from "./BriefPanel.tsx";
import { CardPanel } from "./CardPanel.tsx";
import { PanelBack } from "./PanelBack.tsx";
import styles from "./DeckPanel.module.css";

const ChangeReview = lazy(() => import("./ChangeReview.tsx").then(m => ({ default: m.ChangeReview })));
const ChecksPanel = lazy(() => import("./ChecksPanel.tsx").then(m => ({ default: m.ChecksPanel })));
const HistoryPanel = lazy(() => import("./HistoryPanel.tsx").then(m => ({ default: m.HistoryPanel })));
const MemoriesPanel = lazy(() => import("./MemoriesPanel.tsx").then(m => ({ default: m.MemoriesPanel })));
const PowerPanel = lazy(() => import("./PowerPanel.tsx").then(m => ({ default: m.PowerPanel })));
const StatsPanel = lazy(() => import("./StatsPanel.tsx").then(m => ({ default: m.StatsPanel })));
const TokenPanel = lazy(() => import("./TokenPanel.tsx").then(m => ({ default: m.TokenPanel })));

function visibleOrigin(origin: HTMLElement | null, panel: HTMLElement | null) {
  const sheet = panel?.closest("dialog[open]");
  return origin?.isConnected && origin.getClientRects().length && !origin.closest("[hidden], [inert]") &&
    (!sheet || sheet.contains(origin)) ? origin : null;
}

export function DeckPanel({ edits }: { edits: ReturnType<typeof deckEdits> }) {
  const ui = useDeckUi();
  const state = useDeckState();
  // Tabs appear once they have something to say (DESIGN.md, Deck panel): checks,
  // power and history once the deck holds more than its commander, memories
  // once an agent is connected or they hold something. The open tab stays.
  const { hasAgent, hasMemories } = usePreferences();
  const filled = state.cards.some(card => card.role !== "commander");
  // Brackets are a commander deck's (formats.json), so the tab goes with its format.
  const power = !!formatOf(state.deck.format).commanders || edits.power.length > 0;
  useEffect(() => { if (!power && ui.tab === "power") ui.setTab("brief"); }, [power, ui.tab]);
  const shown = PANEL_VIEWS.filter(({ id }) => {
    if (id === "power" && !power || state.deck.id < 0 && (id === "power" || id === "memories")) return false;
    if (id === "power" && edits.power.length) return true;
    if (id === ui.tab) return true;
    if (id === "checks" || id === "power" || id === "history") return filled;
    return id !== "memories" || hasAgent || hasMemories;
  });
  const showTabs = !ui.openCard && !ui.reviewing;
  const showReview = !ui.openCard && ui.reviewing;
  const [briefVisited, setBriefVisited] = useState(ui.tab === "brief");
  const [reviewVisited, setReviewVisited] = useState(ui.reviewing);
  const panel = useRef<HTMLElement>(null);
  const navigation = useRef<HTMLElement>(null);
  const links = useRef(new Map<string, HTMLButtonElement>());
  const back = useRef<HTMLButtonElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [reviewHeader, setReviewHeader] = useState<HTMLDivElement | null>(null);
  const reviewBody = useRef<HTMLDivElement>(null);
  const cardBody = useRef<HTMLDivElement>(null);
  const deckScroll = useRef(0);
  const reviewScroll = useRef(0);
  const previous = useRef({ tab: ui.tab, card: null as string | null, reviewing: false });
  const openId = ui.openCard?.oracleId ?? null;
  useEffect(() => { if (ui.tab === "brief") setBriefVisited(true); }, [ui.tab]);
  useEffect(() => { if (ui.reviewing) setReviewVisited(true); }, [ui.reviewing]);
  useLayoutEffect(() => {
    const strip = navigation.current;
    const current = links.current.get(ui.tab);
    if (!strip || !current) return;
    const reveal = () => {
      const visible = strip.getBoundingClientRect();
      const selected = current.getBoundingClientRect();
      if (selected.left < visible.left) strip.scrollLeft += selected.left - visible.left;
      else if (selected.right > visible.right) strip.scrollLeft += selected.right - visible.right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(strip);
    return () => observer.disconnect();
  }, [ui.tab, showTabs]);
  useLayoutEffect(() => {
    const before = previous.current;
    const active = document.activeElement;
    const focusInPanel = active === document.body || panel.current?.contains(active);
    if (ui.tab !== before.tab) deckScroll.current = 0;
    if (showTabs && body.current) body.current.scrollTop = deckScroll.current;
    if (showReview && reviewBody.current) reviewBody.current.scrollTop = reviewScroll.current;

    if (openId && openId !== before.card) {
      if (cardBody.current) cardBody.current.scrollTop = 0;
      if (focusInPanel || (!before.card && panel.current?.contains(ui.cardOrigin.current))) back.current?.focus({ preventScroll: true });
    } else if (showReview && !before.reviewing) {
      back.current?.focus({ preventScroll: true });
    } else if (focusInPanel && (before.card || (before.reviewing && showTabs))) {
      const origin = before.reviewing && showTabs ? ui.reviewOrigin : ui.cardOrigin;
      (visibleOrigin(origin.current, panel.current) ?? (showReview ? back.current : links.current.get(ui.tab)))?.focus({ preventScroll: true });
    }
    previous.current = { tab: ui.tab, card: openId, reviewing: ui.reviewing };
  }, [ui.tab, ui.reviewing, openId, showTabs, showReview, ui.cardOrigin, ui.reviewOrigin]);

  return <aside ref={panel} className={styles.panel} aria-label="Deck panel" data-deck-panel onKeyDown={event => {
    if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
    if (event.key === "Escape" && (ui.openCard || ui.reviewing) && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      if (ui.openCard) ui.openCardPanel(null);
      else ui.closeReview();
    }
  }}>
    {showTabs && <div className={styles.navigation}>
      <nav ref={navigation} className={styles.links} aria-label="Deck panel views">
        {shown.map(item => <button key={item.id} type="button" ref={node => { if (node) links.current.set(item.id, node); else links.current.delete(item.id); }} aria-current={ui.tab === item.id ? "true" : undefined} onClick={() => ui.setTab(item.id)}>
          {item.label}{(item.id === "brief" || item.id === "power") && <EditCount count={edits[item.id].length} />}
        </button>)}
      </nav>
    </div>}
    <div ref={body} className={styles.body} role="region" aria-label={panelViewLabel(ui.tab)} tabIndex={0} hidden={!showTabs} inert={!showTabs} data-panel-body={showTabs || undefined} onScroll={event => { if (showTabs) deckScroll.current = event.currentTarget.scrollTop; }}>
      {(briefVisited || ui.tab === "brief") && <div className={styles.retained} hidden={ui.tab !== "brief"} inert={ui.tab !== "brief"}><BriefPanel edits={edits.brief} /></div>}
      {ui.tab !== "brief" && <Suspense fallback={<Loading />}>
        {ui.tab === "power" ? <PowerPanel edits={edits.power} />
          : ui.tab === "stats" ? <StatsPanel />
          : ui.tab === "checks" ? <ChecksPanel checks={state.checks} />
          : ui.tab === "memories" ? <MemoriesPanel />
          : <HistoryPanel />}
      </Suspense>}
    </div>
    {showReview && <div className={styles.reviewHeader}>
      <PanelBack backRef={back} fromReview />
      <div ref={setReviewHeader} className={styles.reviewActions} />
    </div>}
    {(reviewVisited || ui.reviewing) && <div ref={reviewBody} className={styles.body} role="region" aria-label="Review changes" tabIndex={0}
      hidden={!showReview} inert={!showReview} data-panel-body={showReview || undefined} data-reviewing
      onScroll={event => { if (showReview) reviewScroll.current = event.currentTarget.scrollTop; }}>
      <Suspense fallback={<Loading />}><ChangeReview heading="h2" header={reviewHeader} /></Suspense>
    </div>}
    {ui.openCard && (ui.openCard.token
      ? <Suspense fallback={<Loading />}><TokenPanel key={ui.openCard.oracleId} token={ui.openCard} backRef={back} bodyRef={cardBody} /></Suspense>
      : <CardPanel key={ui.openCard.oracleId} card={ui.openCard} backRef={back} bodyRef={cardBody} />)}
  </aside>;
}
