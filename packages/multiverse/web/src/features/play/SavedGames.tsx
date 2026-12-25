import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useState } from "react";
import { api, type GameHistoryItem } from "../../api/client.ts";
import type { Query } from "../../api/useQuery.ts";
import { useFolders } from "../../app/Folders.tsx";
import { gameBrowserHost } from "../../app/game-host.ts";
import { gameDate, gameResult, seatDeck, shortCommanders, type DeckRecord } from "../../domain/gameHistory.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { Button, ConfirmDialog, ErrorLine, ErrorPanel, Icon, IconButton, Loading, Select, TextField } from "../../ui/index.ts";
import { RenameGame } from "./Recap.tsx";
import { WinLoss } from "./WinLoss.tsx";
import styles from "./SavedGames.module.css";

const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const results = ["All results", "Won", "Lost", "Draw", "Ended"].map(label => ({ value: label, label }));
const PAGE = 10, CHIPS = 5;

export function SavedGames({ query, history, records, onRecap }: {
  query: ReturnType<typeof gameBrowserHost.useSavedGames>; history: Query<{ games: GameHistoryItem[] }>;
  /** Each played deck's record, the last played first. */
  records: readonly DeckRecord[];
  onRecap(id: string): void;
}) {
  const { decks } = useFolders();
  const [term, setTerm] = useState("");
  const [filter, setFilter] = useState("All results");
  const [picked, setPicked] = useState<number | null>(null);
  const [allDecks, setAllDecks] = useState(false);
  const [count, setCount] = useState(PAGE);
  const [open, setOpen] = useState<{ game: GameHistoryItem; action: "rename" | "remove" } | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState(false);
  const close = () => { setOpen(null); setFailure(false); };
  async function remove(id: string) {
    setBusy(true);
    try { await api.removeGame(id); close(); query.reload(); }
    catch { setFailure(true); }
    finally { setBusy(false); }
  }
  if (query.error || history.error) return <ErrorPanel title="Couldn't load your games" onRetry={query.error ? query.reload : history.reload}>{query.error ?? history.error}</ErrorPanel>;
  if (history.loading) return <Loading />;
  if (!history.data?.games.length) return null;
  const games = history.data.games;
  const library = new Map(decks.data?.map(d => [d.id, d]));
  // Removing a deck's last game removes its filter too.
  const deckId = records.some(r => r.deckId === picked) ? picked : null;
  const deckName = (game: GameHistoryItem) => game.deckId === undefined ? game.preconName : library.get(game.deckId)?.name;
  const matches = games.filter(game => (deckId === null || game.deckId === deckId) && (filter === "All results" || gameResult(game) === filter) &&
    [game.title, formatOf(game.format).name, deckName(game), ...game.seats.flatMap(seat => [seat.handle, seatDeck(seat)])]
      .join(" ").toLowerCase().includes(term.trim().toLowerCase()));
  const collapsed = records.filter((r, i) => i < CHIPS || r.deckId === deckId), hidden = records.length - collapsed.length;
  const pick = (id: number | null) => { setPicked(id); setCount(PAGE); };
  return <section className={styles.history} aria-label="Game history">
    <div className={styles.heading}>
      <h2>Game history</h2>
      <TextField type="search" aria-label="Search game history" placeholder="Game, player, deck or commander…" value={term}
        onChange={e => { setTerm(e.target.value); setCount(PAGE); }} />
      <Select fitLabel aria-label="Result" options={results} value={filter} onChange={value => { setFilter(value); setCount(PAGE); }} />
    </div>
    <div className={styles.decks} role="group" aria-label="Filter by deck">
      <button type="button" aria-pressed={deckId === null} onClick={() => pick(null)}>All decks <span>{games.length}</span></button>
      {(allDecks ? records : collapsed).map(record => {
        const deck = library.get(record.deckId), played = games.find(g => g.deckId === record.deckId && g.seats.length), seat = played?.seats[played.viewer];
        const name = deck?.name ?? (seatDeck(seat) || "Deleted deck");
        return <button key={record.deckId} type="button" title={name} aria-pressed={record.deckId === deckId} onClick={() => pick(record.deckId === deckId ? null : record.deckId)}>
          <span className={styles.thumb}><DeckThumbnail cards={deck?.commander_art ?? seat?.art} className={styles.image} /></span>
          <strong>{name}</strong><WinLoss record={record} />
        </button>;
      })}
      {hidden > 0 && <Button variant="ghost" aria-expanded={allDecks} onClick={() => setAllDecks(!allDecks)}>{allDecks ? "Fewer decks" : `${hidden} more`}</Button>}
    </div>
    {matches.slice(0, count).map(game => {
      const deck = deckName(game), commander = game.seats[game.viewer]?.commanders.join(" + ");
      const title = game.title || deck || commander || (game.seats.length ? "Deleted deck" : "Playtest");
      const details = game.title && deck ? [deck, game.preconName && commander] : [commander !== title && commander];
      const meta = [formatOf(game.format).name, ...details, !game.seats.length && "From a playtest"].filter(Boolean).join(", ");
      const result = gameResult(game), winner = game.outcome?.kind === "win" ? game.outcome.winner : null;
      return <div className={styles.row} key={game.id}>
        <button className={styles.open} onClick={() => onRecap(game.id)}>
          <strong className={styles.result} data-won={result === "Won" || undefined}>{result}{game.match?.wins.some(Boolean) && <small>{game.match.wins.join("–")}</small>}</strong>
          <span className={styles.copy}><strong title={title}>{title}</strong><small title={meta}>{meta}</small></span>
          <span className={styles.seats}>{game.seats.map((seat, i) => {
            if (i === game.viewer) return null;
            const name = seatDeck(seat) || "Unknown deck", won = winner === i;
            const label = seat.handle ? `${seat.handle}, ${name}` : name;
            return <span key={i} title={won ? `${label}, won` : label} data-won={won || undefined}>
              <span className={styles.thumb}><DeckThumbnail cards={seat.art} className={styles.image} /></span>
              <span className={styles.name}>
                {seat.handle && <strong>{seat.handle}</strong>}
                <span>{shortCommanders(seat.commanders) || name}</span>
              </span>{won && <span className="visually-hidden">won</span>}
            </span>;
          })}</span>
          <span className={styles.round}>{!game.match && !!game.round && `Round ${game.round}`}</span>
          <time dateTime={new Date(game.ended).toISOString()} title={date.format(game.ended)}>{gameDate(game.ended)}</time>
        </button>
        <IconButton label={`Rename ${title}`} onClick={() => setOpen({ game, action: "rename" })}><Icon name="pencil" /></IconButton>
        <IconButton label={`Remove ${title}`} onClick={() => setOpen({ game, action: "remove" })}><Icon name="trash" /></IconButton>
      </div>;
    })}
    {!matches.length && <div className={styles.more}>No games found. <Button variant="ghost" onClick={() => { setFilter("All results"); setTerm(""); pick(null); }}>Clear filters</Button></div>}
    {matches.length > PAGE && <div className={styles.more}><Button variant="ghost" onClick={() => setCount(count < matches.length ? count + PAGE : PAGE)}>
      {count < matches.length ? `Show ${Math.min(PAGE, matches.length - count)} more` : "Show fewer games"}<Icon name="chevronDown" className={count >= matches.length ? styles.up : undefined} />
    </Button></div>}
    {open?.action === "rename" && <RenameGame item={open.game} onClose={close} onSave={history.reload} />}
    {open?.action === "remove" && <ConfirmDialog title={open.game.match ? "Remove this match?" : "Remove this game?"} tone="danger" confirmLabel={open.game.match ? "Remove match" : "Remove game"} busy={busy}
      onClose={close} onConfirm={() => void remove(open.game.id)}>
      This removes {open.game.match ? "its games and their recaps" : "the game and recap"} from your history{open.game.viewer ? "." : " and the machine that hosted it. If you reported a problem, that machine keeps a copy."}
      {failure && <ErrorLine>Couldn't remove this {open.game.match ? "match" : "game"}. Check your connection and try again.</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}
