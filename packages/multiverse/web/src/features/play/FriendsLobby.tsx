import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { api, type PreconSummary } from "../../api/client.ts";
import { lobbies, type LobbyDeckPick, type LobbyProblem, type LobbySeat, type LobbyView, type PublicDeck } from "../../api/lobbies.ts";
import { ApiError, errorWords } from "../../api/transport.ts";
import { useQuery } from "../../api/useQuery.ts";
import { playerCounts, randomDeck, type MatchDeck } from "../../domain/lineup.ts";
import { useFolders } from "../../app/Folders.tsx";
import { ImportDialog } from "../import/index.tsx";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useSession } from "../../app/Session.tsx";
import { href, navigate } from "../../app/routes.ts";
import { enterLobbyGame, preloadLiveGameModule } from "../../app/game-host.ts";
import { Avatar, ColorIdentity, DeckThumbnail, ManaSymbol } from "../../mtg/index.ts";
import { Button, ButtonLink, Chevron, ConfirmDialog, Dialog, Dot, ErrorLine, ErrorPanel, Icon, IconButton, Loading, Page, PageHeader, Segmented, Stack, TextField, useLocalStorage, useToast } from "../../ui/index.ts";
import { seatNames } from "./GameLaunch.tsx";
import styles from "./PlayPage.module.css";
import s from "./Friends.module.css";

const Picker = lazy(() => import("./DeckPicker.tsx").then(m => ({ default: m.DeckPicker })));

export function SeatLayout({ label = "Seat layout", value, onChange }: { label?: string; value: "gallery" | "list"; onChange(value: "gallery" | "list"): void }) {
  return <Segmented label={label} className={styles.views} value={value} onChange={onChange} options={[
    { value: "gallery", label: <><Icon name="grid" /><span>Gallery</span></> },
    { value: "list", label: <><Icon name="log" /><span>List</span></> },
  ]} />;
}

/** Preserve existing bot choices. Deal a playable precon into each new or unfilled seat. */
function botChoices(first: number, choices: (MatchDeck | undefined)[], pool: PreconSummary[], used: number[]) {
  const taken = new Set([...used, ...choices.flatMap(d => d && !("revision" in d) ? [d.id] : [])]);
  const playable = pool.filter(d => d.commanders_playable);
  return choices.map((choice, index): LobbyDeckPick & { seat: number } => {
    const seat = first + index;
    if (choice && "revision" in choice) return { seat, deck_id: choice.id, deck_revision: choice.revision };
    const deck = choice ?? randomDeck(playable.filter(d => !taken.has(d.id))) ?? randomDeck(playable);
    if (!deck) throw new Error("No playable precons available for the new seats. Try again when the deck list has loaded.");
    taken.add(deck.id);
    return { seat, precon: deck.id };
  });
}

/** The saved revision shown in the picker, never a later edit. */
function choiceOf(deck: MatchDeck): LobbyDeckPick {
  return "revision" in deck ? { deck_id: deck.id, deck_revision: deck.revision } : { precon: deck.id };
}

