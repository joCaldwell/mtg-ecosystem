import { useState } from "react";
import { api, type GameHistoryItem } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { useFolders } from "../../app/Folders.tsx";
import { gameBrowserHost } from "../../app/game-host.ts";
import { DeckThumbnail } from "../../mtg/index.ts";
import { Button, ConfirmDialog, ErrorLine, ErrorPanel, Icon, IconButton, Loading, Select, TextField } from "../../ui/index.ts";
import { Recap, RenameGame } from "./Recap.tsx";
import styles from "./Recap.module.css";

const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const results = ["All results", "Won", "Lost", "Draw", "Ended"].map(label => ({ value: label, label }));
const result = ({ outcome }: GameHistoryItem) => !outcome ? "Ended" : outcome.kind === "draw" ? "Draw" : outcome.winner === 0 ? "Won" : "Lost";

export function SavedGames({ query }: { query: ReturnType<typeof gameBrowserHost.useSavedGames> }) {
  const { decks } = useFolders();
  const history = useQuery(() => query.data ? api.gameHistory() : Promise.resolve({ games: [] }), [query.data], { resources: [] });
  const [term, setTerm] = useState("");
  const [filter, setFilter] = useState("All results");
  const [count, setCount] = useState(3);
  const [open, setOpen] = useState<{ game: GameHistoryItem; action: "rename" | "recap" | "remove" } | null>(null);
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
  const library = new Map(decks.data?.map(d => [d.id, d.name]));
  const matches = history.data.games.filter(game => (filter === "All results" || result(game) === filter) &&
    [game.title, library.get(game.deckId), ...game.seats.flatMap(s => [...s.commanders, s.deckId && library.get(s.deckId)])]
      .join(" ").toLowerCase().includes(term.trim().toLowerCase()));
  return <section className={styles.history} aria-label="Game history">
    <div className={styles.heading}>
      <h2>Game history</h2>
      <TextField type="search" aria-label="Search game history" placeholder="Game, deck or commander…" value={term}
        onChange={e => { setTerm(e.target.value); setCount(3); }} />
      <Select fitLabel aria-label="Result" options={results} value={filter} onChange={value => { setFilter(value); setCount(3); }} />
    </div>
    {matches.slice(0, count).map(game => {
      const deck = library.get(game.deckId), commander = game.seats[0]?.commanders.join(" + ");
      const title = game.title || deck || commander || (game.seats.length ? "Deleted deck" : "Playtest");
      const meta = [game.title && deck || (commander !== title && commander), !game.seats.length && "From a playtest", !!game.round && `Round ${game.round}`].filter(Boolean);
      return <div className={styles.row} key={game.id}>
        <button className={styles.open} onClick={() => setOpen({ game, action: "recap" })}>
          <span className={styles.thumb}><DeckThumbnail cards={game.seats[0]?.art} className={styles.image} /></span>
          <span className={styles.copy}><strong>{title}</strong><small>{meta.join(", ")}</small></span>
          <span className={styles.result}><strong className={result(game) === "Won" ? styles.won : undefined}>{result(game)}</strong>
            <time dateTime={new Date(game.ended).toISOString()}>{date.format(game.ended)}</time></span>
        </button>
        <IconButton label={`Rename ${title}`} onClick={() => setOpen({ game, action: "rename" })}><Icon name="pencil" /></IconButton>
        <IconButton label={`Remove ${title}`} onClick={() => setOpen({ game, action: "remove" })}><Icon name="trash" /></IconButton>
      </div>;
    })}
    {!matches.length && <div className={styles.more}>No games found. <Button variant="ghost" onClick={() => { setFilter("All results"); setTerm(""); }}>Clear filters</Button></div>}
    {matches.length > 3 && <div className={styles.more}><Button variant="ghost" onClick={() => setCount(count < matches.length ? count + 3 : 3)}>
      {count < matches.length ? "Show older games" : "Show fewer games"}<Icon name="chevronDown" className={count >= matches.length ? styles.up : undefined} />
    </Button></div>}
    {open?.action === "recap" && <Recap gameId={open.game.id} onClose={close} onRename={history.reload} />}
    {open?.action === "rename" && <RenameGame item={open.game} onClose={close} onSave={history.reload} />}
    {open?.action === "remove" && <ConfirmDialog title="Remove this game?" tone="danger" confirmLabel="Remove game" busy={busy}
      onClose={close} onConfirm={() => void remove(open.game.id)}>
      This removes the game and recap from your history and the machine that hosted it. If you reported a problem, that machine keeps a copy.
      {failure && <ErrorLine>Couldn't remove this game. Check your connection and try again.</ErrorLine>}
    </ConfirmDialog>}
  </section>;
}
