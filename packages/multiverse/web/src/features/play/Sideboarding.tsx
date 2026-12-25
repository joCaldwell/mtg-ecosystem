import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useEffect, useRef, useState } from "react";
import { api, ApiError, errorWords, type MatchView } from "../../api/client.ts";
import { useQuery } from "../../api/useQuery.ts";
import { gameBrowserHost, nextMatchGame } from "../../app/game-host.ts";
import { seatDeck } from "../../domain/gameHistory.ts";
import { move, pilesOf, type Moves, type Pile, type PileView } from "../../domain/sideboarding.ts";
import { CardImage, ManaCost, useCardHover } from "../../mtg/index.ts";
import { Button, Dialog, ErrorLine, ErrorPanel, Icon, Loading, Segmented, useLocalStorage } from "../../ui/index.ts";
import { SeatLayout } from "./FriendsLobby.tsx";
import { admissionMessage, matchGame, matchScore } from "./GameLaunch.tsx";
import styles from "./Sideboarding.module.css";

/** What the player changed but has not started with, so a look at the last board loses none of it. */
let draft: { key: string; moves: Moves; first: boolean } | null = null;

const NAMES: Record<Pile, string> = { deck: "Deck", sideboard: "Sideboard" };

function Cards({ pile, view, list, disabled, onMove }: { pile: Pile; view: PileView; list: boolean; disabled: boolean; onMove(id: string, to: Pile): void }) {
  const hover = useCardHover();
  const to = pile === "deck" ? "sideboard" : "deck";
  return <section aria-label={NAMES[pile]}>
    <h3 className={styles.head}>{NAMES[pile]} <span role="status" data-wrong={view.problem ? "" : undefined}>{view.count} / {view.of}{view.problem && `, ${view.problem}`}</span></h3>
    <div className={list ? styles.rows : styles.tiles}>{view.cards.map(({ card, count, change }) => {
      const changed = change !== 0 && <span className={styles.change} data-in={change > 0 || undefined}>{change > 0 ? `+${change}` : `−${-change}`}</span>;
      return <button key={card.oracle_id} type="button" className={list ? styles.row : styles.tile} disabled={disabled} aria-disabled={!count || undefined}
        aria-label={`${card.name}, ${count} in the ${pile}. Move one to the ${to}`} onClick={() => { if (count) onMove(card.oracle_id, to); }}
        {...(list ? hover({ ...card, oracle_text: "", power: null, toughness: null, loyalty: null }) : {})}>
        {list ? <><span className={styles.n}>{count}</span><span className={styles.name}>{card.name}</span>{changed}<span className={styles.cost}><ManaCost cost={card.mana_cost} /></span></>
          : <><CardImage name={card.name} card={{ ...card, oracle_text: "", power: null, toughness: null, loyalty: null }} />{changed}{count !== 1 && <span className={styles.count}>×{count}</span>}</>}
      </button>;
    })}</div>
  </section>;
}

/** What a match asks its player before a game: who goes first when that is
 * theirs to say, and from the second game on, what to swap. `after` is the
 * game just played, whose result the site may still be saving. */
export function Sideboarding({ matchId, after, back, beforeStart, onClose }: {
  matchId: string; after?: string; back: string; beforeStart?: () => Promise<void>; onClose(): void;
}) {
  const [asked, setAsked] = useState(0);
  const query = useQuery(() => api.getMatch(matchId).then(({ match }) => match).finally(() => setAsked(n => n + 1)), [matchId], { resources: [] });
  const match = query.data;
  const saving = !!match && !match.closed && !match.next && match.games.at(-1)?.id === after;
  useEffect(() => {
    if (!saving) return;
    const timer = setTimeout(query.reload, 1_000);
    return () => clearTimeout(timer);
    // Asked again after a failed answer too.
  }, [saving, asked, query.reload]);
  if (match?.next) return <Next key={`${match.id}:${match.next.number}`} match={{ ...match, next: match.next }} back={back} beforeStart={beforeStart} onClose={onClose} reload={query.reload} />;
  const running = match && !match.closed && !saving ? match.games.at(-1) : undefined;
  return <Dialog title="Sideboarding" onClose={onClose}>
    {query.error && !match ? <ErrorPanel title="Couldn't open this match" onRetry={query.reload}>{query.error}</ErrorPanel>
      : running ? <div className={styles.over}><p>Game {running.number} of this match has started.</p>
          <Button variant="primary" onClick={() => { onClose(); gameBrowserHost.navigateGame(running.id); }}>Open game {running.number}</Button></div>
      : match?.closed ? <div className={styles.over}><p>This match is over.</p><Button onClick={onClose}>{back}</Button></div>
      : <Loading />}
  </Dialog>;
}

