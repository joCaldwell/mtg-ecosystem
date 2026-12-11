import { GameLaunch } from "./GameLaunch.tsx";
import { api } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href } from "../../app/routes.ts";
import { ColorIdentity, DeckPlate } from "../../mtg/index.ts";
import type { ReactNode } from "react";
import { ButtonLink, ErrorPanel, Loading } from "../../ui/index.ts";
import styles from "./PlayPage.module.css";

/** A later response for another deck cannot replace the keyed selection.
 * `host` is where the game runs; null while no picked host can run one.
 * `open` is the owner's game in progress, shown in place of Start.
 * `decks` are the owner's decks the opponents may play. */
export function SelectedDeck({ deckId, decks, host, open, onConflict, onLaunching }: { deckId: number; decks: ReadonlyArray<{ id: number; name: string; revision: number }>; host: { server?: string } | null; open?: ReactNode; onConflict?(): void; onLaunching?(launching: boolean): void }) {
  const query = useQuery(() => api.getDeck(deckId), [deckId], { resources: ["deck"], deckId });
  if (query.error) return <ErrorPanel title="Couldn't load this deck" onRetry={query.reload}>{query.error}</ErrorPanel>;
  if (!query.data) return <div className={styles.lobbyArt}><Loading /></div>;
  const { state } = query.data;
  const commanders = state.cards.filter(card => card.role === "commander" && !card.maybe);
  const identity = state.deck.color_identity;
  return <>
    <div className={styles.hero}>
      <DeckPlate cards={commanders} identity={identity} priority="high" />
      <div className={styles.deckName}>
        <h2>{state.deck.name}</h2>
        <p>{commanders.length ? commanders.map(card => card.name).join(" + ") : "No commander"}</p>
        <div className={styles.deckDetails}>
          <span className={styles.metadata}><ColorIdentity colors={identity} /> <span>{state.computed.card_count} cards</span></span>
          <ButtonLink variant="ghost" href={href({ page: "deck", deckId })}>Edit deck</ButtonLink>
        </div>
      </div>
    </div>
    {open || (host && <GameLaunch key={`${state.deck.revision}:${host.server ?? ""}`} deckId={deckId} revision={state.deck.revision} decks={decks} server={host.server} onConflict={onConflict} onLaunching={onLaunching} />)}
  </>;
}
