import { findFormat, FORMATS, wrongSize } from "@mtg-ecosystem/deck-builder/formats";
import { useFolders } from "../../app/Folders.tsx";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useEffect, useMemo, useState } from "react";
import { api, ApiError, type GameServersView } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useGameServers } from "../../api/useGameServers.ts";
import { type PlaySelection, href, navigate } from "../../app/routes.ts";
import { cancelDeckImagePrefetch, prefetchDeckImages } from "../../app/deck-image-cache.ts";
import { continueMatch, gameBrowserHost, useMatchToContinue, preloadLiveGameModule } from "../../app/game-host.ts";
import { deckRecords } from "../../domain/gameHistory.ts";
import { DeckArt } from "../../mtg/index.ts";
import { Button, ButtonLink, IconButton, Dot, ErrorLine, Loading, Page, PageHeader, Icon, Select, type SelectOption } from "../../ui/index.ts";
import { OpenGame, OpenMatch, openGame } from "./GameLaunch.tsx";
import { SavedGames } from "./SavedGames.tsx";
import { Recap, RenameGame } from "./Recap.tsx";
import { ImportDialog } from "../import/index.tsx";
import { Sideboarding } from "./Sideboarding.tsx";
import { FriendsLobby } from "./FriendsLobby.tsx";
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

export function PlayPage({ lobby, recap, noReplay, ...selection }: PlaySelection & { lobby?: string; recap?: string; noReplay?: boolean }) {
  return lobby ? <FriendsLobby key={lobby} id={lobby} /> : <Setup {...selection} recap={recap} noReplay={noReplay} />;
}

