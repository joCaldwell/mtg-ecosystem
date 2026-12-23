import { DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { useFolderFilter } from "../../app/Folders.tsx";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useEffect, useMemo, useState } from "react";
import { api, type DeckSummary, type PreconSummary, type SeatChoice } from "../../api/client.ts";
import { useQuery, type Query } from "../../api/useQuery.ts";
import { creditedArt } from "../../domain/art.ts";
import { COLOR_NAMES, ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, Chevron, Dialog, ErrorLine, Icon, IconButton, Loading, Segmented, Select, TextField, useLocalStorage } from "../../ui/index.ts";
import { dealBots, deckKey as keyOf, randomDeck, type MatchDeck as Deck, type Strength } from "../../domain/lineup.ts";
import { GameLaunch } from "./GameLaunch.tsx";
import styles from "./PlayPage.module.css";

const choice = (deck: Deck): SeatChoice => "revision" in deck ? { deck_id: deck.id, revision: deck.revision } : { precon: deck.id };
const commander = (deck: Deck) => deck.commanders.join(" + ") || "No commander";
const colors = [{ value: "", label: "All colours" }, ...Object.entries(COLOR_NAMES).map(([value, name]) =>
  ({ value, label: name[0]!.toUpperCase() + name.slice(1), marker: <ColorIdentity colors={value} /> }))];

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
        <strong><span>{deck.name}</span>{gallery && <Chevron />}</strong>
        <span>{commander(deck)}</span>
      </span>
      {gallery && !!art.length && <span className={styles.credit}>Art by {art.map(c => c.artist).join(" / ")}</span>}
    </> : <span className={styles.details}>
      <strong><span>{empty}</span></strong>
      <span>{index ? "From your decks or precons" : "From your library"}</span>
    </span>}
    {deck && follows && <span className={styles.match}>Matches you</span>}
    {!gallery && <Chevron />}
  </button>;
}

