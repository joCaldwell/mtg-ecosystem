import { lazy, Suspense, useState, type ReactNode } from "react";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useSession } from "../../app/Session.tsx";
import { href } from "../../app/routes.ts";
import { ago, parseServerTime } from "../../domain/time.ts";
import { DeckCard, DeckGrid } from "../../mtg/index.ts";
import { Button, ButtonLink, ErrorPanel, Icon, Loading, Page, Text, useToast } from "../../ui/index.ts";
import { CommanderSearch, freeDeckName, NewDeckDialog, startDeck } from "../decks/index.ts";
import { ImportDialog } from "../import/index.ts";
import { HomeBanner } from "./HomeBanner.tsx";
import styles from "./HomePage.module.css";

const PlaygroupDialog = lazy(() => import("../playgroups/index.ts").then(m => ({ default: m.PlaygroupDialog })));
const RecentlyShared = lazy(() => import("../browse/index.ts").then(m => ({ default: m.RecentlyShared })));

/** The deck to pick up again: the newest edit among live decks. */
function lastEdited(decks: readonly DeckSummary[]): DeckSummary | null {
  const live = decks.filter(deck => deck.category !== "archived");
  return live.reduce<DeckSummary | null>((best, deck) => !best || parseServerTime(deck.edited_at) > parseServerTime(best.edited_at) ? deck : best, null);
}

export function HomePage() {
  const decks = useQuery(() => api.listDecks(), [], "decks");
  const [dialog, setDialog] = useState<"new" | "import" | "playgroup" | null>(null);
  // Playgroups are for people with accounts; one local user has no one to invite.
  const hosted = useSession().session.mode === "hosted";
  const create = <>
    <Button onClick={() => setDialog("new")}>New deck</Button>
    {hosted && <Button variant="ghost" onClick={() => setDialog("playgroup")}>New playgroup</Button>}
  </>;
  const recent = decks.data ? lastEdited(decks.data) : null;
  return <Page>
    {/* The page's title; the hero names a deck, not the page. */}
    {recent && <h1 className="visually-hidden">Home</h1>}
    {decks.error ? <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel> : decks.loading || !decks.data ? <Loading />
      : !recent ? <FirstDeck first={decks.data.length === 0} onImport={() => setDialog("import")} create={create} />
      : <>
        <HomeBanner art={recent.commander_art} identity={recent.color_identity} title={recent.name} heading="h2"
          meta={<>Edited {ago(recent.edited_at)}{recent.card_count !== 100 && <>, {recent.card_count} of 100 cards</>}</>}>
          <div className={styles.actions}>
            <ButtonLink variant="primary" href={href({ page: "deck", deckId: recent.id })}>Open deck</ButtonLink>
            <ButtonLink href={href({ page: "play", deckId: recent.id })}>Start a game</ButtonLink>
            <span className={styles.gap} />
            {create}
          </div>
        </HomeBanner>
        <YourDecks decks={decks.data} skip={recent.id} />
      </>}
    {decks.data && <Suspense fallback={null}><RecentlyShared /></Suspense>}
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

/** Up to six other live decks, newest edit first: whole rows in two or three columns. */
function YourDecks({ decks, skip }: { decks: readonly DeckSummary[]; skip: number }) {
  const live = [...decks].filter(deck => deck.category !== "archived" && deck.id !== skip)
    .sort((a, b) => parseServerTime(b.edited_at) - parseServerTime(a.edited_at));
  const shown = live.slice(0, 6);
  if (!shown.length) return null;
  return <section className={styles.section} aria-labelledby="home-decks-title">
    <div className={styles.heading}><h2 id="home-decks-title">Your decks</h2><a href={href({ page: "decks" })}>All {decks.length} decks</a></div>
    <DeckGrid>{shown.map(deck => <DeckCard key={deck.id} name={deck.name} href={href({ page: "deck", deckId: deck.id })}
      art={deck.commander_art} identity={deck.color_identity}
      commanders={deck.commanders.length ? deck.commanders.join(" + ") : <Text tone="faint">No commander yet</Text>}>
      {deck.card_count !== 100 && <span>{deck.card_count} of 100</span>}
      <span data-end data-wide>{ago(deck.edited_at)}</span>
    </DeckCard>)}</DeckGrid>
  </section>;
}
