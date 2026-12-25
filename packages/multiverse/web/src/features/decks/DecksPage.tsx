import { wrongSize } from "@mtg-ecosystem/deck-builder/formats";
import { FolderGroups, useDeckDrag } from "../../app/FolderGroups.tsx";
import { useFolders } from "../../app/Folders.tsx";
import { DeckFilters, useRosterFilters } from "./DeckFilters.tsx";
import { FirstRun } from "./FirstRun.tsx";
import { Fragment, useEffect, useState } from "react";
import { type DeckSummary } from "../../api/client.ts";
import { href, navigate } from "../../app/routes.ts";
import { CardRef, DeckCard, DeckGrid, DeckLead } from "../../mtg/index.ts";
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
import { ImportDialog } from "../import/index.tsx";
import { NewDeckDialog } from "./NewDeckDialog.tsx";
import { DeckActions, type DeckAction } from "./DeckActions.tsx";
import { DeckActionDialog } from "./DeckActionDialog.tsx";
import { VISIBILITY_ICON, VISIBILITY_LABEL } from "../../domain/visibility.ts";


function Commanders({ deck }: { deck: DeckSummary }) {
  if (deck.commanders.length === 0) return <DeckLead format={deck.format} />;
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
function RosterCard({ deck, fork, playable, onAction }: { deck: DeckSummary; fork: boolean; playable: boolean; onAction: (action: DeckAction) => void }) {
  const drag = useDeckDrag();
  return <DeckCard drag={drag(deck.id)} name={deck.name} href={href({ page: "deck", deckId: deck.id })}
    art={deck.commander_art} identity={deck.color_identity}
    commanders={<Commanders deck={deck} />} lineage={fork && deck.parent_name ? `Fork of ${deck.parent_name}` : undefined}
    actions={<DeckActions deck={deck} onAction={onAction} />}>
    <RosterFacts deck={deck} playable={playable} />
  </DeckCard>;
}

/** The roster line after the identity, shared with the phone's roster. */
export function RosterFacts({ deck, playable }: { deck: DeckSummary; playable: boolean }) {
  const { layout } = useFolders();
  return <>
    {layout.grouping !== "lifecycle" && <span data-wide>{DECK_CATEGORY_LABELS[deck.category]}</span>}
    {playable && <Text tone="add" size="sm" title="Live games admit every card in this deck">Playable now</Text>}
    {wrongSize(deck.format, deck.card_count) && <Text tone="warn" size="sm">{wrongSize(deck.format, deck.card_count)}</Text>}
    {deck.visibility !== "private" && <span data-end role="img" aria-label={VISIBILITY_LABEL[deck.visibility]} title={VISIBILITY_LABEL[deck.visibility]}><Icon name={VISIBILITY_ICON[deck.visibility]} size={14} /></span>}
  </>;
}

/** The roster, contract §9: every deck and how far along it is. */
export function DecksPage() {
  const [scrolled, setScrolled] = useState(false);
  const [importing, setImporting] = useState(location.hash === "#import");
  const { decks, edit, layout } = useFolders();
  const [creating, setCreating] = useState(location.hash === "#new");
  useEffect(() => {
    if (location.hash === "#new" || location.hash === "#import") history.replaceState(history.state, "", location.pathname + location.search);
  }, []);
  const [editing, setEditing] = useState<{ deck: DeckSummary; action: DeckAction } | null>(null);
  const { rows, shown, playable, filters, view, filtered } = useRosterFilters();

  return (
    <Page
      width="lg"
      className={`${styles.page} ${scrolled ? styles.scrolled : ""}`}
      onScroll={event => setScrolled(event.currentTarget.scrollTop > 0)}
      header={
        <PageHeader hideTitle
          title="My decks"
          meta={rows.length || layout.folders.length ? <DeckFilters {...filters} /> : undefined}
          actions={
            <Row gap={4} wrap><Button variant={rows.length ? "primary" : "default"} icon={<Icon name="plus" />} onClick={() => setCreating(true)} aria-haspopup="dialog">New deck</Button>
            <Button icon={<Icon name="import" />} onClick={() => setImporting(true)} aria-haspopup="dialog">Import deck</Button>
            <Button variant="ghost" icon={<Icon name="folder" />} onClick={() => edit({ kind: "create" })}>New folder</Button></Row>
          }
        />
      }
    >
      <div className={styles.body}>
        {decks.error && !decks.data && <ErrorPanel title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel>}
        {decks.loading && <Loading />}
        {decks.data &&
          (rows.length === 0 ? (
            <>
              {!!layout.folders.length && <FolderGroups rows={[]}>{() => null}</FolderGroups>}
              <FirstRun onCreate={() => setCreating(true)} />
            </>
          ) : shown.length ? (
            <FolderGroups rows={shown} filtered={filtered}>{members => <DeckGrid view={view}>
              {members.map(({ deck, fork }) => <RosterCard key={deck.id} deck={deck} fork={fork} playable={!!playable?.has(deck.id)} onAction={action => setEditing({ deck, action })} />)}
            </DeckGrid>}</FolderGroups>
          ) : <EmptyState icon="search" title="No decks match" />)}
      </div>
      {creating && <NewDeckDialog folder={filters.folder.active ? filters.folder.value : ""} onClose={() => setCreating(false)} />}
      {importing && <ImportDialog folder={filters.folder.active ? filters.folder.value : ""} onClose={() => setImporting(false)} />}
      {editing && <DeckActionDialog key={`${editing.deck.id}-${editing.action}`} {...editing} onClose={() => setEditing(null)} onSaved={decks.reload} />}
    </Page>
  );
}