function DeckPicker({ index, decks, current, precons, excluded, onClose, onPick, onImport }: {
  index: number; decks: DeckSummary[]; current: string;
  precons: Query<{ precons: PreconSummary[] }>;
  excluded: string[]; onClose(): void; onPick(key: string): void; onImport(): void;
}) {
  const phone = useIsPhone();
  const [source, setSource] = useState("mine");
  const [selected, setSelected] = useState(current);
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState("all");
  const [color, setColor] = useState("");
  const query = search.trim().toLowerCase();
  const folder = useFolderFilter();
  const mine = source === "mine";
  const pool = precons.data?.precons;
  const choices = mine ? decks.filter(deck => folder.matches(deck.id) && (category === "all" || deck.category === category)) : pool ?? [];
  const rows = choices.filter(deck =>
    (!query || [deck.name, ...deck.commanders, mine ? folder.name(deck.id) : ""].some(name => name.toLowerCase().includes(query))) &&
    (!color || (color === "C" ? deck.color_identity === "" : deck.color_identity?.includes(color))));
  const random = rows.filter(deck => keyOf(deck) !== current && !excluded.includes(keyOf(deck)));
  const match = index > 0 && mine && category === "all" && !folder.active && !query && !color;
  const valid = (match && selected === "self") || rows.some(deck => keyOf(deck) === selected);
  return <Dialog title={index ? `Choose Bot ${index}’s deck` : "Choose your deck"} width="lg" placement={phone ? "sheet" : "center"} onClose={onClose}
    bodyClassName={styles.picker} footer={<>
      {!index && <Button className={styles.importPick} icon={<Icon name="import" />} variant="ghost" onClick={onImport}>Import deck</Button>}
      <Button variant="ghost" onClick={onClose}>Cancel</Button>
      <Button variant="primary" disabled={!valid} onClick={() => onPick(selected)}>Use this deck</Button>
    </>}>
    <div className={styles.search}>
      <TextField data-autofocus type="search" aria-label="Search decks" placeholder={mine && folder.control ? "Search decks, commanders or folders" : "Search by deck or commander"} value={search} onChange={e => setSearch(e.target.value)} />
      {!index && <Button icon={<Icon name="dice" />} aria-label="Random deck" title={random.length ? "Pick another deck from these results" : "No other decks match these filters"}
        disabled={!random.length} onClick={() => onPick(keyOf(randomDeck(random)!))}><span>Random deck</span></Button>}
    </div>
    <div className={styles.filters}>
      {index > 0 ? <Segmented label="Deck library" value={source} onChange={setSource} options={[
        { value: "mine", label: `My decks ${decks.length}` }, { value: "precons", label: pool ? `Precons ${pool.length}` : "Precons" },
      ]} /> : <strong>My decks ({decks.length})</strong>}
      {mine && folder.control}
      {mine && <Select fitLabel aria-label="Lifecycle" filterActive={category !== "all"} value={category} onChange={setCategory}
        options={[{ value: "all", label: "All lifecycles" }, ...DECK_CATEGORY_OPTIONS]} />}
      <Select fitLabel aria-label="Colour" options={colors} value={color} onChange={setColor} filterActive={!!color} />
    </div>
    <div className={styles.results} key={JSON.stringify([source, query, color, category, folder.value])}>
      {match && <button type="button" aria-pressed={selected === "self"} onClick={() => setSelected("self")}>
        <span className={styles.thumb}><Icon name="decks" /></span>
        <span className={styles.details}><strong>Match your deck</strong><span>Follows your choice if you switch decks</span></span>
        {selected === "self" && <Icon name="check" />}
      </button>}
      {!mine && !pool ? precons.error ? <ErrorLine action={{ label: "Try again", onAction: precons.reload }}>Couldn't load precons.</ErrorLine> : <Loading /> :
        !rows.length ? <p>No matching decks</p> : rows.map(deck => {
          const key = keyOf(deck);
          return <button key={key} title={deck.name + " — " + commander(deck)} type="button" aria-pressed={selected === key} onClick={() => setSelected(key)}>
            <span className={styles.thumb}><DeckThumbnail cards={deck.commander_art} className={styles.crop} /></span>
            <span className={styles.details}><strong>{deck.name}</strong><span>{commander(deck)}</span>{mine && !folder.active && folder.control && <span className={styles.filed}><Icon name="folder" size={12} /> {folder.name(deck.id)}</span>}</span>
            {deck.color_identity != null && <ColorIdentity colors={deck.color_identity} />}
            <span>{selected === key && <Icon name="check" />}</span>
          </button>;
        })}
    </div>
  </Dialog>;
}

