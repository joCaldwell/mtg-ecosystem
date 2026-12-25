import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { api } from "../../api/client.ts";
import { lobbies, type LobbyProblem, type LobbySeat, type LobbyView, type PublicDeck } from "../../api/lobbies.ts";
import { ApiError, errorWords } from "../../api/transport.ts";
import { useQuery } from "../../api/useQuery.ts";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useSession } from "../../app/Session.tsx";
import { href, navigate } from "../../app/routes.ts";
import { enterLobbyGame, preloadLiveGameModule } from "../../app/game-host.ts";
import { Avatar, ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, Chevron, ConfirmDialog, Dialog, Dot, ErrorLine, ErrorPanel, Icon, IconButton, Loading, Page, PageHeader, Segmented, Stack, TextField, useLocalStorage, useToast } from "../../ui/index.ts";
import styles from "./PlayPage.module.css";
import s from "./Friends.module.css";

const Picker = lazy(() => import("./DeckPicker.tsx").then(m => ({ default: m.DeckPicker })));

export function SeatLayout({ value, onChange }: { value: "gallery" | "list"; onChange(value: "gallery" | "list"): void }) {
  return <Segmented label="Seat layout" className={styles.views} value={value} onChange={onChange} options={[
    { value: "gallery", label: <><Icon name="grid" /><span>Gallery</span></> },
    { value: "list", label: <><Icon name="log" /><span>List</span></> },
  ]} />;
}

export function InviteFriends({ server, precon, disabled }: { server: string; precon?: number; disabled: boolean }) {
  const { session } = useSession();
  const { toast } = useToast();
  const [pending, setPending] = useState(false);
  const request = useRef<{ server: string; id: string } | null>(null);
  if (!session.user?.is_admin) return null;
  async function create() {
    if (request.current?.server !== server) request.current = { server, id: crypto.randomUUID() };
    setPending(true);
    try {
      const { lobby } = await lobbies.create({ server_id: server, players: 2, request_id: request.current.id });
      if (precon && !lobby.seats[lobby.you].deck) {
        try { await lobbies.update(lobby.id, "deck", { revision: lobby.revision, precon }); }
        catch { toast("Choose a precon in the lobby.", { tone: "error" }); }
      }
      navigate({ page: "play", lobby: lobby.id }, { hash: "invite" });
    } catch (e) { toast(errorWords(e), { tone: "error" }); setPending(false); }
  }
  return <Button className={s.invite} icon={<Icon name="people" />} disabled={disabled || pending} onClick={create}>
    {pending ? "Creating…" : "Invite friends"}
  </Button>;
}

function InviteDialog({ lobby, busy, notice, replace, close }: { lobby: LobbyView; busy: boolean; notice?: string; replace(): void; close(): void }) {
  const url = lobby.code && lobby.code_expires_at! > Date.now()
    ? new URL(href({ page: "join", game: true, code: lobby.code }), location.origin).href : null;
  const { toast } = useToast();
  async function copy() {
    if (!url) return;
    try { await navigator.clipboard.writeText(url); toast("Link copied."); }
    catch { toast("Select the link and copy it.", { tone: "error" }); }
  }
  return <Dialog title="Invite friends" width="md" onClose={close}>
    <Stack gap={4}>
      {notice && <span role="status">{notice}</span>}
      {url && <div className={s.link}>
        <TextField readOnly value={url} aria-label="Invite link" onFocus={e => e.currentTarget.select()} />
        <Button variant="primary" onClick={copy}>Copy link</Button>
      </div>}
      <div className={s.renew}>
        <span>{!url ? "This link has expired." : lobby.seats.every(p => p.person) ? "Both seats are taken." : "Anyone with the link can sign in and take the open seat."}</span>
        <Button variant="ghost" size="sm" disabled={busy} onClick={replace}>{url ? "Replace link" : "New link"}</Button>
      </div>
    </Stack>
  </Dialog>;
}

/** Only precons have a public name and a list that both players can inspect. */
function openDeck(seat: LobbySeat) {
  return seat.deck?.kind === "precon" ? seat.deck : null;
}

