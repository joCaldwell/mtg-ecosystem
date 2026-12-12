import { useFolders } from "../../app/Folders.tsx";
import { lazy, Suspense, useState, type ReactNode } from "react";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useSession } from "../../app/Session.tsx";
import { waitingDeckChanges } from "../../domain/changeReview.ts";
import { bracketLabel } from "../../domain/power.ts";
import { wholePrice } from "../../domain/price.ts";
import { parseServerTime } from "../../domain/time.ts";
import { Button, ErrorPanel, Icon, Loading, Page, useToast } from "../../ui/index.ts";
import { CommanderSearch, freeDeckName, NewDeckDialog, startDeck } from "../decks/index.ts";
import { ImportDialog } from "../import/index.ts";
import { HomeBanner } from "./HomeBanner.tsx";
import { HomeShowcase } from "./HomeShowcase.tsx";
import { RecentlyShared } from "./RecentlyShared.tsx";
import styles from "./HomePage.module.css";

const PlaygroupDialog = lazy(() => import("../playgroups/index.ts").then(m => ({ default: m.PlaygroupDialog })));

type HomeDialog = "new" | "import" | "playgroup";

export function HomePage() {
  const { decks } = useFolders();
  const [dialog, setDialog] = useState<HomeDialog | null>(null);
  const live = decks.data?.filter(deck => deck.category !== "archived")
    .sort((a, b) => parseServerTime(b.edited_at) - parseServerTime(a.edited_at)).slice(0, 4);
  const hosted = useSession().session.mode === "hosted";
  const onImport = () => setDialog("import");
  const onNew = () => setDialog("new");
  const onPlaygroup = hosted ? () => setDialog("playgroup") : undefined;
  return <Page width="full">
    {decks.error ? <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel> : decks.loading || !decks.data ? <Loading />
      : live?.length ? <MyDecks decks={live} onNew={onNew} onImport={onImport} onPlaygroup={onPlaygroup} />
      : <FirstDeck first={decks.data.length === 0} onImport={onImport} create={<>
        <Button variant="primary" onClick={onNew}>New deck</Button>
        {onPlaygroup && <Button variant="ghost" onClick={onPlaygroup}>New playgroup</Button>}
      </>} />}
    {decks.data && <RecentlyShared />}
    {dialog === "new" && <NewDeckDialog onClose={() => setDialog(null)} />}
    {dialog === "import" && <ImportDialog onClose={() => setDialog(null)} />}
    {dialog === "playgroup" && <Suspense fallback={null}><PlaygroupDialog onClose={() => setDialog(null)} /></Suspense>}
  </Page>;
}

/** No live decks (none yet, or all archived): the first step is choosing a commander. */
function FirstDeck({ first, onImport, create }: { first: boolean; onImport: () => void; create: ReactNode }) {
  const { session } = useSession();
  const { toast } = useToast();
  const [busy, setBusy] = useState(false);
  return <HomeBanner art={session.backdrop ? [session.backdrop] : null} title={first ? "Start your first deck" : "Start a deck"}>
    <div className={styles.start}>
      <CommanderSearch disabled={busy} onPick={function start(card) {
        setBusy(true);
        void freeDeckName(card.name).then(name => startDeck(name, card.oracle_id)).catch(e => {
          toast(`Couldn't start this deck. ${errorWords(e)}`, { tone: "error", action: { label: "Try again", onAction: () => start(card) } });
          setBusy(false);
        });
      }} />
      <div className={styles.actions}><Button icon={<Icon name="import" />} onClick={onImport}>Import a list</Button>{create}</div>
    </div>
  </HomeBanner>;
}

function MyDecks({ decks, onNew, onImport, onPlaygroup }: {
  decks: DeckSummary[];
  onNew: () => void;
  onImport: () => void;
  onPlaygroup?: () => void;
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
    onNew={onNew} onImport={onImport} onPlaygroup={onPlaygroup}
    waiting={state ? waitingDeckChanges(state).length : 0}
    stats={{
      cards: selected.card_count,
      power: assessment && !assessment.stale && assessment.mapping.bracket != null ? bracketLabel(assessment.mapping) : "—",
      price: cost?.as_of ? wholePrice(cost.cents, cost.currency) : "—",
    }} />;
}
