import { formatOf, wrongSize, type Format } from "@mtg-ecosystem/deck-builder/formats";
import { useMemo, useState } from "react";
import type { BlockedDeck, DeckSummary, PreconSummary } from "../../api/client.ts";
import type { Query } from "../../api/useQuery.ts";
import { useIsPhone } from "../../app/breakpoints.ts";
import { useFolderFilter } from "../../app/Folders.tsx";
import { DECK_CATEGORY_OPTIONS } from "../../domain/deckCategory.ts";
import { playedWhen, type DeckRecord } from "../../domain/gameHistory.ts";
import { deckKey as keyOf, deckLine, randomDeck } from "../../domain/lineup.ts";
import { COLOR_NAMES, ColorIdentity, DeckThumbnail, ManaSymbol, WUBRG } from "../../mtg/index.ts";
import { Button, Dialog, ErrorLine, Icon, Loading, Segmented, Select, TextField } from "../../ui/index.ts";
import { WinLoss } from "./WinLoss.tsx";
import styles from "./DeckPicker.module.css";

function whyBlocked({ reason, count }: Pick<BlockedDeck, "reason" | "count">, format: string): string {
  switch (reason) {
    case "commanders": return count ? `${count} commanders` : "No commander";
    case "copies": return `${count} copies of a commander`;
    case "companion": return "Companion not playable yet";
    case "size": return `${wrongSize(format, count) ?? count} cards`;
    case "sideboard": return formatOf(format).sideboard ? `Sideboard is ${count} of ${formatOf(format).sideboard}` : `${formatOf(format).name} decks have no sideboard`;
    case "legality": return `${count} card${count === 1 ? "" : "s"} not legal in ${formatOf(format).name}`;
    case "cards": return `${count} card${count === 1 ? "" : "s"} not playable yet`;
  }
}

