import { DeckFilters } from "./DeckFilters.tsx";
import { FirstRun } from "./FirstRun.tsx";
import { familyOrder } from "../../domain/familyOrder.ts";
import { Fragment, useState } from "react";
import { api, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href, navigate } from "../../app/routes.ts";
import { CardRef, DeckCard, DeckGrid } from "../../mtg/index.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import {
  Button,
  ErrorPanel,
  EmptyState,
  Icon,
  Loading,
  Page,
  PageHeader,
  Row,
  Text,
} from "../../ui/index.ts";
import styles from "./DecksPage.module.css";
import { ImportDialog } from "../import/index.ts";
import { NewDeckDialog } from "./NewDeckDialog.tsx";
import { DeckActions, type DeckAction } from "./DeckActions.tsx";
import { DeckActionDialog } from "./DeckActionDialog.tsx";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../../domain/visibility.ts";


function Commanders({ deck }: { deck: DeckSummary }) {
  if (deck.commanders.length === 0) return <Text tone="faint">none yet</Text>;
  // A card name inside a row would swallow the click; send it to the deck instead.
  const open = () => navigate({ page: "deck", deckId: deck.id });
  return (
    <>
      {deck.commanders.map((name, i) => (
        <Fragment key={name}>
          {i > 0 && <Text tone="faint"> + </Text>}
          <CardRef name={name} onOpen={open} />
        </Fragment>
      ))}
    </>
  );
}

/** One deck on the roster: its lifecycle, an unfinished count, and who can
 * see it. What agents left waiting lives in the Inbox and the deck itself. */
function RosterCard({ deck, fork, onAction }: { deck: DeckSummary; fork: boolean; onAction: (action: DeckAction) => void }) {
  return <DeckCard name={deck.name} href={href({ page: "deck", deckId: deck.id })}
    art={deck.commander_art} identity={deck.color_identity}
    commanders={<Commanders deck={deck} />} lineage={fork && deck.parent_name ? `Fork of ${deck.parent_name}` : undefined}
    actions={<DeckActions deck={deck} onAction={onAction} />}>
    <RosterFacts deck={deck} />
  </DeckCard>;
}

/** The roster line after the identity, shared with the phone's roster. */
export function RosterFacts({ deck }: { deck: DeckSummary }) {
  return <>
    <span data-wide>{DECK_CATEGORY_LABELS[deck.category]}</span>
    {deck.card_count !== 100 && <Text tone="warn" size="sm">{deck.card_count} of 100</Text>}
    {deck.visibility !== "private" && <span data-end role="img" aria-label={VISIBILITY_LABEL[deck.visibility]} title={VISIBILITY_LABEL[deck.visibility]}><Icon name={VISIBILITY_ICON[deck.visibility]} size={14} /></span>}
  </>;
}

/** The roster, contract §9: every deck, how far along it is, and what is waiting on the owner. */
export function DecksPage() {
  const [scrolled, setScrolled] = useState(false);
  const [importing, setImporting] = useState(false);
  const decks = useQuery(() => api.listDecks(), [], "decks");
  const [creating, setCreating] = useState(false);
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState("all");
  const [editing, setEditing] = useState<{ deck: DeckSummary; action: DeckAction } | null>(null);
  const rows = familyOrder(decks.data ?? []);
  const query = search.trim().toLocaleLowerCase();
  const shown = rows.filter(({ deck }) => (category === "all" || deck.category === category)
    && (!query || [deck.name, ...deck.commanders].some(name => name.toLocaleLowerCase().includes(query))));

  return (
    <Page
      width="lg"
      className={`${styles.page} ${scrolled ? styles.scrolled : ""}`}
      onScroll={event => setScrolled(event.currentTarget.scrollTop > 0)}
      header={
        <PageHeader
          title="My decks"
          actions={
            <Row gap={4} wrap><Button onClick={() => setCreating(true)} aria-haspopup="dialog">New deck</Button>
            <Button onClick={() => setImporting(true)} aria-haspopup="dialog">Import deck</Button></Row>
          }
        />
      }
    >
      <div className={styles.body}>
        {decks.error && !decks.data && <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel>}
        {decks.loading && <Loading />}
        {decks.data &&
          (rows.length === 0 ? (
            <FirstRun onCreate={() => setCreating(true)} />
          ) : (
            <div className={styles.collection}>
              <DeckFilters search={search} category={category} shown={shown.length} total={rows.length}
                onSearch={setSearch} onCategory={setCategory} />
              {shown.length ? <DeckGrid>
                {shown.map(({ deck, fork }) => <RosterCard key={deck.id} deck={deck} fork={fork} onAction={action => setEditing({ deck, action })} />)}
              </DeckGrid> : <EmptyState icon="search" title="No decks match" />}
            </div>
          ))}
      </div>
      {creating && <NewDeckDialog onClose={() => setCreating(false)} />}
      {importing && <ImportDialog onClose={() => setImporting(false)} />}
      {editing && <DeckActionDialog key={`${editing.deck.id}-${editing.action}`} {...editing} onClose={() => setEditing(null)} onSaved={decks.reload} />}
    </Page>
  );
}
