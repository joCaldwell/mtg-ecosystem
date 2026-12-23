import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useFolders } from "../../app/Folders.tsx";
import { useInbox } from "../../app/Inbox.tsx";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { useLive } from "../../api/live.tsx";
import { useQuery } from "../../api/useQuery.ts";
import { useSession } from "../../app/Session.tsx";
import { waitingDeckChanges } from "../../domain/changeReview.ts";
import { bracketLabel } from "../../domain/power.ts";
import { wholePrice } from "../../domain/price.ts";
import { parseServerTime } from "../../domain/time.ts";
import { Button, ErrorPanel, Icon, Loading, Page, useToast } from "../../ui/index.ts";
import { HomeBanner } from "./HomeBanner.tsx";
import { HomeShowcase } from "./HomeShowcase.tsx";
import { RecentlyShared } from "./RecentlyShared.tsx";
import styles from "./HomePage.module.css";

const CommanderSearch = lazy(() => import("../decks/index.ts").then(m => ({ default: m.CommanderSearch })));
const NewDeckDialog = lazy(() => import("../decks/index.ts").then(m => ({ default: m.NewDeckDialog })));
const ImportDialog = lazy(() => import("../import/index.ts").then(m => ({ default: m.ImportDialog })));

type HomeDialog = "new" | "import";

export function HomePage() {
  const { decks } = useFolders();
  const [dialog, setDialog] = useState<HomeDialog | null>(null);
  const live = decks.data?.filter(deck => deck.category !== "archived")
    .sort((a, b) => parseServerTime(b.edited_at) - parseServerTime(a.edited_at)).slice(0, 4);
  const onImport = () => setDialog("import");
  const onNew = () => setDialog("new");
  return <Page width="full">
    {decks.error ? <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel> : decks.loading || !decks.data ? <Loading />
      : live?.length ? <MyDecks decks={live} onNew={onNew} onImport={onImport} />
      : <FirstDeck first={decks.data.length === 0} onImport={onImport} onNew={onNew} />}
    {decks.data && <RecentlyShared />}
    {dialog === "new" && <Suspense fallback={null}><NewDeckDialog onClose={() => setDialog(null)} /></Suspense>}
    {dialog === "import" && <Suspense fallback={null}><ImportDialog onClose={() => setDialog(null)} /></Suspense>}
  </Page>;
}

/** No live decks (none yet, or all archived): the first step is choosing a commander. */
function FirstDeck({ first, onImport, onNew }: { first: boolean; onImport: () => void; onNew: () => void }) {
  const { session } = useSession();
  const { toast } = useToast();
  const [busy, setBusy] = useState(false);
  return <HomeBanner art={session.backdrop ? [session.backdrop] : null} title={first ? "Start your first deck" : "Start a deck"}>
    <div className={styles.start}>
      <Suspense fallback={null}>
        <CommanderSearch disabled={busy} onPick={function start(card) {
          setBusy(true);
          void import("../decks/index.ts")
            .then(({ freeDeckName, startDeck }) => freeDeckName(card.name).then(name => startDeck(name, card.oracle_id)))
            .catch(e => {
              toast(`Couldn't start this deck. ${errorWords(e)}`, { tone: "error", action: { label: "Try again", onAction: () => start(card) } });
              setBusy(false);
            });
        }} />
      </Suspense>
      <div className={styles.actions}><Button icon={<Icon name="import" />} onClick={onImport}>Import a list</Button><Button variant="primary" onClick={onNew}>New deck</Button></div>
    </div>
  </HomeBanner>;
}

function MyDecks({ decks, onNew, onImport }: {
  decks: DeckSummary[];
  onNew: () => void;
  onImport: () => void;
}) {
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const { decks: roster, folderOf } = useFolders();
  const { deckWaiting } = useInbox();
  const selected = decks.find(deck => deck.id === selectedId) ?? decks[0];
  const deckId = selected.id;
  // Server-backed DeckSummary already carries cost and power_mapping; only
  // older browser-saved guest decks without summary cost fall back to getDeck.
  const hasSummaryStats = selected.cost !== undefined;
  // Refresh the roster when a deck-only event (e.g. assess_deck_power) updates
  // the showcase deck without also invalidating the broader "decks" resource.
  const deckLive = useLive({ resources: ["deck"], deckId });
  const decksLive = useLive("decks");
  const prevLive = useRef({ deckLive, decksLive, deckId });
  useEffect(() => {
    const prev = prevLive.current;
    prevLive.current = { deckLive, decksLive, deckId };
    if (hasSummaryStats && prev.deckId === deckId && deckLive !== prev.deckLive && decksLive === prev.decksLive) {
      roster.reload();
    }
  }, [hasSummaryStats, deckId, deckLive, decksLive, roster.reload]);
  const { data } = useQuery(
    () => hasSummaryStats ? Promise.resolve(null) : api.getDeck(deckId),
    [deckId, hasSummaryStats],
    { resources: ["deck"], deckId },
  );
  const state = !hasSummaryStats && data?.state.deck.id === deckId ? data.state : null;
  const assessment = state?.power.assessment;
  const powerMapping = hasSummaryStats ? selected.power_mapping : (assessment && !assessment.stale ? assessment.mapping : null);
  const cost = hasSummaryStats ? selected.cost : state?.computed.cost;
  const waiting = hasSummaryStats ? (deckWaiting?.get(deckId) ?? 0) : (state ? waitingDeckChanges(state).length : 0);
  return <HomeShowcase folder={folderOf(selected.id)?.name} decks={decks} selected={selected} onSelect={setSelectedId}
    onNew={onNew} onImport={onImport}
    waiting={waiting}
    stats={{
      cards: selected.card_count,
      power: powerMapping?.bracket != null ? bracketLabel(powerMapping) : "—",
      price: cost?.as_of ? wholePrice(cost.cents, cost.currency) : "—",
    }} />;
}