export function DeckPicker({ format, index, decks, current, precons, blocked, records, excluded, onClose, onPick, onImport }: {
  format: Format; index: number; decks: DeckSummary[]; current: string; precons: Query<{ precons: PreconSummary[] }>;
  /** Undefined while the playable list is unknown: then no deck is marked. */
  blocked: readonly BlockedDeck[] | undefined; records: readonly DeckRecord[];
  excluded: string[]; onClose(): void; onPick(key: string): void; onImport?(): void;
}) {
  const phone = useIsPhone();
  const [source, setSource] = useState(current.startsWith("precon:") || !decks.length ? "precons" : "mine");
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState("all");
  const [colors, setColors] = useState("");
  const folder = useFolderFilter();
  const query = search.trim().toLowerCase();
  const mine = source === "mine";
  const pool = precons.data?.precons;
  const played = useMemo(() => new Map(records.map(record => [record.deckId, record])), [records]);
  const reasons = useMemo(() => blocked && new Map(blocked.map(deck => [deck.deck_id, whyBlocked(deck, format.id)])), [blocked, format]);
  const recent = useMemo(() => [...decks].sort((a, b) => (played.get(b.id)?.last ?? 0) - (played.get(a.id)?.last ?? 0)), [decks, played]);
  const why = (deck: DeckSummary | PreconSummary) => "revision" in deck
    ? reasons && (deck.card_count ? reasons.get(deck.id) : "No cards")
    : deck.commanders_playable === false ? "Commander not playable yet" : undefined;
  const choices = mine ? recent.filter(deck => folder.matches(deck.id) && (category === "all" || deck.category === category)) : pool ?? [];
  const rows = choices.filter(deck =>
    (!query || [deck.name, ...deck.commanders, "kind" in deck ? deck.kind ?? "" : "", mine ? folder.name(deck.id) : ""].some(name => name.toLowerCase().includes(query))) &&
    [...colors].every(color => deck.color_identity?.includes(color)));
  const random = rows.filter(deck => keyOf(deck) !== current && !excluded.includes(keyOf(deck)) && !why(deck));
  const match = !!onImport && index > 0 && !query && !colors && (!mine || (category === "all" && !folder.active));
  return <Dialog title={index ? `Choose Bot ${index}’s deck` : "Choose your deck"} width="gallery" placement={phone ? "sheet" : "center"} onClose={onClose}
    bodyClassName={styles.picker}>
    <div className={styles.bar}>
      {onImport && <Segmented label="Deck library" value={source} onChange={setSource} options={[
        { value: "mine", label: `My decks ${decks.length}` }, { value: "precons", label: pool ? `Precons ${pool.length}` : "Precons" },
      ]} />}
      <div className={styles.search}>
        <Icon name="search" size={16} />
        <TextField data-autofocus type="search" aria-label="Search decks" placeholder={format.commanders ? mine && folder.control ? "Search decks, commanders or folders" : "Search by deck or commander" : mine && folder.control ? "Search decks or folders" : "Search by deck"}
          value={search} onChange={e => setSearch(e.target.value)} />
      </div>
      {mine && folder.control}
      {mine && <Select fitLabel aria-label="Lifecycle" filterActive={category !== "all"} value={category} onChange={setCategory}
        options={[{ value: "all", label: "All lifecycles" }, ...DECK_CATEGORY_OPTIONS]} />}
      <div className={styles.colors} role="group" aria-label="Colours">
        {[...WUBRG].map(color => {
          const on = colors.includes(color), name = COLOR_NAMES[color]!;
          return <button key={color} type="button" aria-pressed={on} aria-label={name} title={`Decks with ${name}`}
            onClick={() => setColors(on ? colors.replace(color, "") : colors + color)}><ManaSymbol symbol={color} /></button>;
        })}
      </div>
      {!index && <>
        <Button icon={<Icon name="dice" />} title={random.length ? "Pick another deck from these results" : "No other playable decks match these filters"}
          disabled={!random.length} onClick={() => onPick(keyOf(randomDeck(random)!))}>Random deck</Button>
        {mine && onImport && <Button icon={<Icon name="import" />} onClick={onImport}>Import deck</Button>}
      </>}
    </div>
    <div className={styles.grid} key={JSON.stringify([source, query, colors, category, folder.value])}>
      {match && <button type="button" className={styles.tile} aria-current={current === "self" || undefined} onClick={() => onPick("self")}>
        <span className={styles.mirror}><Icon name="decks" size={24} /></span>
        <span className={styles.caption}><strong>Match your deck</strong><span className={styles.note}>Follows your choice if you switch decks</span></span>
      </button>}
      {!mine && !pool ? precons.error ? <ErrorLine action={{ label: "Try again", onAction: precons.reload }}>Couldn't load precons.</ErrorLine> : <Loading /> :
        !rows.length && !match ? <p>No matching decks</p> : rows.map(deck => {
          const key = keyOf(deck), reason = why(deck), record = mine ? played.get(deck.id) : undefined;
          const count = "replacements" in deck ? deck.replacements : null;
          return <button key={key} type="button" disabled={!mine && !!reason} className={styles.tile} data-blocked={reason && ""} aria-current={current === key || undefined}
            title={`${deck.name} — ${deckLine(deck)}`} onClick={() => onPick(key)}>
            <DeckThumbnail cards={deck.commander_art} className={styles.art} />
            {deck.color_identity != null && <span className={styles.identity}><ColorIdentity colors={deck.color_identity} /></span>}
            <span className={styles.caption}>
              <strong>{deck.name}</strong>
              <span className={styles.facts}>{reason ? <span className={styles.reason}>{reason}</span>
                : record ? <><span>Played {playedWhen(record.last)}</span><WinLoss record={record} /></> : <span>{deckLine(deck)}</span>}</span>
              {!!count && <span className={styles.note}>{count === 1 ? "1 card becomes a basic land" : `${count} cards become basic lands`}</span>}
            </span>
          </button>;
        })}
    </div>
  </Dialog>;
}
