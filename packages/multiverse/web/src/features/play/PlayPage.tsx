import { useEffect, useMemo, useState } from "react";
import { api, type GameServersView } from "../../api/client.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { useQuery } from "../../api/useQuery.ts";
import { href, navigate } from "../../app/routes.ts";
import { gameBrowserHost } from "../../app/game-host.ts";
import { useSession } from "../../app/Session.tsx";
import { DeckArt, DeckThumbnail } from "../../mtg/index.ts";
import { ButtonLink, Dot, EmptyState, ErrorLine, Loading, Page, PageHeader, Select, type SelectOption } from "../../ui/index.ts";
import { OpenGame, openGame } from "./GameLaunch.tsx";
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
  const games = gameBrowserHost.useSavedGames();
  const { session } = useSession();
  const display = useMemo(() => decks.data && new Map(decks.data.map(deck => [deck.id, {
    name: deck.name, thumbnail: <DeckThumbnail cards={deck.commander_art} className={styles.savedArt} />,
  }] as const)), [decks.data]);
  // A new game cannot start while one is open: show that game instead of Start.
  const open = games.data ? openGame(games.data.games) : undefined;
  const openCard = open && <OpenGame game={open} deck={display ? display.get(open.deck.deck_id) ?? null : undefined} onChanged={games.reload} />;
  const [launching, setLaunching] = useState<string | null>(null);
  const [fallback, setFallback] = useState<string>();
  const listed = hostOptions(servers.data);
  // Without `?server=`, the first host that can run a game becomes the stable
  // default; later polls never move it to another host.
  const usable = listed.find(option => !option.disabled)?.value;
  useEffect(() => { if (server === undefined && fallback === undefined && usable) setFallback(usable); }, [server, fallback, usable]);
  // A launch in flight stays on its host whatever the poll says next.
  const picked = launching ?? server ?? fallback ?? usable ?? listed[0]?.value;
  // A picked host that is gone stays picked and says so; nothing switches hosts unseen.
  const hosts = picked && servers.data && !listed.some(option => option.value === picked)
    ? [...listed, { value: picked, label: picked === SITE ? "This site" : "Removed server", disabled: true, detail: "Unavailable", marker: <Dot tone="neutral" className={styles.dot} /> }]
    : listed;
  const host = hosts.find(option => option.value === picked);
  const blocked = host?.disabled ? host.detail : undefined;
  const runOn = host && (!host.disabled || launching === host.value) ? { server: host.value === SITE ? undefined : host.value } : null;
  return <Page width="lg" header={<PageHeader title="New game" />}>
    <div className={styles.setup}>
      <div className={styles.controls}>
        {decks.error ? <ErrorLine action={{ label: "Try again", onAction: decks.reload }}>Couldn't load your decks.</ErrorLine> : decks.loading ? <Loading /> : decks.data && (decks.data.length === 0
          ? <EmptyState icon="decks" title="You have no decks to play yet" action={<ButtonLink variant="primary" href={href({ page: "decks" })}>Start a deck</ButtonLink>} />
          : <div className={styles.selector}>
            <label id="your-deck-label">Your deck</label>
            <Select aria-labelledby="your-deck-label" value={deckId === undefined ? "" : String(deckId)} placeholder="Choose a deck" disabled={launching !== null}
              options={decks.data.map(deck => ({ value: String(deck.id), label: deck.name }))}
              onChange={value => navigate({ page: "play", deckId: Number(value), ...(server ? { server } : {}) })} />
          </div>)}
        <div className={styles.selector}>
          <label id="game-server-label">Server</label>
          {servers.error && !servers.data ? <ErrorLine action={{ label: "Try again", onAction: servers.reload }}>Couldn't load your servers.</ErrorLine> : !servers.data ? <Loading /> : <span className={styles.host}>
            <Select aria-labelledby="game-server-label" value={host?.value ?? ""} placeholder="No servers" disabled={!hosts.length || launching !== null}
              options={hosts} onChange={value => navigate({ page: "play", ...(deckId === undefined ? {} : { deckId }), server: value })} />
            {blocked && <span className={styles.blocked} role="status">{blocked}</span>}
            <ButtonLink variant="ghost" href={href({ page: "servers" })}>{hosts.length ? "Servers" : "Add server"}</ButtonLink>
          </span>}
        </div>
        <p className={styles.format}><strong>Commander</strong><span>3 automated opponents</span></p>
      </div>
      <section className={styles.deck} aria-label="Selected deck">
        {deckId !== undefined ? <SelectedDeck deckId={deckId} host={runOn} open={openCard} onConflict={games.reload} onLaunching={on => setLaunching(on && host ? host.value : null)} key={deckId} /> :
          <><DeckArt cards={session.backdrop ? [session.backdrop] : null} variant="feature" priority="high" />{openCard}</>}
      </section>
      <SavedGames query={games} decks={display} loading={decks.loading} />
    </div>
  </Page>;
}