function DeckList({ deck, close, change }: { deck: Extract<PublicDeck, { kind: "precon" }>; close(): void; change?: () => void }) {
  return <Dialog title={deck.name} width="lg" onClose={close} footer={change && <Button onClick={change}>Change deck</Button>}>
    {(["commander", "card"] as const).map(role => {
      const cards = deck.cards.filter(c => c.role === role).sort((a, b) => a.name.localeCompare(b.name));
      return <section className={s.cards} key={role}>
        <h3>{role === "card" ? "Deck" : "Commander"} <span>{cards.reduce((sum, c) => sum + c.quantity, 0)}</span></h3>
        <ul>{cards.map(card => <li key={card.name}><span>{card.quantity}</span> {card.name}</li>)}</ul>
      </section>;
    })}
  </Dialog>;
}

function Seat({ seat, mine, gallery, colors, busy, choose, inspect, invite, remove }: {
  seat: LobbySeat; mine: boolean; gallery: boolean; colors?: string | null; busy: boolean;
  choose(): void; inspect(): void; invite(): void; remove?: () => void;
}) {
  const { person, deck, ready } = seat;
  const name = mine ? "You" : person?.handle ?? "Open seat";
  const art = deck?.art ?? [];
  const precon = openDeck(seat);
  const title = precon?.name ?? deck?.commanders.join(" + ") ?? (mine ? "Choose a deck" : person ? "Choosing a deck" : "Invite a friend");
  const action = !person ? invite : mine ? choose : precon ? inspect : undefined;
  const content = <>
    {gallery && (art.length ? <span className={styles.art}>{art.map(c => <img key={c.oracle_id} src={c.image_art_crop} alt="" />)}</span>
      : <span className={s.wait}>{person ? <Avatar name={person.handle} art={person.art} online={person.online} /> : <span className={s.open}><Icon name="plus" size={24} /></span>}</span>)}
    <span className={`${styles.badge} ${s.person}`}><span>{name}</span>
      {(!mine && seat.host || ready) && <span className={s.detail}>{ready && <Dot tone="add" />}
        {!mine && seat.host ? ready ? "Host, ready" : "Host" : "Ready"}
      </span>}
    </span>
    {!gallery && <span className={styles.thumb}><DeckThumbnail cards={art} className={styles.crop} /></span>}
    {colors != null && <ColorIdentity colors={colors} />}
    <span className={styles.details}>
      <strong data-long={title.length > 40 || undefined}><span>{title}</span>{mine && <Chevron />}</strong>
      {precon && <span>{precon.commanders.join(" + ")}</span>}
    </span>
    {gallery && !!art.length && <span className={styles.credit}>Art by {art.map(c => c.artist).join(" / ")}</span>}
  </>;
  return <div className={styles.place}>
    {action ? <button className={styles.seat} type="button" aria-haspopup="dialog" onClick={action}
      aria-label={mine ? deck ? "Change your deck" : "Choose your deck" : precon ? `View ${precon.name}` : "Invite a friend"}
      disabled={busy && (mine || !person)}>{content}</button> : <div className={styles.seat}>{content}</div>}
    {remove && <IconButton className={styles.lock} label={`Remove ${name}`} onClick={remove} disabled={busy}><Icon name="close" /></IconButton>}
    {mine && precon && <Button size="sm" className={styles.lock} onClick={inspect} icon={<Icon name="log" />}>View deck</Button>}
  </div>;
}

function problemText(problem: LobbyProblem, lobby: LobbyView) {
  const who = problem.seat === undefined ? "A player" : problem.seat === lobby.you ? "You" : lobby.seats[problem.seat]?.person?.handle ?? "A player";
  return ({
    changed: "The table changed. Check both decks and mark yourself ready again.",
    not_open: "The lobby is no longer open.", empty_seat: "Waiting for a friend to join.",
    no_deck: "Each player needs a deck.", not_ready: "Both players must be ready.",
    busy: who === "You" ? "Finish your open game first." : `${who} has another game open.`,
    not_allowed: `${who} can’t play right now.`, deck: who === "You" ? "Choose another deck." : `${who} needs a different deck.`,
    server_offline: "The host’s computer is offline.", update_required: "The host needs to update the server.",
    failed: "The game couldn’t start. Check the server and try again.",
  })[problem.kind];
}

