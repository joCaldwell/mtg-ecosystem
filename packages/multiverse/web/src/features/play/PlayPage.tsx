import { useFolders } from "../../app/Folders.tsx";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useEffect, useMemo, useState } from "react";
import { type GameServersView } from "../../api/client.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { href, navigate } from "../../app/routes.ts";
import { cancelDeckImagePrefetch, prefetchDeckImages } from "../../app/deck-image-cache.ts";
import { gameBrowserHost, preloadLiveGameModule } from "../../app/game-host.ts";
import { DeckArt, DeckThumbnail } from "../../mtg/index.ts";
import { ButtonLink, Dot, EmptyState, ErrorLine, Loading, Page, PageHeader, Icon, Segmented, Select, useLocalStorage, type SelectOption } from "../../ui/index.ts";
import { OpenGame, openGame } from "./GameLaunch.tsx";
import { SavedGames } from "./SavedGames.tsx";
import { Lobby } from "./Lobby.tsx";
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
  const { decks } = useFolders();
  const servers = useGameServers();
  const games = gameBrowserHost.useSavedGames();
  const display = useMemo(() => decks.data && new Map(decks.data.map(deck => [deck.id, {
    name: deck.name, thumbnail: <DeckThumbnail cards={deck.commander_art} className={styles.savedArt} />,
  }] as const)), [decks.data]);
  // Keep setup accessible while an open game blocks launching another.
  const open = games.data ? openGame(games.data.games) : undefined;
  const [launching, setLaunching] = useState<string | null>(null);
  const { fallback, setFallback } = usePlaySetup();
  const listed = hostOptions(servers.data);
  // Without `?server=`, the first host that can run a game becomes the stable
  // default; later polls never move it to another host.
  const usable = listed.find(option => !option.disabled)?.value;
  useEffect(() => { if (server === undefined && fallback === undefined && usable) setFallback(usable); }, [server, fallback, usable, setFallback]);
  // A launch in flight stays on its host whatever the poll says next.
  const picked = launching ?? server ?? fallback ?? usable ?? listed[0]?.value;
  // A picked host that is gone stays picked and says so; nothing switches hosts unseen.
  const hosts = picked && servers.data && !listed.some(option => option.value === picked)
    ? [...listed, { value: picked, label: picked === SITE ? "This site" : "Removed server", disabled: true, detail: "Unavailable", marker: <Dot tone="neutral" className={styles.dot} /> }]
    : listed;
  const host = hosts.find(option => option.value === picked);
  const blocked = host?.disabled ? host.detail : undefined;
  const runOn = host && (!host.disabled || launching === host.value) ? { server: host.value === SITE ? undefined : host.value } : null;
  const [view, setView] = useLocalStorage("play.view", value => value === "list" ? "list" : "gallery", String);
  const pickedDeck = !open && deckId !== undefined ? decks.data?.find(deck => deck.id === deckId) : undefined;
  const openDeck = open ? decks.data?.find(deck => deck.id === open.deck.deck_id) : undefined;
  const prefetchDeckId = open ? (openDeck?.revision === open.deck.revision ? openDeck.id : undefined) : deckId;
  const prefetchRevision = open ? openDeck?.revision : pickedDeck?.revision;
  useEffect(() => () => cancelDeckImagePrefetch(), []);
  // Warm the picked deck's (or unchanged open game's) card images in document
  // memory (commander high priority, main deck low priority) as soon as the
  // deck id is known, overlapping with `/play` setup so the opening hand paints
  // with zero image fetch delay.
  useEffect(() => {
    if (prefetchDeckId === undefined || (decks.data && !open && !pickedDeck)) {
      cancelDeckImagePrefetch();
      return;
    }
    prefetchDeckImages(prefetchDeckId, prefetchRevision);
  }, [prefetchDeckId, prefetchRevision, decks.data !== undefined, !!open]);
  // Preload the lazy live-table chunk while the start screen is idle.
  useEffect(() => {
    if (decks.loading || servers.loading) return;
    const w = window as Window & {
      requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number;
      cancelIdleCallback?: (id: number) => void;
    };
    if (typeof w.requestIdleCallback === "function") {
      const id = w.requestIdleCallback(() => { void preloadLiveGameModule(); }, { timeout: 500 });
      return () => w.cancelIdleCallback?.(id);
    }
    const timer = setTimeout(() => { void preloadLiveGameModule(); }, 150);
    return () => clearTimeout(timer);
  }, [decks.loading, servers.loading]);
  return <Page width="lg" header={<PageHeader hideTitle title="New game" />}>
    <div className={styles.setup}>
      {open && <DeckArt variant="game" cards={openDeck?.commander_art} priority="high" named>
        <OpenGame game={open} deckName={decks.loading ? undefined : openDeck?.name ?? null} onChanged={games.reload} />
      </DeckArt>}
      <div className={styles.controls}>
        <strong>{open ? "Next game" : "Commander"}</strong>
        {servers.error && !servers.data ? <ErrorLine action={{ label: "Try again", onAction: servers.reload }}>Couldn't load your servers.</ErrorLine> : !servers.data ? <Loading /> : <>
          {hosts.length > 0 && <Select aria-label="Server" fitLabel value={host?.value ?? ""} disabled={launching !== null}
            options={hosts} onChange={value => navigate({ page: "play", ...(deckId === undefined ? {} : { deckId }), server: value })} />}
          {blocked && <span role="status">{blocked}</span>}
          <ButtonLink variant="ghost" href={href({ page: "servers", deckId, server })} aria-label={hosts.length ? "Manage servers" : "Add server"} title="Manage servers">
            <Icon name="settings" />{!hosts.length && "Add server"}
          </ButtonLink>
        </>}
        <Segmented label="Seat layout" className={styles.views} value={view} onChange={setView} options={[
          { value: "gallery", label: <><Icon name="grid" /> Gallery</> }, { value: "list", label: <><Icon name="log" /> List</> },
        ]} />
      </div>
      {decks.error && !decks.data ? <ErrorLine action={{ label: "Try again", onAction: decks.reload }}>Couldn't load your decks.</ErrorLine> : decks.loading ? <Loading /> : decks.data && (decks.data.length === 0
        ? <EmptyState icon="decks" title={deckId ? "Deck unavailable" : "You have no decks to play yet"} action={<ButtonLink variant="primary" href={href({ page: "decks" })}>Start a deck</ButtonLink>} />
        : <>
          <span className={styles.summary}>{open ? "Commander with 3 automated opponents" : "You and 3 automated opponents"}</span>
          <Lobby deckId={deckId} decks={decks.data} gallery={view === "gallery"} host={games.loading ? null : runOn}
            gameOpen={!!open} onConflict={games.reload}
            onLaunching={on => {
              if (on) void preloadLiveGameModule();
              setLaunching(on && host ? host.value : null);
            }}
            onDeck={id => navigate({ page: "play", deckId: id, ...(server ? { server } : {}) })} />
        </>)}
      <SavedGames query={games} decks={display} loading={decks.loading} />
    </div>
  </Page>;
}
