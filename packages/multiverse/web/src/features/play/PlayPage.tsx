import { api, type GameServersView } from "../../api/client.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href, navigate } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { DeckArt } from "../../mtg/index.ts";
import { ButtonLink, Dot, EmptyState, ErrorNote, Loading, Page, PageHeader, Select, type SelectOption } from "../../ui/index.ts";
import { SavedGames } from "./SavedGames.tsx";
import { SelectedDeck } from "./SelectedDeck.tsx";
import styles from "./PlayPage.module.css";

const SITE = "site";
/** Every host the owner can see; offline or outdated servers say why in a few words. */
function hostOptions(view: GameServersView | null): SelectOption[] {
  if (!view) return [];
  return [
    ...(view.site_host ? [{ value: SITE, label: "This site", marker: <Dot tone="add" pulse className={styles.dot} /> }] : []),
    ...view.servers.map(server => ({
      value: server.id, label: server.name, disabled: server.status !== "online",
      marker: <Dot tone={server.status === "online" ? "add" : server.status === "update_required" ? "warn" : "neutral"} pulse={server.status === "online"} className={styles.dot} />,
      ...(server.status === "offline" ? { detail: "Offline" } : server.status === "update_required" ? { detail: "Needs update" } : {}),
    })),
  ];
}

export function PlayPage({ deckId, server }: { deckId?: number; server?: string }) {
  const decks = useQuery(() => api.listDecks(), [], "decks");
  const servers = useGameServers();
  const { session } = useSession();
  const hosts = hostOptions(servers.data);
  // The picked host, else the first that can host now. A picked server that
  // goes away stays picked and says why, rather than switching hosts unseen.
  const host = hosts.find(option => option.value === server) ?? hosts.find(option => !option.disabled) ?? hosts[0];
  const blocked = host?.disabled ? host.detail : undefined;
  return <Page width="lg" header={<PageHeader title="New game" />}>
    <div className={styles.setup}>
      <div className={styles.controls}>
        {decks.error ? <ErrorNote>{decks.error}</ErrorNote> : decks.loading ? <Loading /> : decks.data && (decks.data.length === 0
          ? <EmptyState title="Your library is empty"><ButtonLink href={href({ page: "decks" })}>Go to My decks</ButtonLink></EmptyState>
          : <div className={styles.selector}>
            <label id="your-deck-label">Your deck</label>
            <Select aria-labelledby="your-deck-label" value={deckId === undefined ? "" : String(deckId)} placeholder="Choose a deck"
              options={decks.data.map(deck => ({ value: String(deck.id), label: deck.name }))}
              onChange={value => navigate({ page: "play", deckId: Number(value), ...(server ? { server } : {}) })} />
          </div>)}
        <div className={styles.selector}>
          <label id="game-server-label">Server</label>
          {servers.error && !servers.data ? <ErrorNote>{servers.error}</ErrorNote> : !servers.data ? <Loading /> : <span className={styles.host}>
            <Select aria-labelledby="game-server-label" value={host?.value ?? ""} placeholder="No servers" disabled={!hosts.length}
              options={hosts} onChange={value => navigate({ page: "play", ...(deckId === undefined ? {} : { deckId }), server: value })} />
            {blocked && <span className={styles.blocked} role="status">{blocked}</span>}
            <ButtonLink variant="ghost" href={href({ page: "servers" })}>{hosts.length ? "Servers" : "Add server"}</ButtonLink>
          </span>}
        </div>
        <p className={styles.format}><strong>Commander</strong><span>3 automated opponents</span></p>
      </div>
      <section className={styles.deck} aria-label="Selected deck">
        {deckId !== undefined ? <SelectedDeck deckId={deckId} host={host && !host.disabled ? { server: host.value === SITE ? undefined : host.value } : null} key={deckId} /> :
          <DeckArt cards={session.backdrop ? [session.backdrop] : null} variant="feature" priority="high" />}
      </section>
      <SavedGames decks={decks.data} loading={decks.loading} />
    </div>
  </Page>;
}