export function FriendsLobby({ id }: { id: string }) {
  const { session } = useSession();
  const query = useQuery(() => lobbies.get(id, AbortSignal.timeout(15_000)).catch(e => {
    if (e instanceof ApiError && e.status === 404) return null;
    throw e;
  }), [id], "lobbies");
  const { reload } = query;
  const lobby = query.data?.lobby;
  // Back from an active game must leave the player here until they choose to return.
  const [returning, setReturning] = useState(() => location.hash === "#back");
  useEffect(() => {
    if (returning && lobby?.state === "open") {
      setReturning(false);
      navigate({ page: "play", lobby: id }, { replace: true });
    }
  }, [returning, lobby?.state, id]);
  const { player } = usePlaySetup();
  const precons = useQuery(() => api.listPrecons(DEFAULT_FORMAT.id), [], { resources: [] });
  const [view, setView] = useLocalStorage("play.view", v => v === "list" ? "list" : "gallery", String);
  const [dialog, show] = useState<"invite" | "pick" | "leave" | { list: number } | { remove: number; revision: number } | null>(() => location.hash === "#invite" ? "invite" : null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const startKey = useRef<{ revision: number; id: string } | null>(null);
  const { toast } = useToast();
  // Events report edits. Reading also renews presence and picks up disconnected servers.
  useEffect(() => {
    if (!lobby || lobby.state === "closed") return;
    if (!returning && lobby.state === "playing" && lobby.game_id) {
      enterLobbyGame(lobby, session.user?.id);
      return;
    }
    const interval = setInterval(reload, lobby.state === "starting" ? 2000 : 10_000);
    return () => clearInterval(interval);
  }, [lobby?.state, lobby?.game_id, reload, session.user?.id, returning]);
  useEffect(() => { void preloadLiveGameModule(); }, []);
  // Consume the initial invite intent once, so a reload never reopens a dismissed dialog.
  useEffect(() => {
    if (location.hash === "#invite") navigate({ page: "play", lobby: id }, { replace: true });
  }, [id]);
  const close = () => show(null);
  if (returning && lobby?.state === "playing" && lobby.game_id) return <Page width="lg" header={<PageHeader title="Game in progress" />}>
    <Button variant="primary" onClick={() => enterLobbyGame(lobby, session.user?.id)}>Return to game</Button>
    <ButtonLink variant="ghost" href={href({ page: "play" })}>Back to Play</ButtonLink>
  </Page>;
  if (query.loading || lobby?.state === "playing") return <Loading />;
  if (!lobby || lobby.state === "closed") return <Page><ErrorPanel heading="h1" title={query.error ? "Couldn't load the lobby" : "This lobby is no longer available"}
    onRetry={query.error ? reload : undefined}>{query.error ?? "Ask the host for a new invitation."}</ErrorPanel><ButtonLink href={href({ page: "play" })}>Back to Play</ButtonLink></Page>;

  const me = lobby.seats[lobby.you], friend = lobby.seats.find(p => p.seat !== lobby.you)!;
  const host = lobby.seats[0].person!.handle;
  const allReady = lobby.seats.every(p => p.person && p.deck && p.ready);
  const starting = lobby.state === "starting";
  const locked = busy || starting || !!query.error;
  const skipped = me.host && !me.deck && precons.data?.precons.find(p => `precon:${p.id}` === player && p.commanders_playable === false);
  const notice = skipped ? `${skipped.name}’s commander isn’t playable yet. Choose another precon.`
    : me.host && !me.deck && player.startsWith("deck:") ? "Games with friends use precons for now. Choose one for your seat." : undefined;
  const status = starting ? "Starting game…" : notice ? notice : !friend.person ? "1 seat open" : !me.deck ? "Choose your deck" :
    !friend.deck ? `Waiting for ${friend.person.handle} to choose a deck` : !me.ready ? "Check both decks before marking yourself ready." :
    !friend.ready ? `Waiting for ${friend.person.handle} to be ready` : me.host ? "Both players are ready." : `Waiting for ${host} to start`;
  const list = dialog && typeof dialog === "object" && "list" in dialog && openDeck(lobby.seats[dialog.list]);
  const removing = dialog && typeof dialog === "object" && "remove" in dialog && dialog.revision === lobby.revision ? lobby.seats[dialog.remove] : undefined;

  async function act(task: () => Promise<unknown>, dismiss = true) {
    if (busy) return;
    setBusy(true); setError("");
    try {
      await task();
      if (dismiss) close();
    } catch (e) {
      if (dialog) toast(errorWords(e), { tone: "error" });
      else setError(errorWords(e));
    } finally { reload(); setBusy(false); }
  }
  const { revision } = lobby;
  const choose = () => show("pick");
  const invite = () => show("invite");
  const ready = () => act(() => lobbies.update(id, "ready", { revision, ready: !me.ready }));
  const start = () => act(async () => {
    if (startKey.current?.revision !== revision) startKey.current = { revision, id: crypto.randomUUID() };
    const result = await lobbies.start({ lobby_id: id, revision, request_id: startKey.current.id });
    if ("problem" in result) {
      startKey.current = null;
      setError(problemText(result.problem, lobby));
    }
  });

  return <Page width="lg" header={<PageHeader hideTitle title="Play" />}>
    <div className={styles.setup}>
      <div className={styles.controls}><strong>{DEFAULT_FORMAT.name}</strong><span role="status" className={s.server}>
        <Dot tone={lobby.server.online ? "add" : "neutral"} pulse={lobby.server.online} />{lobby.server.name}
      </span></div>
      <div className={styles.strip}>
        <h2>{me.host ? "Your game" : `${host}’s game`}</h2><span className={styles.players}>2 players</span>
        {me.host && <Button className={styles.shuffle} icon={<Icon name="people" />} onClick={invite} disabled={locked}>Invite friends</Button>}
        <div className={!me.host ? styles.shuffle : undefined}><SeatLayout value={view} onChange={setView} /></div>
      </div>
      <div className={`${view === "gallery" ? styles.gallery : styles.list} ${s.friends}`} data-layout={view} role="group" aria-label="Game seats" data-players={lobby.seats.length}>
        {[me, friend].map(seat => <Seat key={seat.seat} seat={seat} mine={seat === me} gallery={view === "gallery"} busy={locked}
          colors={precons.data?.precons.find(p => p.id === openDeck(seat)?.precon)?.color_identity}
          choose={choose} inspect={() => show({ list: seat.seat })} invite={invite}
          remove={me.host && seat !== me && seat.person ? () => show({ remove: seat.seat, revision }) : undefined} />)}
      </div>
      <div className={s.footer}>
        <p>Both decks are open. The game runs on {me.host ? "your" : `${host}’s`} computer, whose owner can inspect every deck and hand.</p>
        {(error || query.error || lobby.problems.length > 0) && <ErrorLine>{error || query.error || problemText(lobby.problems[0], lobby)}</ErrorLine>}
        <div className={styles.bottom}>
          <span role="status">{status}</span>
          <Button variant="ghost" disabled={busy} onClick={() => show("leave")}>{me.host ? "Close lobby" : "Leave"}</Button>
          <Button variant={me.ready ? "default" : "primary"} disabled={locked || !me.deck || !friend.deck} onClick={ready} icon={<Icon name="check" />}>
            {me.ready ? "Not ready" : "Ready"}
          </Button>
          {me.host && <Button variant="primary" disabled={locked || !allReady || !lobby.server.online} onClick={start}>Start game</Button>}
        </div>
      </div>
    </div>
    {dialog === "invite" && me.host && !starting && <InviteDialog lobby={lobby} busy={busy} notice={notice} close={close}
      replace={() => act(() => lobbies.update(id, "link", {}), false)} />}
    {dialog === "pick" && !starting && <Suspense fallback={<Loading />}><Picker format={DEFAULT_FORMAT} index={0} current={`precon:${openDeck(me)?.precon ?? ""}`}
      precons={precons} decks={[]} records={[]} blocked={undefined} excluded={[]} onClose={close}
      onPick={key => act(() => lobbies.update(id, "deck", { revision, precon: Number(key.slice(7)) }))} /></Suspense>}
    {list && <DeckList deck={list} close={close} change={list === me.deck && !locked ? choose : undefined} />}
    {removing?.person && <ConfirmDialog title={`Remove ${removing.person.handle}?`} tone="danger" confirmLabel="Remove" cancelLabel="Keep player"
      busy={busy} onClose={close} onConfirm={() => act(() => lobbies.update(id, "remove", { revision, seat: removing.seat }))}>
      They won’t be able to rejoin this lobby, even with a new link.
    </ConfirmDialog>}
    {dialog === "leave" && <ConfirmDialog title={me.host ? "Close this lobby?" : "Leave this lobby?"} tone="danger"
      confirmLabel={me.host ? "Close lobby" : "Leave"} cancelLabel="Stay" busy={busy} onClose={close}
      onConfirm={() => act(async () => { await lobbies.leave(lobby); navigate({ page: "play" }, { replace: true }); }, false)}>
      {me.host ? "Everyone leaves and the invite link stops working." : "Your seat will be open for someone else."}
    </ConfirmDialog>}
  </Page>;
}
