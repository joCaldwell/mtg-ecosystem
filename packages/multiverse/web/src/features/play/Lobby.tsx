import { DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { useFolderFilter } from "../../app/Folders.tsx";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useState } from "react";
import { api, type DeckSummary, type PreconSummary, type SeatChoice } from "../../api/client.ts";
import { useQuery, type Query } from "../../api/useQuery.ts";
import { href } from "../../app/routes.ts";
import { creditedArt } from "../../domain/art.ts";
import { COLOR_NAMES, ColorIdentity, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, Chevron, Dialog, ErrorLine, Icon, Loading, Segmented, Select, TextField } from "../../ui/index.ts";
import { GameLaunch } from "./GameLaunch.tsx";
import styles from "./PlayPage.module.css";

type Deck = DeckSummary | PreconSummary;
const keyOf = (deck: Deck) => ("revision" in deck ? "deck:" : "precon:") + deck.id;
const choice = (deck: Deck): SeatChoice => "revision" in deck ? { deck_id: deck.id, revision: deck.revision } : { precon: deck.id };
const commander = (deck: Deck) => deck.commanders.join(" + ") || "No commander";
const colors = [{ value: "", label: "All colours" }, ...Object.entries(COLOR_NAMES).map(([value, name]) =>
  ({ value, label: name[0]!.toUpperCase() + name.slice(1), marker: <ColorIdentity colors={value} /> }))];

function Seat({ index, deck, follows, gallery, disabled, onClick }: {
  index: number; deck?: Deck; follows: boolean; gallery: boolean; disabled: boolean; onClick(): void;
}) {
  const art = creditedArt(deck?.commander_art);
  const empty = index && !follows ? "Deck unavailable" : index ? "Match your deck" : "Choose your deck";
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
      <span>{index ? "Or pick a deck or precon" : "From your library"}</span>
    </span>}
    {deck && follows && <span className={styles.match}>Matches you</span>}
    {!gallery && <Chevron />}
  </button>;
}

function DeckPicker({ index, decks, current, precons, onClose, onPick }: {
  index: number; decks: DeckSummary[]; current: string;
  precons: Query<{ precons: PreconSummary[] }>;
  onClose(): void; onPick(key: string): void;
}) {
  const phone = useIsPhone();
  const [source, setSource] = useState(current.startsWith("precon:") ? "precons" : "mine");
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
  const match = index > 0 && mine && category === "all" && !folder.active && !query && !color;
  const valid = (match && selected === "self") || rows.some(deck => keyOf(deck) === selected);
  return <Dialog title={index ? `Choose Bot ${index}’s deck` : "Choose your deck"} width="lg" placement={phone ? "sheet" : "center"} onClose={onClose}
    bodyClassName={styles.picker} footer={<>
      <Button variant="ghost" onClick={onClose}>Cancel</Button>
      <Button variant="primary" disabled={!valid} onClick={() => onPick(selected)}>Use this deck</Button>
    </>}>
    <TextField data-autofocus type="search" aria-label="Search decks" placeholder={mine && folder.control ? "Search decks, commanders or folders" : "Search by deck or commander"} value={search} onChange={e => setSearch(e.target.value)} />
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

export function Lobby({ deckId, decks, gallery, host, gameOpen, onDeck, onLaunching, onConflict }: {
  deckId?: number; decks: DeckSummary[]; gallery: boolean; host: { server?: string } | null; gameOpen: boolean;
  onDeck(id: number): void; onLaunching(on: boolean): void; onConflict(): void;
}) {
  const precons = useQuery(api.listPrecons, [], { resources: [] });
  const { bots, setBots } = usePlaySetup();
  const [editing, setEditing] = useState<number | null>(null);
  // A live roster refresh must not change an in-flight launch or its retry key.
  const [frozen, setFrozen] = useState<{ player: DeckSummary; lineup: Deck[] } | null>(null);
  const player = frozen?.player ?? decks.find(d => d.id === deckId);
  const library = new Map([...decks, ...(precons.data?.precons ?? [])].map(deck => [keyOf(deck), deck]));
  const lineup = frozen?.lineup ?? [player, ...bots.map(key => key === "self" ? player : library.get(key))];
  const ready = lineup.every(deck => deck !== undefined);
  return <>
    <div className={gallery ? styles.gallery : styles.list} role="group" aria-label="Game seats">
      {lineup.map((deck, i) => <Seat key={i} index={i} deck={deck} follows={bots[i - 1] === "self"}
        gallery={gallery} disabled={!!frozen} onClick={() => setEditing(i)} />)}
    </div>
    <div className={styles.bottom}>
      {player && <div className={styles.edit}>{player.card_count} cards
        <ButtonLink variant="ghost" href={href({ page: "deck", deckId: player.id })}>Edit deck</ButtonLink>
      </div>}
      {!player || !ready ? <span role="status">{!player ? deckId ? "Deck unavailable" : "Choose your deck to get started." : "Choose a replacement for the unavailable deck."}</span> :
        gameOpen ? <span role="status">You can start another game when the current one ends.</span> :
        host && <GameLaunch seats={lineup.map(choice)} server={host.server} onConflict={onConflict}
          onLaunching={on => { setFrozen(on ? { player, lineup } : null); onLaunching(on); }} />}
    </div>
    {editing !== null && <DeckPicker index={editing} decks={decks} precons={precons}
      current={editing ? bots[editing - 1]! : player ? keyOf(player) : ""} onClose={() => setEditing(null)}
      onPick={key => {
        if (!editing) onDeck(library.get(key)!.id);
        else setBots(bots.map((v, i) => i + 1 === editing ? key : v));
        setEditing(null);
      }} />}
  </>;
}