export function Lobby({ deckId, decks, playable, host, gameOpen, onDeck, onImport, onLaunching, onConflict }: {
  deckId?: number; decks: DeckSummary[]; playable: Set<number> | null | undefined; host: { server?: string } | null; gameOpen: boolean;
  onDeck(id: number): void; onImport(): void; onLaunching(on: boolean): void; onConflict(): void;
}) {
  const precons = useQuery(api.listPrecons, [], { resources: [] });
  const brackets = useQuery(api.deckBrackets, [], "decks");
  const { bots, setBots, editing, setEditing, title, setTitle, strength, setStrength } = usePlaySetup();
  const [custom, setCustom] = useState(false);
  const [view, setView] = useLocalStorage("play.view", value => value === "list" ? "list" : "gallery", String);
  const gallery = view === "gallery";
  // A live roster refresh must not change an in-flight launch or its retry key.
  const [frozen, setFrozen] = useState<{ player: DeckSummary; lineup: Deck[] } | null>(null);
  const player = frozen?.player ?? decks.find(d => d.id === deckId);
  const library = useMemo(() => new Map([...decks, ...(precons.data?.precons ?? [])].map(deck => [keyOf(deck), deck])), [decks, precons.data]);
  const ratings = useMemo(() => {
    const result = new Map<number, number>();
    for (const { id, revision, bracket } of brackets.data ?? []) {
      const deck = library.get("deck:" + id);
      if (deck && "revision" in deck && deck.revision === revision && (!playable || playable.has(id))) result.set(id, bracket);
    }
    return result;
  }, [brackets.data, library, playable]);
  // An explicit deck URL can arrive before the playable list. Wait to deal once,
  // then keep the user's seats, even if they unlock a manually chosen opponent.
  const loading = playable === undefined || precons.loading || brackets.loading;
  useEffect(() => {
    if (!player || frozen || loading) return;
    const next = dealBots(player, bots, library, ratings, strength, false);
    if (next.some((seat, i) => seat.key !== bots[i]?.key)) setBots(next);
  }, [player, frozen, loading, library, ratings, strength, bots, setBots]);
  const lineup = frozen?.lineup ?? [player, ...bots.map(b => b.key === "self" ? player : library.get(b.key))];
  const ready = lineup.every(deck => deck !== undefined);
  const canShuffle = !!player && !loading && !frozen && bots.some(b => !b.locked);
  function shuffle(level: Strength) {
    if (!player || !canShuffle) return;
    setStrength(level);
    setBots(dealBots(player, bots, library, ratings, level, true));
  }
  const varied = decks.some(d => d.id !== player?.id && d.category !== "archived" && d.card_count === 100 &&
    ratings.has(d.id) && ratings.get(d.id) !== 2 && !bots.some(b => b.locked && b.key === keyOf(d)));
  const options = <Button disabled={!!frozen} aria-expanded={custom} aria-controls="match-options"
    variant={custom ? "ghost" : "default"} onClick={() => setCustom(!custom)}>
    {!custom && <Icon name="settings" />}{custom ? "Hide options" : "Customize match"}
  </Button>;
  return <>
    <div className={styles.strip}>
      <h2>{custom ? "Customize match" : title.trim() || "Play vs bots"}</h2>
      <Button className={styles.shuffle} icon={<Icon name="shuffle" />} disabled={!canShuffle} aria-label="Shuffle opponents"
        title={bots.every(b => b.locked) ? "Unlock an opponent to shuffle" : "Shuffle unlocked opponents"} onClick={() => shuffle(strength)}>
        <span>Shuffle<span className={styles.long}> opponents</span></span>
      </Button>
      <Segmented label="Seat layout" className={styles.views} value={view} onChange={setView} options={[
        { value: "gallery", label: <><Icon name="grid" /><span>Gallery</span></> },
        { value: "list", label: <><Icon name="log" /><span>List</span></> },
      ]} />
    </div>
    <div className={gallery ? styles.gallery : styles.list} role="group" aria-label="Game seats">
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
      <div>Opponent deck strength
        <Segmented label="Opponent deck strength" disabled={!canShuffle || !varied} value={strength} onChange={level => { if (level !== strength) shuffle(level); }}
          options={[{ value: "relaxed", label: "Relaxed" }, { value: "balanced", label: "Balanced" }, { value: "challenging", label: "Challenging" }]} />
        {!varied && !brackets.loading && <small>Strength options need playable opponents with different deck ratings.</small>}
      </div>
    </div>
    <div className={styles.bottom}>
      {!player || !ready || gameOpen || !host ? <>
        <span role="status">{gameOpen ? "End the current game to start another." : loading ? "Preparing opponents…" :
          !player ? deckId ? "Deck unavailable" : "Choose your deck." : !ready ? "Choose a deck for each open seat." : ""}</span>
        {options}
      </> : <GameLaunch seats={lineup.map(choice)} title={title.trim() || undefined} options={options}
        onCreated={() => setTitle(current => current === title ? "" : current)} server={host.server} onConflict={onConflict}
        onLaunching={on => { setFrozen(on ? { player, lineup } : null); onLaunching(on); }} />}
    </div>
    {editing !== null && <DeckPicker index={editing} decks={decks} precons={precons}
      excluded={bots.filter(b => b.locked).map(b => b.key)} onImport={() => { setEditing(null); onImport(); }}
      current={editing ? bots[editing - 1]!.key : player ? keyOf(player) : ""} onClose={() => setEditing(null)}
      onPick={key => {
        if (!editing) onDeck(library.get(key)!.id);
        else setBots(bots.map((v, i) => i + 1 === editing ? { key, locked: true } : v));
        setEditing(null);
      }} />}
  </>;
}