export function InviteFriends({ server, player, bots, precons, disabled }: {
  server: string; player?: MatchDeck; bots: (MatchDeck | undefined)[]; precons: PreconSummary[]; disabled: boolean;
}) {
  const { session } = useSession();
  const { toast } = useToast();
  const [pending, setPending] = useState(false);
  const request = useRef<{ key: string; body: Parameters<typeof lobbies.create>[0] } | null>(null);
  if (!session.user?.is_admin) return null;
  async function create() {
    setPending(true);
    try {
      // Compare seats before dealing so a lost reply retries the same random decks and request ID.
      const key = JSON.stringify([server, player && choiceOf(player), bots.map(d => d && choiceOf(d))]);
      if (request.current?.key !== key) {
        request.current = { key, body: { server_id: server, players: bots.length + 1, request_id: crypto.randomUUID(),
          bots: botChoices(1, bots, precons, player && !("revision" in player) ? [player.id] : []) } };
      }
      const { lobby } = await lobbies.create(request.current.body);
      if (player && !lobby.mine && lobby.state === "open") {
        try { await lobbies.update(lobby.id, "deck", choiceOf(player)); }
        catch { toast("Choose your deck in the lobby.", { tone: "error" }); }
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
        <span>{!url ? "This link has expired." : lobby.seats.every(p => p.person) ? "Every seat is taken." : "Anyone with the link can sign in and take a bot’s seat."}</span>
        <Button variant="ghost" size="sm" disabled={busy} onClick={replace}>{url ? "Replace link" : "New link"}</Button>
      </div>
    </Stack>
  </Dialog>;
}

/** Only precons have a public name and a list that both players can inspect. */
function openDeck(seat?: LobbySeat) {
  return seat?.deck?.kind === "precon" ? seat.deck : null;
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

/** A lobby's seats by their names at the table: an open seat has the name of the bot that can fill it. */
function lobbySeatNames(seats: readonly LobbySeat[]) {
  return seatNames({ seats: seats.map(s => ({ seat: s.seat, handle: s.person?.handle ?? null })) });
}

function Seat({ seat, label, mine, ownName, gallery, colors, busy, choose, inspect, remove }: {
  seat: LobbySeat; label?: string | null; mine: boolean; ownName?: string; gallery: boolean; colors?: string | null; busy: boolean;
  choose?: () => void; inspect(): void; remove?: () => void;
}) {
  const { person, deck, ready } = seat;
  const name = mine ? "You" : person || seat.bot ? label : "Open seat";
  const art = deck?.art ?? [];
  const precon = openDeck(seat);
  const title = ownName || precon?.name || deck?.commanders.join(" + ") || (mine ? "Choose a deck" : person ? "Choosing a deck" : choose ? "Choose a bot deck" : "Waiting for the host");
  const action = choose ?? (precon ? inspect : undefined);
  const content = <>
    {gallery && (art.length ? <span className={styles.art}>{art.map(c => <img key={c.oracle_id} src={c.image_art_crop} alt="" />)}</span>
      : <span className={s.wait}>{person ? <Avatar name={person.handle} art={person.art} online={person.online} /> : <span className={s.open}><Icon name="plus" size={24} /></span>}</span>)}
    <span className={`${styles.badge} ${s.person}`}><span className={s.who}>{seat.bot && <Icon name="bot" />}{name}</span>
      {person && (!mine && (seat.host || person.at_recap) || ready) && <span className={s.detail}>{ready && <Dot tone="add" />}
        {!mine && person.at_recap && !ready ? "At the recap" : !mine && seat.host ? ready ? "Host, ready" : "Host" : "Ready"}
      </span>}
    </span>
    {!gallery && <span className={styles.thumb}><DeckThumbnail cards={art} className={styles.crop} /></span>}
    {colors != null && <ColorIdentity colors={colors} />}
    <span className={styles.details}>
      <strong data-long={title.length > 40 || undefined}><span>{title}</span>{choose && <Chevron />}</strong>
      {seat.works === false ? <span>{choose ? "Choose a different deck" : "Deck can’t be played yet"}</span>
        : (precon || ownName) && <span>{deck?.commanders.join(" + ")}</span>}
      {!!seat.replacements && <span>{seat.replacements === 1 ? "1 basic land" : `${seat.replacements} basic lands`} for this game</span>}
    </span>
    {gallery && !!art.length && <span className={styles.credit}>Art by {art.map(c => c.artist).join(" / ")}</span>}
  </>;
  return <div className={styles.place}>
    {action ? <button className={styles.seat} type="button" aria-haspopup="dialog" onClick={action}
      aria-label={mine ? deck ? "Change your deck" : "Choose your deck" : choose ? `Choose ${label}’s deck` : `View ${precon?.name}`}
      disabled={busy && (mine || !person)}>{content}</button> : <div className={styles.seat}>{content}</div>}
    {remove && <IconButton className={styles.lock} label={`Remove ${name}`} onClick={remove} disabled={busy}><Icon name="close" /></IconButton>}
    {choose && precon && <Button size="sm" aria-label={mine ? "View deck" : `View ${name}’s deck`} className={`${styles.lock} ${s.viewDeck}`} title="View deck" onClick={inspect} icon={<Icon name="log" />}><span>View deck</span></Button>}
  </div>;
}

function problemText(problem: LobbyProblem, lobby: LobbyView, names: readonly (string | null)[]) {
  const seat = problem.seat === undefined ? null : lobby.seats[problem.seat];
  const who = problem.seat === lobby.you ? "You" : seat && names[seat.seat] || "A player";
  return ({
    changed: "The table changed. Check the decks and mark yourself ready again.",
    not_open: "The lobby is no longer open.", empty_seat: "Choose a bot or invite a friend for the open seat.",
    no_deck: "Each player needs a deck.", not_ready: "Everyone must be ready.",
    busy: who === "You" ? "Finish your open game first." : `${who} has another game open.`,
    not_allowed: `${who} can’t play right now.`, deck: who === "You" ? "Choose another deck." : `${who} needs a different deck.`,
    server_offline: lobby.you === 0 ? "Your computer is offline." : "The host’s computer is offline.", update_required: "The host needs to update the server.",
    failed: "The game couldn’t start. Check the server and try again.",
  })[problem.kind];
}

type Check = NonNullable<LobbyView["mine"]>["check"];
const mana = { Plains: "W", Island: "U", Swamp: "B", Mountain: "R", Forest: "G", Wastes: "C" };

function deckNotice(check: Check | undefined) {
  if (check?.state === "checking") return "Checking your deck…";
  if (check?.state === "changed") return "Your deck changed. Choose it again or pick another deck.";
  if (check?.state !== "blocked") return;
  const reason = {
    commanders: "Choose a deck with a commander.", copies: "A commander can only appear once.",
    companion: "Companions can’t be played yet.", size: "Choose a deck with 100 cards.",
    sideboard: `${DEFAULT_FORMAT.name} decks have no sideboard.`,
    legality: "This deck doesn’t meet the Commander rules.", cards: "These cards can’t be played on this server.",
    refused: "The server couldn’t play this deck.",
  }[check.reason];
  return [reason, check.cards.map(c => c.name).join(", ")].join(" ").trim();
}

function LandDialog({ check, busy, close, choose, agree }: {
  check: Extract<Check, { state: "lands" }>; busy: boolean; close(): void; choose(): void; agree(): void;
}) {
  const n = check.replacements.reduce((sum, r) => sum + r.quantity, 0);
  return <Dialog title={`${n} ${n === 1 ? "card" : "cards"} can’t be played yet`} busy={busy} onClose={close} footer={<>
    <Button disabled={busy} onClick={choose}>Choose another deck</Button>
    <Button variant="primary" disabled={busy} onClick={agree}>Play with basic lands</Button>
  </>}>
    <Stack gap={5}>
      <p>For this game only, {n === 1 ? "a basic land takes its place" : "basic lands take their place"}. Your deck stays as it is.</p>
      <ul className={s.lands}>{check.replacements.map(r => <li key={r.oracle_id + r.land}>
        <strong>{r.quantity > 1 && `${r.quantity} × `}{r.name}</strong>
        <span>→</span><ManaSymbol symbol={mana[r.land]} /><span>{r.land}</span>
      </li>)}</ul>
    </Stack>
  </Dialog>;
}

export function FriendsLobby({ id }: { id: string }) {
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
  const { decks } = useFolders();
  const personal = decks.data?.filter(d => d.format === DEFAULT_FORMAT.id) ?? [];
  const precons = useQuery(() => api.listPrecons(DEFAULT_FORMAT.id), [], { resources: [] });
  const [view, setView] = useLocalStorage("play.view", v => v === "list" ? "list" : "gallery", String);
  const [dialog, show] = useState<"invite" | "import" | { lands: string; revision: number } | "mine" | { seat: number; handle: string | null } | "leave" | { list: number } | null>(() => location.hash === "#invite" ? "invite" : null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const startKey = useRef<{ revision: number; id: string } | null>(null);
  const { toast } = useToast();
  // Keep the host's search or confirmation across unrelated picks, never across a seat takeover.
  const target = dialog && typeof dialog === "object" && "seat" in dialog ? dialog : null;
  const seat = target && lobby?.state === "open" ? lobby.seats[target.seat] : undefined;
  const current = seat && (seat.person?.handle ?? null) === target?.handle ? seat : undefined;
  useEffect(() => {
    if (target && !current) {
      show(null);
      if (!busy && lobby?.state === "open") toast("That seat changed. Check the lineup again.");
    }
  }, [target, current, busy, lobby?.state, toast]);
  // Events report edits. Reading also renews presence and picks up disconnected servers.
  useEffect(() => {
    if (!lobby || lobby.state === "closed") return;
    if (!returning && lobby.state === "playing" && lobby.game_id) {
      enterLobbyGame(lobby);
      return;
    }
    const interval = setInterval(reload, lobby.state === "starting" ? 2000 : 10_000);
    return () => clearInterval(interval);
  }, [lobby?.state, lobby?.game_id, reload, returning]);
  useEffect(() => { void preloadLiveGameModule(); }, []);
  // Consume the initial invite intent once, so a reload never reopens a dismissed dialog.
  useEffect(() => {
    if (location.hash === "#invite") navigate({ page: "play", lobby: id }, { replace: true });
  }, [id]);
  const close = () => show(null);
  if (lobby?.state === "playing" && (returning || !lobby.game_id)) return <Page width="lg" header={<PageHeader title="Game in progress" />}>
    <div className={styles.controls}>
      {lobby.game_id
        ? <Button variant="primary" onClick={() => enterLobbyGame(lobby)}>Return to game</Button>
        : <span>You left this game. Your place in the lobby is saved for the next one.</span>}
      <ButtonLink variant="ghost" href={href({ page: "play" })}>Back to Play</ButtonLink>
    </div>
  </Page>;
  if (query.loading || lobby?.state === "playing") return <Loading />;
  if (!lobby || lobby.state === "closed") return <Page><ErrorPanel heading="h1" title={query.error ? "Couldn't load the lobby" : "This lobby is no longer available"}
    onRetry={query.error ? reload : undefined}>{query.error ?? "Ask the host for a new invitation."}</ErrorPanel><ButtonLink href={href({ page: "play" })}>Back to Play</ButtonLink></Page>;

  const me = lobby.seats[lobby.you], others = lobby.seats.filter(p => p !== me);
  const names = lobbySeatNames(lobby.seats);
  const people = lobby.seats.filter(p => p.person);
  const missing = others.find(p => !p.deck || p.works === false);
  const waiting = others.find(p => p.person && !p.ready);
  const host = lobby.seats[0].person!.handle;
  const { check, deck: mine } = lobby.mine ?? {};
  const own = mine && "deck_id" in mine ? mine : undefined;
  const allReady = !missing && !!me.deck && people.every(p => p.ready);
  const starting = lobby.state === "starting";
  const locked = busy || starting || !!query.error;
  const skipped = me.host && !me.deck && precons.data?.precons.find(p => `precon:${p.id}` === player && p.commanders_playable === false);
  const notice = skipped ? `${skipped.name}’s commander isn’t playable yet. Choose another precon.`
    : deckNotice(check);
  const reset = lobby.readyReset;
  const editor = me.host ? "You" : host;
  const reason = reset?.kind === "size" ? `${editor} changed the table to ${lobby.seats.length} players.`
    : reset?.kind === "bot" ? `${editor} changed ${names[reset.seat]}’s deck.`
    : reset?.kind === "deck" ? `${names[reset.seat]} changed decks.` : null;
  const status = starting ? "Starting game…" : notice ?? (!me.deck ? "Choose your deck" :
    missing?.person ? `Waiting for ${missing.person.handle} to choose a deck` :
    missing ? me.host ? `Choose a deck for ${names[missing.seat]}` : `Waiting for ${host} to choose a bot deck` :
    !lobby.server.online ? "Waiting for the server." :
    reason ? check?.state === "lands" ? "Review the basic lands again." : "Mark yourself ready again." :
    !me.ready && check?.state === "lands" ? "Review the basic lands before marking yourself ready." :
    !me.ready ? "Check the decks before marking yourself ready." : waiting ? `Waiting for ${waiting.person!.handle} to be ready` :
    me.host ? "Everyone is ready." : `Waiting for ${host} to start`);
  const picking = dialog === "mine" ? me : current?.person ? undefined : current;
  const list = dialog && typeof dialog === "object" && "list" in dialog && openDeck(lobby.seats[dialog.list]);
  const removing = current?.person ? current : undefined;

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
  const choose = (seat: number) => show(seat === me.seat ? "mine" : { seat, handle: null });
  const resize = (players: number) => act(() => {
    const first = lobby.seats.length;
    const bots = botChoices(first, Array.from({ length: Math.max(0, players - first) }), precons.data?.precons ?? [],
      lobby.seats.flatMap(s => openDeck(s)?.precon ?? []));
    return lobbies.update(id, "size", { revision, players, bots });
  });
  const invite = () => show("invite");
  const ready = () => !me.ready && check?.state === "lands"
    ? show({ lands: check.key, revision })
    : act(() => lobbies.update(id, "ready", { revision, ready: !me.ready }));
  const confirmLands = dialog && typeof dialog === "object" && "lands" in dialog && dialog.revision === revision &&
    check?.state === "lands" && dialog.lands === check.key && !me.ready && !missing;
  const selected = picking === me && own ? `deck:${own.deck_id}` : picking?.deck?.kind === "precon" ? `precon:${picking.deck.precon}` : "";
  const pick = (key: string) => act(async () => {
    const deck = personal.find(d => key === `deck:${d.id}`) ?? precons.data?.precons.find(d => key === `precon:${d.id}`);
    if (!deck) throw new Error("That deck is no longer available. Choose another.");
    const choice = choiceOf(deck);
    if (picking === me) await lobbies.update(id, "deck", choice);
    else if (picking) await lobbies.update(id, "bot", { revision, seat: picking.seat, ...choice });
  });
  const start = () => act(async () => {
    if (startKey.current?.revision !== revision) startKey.current = { revision, id: crypto.randomUUID() };
    const result = await lobbies.start({ lobby_id: id, revision, request_id: startKey.current.id });
    if ("problem" in result) {
      startKey.current = null;
      setError(problemText(result.problem, lobby, names));
    }
  });

  return <Page width="lg" header={<PageHeader hideTitle title="Play" />}>
    <div className={styles.setup}>
      <div className={styles.controls}><strong>{DEFAULT_FORMAT.name}</strong><span role="status" className={s.server}>
        <Dot tone={lobby.server.online ? "add" : "neutral"} pulse={lobby.server.online} />{lobby.server.name}
      </span></div>
      <div className={styles.strip}>
        <h2>{me.host ? "Your game" : `${host}’s game`}</h2>
        {me.host ? <div className={styles.players}><span>Players</span>
          <Segmented label="Players" value={String(lobby.seats.length)} disabled={locked || precons.loading}
            options={playerCounts(DEFAULT_FORMAT).filter(n => n >= people.length).map(n => ({ value: String(n), label: n }))} onChange={n => resize(Number(n))} />
        </div> : <span className={styles.players}>{lobby.seats.length} players</span>}
        {me.host && <Button className={styles.shuffle} icon={<Icon name="people" />} onClick={invite} disabled={locked}>Invite friends</Button>}
        <div className={!me.host ? styles.shuffle : undefined}><SeatLayout value={view} onChange={setView} /></div>
      </div>
      <div className={`${view === "gallery" ? styles.gallery : styles.list} ${s.friends}`} data-layout={view} role="group" aria-label="Game seats" data-players={lobby.seats.length}>
        {[me, ...others].map(seat => <Seat key={seat.seat} seat={seat} label={names[seat.seat]} mine={seat === me} gallery={view === "gallery"} busy={locked}
          ownName={seat === me ? own?.name : undefined}
          colors={seat === me && own ? personal.find(d => d.id === own.deck_id)?.color_identity : precons.data?.precons.find(p => p.id === openDeck(seat)?.precon)?.color_identity}
          choose={seat === me || me.host && !seat.person ? () => choose(seat.seat) : undefined} inspect={() => show({ list: seat.seat })}
          remove={me.host && seat !== me && seat.person ? () => show({ seat: seat.seat, handle: seat.person!.handle }) : undefined} />)}
      </div>
      <div className={s.footer}>
        <p>Precon lists are open. For personal decks, others see commanders and the number of substitutions. The game runs on {me.host ? "your" : `${host}’s`} computer, whose owner can inspect every deck and hand.</p>
        {(error || query.error || lobby.problems.length > 0) && <ErrorLine>{error || query.error || problemText(lobby.problems[0], lobby, names)}</ErrorLine>}
        <div className={styles.bottom}>
          <span role="status">{reason && `${reason} `}{status}</span>
          <Button variant="ghost" disabled={busy} onClick={() => show("leave")}>{me.host ? "Close lobby" : "Leave"}</Button>
          <Button variant={me.ready ? "default" : "primary"} disabled={locked || !me.ready && (!me.deck || !!missing || !!notice || !lobby.server.online)} onClick={ready} icon={<Icon name="check" />}>
            {me.ready ? "Not ready" : check?.state === "lands" ? "Review basic lands" : "Ready"}
          </Button>
          {me.host && <Button variant="primary" disabled={locked || !allReady || !lobby.server.online} onClick={start}>Start game</Button>}
        </div>
      </div>
    </div>
    {dialog === "invite" && me.host && !starting && <InviteDialog lobby={lobby} busy={busy} notice={notice} close={close}
      replace={() => act(() => lobbies.update(id, "link", {}), false)} />}
    {picking && !starting && <Suspense fallback={<Loading />}><Picker format={DEFAULT_FORMAT} index={picking === me ? 0 : Number(names[picking.seat]?.slice(4))}
      current={selected}
      precons={precons} decks={picking === me ? personal : []} records={[]} blocked={undefined} excluded={[]} onClose={close}
      onImport={picking === me ? () => show("import") : undefined} onPick={pick} /></Suspense>}
    {dialog === "import" && !starting && <ImportDialog format={DEFAULT_FORMAT.id} onClose={close}
      onCreated={deckId => act(async () => {
        decks.reload();
        const { state } = await api.getDeck(deckId);
        if (state.deck.format !== DEFAULT_FORMAT.id) throw new Error("Deck imported. Choose a Commander deck for this game.");
        await lobbies.update(id, "deck", { deck_id: deckId, deck_revision: state.deck.revision });
      })} />}
    {confirmLands && !starting && <LandDialog check={check} busy={locked} close={close} choose={() => choose(me.seat)}
      agree={() => act(() => lobbies.update(id, "ready", { revision, ready: true, lands: check.key }))} />}
    {list && <DeckList deck={list} close={close} change={list === me.deck && !locked ? () => choose(me.seat) : undefined} />}
    {removing?.person && <ConfirmDialog title={`Remove ${removing.person.handle}?`} tone="danger" confirmLabel="Remove" cancelLabel="Keep player"
      busy={busy} onClose={close} onConfirm={() => act(() => lobbies.update(id, "remove", { revision, seat: removing.seat }))}>
      They won’t be able to rejoin this lobby, even with a new link.
    </ConfirmDialog>}
    {dialog === "leave" && <ConfirmDialog title={me.host ? "Close this lobby?" : "Leave this lobby?"} tone="danger"
      confirmLabel={me.host ? "Close lobby" : "Leave"} cancelLabel="Stay" busy={busy} onClose={close}
      onConfirm={() => act(async () => { await lobbies.leave(lobby); navigate({ page: "play" }, { replace: true }); }, false)}>
      {me.host ? "Everyone leaves and the invite link stops working." : "A bot will take your seat."}
    </ConfirmDialog>}
  </Page>;
}
