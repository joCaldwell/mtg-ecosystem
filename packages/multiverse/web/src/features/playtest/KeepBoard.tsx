import { useEffect, useRef, useState } from "react";
import { api, errorWords, type GameBoard, type PlaytestAction, type PlaytestView, type TokenPrinting } from "../../api/client.ts";
import { Button, Dialog, ErrorLine, Loading } from "../../ui/index.ts";
import { keepBoard, keepNeeds, notNowWords, type LostRow } from "./keepBoard.ts";
import styles from "./KeepBoard.module.css";

type BoardAction = Extract<PlaytestAction, { type: "board" }>;
type Ready = Extract<GameBoard, { state: "ready" }>;
interface Plan { board: Ready; playtest: PlaytestView; action: BoardAction; rows: LostRow[]; moment: { turn: string; phase: string } }
/** The most makers one token read takes (`TOKEN_PRINTINGS_LIMIT`). */
const PER_READ = 100;

/** Why the board can't be kept at this moment, in words; `fault`: a rules error stopped the game. */
export async function notNow(gameId: string, fault: boolean): Promise<string | null> {
  try {
    const { not_now } = await api.gameBoardReady(gameId);
    return not_now && notNowWords(not_now, fault);
  } catch (error) { return errorWords(error); }
}

/** When the board a game stopped at a limit kept is from; null when it kept none. */
export async function kept(gameId: string, deckId: number): Promise<Plan["moment"] | null> {
  const found = await plan(gameId, deckId, () => null, false);
  if (typeof found !== "string") return found.moment;
  if (found === notNowWords("nothing_kept", false)) return null;
  throw new Error(found);
}
/** The game's board as the playtest would take it now, or why it can't. */
async function plan(gameId: string, deckId: number, round: () => number | null, fault: boolean): Promise<Plan | string> {
  // The round as the board arrives: the game goes on while the rest is read.
  const [{ board, at }, held] = await Promise.all([api.gameBoard(gameId).then(({ board }) => ({ board, at: round() })), api.getPlaytest(deckId)]);
  if (board.state === "not_now") return notNowWords(board.reason, fault);
  const playtest = "playtest" in held ? held.playtest : null;
  if (!playtest) return "This deck's playtest is gone, so there is nowhere to keep the board.";
  const needs = keepNeeds(playtest.session, board.export);
  const [cards, made, decks] = await Promise.all([
    Promise.all(needs.cards.map(async (id) => [id, (await api.tableCard(id)).card] as const)),
    Promise.all(Array.from({ length: Math.ceil(needs.makers.length / PER_READ) }, (_, n) => api.tokensMadeBy(needs.makers.slice(n * PER_READ, (n + 1) * PER_READ)))),
    needs.decks ? api.listDecks() : [],
  ]);
  const printings: Record<string, TokenPrinting[]> = Object.assign({}, ...made.map(({ creators }) => creators));
  const kept = keepBoard({ session: playtest.session, started: board.started, kept: board.export,
    // The round may be past a board the game kept earlier.
    round: board.before ? null : at, cards: Object.fromEntries(cards), printings,
    decks: Object.fromEntries(decks.map(({ id, name }) => [id, name])), game: gameId, newId: () => crypto.randomUUID() });
  return { board, playtest, ...kept };
}
/** A value as text, whatever order its fields came in. */
const plain = (value: unknown) => JSON.stringify(value, (_, x: unknown) => x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => a < b ? -1 : 1)) : x);
/** Whether the playtest already holds this board: kept before, though its
 * answer was lost or the game never ended. */
const landed = ({ session: { frame } }: PlaytestView, kept: BoardAction["frame"]) =>
  (Object.keys({ lands_played: 0, effects: 0, ...kept }) as (keyof typeof kept)[]).every((key) => plain(frame[key]) === plain(kept[key]));

/** "Switch rules off, keep this board": what the playtest can't hold, then the
 * playtest takes the board, and only then the game ends. */
export function KeepBoard({ gameId, deckId, fault, round, end, onDone, onClose }: {
  gameId: string; deckId: number;
  /** A rules error stopped the game. */
  fault: boolean;
  /** The round being played now, as the game's view gives it. */
  round: () => number | null;
  end: () => Promise<void>; onDone: () => void; onClose: () => void;
}) {
  const [shown, setShown] = useState<Plan | null>(null), [busy, setBusy] = useState(false), [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState(false), mounted = useRef(true);
  useEffect(() => { mounted.current = true; void load(); return () => { mounted.current = false; }; }, []); // eslint-disable-line react-hooks/exhaustive-deps
  /** Reads the board as it is now; null when it can't be kept, which it says. */
  async function load(): Promise<Plan | null> {
    setProblem(null);
    try {
      const now = await plan(gameId, deckId, round, fault);
      if (!mounted.current) return null;
      if (typeof now === "string") { setShown(null); setProblem(now); return null; }
      setShown(now);
      return now;
    } catch (error) {
      if (mounted.current) setProblem(`Couldn't read the game's board. ${errorWords(error)}`);
      return null;
    }
  }
  async function keep() {
    setBusy(true);
    let has = saved;
    try {
      if (!has) {
        const now = await load();
        if (!now) return;
        // What the player agreed to is what is kept.
        if (JSON.stringify(now.board) !== JSON.stringify(shown?.board)) return setProblem("The game moved on. Check the list again.");
        const { session } = now.playtest;
        if (!landed(now.playtest, now.action.frame)) await api.playtestAction(deckId, session.id, session.version, now.action);
        has = true;
        if (mounted.current) setSaved(true);
      }
      await end();
      if (mounted.current) onDone();
    } catch (error) {
      if (mounted.current) setProblem(has ? `Your playtest has this board, but the game hasn't ended. ${errorWords(error)}` : `Your playtest couldn't take the board, so the game hasn't ended. ${errorWords(error)}`);
    } finally { if (mounted.current) setBusy(false); }
  }
  return <Dialog title="Switch the rules off and keep this board?" busy={busy} onClose={onClose} footer={<>
    <Button variant="ghost" disabled={busy} data-autofocus="" onClick={onClose}>Cancel</Button>
    {shown || saved ? <Button variant="primary" tone="cut" aria-disabled={busy || undefined} onClick={() => { if (!busy) void keep(); }}>{saved ? "End game" : "End game, keep board"}</Button>
      : problem !== notNowWords("nothing_kept", fault) && <Button variant="primary" disabled={!problem} onClick={() => void load()}>Try again</Button>}
  </>}>
    {shown ? <div className={styles.body}>
      {shown.board.before && <p>Keeps the board from {shown.moment.turn}, {shown.moment.phase}, before the {shown.board.before}.</p>}
      <p>This game ends and can't be resumed. Its board opens in your playtest, where one Undo takes it back.</p>
      {shown.rows.length ? <section aria-label="What the playtest can't hold"><h3>What the playtest can't hold</h3><ul>{shown.rows.map((row) => <li key={`${row.title} ${row.reason} ${row.source}`}>
        <b>{row.count > 1 ? `${row.count} × ${row.title}` : row.title}</b><span>{row.reason}{row.source && ` From ${row.source}.`}</span></li>)}</ul></section>
        : <p>Everything on this board comes along.</p>}
      <p>This turn's history starts fresh.</p>
    </div> : !problem && <Loading />}
    {problem && <ErrorLine>{problem}</ErrorLine>}
  </Dialog>;
}
export default KeepBoard;
