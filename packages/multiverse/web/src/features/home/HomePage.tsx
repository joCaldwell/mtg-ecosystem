import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { lazy, Suspense, useState } from "react";
import { useFolders } from "../../app/Folders.tsx";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useSession } from "../../app/Session.tsx";
import { waitingDeckChanges } from "../../domain/changeReview.ts";
import { bracketLabel } from "../../domain/power.ts";
import { wholePrice } from "../../domain/price.ts";
import { parseServerTime } from "../../domain/time.ts";
import { Button, ErrorPanel, Icon, Loading, Page, useToast } from "../../ui/index.ts";
import { ImportDialog } from "../import/index.tsx";
import { HomeBanner } from "./HomeBanner.tsx";
import { HomeShowcase } from "./HomeShowcase.tsx";
import { RecentlyShared } from "./RecentlyShared.tsx";
import styles from "./HomePage.module.css";

const CommanderSearch = lazy(() => import("../decks/index.ts").then(m => ({ default: m.CommanderSearch })));
const NewDeckDialog = lazy(() => import("../decks/index.ts").then(m => ({ default: m.NewDeckDialog })));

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
    {dialog === "import" && <ImportDialog onClose={() => setDialog(null)} />}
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
            .then(({ freeDeckName, startDeck }) => freeDeckName(card.name).then(name => startDeck(name, DEFAULT_FORMAT.id, card.oracle_id)))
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
  const { folderOf } = useFolders();
  const selected = decks.find(deck => deck.id === selectedId) ?? decks[0];
  const deckId = selected.id;
  const { data } = useQuery(() => api.getDeck(deckId), [deckId], { resources: ["deck"], deckId });
  // useQuery retains the last response while the next deck loads.
  const state = data?.state.deck.id === deckId ? data.state : null;
  const assessment = state?.power.assessment;
  const cost = state?.computed.cost;
  return <HomeShowcase folder={folderOf(selected.id)?.name} decks={decks} selected={selected} onSelect={setSelectedId}
    onNew={onNew} onImport={onImport}
    waiting={state ? waitingDeckChanges(state).length : 0}
    stats={{
      cards: selected.card_count,
      power: assessment && !assessment.stale && assessment.mapping.bracket != null ? bracketLabel(assessment.mapping) : "—",
      price: cost?.as_of ? wholePrice(cost.cents, cost.currency) : "—",
    }} />;
}
