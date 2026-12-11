import { Fragment } from "react";
import { DeckFilters, RosterFacts, useRosterFilters } from "../decks/index.ts";
import { useSession } from "../../app/Session.tsx";
import { useVoice } from "../../app/Preferences.tsx";
// The deck list on a phone: one tappable row per deck, with what is waiting.

import { api, type DeckSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href, navigate, useScrollRestore } from "../../app/routes.ts";
import { CardRef, DeckArt, DeckCard, DeckGrid } from "../../mtg/index.ts";
import { EmptyState, ErrorPanel, Loading, Text } from "../../ui/index.ts";
import styles from "./PhoneDecks.module.css";

function PhoneDeckRow({ deck, fork, playable }: { deck: DeckSummary; fork: boolean; playable: boolean }) {
  const route = { page: "deck" as const, deckId: deck.id };
  return <DeckCard name={deck.name} href={href(route)} art={deck.commander_art} identity={deck.color_identity}
    commanders={deck.commanders.length ? deck.commanders.map((name, i) => <Fragment key={name}>
      {i > 0 && " + "}<CardRef name={name} onOpen={() => navigate(route)} />
    </Fragment>) : <Text tone="faint">No commander yet</Text>}
    lineage={fork && deck.parent_name ? `Fork of ${deck.parent_name}` : undefined}>
    <RosterFacts deck={deck} playable={playable} />
  </DeckCard>;
}

export function PhoneDecks() {
  const voice = useVoice();
  const { session } = useSession();
  const decks = useQuery(() => api.listDecks(), [], "decks");
  const { shown, playable, filters, view } = useRosterFilters(decks.data);
  useScrollRestore(decks.data !== null);
  if (decks.error && !decks.data) return <div className={styles.page}><ErrorPanel heading="h1" title="Couldn't load your decks" onRetry={decks.reload}>{decks.error}</ErrorPanel></div>;
  if (!decks.data) return <Loading />;
  if (!decks.data.length)
    return <div className={styles.page}><h1 className="visually-hidden">My decks</h1><DeckArt cards={session.backdrop ? [session.backdrop] : null} variant="backdrop" priority="auto"><div className={styles.empty}><h2>No decks yet</h2><Text as="p" tone="muted" size="sm">{voice("Create or import your first deck on a larger screen, then read it here.", "Ask your agent to build one, or create one on a larger screen.")}</Text></div></DeckArt></div>;
  return (
    <div className={styles.page}>
      <h1 className="visually-hidden">My decks</h1>
      <DeckFilters {...filters} />
      {shown.length ? <DeckGrid view={view}>
        {shown.map(({ deck, fork }) => <PhoneDeckRow key={deck.id} deck={deck} fork={fork} playable={!!playable?.has(deck.id)} />)}
      </DeckGrid> : <EmptyState icon="search" title="No decks match" />}
    </div>
  );
}