function Setup({ deckId: requested, precon: requestedPrecon, format: requestedFormat, server, recap, noReplay }: PlaySelection & { recap?: string; noReplay?: boolean }) {
  const { player, setPlayer, fallback, setFallback, format, setFormat } = usePlaySetup();
  const { decks: all } = useFolders();
  const decks = useMemo(() => ({ ...all, data: all.data?.filter(d => d.format === format.id) }), [all, format]);
  // A link to a deck plays that deck's format; a precon plays in several, so its link says which.
  const linked = requested === undefined ? findFormat(requestedFormat)?.id : all.data?.find(d => d.id === requested)?.format;
  const switching = linked !== undefined && linked !== format.id;
  useEffect(() => { if (switching) setFormat(linked); }, [requested, requestedPrecon, linked, switching]);
  const servers = useGameServers();
  const games = gameBrowserHost.useSavedGames();
  // Keep setup accessible while an open game blocks launching another.
  const open = games.data ? openGame(games.data.games) : undefined;
  // A match stands open between its games, and before the first while its player chooses who starts.
  const openMatch = useQuery(api.openMatch, [games.data], { resources: [] });
  const match = open ? undefined : openMatch.data?.match ?? undefined, waiting = match?.next ? { ...match, next: match.next } : undefined;
  // Whoever leaves the table as a game ends is here before the site has saved its result.
  useEffect(() => {
    if (!open) return;
    const timer = setInterval(() => {
      if (!document.hidden) void api.getGame(open.id).then(
        ({ game }) => { if (game.state !== open.state || !openGame([game])) games.reload(); },
        error => { if (error instanceof ApiError && error.status === 404) games.reload(); });
    }, 3_000);
    return () => clearInterval(timer);
  }, [open?.id, open?.state, games.reload]);
  // Another tab may have begun one since; starting a game here would close it unseen.
  useEffect(() => {
    window.addEventListener("focus", openMatch.reload);
    return () => window.removeEventListener("focus", openMatch.reload);
  }, [openMatch.reload]);
  const continuing = useMatchToContinue();
  const [launching, setLaunching] = useState<string | null>(null);
  const listed = hostOptions(servers.data);
  // Keep a listed host even when offline. Replace a removed default only
  // once the server list offers a usable host.
  const remembered = listed.find(option => option.value === fallback)?.value;
  const usable = listed.find(option => !option.disabled)?.value;
  useEffect(() => {
    if (server) setFallback(server);
    else if (!remembered && usable) setFallback(usable);
  }, [server, remembered, usable, setFallback]);
  // A launch in flight stays on its host whatever the poll says next.
  const picked = launching ?? server ?? remembered ?? usable ?? listed[0]?.value;
  // Explicit links and launches never silently switch to another host.
  const hosts = picked && servers.data && !listed.some(option => option.value === picked)
    ? [...listed, { value: picked, label: picked === SITE ? "This site" : "Removed server", disabled: true, detail: "Unavailable", marker: <Dot tone="neutral" className={styles.dot} /> }]
    : listed;
  const host = hosts.find(option => option.value === picked);
  const blocked = host?.disabled ? host.detail : undefined;
  const runOn = host && (!host.disabled || launching === host.value) ? { server: host.value === SITE ? undefined : host.value } : null;
  const [renaming, setRenaming] = useState(false);
  const [importing, setImporting] = useState(false);
  const listedDecks = useQuery(api.playableDecks, [], "decks");
  const playable = useMemo(() => listedDecks.data && new Set(listedDecks.data.deck_ids), [listedDecks.data]);
  const dealt = useQuery(async () => ({ format: format.id, ...await api.listPrecons(format.id) }), [format.id], { resources: [] });
  // The last format's precons are no answer for this one.
  const precons = useMemo(() => dealt.data && dealt.data.format !== format.id ? { ...dealt, data: null, loading: !dealt.error } : dealt, [dealt.data, dealt.error, dealt.loading, format.id]);
  // A precon link this format doesn't have chooses nothing.
  const dealtHere = switching ? undefined : precons.data?.precons.some(p => p.id === requestedPrecon);
  const explicit = requestedPrecon ? dealtHere === false ? undefined : `precon:${requestedPrecon}` : requested ? `deck:${requested}` : undefined;
  const playerKey = explicit ?? player;
  const deckId = playerKey.startsWith("deck:") ? Number(playerKey.slice(5)) : undefined;
  const precon = playerKey.startsWith("precon:") ? Number(playerKey.slice(7)) : undefined;
  const history = useQuery(() => games.data ? api.gameHistory() : Promise.resolve({ games: [] }), [games.data, openMatch.data?.match?.id ?? null], { resources: [] });
  const records = useMemo(() => deckRecords(history.data?.games ?? []), [history.data]);
  // An explicit link wins. Never discard a saved choice while its catalog is pending.
  useEffect(() => {
    if (switching) return;
    // Save a linked choice only once it is known to be this format's.
    if (explicit) { if (requested ? all.data?.some(d => d.id === requested) : dealtHere) setPlayer(explicit); return; }
    if (listedDecks.loading || !decks.data) return;
    if (precon && (!precons.data || precons.data.precons.some(p => p.id === precon && p.commanders_playable !== false))) return;
    if (deckId && decks.data.some(d => d.id === deckId) && (!playable || playable.has(deckId))) return;
    const recent = decks.data.filter(d => d.category !== "archived").sort((a, b) => (b.edited_at ?? "").localeCompare(a.edited_at ?? ""));
    const suggested = recent.find(d => playable?.has(d.id)) ?? recent.find(d => !wrongSize(d.format, d.card_count)) ?? recent[0] ?? decks.data[0];
    setPlayer(suggested ? `deck:${suggested.id}` : "");
  }, [explicit, dealtHere, all.data, switching, format, deckId, precon, listedDecks.loading, decks.data, playable, precons.data, setPlayer]);
  const selectDeck = (selection: { deckId: number } | { precon: number }) => navigate({ page: "play", ...selection, ...("precon" in selection && { format: format.id }), server });
  const pickedDeck = !open && deckId !== undefined ? decks.data?.find(deck => deck.id === deckId) : undefined;
  const owned = open && "deck_id" in open.deck ? open.deck : undefined;
  const openDeck = owned && all.data?.find(deck => deck.id === owned.deck_id);
  const openPrecon = open ? "precon" in open.deck ? open.deck.precon : undefined : precon;
  const prefetchDeckId = openPrecon ? `precon:${openPrecon}` as const : open ? (openDeck && openDeck.revision === owned?.revision ? openDeck.id : undefined) : deckId;
  const prefetchRevision = open ? openDeck?.revision : pickedDeck?.revision;
  useEffect(() => () => cancelDeckImagePrefetch(), []);
  // Warm the picked deck's (or unchanged open game's) card images in document
  // memory (commander high priority, main deck low priority) as soon as the
  // deck id is known, overlapping with `/play` setup so the opening hand paints
  // with zero image fetch delay.
  useEffect(() => {
    if (prefetchDeckId === undefined || (decks.data && !open && !pickedDeck && !openPrecon)) {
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
      {open && <DeckArt variant="game" cards={openDeck?.commander_art ?? open.seats[open.viewer]?.art} priority="high" named>
        <OpenGame game={open} deckName={"precon" in open.deck ? open.deck.name : decks.loading ? undefined : openDeck?.name ?? null} onChanged={games.reload}
          rename={open.owner && !open.practice && <IconButton label="Rename game" onClick={() => setRenaming(true)}><Icon name="pencil" /></IconButton>} />
      </DeckArt>}
      {waiting && <DeckArt variant="game" cards={waiting.seats[0]?.art} priority="high" named>
        <OpenMatch match={waiting} deckName={waiting.seats[0]?.deck_name ?? undefined} onContinue={() => continueMatch(waiting.id)} onChanged={openMatch.reload} />
      </DeckArt>}
      {!open && openMatch.error && <ErrorLine action={{ label: "Try again", onAction: openMatch.reload }}>Couldn't check for an open match.</ErrorLine>}
      {continuing && <Sideboarding key={continuing} matchId={continuing} back="Back to Play" onClose={() => { continueMatch(null); games.reload(); }} />}
      <div className={styles.controls}>
        {(open || waiting) && <strong>Next game</strong>}
        <Select aria-label="Format" fitLabel value={format.id} disabled={launching !== null} options={FORMATS.map(({ id, name }) => ({ value: id, label: name }))}
          onChange={id => { if (requested || requestedPrecon) navigate({ page: "play", server }); setFormat(id); }} />
        {servers.error && !servers.data ? <ErrorLine action={{ label: "Try again", onAction: servers.reload }}>Couldn't load your servers.</ErrorLine> : !servers.data ? <Loading /> : <>
          {hosts.length > 0 && <Select aria-label="Server" fitLabel value={host?.value ?? ""} disabled={launching !== null}
            options={hosts} onChange={value => navigate({ page: "play", deckId, precon, format: precon ? format.id : undefined, server: value })} />}
          {blocked && <span role="status">{blocked}</span>}
          <ButtonLink variant="ghost" href={href({ page: "servers", deckId, precon, format: precon ? format.id : undefined, server })} aria-label={hosts.length ? "Manage servers" : "Add server"} title="Manage servers">
            <Icon name="settings" />{!hosts.length && "Add server"}
          </ButtonLink>
        </>}
        <div className={styles.deckActions}>
          {deckId && decks.data?.some(d => d.id === deckId) && <ButtonLink variant="ghost" aria-label="Edit deck" title="Edit deck"
            href={href({ page: "deck", deckId })}><Icon name="pencil" /><span>Edit deck</span></ButtonLink>}
          <Button title="Import deck" icon={<Icon name="import" />} disabled={!!launching} onClick={() => setImporting(true)} aria-label="Import deck"><span>Import deck</span></Button>
        </div>
      </div>
      {decks.error && !decks.data ? <ErrorLine action={{ label: "Try again", onAction: decks.reload }}>Couldn't load your decks.</ErrorLine> : decks.loading || switching ? <Loading /> : decks.data &&
        <Lobby key={format.id} playerKey={playerKey} precons={precons} decks={decks.data} playable={listedDecks.loading ? undefined : playable} blocked={listedDecks.data?.blocked} records={records} host={games.loading || openMatch.loading || openMatch.error ? null : runOn}
          gameOpen={open ? "game" : waiting ? "match" : undefined} onConflict={games.reload}
          onLaunching={on => {
            if (on) void preloadLiveGameModule();
            setLaunching(on && host ? host.value : null);
          }}
          onDeck={deck => selectDeck("revision" in deck ? { deckId: deck.id } : { precon: deck.id })} onImport={() => setImporting(true)} />}
      <SavedGames query={games} history={history} records={records} onRecap={id => navigate({ page: "play", deckId: requested, precon: requestedPrecon, format: requestedFormat, server, recap: id })} />
      {recap && <Recap key={recap} gameId={recap} noReplay={noReplay} onClose={() => navigate({ page: "play", deckId: requested, precon: requestedPrecon, format: requestedFormat, server }, { replace: true })} onRename={history.reload} />}
      {open && renaming && <RenameGame item={open} onSave={games.reload} onClose={() => setRenaming(false)} />}
      {importing && <ImportDialog format={format.id} onClose={() => setImporting(false)} onCreated={id => { decks.reload(); selectDeck({ deckId: id }); }} />}
    </div>
  </Page>;
}
