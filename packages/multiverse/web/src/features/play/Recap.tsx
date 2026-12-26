import { useEffect, useRef, useState } from "react";
import { api, errorWords, type GameHistoryItem, type GameRecap, type GameRound, type MatchSummary } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { usePlaySetup } from "../../app/PlaySetup.tsx";
import { useFolders } from "../../app/Folders.tsx";
import { gameBrowserHost, navigateReplay, playAgain, type ReplayLink } from "../../app/game-host.ts";
import { href, navigate } from "../../app/routes.ts";
import { gameResult, resultFor, seatDeck } from "../../domain/gameHistory.ts";
import { useLobbyRematch } from "../../app/useLobbyRematch.ts";
import { Avatar, DeckArt, DeckThumbnail } from "../../mtg/index.ts";
import { Button, ButtonLink, Dialog, ErrorLine, ErrorPanel, Icon, IconButton, Loading, Segmented, TextArea, TextField, Toolbar, useToast } from "../../ui/index.ts";
import { admissionMessage, matchScore, opened, REPORT_NOTE_MAX, ReportForm, seatNames, useReport } from "./GameLaunch.tsx";
import { RecapGraph, stats } from "./RecapGraph.tsx";
import { replayUpload } from "./replay-uploads.ts";
import styles from "./Recap.module.css";

