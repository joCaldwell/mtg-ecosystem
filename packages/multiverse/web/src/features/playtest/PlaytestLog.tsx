import { useLayoutEffect, useRef } from "react";
import { usePlay } from "@multiverse/game-ui";
import type { PlaytestView } from "../../api/client.ts";
import { logTurns, type LogPart, type TurnCounts } from "./playLog.ts";
import { opponentsOf, printedCard } from "./playModel.ts";
import styles from "./PlaytestLog.module.css";

const COUNTS = [["drawn", "drawn"], ["lands", "land", "lands"], ["spells", "spell", "spells"]] as const;
function Counts({ counts, label }: { counts: TurnCounts; label: string }) {
  const parts = COUNTS.filter(([key]) => counts[key] > 0);
  if (!parts.length) return null;
  return <span className={styles.counts} aria-label={label}>
    {parts.map(([key, one, many = one]) => <span key={key}><b>{counts[key]}</b> {counts[key] === 1 ? one : many}</span>)}
  </span>;
}

/** A card's name in a line: pointing at it shows the card in the table's preview. */
function Part({ part, view }: { part: LogPart; view: PlaytestView }) {
  const play = usePlay();
  if (typeof part === "string") return <>{part}</>;
  const card = printedCard(view, part.oracle);
  return <span className={styles.card} onPointerEnter={(e) => card && play.hover(card, e.currentTarget)}
    onPointerLeave={() => play.hover(null, null)}>{part.name}</span>;
}

/** The game's totals pinned above the log, grouped by turn with the newest
 * entry last; each turn heading counts its own draws, lands and spells and
 * stays opaque at the top of the log's own scroll. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session, stats = s.frame.stats;
  const turns = logTurns(s);
  const log = useRef<HTMLDivElement>(null);
  const size = turns.reduce((n, t) => n + t.lines.length, 0);
  // Newest last: the log opens on the newest turn and keeps the end in view
  // as entries arrive. A turn's stuck heading covers what scrolls under it,
  // so the entry it would cut lines up just below it instead.
  useLayoutEffect(() => {
    const el = log.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    const top = el.getBoundingClientRect().top;
    const turn = Array.from(el.children).find((section) => {
      const box = section.getBoundingClientRect();
      return box.top < top && box.bottom > top;
    });
    const heading = turn?.querySelector("h3")?.getBoundingClientRect();
    if (!turn || !heading) return;
    const under = top + heading.height;
    const cut = Array.from(turn.querySelectorAll("li")).map((li) => li.getBoundingClientRect()).find((box) => box.bottom > under);
    if (cut && cut.top < under) el.scrollTop -= under - cut.top;
  }, [size]);
  // Sessions saved before game totals count from the turn they were opened in.
  const since = stats.since_turn;
  // The turn each opponent was marked out; the kill turn once all of them are.
  const opponents = opponentsOf(view);
  const defeated = opponents.filter((o) => o.defeated_turn !== null);
  const kill = opponents.length && defeated.length === opponents.length ? Math.max(...defeated.map((o) => o.defeated_turn!)) : null;
  return (
    <div className={styles.panel}>
      <div className={styles.totalsBox}>
      <span className={styles.totalsLabel} aria-hidden="true">Game totals</span>
      <dl className={styles.totals} aria-label={since ? `Game totals since turn ${since}` : "Game totals"}>
        {([["Drawn", "drawn"], ["Lands", "lands"], ["Spells", "spells"]] as const).map(([label, key]) => (
          <div key={key}><dt>{label}</dt><dd>{stats[key]}</dd></div>
        ))}
        {kill !== null && <div><dt>Kill turn</dt><dd>{kill}</dd></div>}
        {since !== null && <span className={styles.since} title={`Counted since turn ${since}`}>since T{since}</span>}
      </dl>
      {defeated.length > 0 && <dl className={`${styles.totals} ${styles.defeats}`} aria-label="Out of the game">
        {defeated.map((o) => <div key={o.name}><dt>{o.name}</dt><dd>T{o.defeated_turn}</dd></div>)}
      </dl>}
      </div>
      <div ref={log} className={styles.log} aria-label="Action log">
        {turns.map((turn) => (
          <section key={`${turn.turn}-${turn.lines[0]!.key}`} className={styles.turn}>
            <h3><span>{turn.label}</span><Counts counts={turn.counts} label={`${turn.label} counts`} /></h3>
            <ol>{turn.lines.map((line) => <li key={line.key}>{line.parts.map((part, i) => <Part key={i} part={part} view={view} />)}</li>)}</ol>
          </section>
        ))}
      </div>
    </div>
  );
}