function Next({ match, back, beforeStart, onClose, reload }: {
  match: MatchView & { next: NonNullable<MatchView["next"]> }; back: string; beforeStart?: () => Promise<void>; onClose(): void; reload(): void;
}) {
  const { number, after, choose, pool } = match.next;
  const key = `${match.id}:${number}`, kept = draft?.key === key ? draft : null;
  const [moves, setMoves] = useState<Moves>(kept?.moves ?? {});
  const [first, setFirst] = useState(kept?.first ?? true);
  const [layout, setLayout] = useLocalStorage("play.sideboarding", value => value === "list" ? "list" : "gallery", String);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const request = useRef<{ body: string; id: string } | null>(null);
  useEffect(() => { draft = { key, moves, first }; }, [key, moves, first]);
  const piles = pool && pilesOf(pool, moves, formatOf(match.format));
  const wrong = !!piles && !!(piles.deck.problem || piles.sideboard.problem);
  const title = matchGame(match.length, number), { wins } = matchScore(match);
  async function start() {
    setBusy(true); setError("");
    const pile = (which: Pile) => piles![which].cards.flatMap(({ card, count }) => count ? [{ oracle_id: card.oracle_id, quantity: count }] : []);
    const choice = { after, ...(piles && { deck: pile("deck"), sideboard: pile("sideboard") }), ...(choose && { first }) };
    // Without an answer the same start is sent again under its id, so it can't begin two games.
    const body = JSON.stringify(choice);
    if (request.current?.body !== body) request.current = { body, id: crypto.randomUUID() };
    try {
      await beforeStart?.();
      const result = await nextMatchGame(match.id, { ...choice, request_id: request.current.id });
      if (result.game) {
        draft = null;
        onClose();
        gameBrowserHost.navigateGame(result.game.id, result.opening, result.game);
        return;
      }
      request.current = null;
      setError(admissionMessage(result.admission));
      // Cards the rules no longer take end the match.
      reload();
    } catch (failure) {
      setError(errorWords(failure));
      if (failure instanceof ApiError && failure.status > 0 && failure.status < 500) { request.current = null; reload(); }
    }
    setBusy(false);
  }
  return <Dialog title={title} hideHeader width="gallery" busy={busy} onClose={onClose} bodyClassName={styles.body}>
    <div className={styles.top}>
      <Button variant="ghost" disabled={busy} onClick={onClose}><Icon name="back" />{back}</Button>
      {piles && <span className={styles.tools}>
        <Button variant="ghost" icon={<Icon name="undo" />} disabled={busy || !Object.values(moves).some(Boolean)} onClick={() => setMoves({})}>Reset</Button>
        <SeatLayout label="Card layout" value={layout} onChange={setLayout} />
      </span>}
    </div>
    <div className={styles.lead}>
      <h2>{title}</h2>
      {number > 1 ? <p className={styles.score}><span>You <b>{wins[0]}</b></span><span>{seatDeck(match.seats[1]) || "Opponent"} <b>{wins[1]}</b></span></p>
        : <p className={styles.score}>You choose who goes first.</p>}
      {choose && <Segmented label="Who goes first" disabled={busy} value={first ? "first" : "second"} onChange={value => setFirst(value === "first")}
        options={[{ value: "first", label: "Go first" }, { value: "second", label: "Go second" }]} />}
      <Button variant="primary" data-autofocus disabled={busy || wrong} icon={<Icon name="play" />} onClick={() => void start()}>{busy ? "Starting…" : `Start game ${number}`}</Button>
    </div>
    {error && <ErrorLine>{error}</ErrorLine>}
    {piles && (["deck", "sideboard"] as const).map(pile => <Cards key={pile} pile={pile} view={piles[pile]} list={layout === "list"} disabled={busy}
      onMove={(id, to) => setMoves(now => move(now, id, to))} />)}
  </Dialog>;
}