export function RenameGame({ item, onSave, onClose }: { item: { id: string; title?: string | null }; onSave?(): void; onClose(): void }) {
  const [title, setTitle] = useState(item.title ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function save() {
    setBusy(true);
    try { await api.renameGame(item.id, title); onSave?.(); onClose(); }
    catch (e) { setError(errorWords(e)); setBusy(false); }
  }
  return <Dialog title="Rename game" onClose={onClose} busy={busy}>
    <form className={styles.form} onSubmit={e => { e.preventDefault(); void save(); }}>
      <TextField aria-label="Game name" data-autofocus maxLength={100} placeholder="Use deck name" value={title} onChange={e => setTitle(e.target.value)} />
      {error && <ErrorLine>{error}</ErrorLine>}
      <div className={styles.actions}><Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={busy}>Save</Button></div>
    </form>
  </Dialog>;
}

function DeckAfterGame({ data, name }: { data: GameRecap; name?: string }) {
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { toast } = useToast();
  const deckId = data.item.deckId;
  async function save() {
    if (deckId === undefined || !note?.trim()) return;
    setBusy(true);
    try {
      await api.addMemory({ scope: "deck", deck_id: deckId, text: note.trim() });
      setNote(null);
      toast("Saved to deck memories");
    } catch (e) { setError(errorWords(e)); }
    finally { setBusy(false); }
  }
  return <section className={styles.deck}>
    <div className={styles.heading}>
      <strong>{name ?? "Original deck unavailable"}</strong>
      {deckId !== undefined && name && <>
        {note === null && <Button onClick={() => setNote("")}>Add note</Button>}
        <ButtonLink href={href({ page: "deck", deckId })}><Icon name="decks" />Open deck</ButtonLink>
      </>}
    </div>
    {note !== null && <form className={styles.form} onSubmit={e => { e.preventDefault(); void save(); }}>
      <TextArea aria-label="Deck note" autoFocus value={note} disabled={busy} placeholder="What would you change next time?" onChange={e => setNote(e.target.value)} />
      {error && <ErrorLine>{error}</ErrorLine>}
      <div className={styles.actions}>
        <Button variant="ghost" disabled={busy} onClick={() => { setNote(null); setError(""); }}>Cancel</Button>
        <Button type="submit" disabled={busy || !note.trim()} variant="primary">Save to deck memories</Button>
      </div>
    </form>}
    {!!data.cards.length && <details>
      <summary>Deck as played</summary>
      <ul className={styles.cards}>{[...data.cards].sort((a, b) => a.name.localeCompare(b.name)).map((card, i) =>
        <li key={i}>{card.quantity} {card.name}{card.role !== "card" && <small> ({card.role})</small>}</li>)}</ul>
    </details>}
  </section>;
}

const reasons: Record<string, string> = {
  commander_damage: "Commander damage", life: "Out", poison: "Poison", failed_draw: "Empty library",
  effect: "Card effect", conceded: "Conceded",
};

type SeatName = (seat: number) => string;
/** The reader is "You", everybody else goes by the name they had at the table. */
function seatNamer({ game, item }: GameRecap): SeatName {
  const names = seatNames(game);
  return seat => seat === item.viewer ? "You" : names[seat] ?? `Seat ${seat + 1}`;
}
/** A bot won in a person's seat: nobody's win, the reader's neither once they had left. */
const botWon = ({ outcome, seats, viewer, result }: GameHistoryItem) =>
  outcome?.kind === "win" && (seats[outcome.winner]?.played_by === "bot" || outcome.winner === viewer && result !== "won");

function Players({ data, name }: { data: GameRecap; name: SeatName }) {
  const { item, rounds } = data;
  const final = rounds.at(-1);
  const numbers = final?.seats.map(p => p.seat) ?? item.seats.map((_, i) => i);
  if (!numbers.length) return null;
  const columns = final?.seats.some(p => p.totals) ? stats : [];
  return <div className={styles.matrix}>
    <table>{final && !final.final && <caption>Last recorded {final.round ? `at round ${final.round}` : "during setup"}</caption>}<thead><tr><th>Players</th>{final && <th>Life</th>}{columns.map(s => <th key={s.value}>{s.label}</th>)}</tr></thead>
      <tbody>{numbers.map(i => {
        const player = final?.seats.find(s => s.seat === i);
        const won = item.outcome?.kind === "win" && item.outcome.winner === i && !botWon(item);
        const seat = item.seats[i];
        return <tr key={i}>
          <th scope="row"><div className={styles.seat}>
            {!!seat?.art.length && <DeckThumbnail cards={seat.art} className={styles.image} />}
            <span><strong>{name(i)}</strong>{won && <span className={styles.won}> — Winner</span>}
              {player?.out && <small> — {reasons[player.reason ?? ""] ?? "Out"}</small>}
              <small className={styles.commander}>{seatDeck(seat)}</small></span>
          </div></th>
          {final && <td>{player?.life ?? "—"}</td>}
          {columns.map(s => <td key={s.value}>{player?.totals?.[s.value] ?? "—"}</td>)}
        </tr>;
      })}</tbody>
    </table>
  </div>;
}

function verdict({ item, game }: GameRecap, name: SeatName) {
  if (item.outcome?.kind === "draw") return "Draw";
  if (item.outcome?.kind === "win") {
    const winner = item.outcome.winner, deck = seatDeck(item.seats[winner]);
    if (botWon(item)) return `A bot won with ${winner === item.viewer ? "your" : `${name(winner)}’s`} deck`;
    return name(winner) + " won" + (deck ? " with " + deck : "");
  }
  if (game.state !== "interrupted") return game.state === "completed" ? "Game complete" : "Waiting for the final result…";
  switch (game.pause) {
    case "owner_ended": return "Ended without a result";
    case "rule_fault": return "Interrupted by a rules error";
    case "person_gone": return "No players left";
    case "human_timeout": return game.shared ? "The last player timed out" : "Decision timed out";
    case "lifetime_exceeded": return "Game timed out";
    default: return "Game interrupted";
  }
}

/** How the match stands, once `games` are played. */
function matchVerdict({ item }: GameRecap, games: MatchSummary["games"], name: SeatName) {
  const { wins: [you = 0, they = 0], decided } = matchScore({ ...item.match!, games });
  if (!decided) return item.match!.closed ? `Match ended ${you}–${they}` : `Match ${you}–${they}`;
  return you > they ? `You won the match ${you}–${they}` : `${seatDeck(item.seats[1]) || name(1)} won the match ${they}–${you}`;
}

function finish({ rounds, item }: GameRecap, name: SeatName) {
  const { viewer } = item;
  if (item.result === "lost") {
    const index = rounds.findIndex(r => r.seats.some(s => s.seat === viewer && s.out));
    if (index < 0) return null;
    const round = rounds[index], reason = round.seats.find(s => s.seat === viewer)?.reason;
    const exact = round.round === 1 || (index > 0 && rounds[index - 1].round === round.round - 1 &&
      rounds[index - 1].seats.some(s => s.seat === viewer && !s.out));
    const when = round.round === 0 ? "during setup" : `${exact ? "in" : "by"} round ${round.round}`;
    if (reason === "conceded") return `You conceded ${when}.`;
    if (reason === "commander_damage") return `You lost to commander damage ${when}.`;
    if (reason === "poison") return `You lost to poison ${when}.`;
    if (reason === "failed_draw") return `You tried to draw from an empty library ${when}.`;
    return `You went out ${when}.`;
  }
  const last = rounds.at(-1);
  const out = last?.seats.filter(p => p.out && !rounds.at(-2)?.seats.find(s => s.seat === p.seat)?.out) ?? [];
  if (!last?.final || !out.length || rounds.at(-2)?.round !== last.round - 1) return null;
  return out.map(p => {
    const who = name(p.seat);
    switch (p.reason) {
      case "life": return `${who} finished at ${p.life} life.`;
      case "failed_draw": return `${who} tried to draw from an empty library.`;
      case "commander_damage": return `${who} lost to commander damage.`;
      case "poison": return `${who} lost to poison.`;
      case "conceded": return `${who} conceded.`;
      default: return "";
    }
  }).filter(Boolean).join(" ");
}

function replayCoverage(rounds: readonly number[]) {
  const sorted = Array.from(new Set(rounds)).sort((a, b) => a - b);
  if (!sorted.length) return "";
  const parts: string[] = [];
  let i = 0;
  if (sorted[0] === 0) { parts.push("opening"); i = 1; }
  while (i < sorted.length) {
    const start = sorted[i]!;
    let end = start;
    while (i + 1 < sorted.length && sorted[i + 1] === end + 1) { end = sorted[++i]!; }
    parts.push(start === end ? `round ${start}` : `rounds ${start}–${end}`);
    i++;
  }
  return parts.join(", ");
}

/** One game's recap, or a match's with a way to each of its games. `gameId` is the one it opens on. */
export function Recap({ gameId: opened, ...props }: Parameters<typeof OneRecap>[0]) {
  const [gameId, setGameId] = useState(opened);
  // Only the game it opened on is the one still on the table.
  const { finalBoard, replay, beforeLoad, beforeRematch, ...rest } = props;
  return <OneRecap {...rest} gameId={gameId} atTable={finalBoard !== undefined} onGame={setGameId} {...(gameId === opened ? { finalBoard, replay, beforeLoad, beforeRematch } : {})} />;
}

function OneRecap({ gameId, onClose, onRename, finalBoard, replay, noReplay, beforeLoad, beforeRematch, atTable, onGame }: {
  atTable?: boolean; onGame?(id: string): void;
  gameId: string; onClose(): void; onRename?(): void; finalBoard?: GameHistoryItem["outcome"]; replay?: ReplayLink; noReplay?: boolean; beforeLoad?: () => Promise<void>; beforeRematch?: () => Promise<void>;
}) {
  const recap = useQuery(async () => { await beforeLoad?.(); return api.recap(gameId); }, [gameId], { resources: [] });
  const report = useReport(gameId, REPORT_NOTE_MAX, api.reportGame);
  const { decks } = useFolders();
  const { resetLineup } = usePlaySetup();
  const [editing, setEditing] = useState(false);
  const [starting, setBusy] = useState(false);
  const [error, setError] = useState("");
  const request = useRef<string | null>(null);
  // Until another game of the match has loaded, the last one stays in view.
  const saved = recap.data, loadingGame = !!saved && saved.item.id !== gameId;
  const busy = starting || loadingGame && !recap.error;
  const pending = saved && !loadingGame && !["completed", "interrupted"].includes(saved.game.state);
  const friends = useLobbyRematch(saved?.game.lobby_id, !loadingGame && !pending ? saved?.item.id : undefined, "recap", beforeRematch);
  useEffect(() => {
    if (!pending || recap.error) return;
    // The table has seen the end, so the site has it in a moment; a game that others play on may take an hour.
    const timer = setTimeout(recap.reload, finalBoard ? 2500 : 15_000);
    return () => clearTimeout(timer);
  }, [pending, saved, finalBoard, recap.error, recap.reload]);
  // The table's upload may still be under way: its replay shows once it has landed.
  useEffect(() => {
    let current = true;
    void replayUpload(gameId)?.then(() => { if (current) recap.reload(); }, () => {});
    return () => { current = false; };
  }, [gameId, recap.reload]);
  // The seat sees the result before the host saves it. Preview it only
  // in this recap while the saved game still controls rematch eligibility.
  const data = saved && pending && finalBoard && !saved.item.outcome
    ? { ...saved, item: { ...saved.item, outcome: finalBoard, result: saved.item.result ?? resultFor(saved.item.viewer, finalBoard) } } : saved;
  if (!data) return <Dialog title="Game recap" onClose={onClose}>{recap.error ?
    <ErrorPanel title="Couldn't open this recap" onRetry={recap.reload}>{recap.error}</ErrorPanel> : <Loading />}</Dialog>;
  const { game, item, rounds } = data;
  const deck = decks.data?.find(d => d.id === item.deckId);
  const name = item.preconName ?? deck?.name;
  const nameOf = seatNamer(data);
  // A lineup of people is not one the reader can set up alone.
  const selection = game.shared ? undefined : "precon" in game.deck ? { precon: game.deck.precon, format: game.format } : deck && { deckId: deck.id };
  const games = item.match?.games.map(g => g.id === game.id && !g.outcome ? { ...g, outcome: item.outcome } : g);
  const wonMatch = !!item.match && !!games && (score => score.decided && score.wins[0]! > score.wins[1]!)(matchScore({ ...item.match, games }));
  const title = item.title || name || seatDeck(item.seats[item.viewer]) || "Game recap";
  const winner = item.outcome?.kind === "win" ? item.outcome.winner : item.viewer;
  const youWon = item.result === "won";
  const same = data.rematch;
  const exchange = (item.outcome || item.result) && finish(data, nameOf);
  const replayLink: ReplayLink | undefined = replay
    ? { ...replay, saved: Boolean(replay.saved || data.replay) }
    : data.replay && data.replay.rounds.length
      ? { rounds: data.replay.rounds, partial: data.replay.partial, saved: true, watch: round => navigateReplay(item.id, round) }
      : undefined;
  const coverage = replayLink?.partial ? replayCoverage(replayLink.rounds) : "";
  const replayNote = replayLink
    ? replayLink.saved
      ? (coverage ? `Recorded ${coverage}.` : "")
      : `${coverage ? `Recorded ${coverage}. ` : ""}Replay expires when you leave or reload the table.`
    : noReplay ? "A replay isn’t available for this game." : "";
  function watch(round?: number) {
    onClose();
    replayLink?.watch(round);
  }
  async function rematch() {
    setBusy(true); setError("");
    request.current ??= crypto.randomUUID();
    try {
      // One game stands for the match, so a retry from another of its games is the same request.
      const result = await playAgain(item.match?.games[0]?.id ?? gameId, request.current);
      const next = opened(result);
      if (next) { gameBrowserHost.navigateGame(next.id, result.opening, next); return; }
      if (result.match) { onClose(); gameBrowserHost.navigateMatch(result.match); return; }
      setError(result.game ? "Check the current game on Play." : admissionMessage(result.admission));
      request.current = null;
    } catch (e) { setError(errorWords(e)); }
    setBusy(false);
  }
  return <Dialog title="Game recap" width="wide" hideHeader busy={starting} onClose={onClose} bodyClassName={styles.body}>
    <DeckArt cards={item.seats[winner]?.art} variant="banner" named priority="high">
      <div className={styles.hero}>
        <div className={styles.back}><Button variant="glass" disabled={starting} onClick={onClose}><Icon name="back" />{atTable ? "Final board" : "Back"}</Button></div>
        <div className={styles.verdict} data-won={(games ? wonMatch : youWon) || undefined}>{games ? matchVerdict(data, games, nameOf) : verdict(data, nameOf)}{!games && !!item.round && rounds.at(-1)?.final && <span>Round {item.round}</span>}</div>
        <div className={styles.title}><h2>{title}</h2><IconButton label="Rename game" onClick={() => setEditing(true)}><Icon name="pencil" /></IconButton></div>
        {exchange && <p>{exchange}</p>}
        {(selection || same || replayLink || friends) && <Toolbar label="Game actions" className={styles.play}>
          {friends && <>
            <Button variant="primary" disabled={friends.busy} onClick={friends.join}><Icon name="retry" />Rematch</Button>
            {friends.players.length > 0 && <span role="status" className={styles.again}>
              {friends.players.map(p => <Avatar key={p.handle} name={p.handle} art={p.art} online />)}
              {friends.note}
            </span>}
          </>}
          {replayLink && <Button variant={friends ? "ghost" : "primary"} disabled={busy} onClick={() => watch()}><Icon name="play" />{replayLink.partial ? "Watch partial replay" : "Watch replay"}</Button>}
          {same && <Button variant={replayLink ? "ghost" : "primary"} disabled={busy || !!pending} onClick={() => void rematch()}><Icon name="retry" />{starting ? "Starting…" : "Rematch"}</Button>}
          {selection && <Button variant="ghost" disabled={busy} onClick={() => {
            onClose();
            resetLineup(game.format, game.from_board ? undefined : game.seats.length);
            navigate({ page: "play", ...selection, server: game.server });
          }}>{same ? "New opponents" : "Set up new game"}</Button>}
        </Toolbar>}
        {replayNote && <small className={styles.replayNote}>{replayNote}</small>}
      </div>
    </DeckArt>
    <div className={styles.inside}>
      {games && games.length > 1 && <Segmented className={styles.games} label="Game" value={gameId} disabled={starting} onChange={id => onGame?.(id)}
        options={games.map(g => ({ value: g.id, label: `Game ${g.number}: ${gameResult({ result: resultFor(item.viewer, g.outcome) }).toLowerCase()}` }))} />}
      {(error || recap.error) && <ErrorLine>{error || recap.error}</ErrorLine>}
      {!game.from_board && !same && selection && <small>The original lineup changed. Set up a new game with your current decks.</small>}
      {rounds.length > 1 && <RecapGraph rounds={rounds} seats={item.seats} name={nameOf} replay={busy || !replayLink ? undefined : { ...replayLink, watch }} />}
      <Players data={data} name={nameOf} />
      <DeckAfterGame data={data} name={name} />
      {game.reportable && <div className={styles.report}>
        {report.form ? <ReportForm report={report} /> : <Button variant="ghost" onClick={report.open}>Report a problem</Button>}
      </div>}
    </div>
    {editing && <RenameGame item={item} onClose={() => setEditing(false)} onSave={() => { recap.reload(); onRename?.(); }} />}
  </Dialog>;
}
