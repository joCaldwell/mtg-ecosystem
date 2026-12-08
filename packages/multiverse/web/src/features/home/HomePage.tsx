import { lazy, Suspense, useState } from "react";
import { api, errorWords, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useSession } from "../../app/Session.tsx";
import { href } from "../../app/routes.ts";
import { parseServerTime } from "../../domain/time.ts";
import { ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, ErrorPanel, Icon, Loading, Page, PageHeader, useToast } from "../../ui/index.ts";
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
  const actions = <>
    {hosted && <Button variant="ghost" icon={<Icon name="people" />} onClick={() => setDialog("playgroup")}>New playgroup</Button>}
    <Button variant="primary" icon={<Icon name="plus" />} onClick={() => setDialog("new")}>New deck</Button>
  </>;
  const recent = decks.data ? lastEdited(decks.data) : null;
  return <Page header={<PageHeader title="Home" actions={actions} />}>
    {decks.error ? <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel> : decks.loading || !decks.data ? <Loading />
      : !recent ? <FirstDeck first={decks.data.length === 0} onImport={() => setDialog("import")} />
      : <>
        <HomeBanner art={recent.commander_art} identity={recent.color_identity} eyebrow="Continue" title={recent.name}
          meta={<>{recent.card_count} / 100 cards{recent.pending_items > 0 && ` · ${recent.pending_items} waiting on you`}</>}>
          <div className={styles.actions}>
            <ButtonLink variant="primary" href={href({ page: "deck", deckId: recent.id })}>Open deck</ButtonLink>
            <ButtonLink variant="glass" href={href({ page: "play", deckId: recent.id })}>Start a game</ButtonLink>
          </div>
        </HomeBanner>
        <YourDecks decks={decks.data} />
      </>}
    {decks.data && <Suspense fallback={null}><RecentlyShared /></Suspense>}
    {dialog === "new" && <NewDeckDialog onClose={() => setDialog(null)} />}
    {dialog === "import" && <ImportDialog onClose={() => setDialog(null)} />}
    {dialog === "playgroup" && <Suspense fallback={null}><PlaygroupDialog onClose={() => setDialog(null)} /></Suspense>}
  </Page>;
}

/** No live decks (none yet, or all archived): the first step is choosing a commander. */
function FirstDeck({ first, onImport }: { first: boolean; onImport: () => void }) {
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
      <div className={styles.actions}><Button variant="glass" icon={<Icon name="import" />} onClick={onImport}>Import a list</Button></div>
    </div>
  </HomeBanner>;
}

function YourDecks({ decks }: { decks: readonly DeckSummary[] }) {
  const shown = [...decks].filter(deck => deck.category !== "archived")
    .sort((a, b) => parseServerTime(b.edited_at) - parseServerTime(a.edited_at)).slice(0, 6);
  return <section className={styles.library} aria-labelledby="home-decks-title">
    <div className={styles.heading}><h2 id="home-decks-title">Your decks</h2><ButtonLink variant="ghost" href={href({ page: "decks" })}>My decks</ButtonLink></div>
    <ul className={styles.decks} role="list">{shown.map(deck => <li key={deck.id}>
      <DeckThumbnail cards={deck.commander_art} className={styles.art} />
      <div className={styles.deck}>
        <a className={styles.name} href={href({ page: "deck", deckId: deck.id })}>{deck.name}</a>
        <p>{deck.commanders.length ? deck.commanders.join(" + ") : "No commander"}</p>
        <div className={styles.details}><ColorIdentity colors={deck.color_identity} /> <span>{deck.card_count} cards</span></div>
      </div>
      <ButtonLink variant="ghost" href={href({ page: "play", deckId: deck.id })} aria-label={`Play with ${deck.name}`}>Play <span aria-hidden="true">→</span></ButtonLink>
    </li>)}</ul>
  </section>;
}
