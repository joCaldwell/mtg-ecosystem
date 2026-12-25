import { DEFAULT_FORMAT, wrongSize } from "@mtg-ecosystem/deck-builder/formats";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { api, type BlockedDeck, type DeckSummary, type PreconSummary, type SeatChoice } from "../../api/client.ts";
import { useQuery, type Query } from "../../api/useQuery.ts";
import { creditedArt } from "../../domain/art.ts";
import { ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, Chevron, Icon, IconButton, Segmented, TextField, useLocalStorage } from "../../ui/index.ts";
import type { DeckRecord } from "../../domain/gameHistory.ts";
import { dealBots, deckKey as keyOf, deckLine, playerCounts, type MatchDeck as Deck, type Strength } from "../../domain/lineup.ts";
import { InviteFriends, SeatLayout } from "./FriendsLobby.tsx";
import { GameLaunch } from "./GameLaunch.tsx";
import styles from "./PlayPage.module.css";

const choice = (deck: Deck): SeatChoice => "revision" in deck ? { deck_id: deck.id, revision: deck.revision } : { precon: deck.id };

function Seat({ index, deck, follows, gallery, disabled, onClick }: {
  index: number; deck?: Deck; follows: boolean; gallery: boolean; disabled: boolean; onClick(): void;
}) {
  const art = creditedArt(deck?.commander_art);
  const empty = index ? "Choose an opponent" : "Choose your deck";
  const title = index ? `Bot ${index}` : "You";
  return <button type="button" className={styles.seat} aria-haspopup="dialog" disabled={disabled} onClick={onClick}
    aria-label={`${index ? title : "Your deck"}: ${deck?.name ?? empty}${follows && deck ? ", matches you" : ""}`}>
    {gallery && <span className={styles.art}>{art.map(card => <img key={card.oracle_id} src={card.image_art_crop} alt="" />)}</span>}
    <span className={styles.badge}>{index > 0 && <Icon name="bot" />}{title}</span>
    {!gallery && <span className={styles.thumb}><DeckThumbnail cards={art} className={styles.crop} /></span>}
    {!deck && gallery && <span className={styles.empty}><Icon name="plus" size={24} /></span>}
    {deck ? <>
      {deck.color_identity != null && <ColorIdentity colors={deck.color_identity} />}
      <span className={styles.details}>
        <strong data-long={deck.name.length > 40 || undefined}><span>{deck.name}</span>{gallery && <Chevron />}</strong>
        <span>{deckLine(deck)}</span>
      </span>
      {gallery && !!art.length && <span className={styles.credit}>Art by {art.map(c => c.artist).join(" / ")}</span>}
    </> : <span className={styles.details}>
      <strong><span>{empty}</span></strong>
      <span>From your decks or precons</span>
    </span>}
    {deck && follows && <span className={styles.match}>Matches you</span>}
    {!gallery && <Chevron />}
  </button>;
}

const DeckPicker = lazy(() => import("./DeckPicker.tsx").then(m => ({ default: m.DeckPicker })));

export function Lobby({ playerKey, precons, decks, playable, blocked, records, host, gameOpen, onDeck, onImport, onLaunching, onConflict }: {
  precons: Query<{ precons: PreconSummary[] }>;
  playerKey?: string; decks: DeckSummary[]; playable: Set<number> | null | undefined; blocked: readonly BlockedDeck[] | undefined; records: readonly DeckRecord[]; host: { server?: string } | null; gameOpen?: "game" | "match";
  onDeck(deck: Deck): void; onImport(): void; onLaunching(on: boolean): void; onConflict(): void;
}) {
  const brackets = useQuery(api.deckBrackets, [], "decks");
  const { format, bots, setBots, length, setLength, setPlayers, editing, setEditing, title, setTitle, strength, setStrength } = usePlaySetup();
  const [custom, setCustom] = useState(false);
  const [view, setView] = useLocalStorage("play.view", value => value === "list" ? "list" : "gallery", String);
  const gallery = view === "gallery";
  // A live roster refresh must not change an in-flight launch or its retry key.
  const [frozen, setFrozen] = useState<{ player: Deck; lineup: Deck[] } | null>(null);
  const library = useMemo(() => new Map([...decks, ...(precons.data?.precons ?? [])].map(deck => [keyOf(deck), deck])), [decks, precons.data]);
  const player = frozen?.player ?? library.get(playerKey ?? "");
  const ratings = useMemo(() => {
    const result = new Map<number, number>();
    // Without commanders no deck has a bracket, so every playable one fits.
    if (!format.commanders) for (const { id } of decks) if (!playable || playable.has(id)) result.set(id, 2);
    for (const { id, revision, bracket } of brackets.data ?? []) {
      const deck = library.get("deck:" + id);
      if (deck && "revision" in deck && deck.revision === revision && (!playable || playable.has(id))) result.set(id, bracket);
    }
    return result;
  }, [brackets.data, library, playable, decks, format]);
  // An explicit deck URL can arrive before the playable list. Wait to deal once,
  // then keep the user's seats, even if they unlock a manually chosen opponent.
  const loading = playable === undefined || precons.loading || brackets.loading;
  useEffect(() => {
    if (!player || frozen || loading) return;
    const available = bots.map(seat => {
      if (!seat.key || seat.key === "self" || (seat.key.startsWith("precon:") && !precons.data)) return seat;
      const deck = library.get(seat.key);
      if (deck && ("revision" in deck ? !playable || playable.has(deck.id) : deck.commanders_playable !== false)) return seat;
      return { key: "", locked: false };
    });
    const next = dealBots(player, available, library, ratings, strength, false);
    if (next.some((seat, i) => seat.key !== bots[i]?.key)) setBots(next);
  }, [player, frozen, loading, library, ratings, strength, bots, setBots, playable, precons.data]);
  const lineup = frozen?.lineup ?? [player, ...bots.map(b => b.key === "self" ? player : library.get(b.key))];
  const ready = lineup.every(deck => deck !== undefined);
  const blockedCommander = lineup.some(deck => deck && "commanders_playable" in deck && deck.commanders_playable === false);
  const canShuffle = !!player && !loading && !frozen && bots.some(b => !b.locked);
  function shuffle(level: Strength) {
    if (!player || !canShuffle) return;
    setStrength(level);
    setBots(dealBots(player, bots, library, ratings, level, true));
  }
  const varied = decks.some(d => keyOf(d) !== playerKey && d.category !== "archived" && !wrongSize(d.format, d.card_count) &&
    ratings.has(d.id) && ratings.get(d.id) !== 2 && !bots.some(b => b.locked && b.key === keyOf(d)));
  const counts = playerCounts(format);
  const options = <Button disabled={!!frozen} aria-expanded={custom} aria-controls="match-options"
    variant={custom ? "ghost" : "default"} onClick={() => setCustom(!custom)}>
    {!custom && <Icon name="settings" />}{custom ? "Hide options" : "Customize match"}
  </Button>;
  return <>
    <div className={styles.strip}>
      <h2>{custom ? "Customize match" : title.trim() || "New game"}</h2>
      {counts.length > 1 && <div className={styles.players}><span aria-hidden="true">Players</span>
        <Segmented label="Players" disabled={!!frozen} value={String(bots.length + 1)} options={counts.map(n => ({ value: String(n), label: n }))}
          onChange={value => setPlayers(Number(value))} />
      </div>}
      {format.matches.length > 1 && <div className={styles.players}><span aria-hidden="true">Match</span>
        <Segmented label="Match" disabled={!!frozen} value={String(length)} options={format.matches.map(n => ({ value: String(n), label: n === 1 ? "1 game" : `Best of ${n}` }))}
          onChange={value => setLength(Number(value))} />
      </div>}
      {/* Games with friends are played in the default format. */}
      {format === DEFAULT_FORMAT && host?.server && !gameOpen && !custom && <InviteFriends server={host.server} disabled={!!frozen || loading} bots={lineup.slice(1)} precons={precons.data?.precons ?? []}
        precon={player && !("revision" in player) && player.commanders_playable !== false ? player.id : undefined} />}
      <Button className={styles.shuffle} icon={<Icon name="shuffle" />} disabled={!canShuffle} aria-label="Shuffle opponents"
        title={bots.every(b => b.locked) ? "Unlock an opponent to shuffle" : "Shuffle unlocked opponents"} onClick={() => shuffle(strength)}>
        <span>Shuffle<span className={styles.long}> opponents</span></span>
      </Button>
      <SeatLayout value={view} onChange={setView} />
    </div>
    <div className={gallery ? styles.gallery : styles.list} role="group" aria-label="Game seats" data-players={lineup.length}>
      {lineup.map((deck, i) => {
        const seat = bots[i - 1];
        return <div className={styles.place} key={i}>
          <Seat index={i} deck={deck} follows={seat?.key === "self"} gallery={gallery} disabled={!!frozen} onClick={() => setEditing(i)} />
          {seat && <IconButton className={styles.lock} disabled={!deck || !!frozen} aria-pressed={seat.locked}
            label={`${seat.locked ? "Unlock" : "Lock"} Bot ${i}`} onClick={() => setBots(bots.map(b => b === seat ? { ...b, locked: !b.locked } : b))}>
            <Icon name={seat.locked ? "lock" : "unlock"} />
          </IconButton>}
        </div>;
      })}
    </div>
    <div id="match-options" className={styles.options} hidden={!custom}>
      <label>Game name <small>Optional</small>
        <TextField disabled={!!frozen} maxLength={100} value={title} placeholder={player?.name ?? "Use deck name"} onChange={e => setTitle(e.target.value)} />
      </label>
      {format.commanders && <div>Opponent deck strength
        <Segmented label="Opponent deck strength" disabled={!canShuffle || !varied} value={strength} onChange={level => { if (level !== strength) shuffle(level); }}
          options={[{ value: "relaxed", label: "Relaxed" }, { value: "balanced", label: "Balanced" }, { value: "challenging", label: "Challenging" }]} />
        {!varied && !brackets.loading && <small>Strength options need playable opponents with different deck ratings.</small>}
      </div>}
    </div>
    <div className={styles.bottom}>
      {!player || !ready || blockedCommander || gameOpen || !host ? <>
        <span role="status">{gameOpen ? `End the current ${gameOpen} to start another.` : loading ? "Preparing opponents…" :
          !player ? playerKey ? "Deck unavailable" : "Choose your deck." : !ready ? "Choose a deck for each open seat." : blockedCommander ? "Choose a precon with a playable commander." : ""}</span>
        {options}
      </> : <GameLaunch format={format.id} seats={lineup.map(choice)} length={length} title={title.trim() || undefined} options={options}
        onCreated={() => setTitle(current => current === title ? "" : current)} server={host.server} onConflict={onConflict}
        onLaunching={on => { setFrozen(on ? { player, lineup } : null); onLaunching(on); }} />}
    </div>
    {editing !== null && <Suspense fallback={null}><DeckPicker format={format} index={editing} decks={decks} precons={precons} blocked={blocked} records={records}
      excluded={bots.filter(b => b.locked).map(b => b.key)} onImport={() => { setEditing(null); onImport(); }}
      current={editing ? bots[editing - 1]!.key : player ? keyOf(player) : ""} onClose={() => setEditing(null)}
      onPick={key => {
        if (!editing) onDeck(library.get(key)!);
        else setBots(bots.map((v, i) => i + 1 === editing ? { key, locked: true } : v));
        setEditing(null);
      }} /></Suspense>}
  </>;
}
