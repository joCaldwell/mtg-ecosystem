import { useEffect, useRef } from "react";
import type { PlaytestView } from "../../api/client.ts";
import { logTurns, type TurnCounts } from "./playLog.ts";
import styles from "./PlaytestLog.module.css";

const COUNTS = [["drawn", "drawn"], ["lands", "land", "lands"], ["spells", "spell", "spells"]] as const;
function Counts({ counts, label }: { counts: TurnCounts; label: string }) {
  const parts = COUNTS.filter(([key]) => counts[key] > 0);
  if (!parts.length) return null;
  return <span className={styles.counts} aria-label={label}>
    {parts.map(([key, one, many = one]) => <span key={key}><b>{counts[key]}</b> {counts[key] === 1 ? one : many}</span>)}
  </span>;
}

/** The game's totals pinned above the log, grouped by turn with the newest
 * entry last; each turn heading counts its own draws, lands and spells. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session, stats = s.frame.stats;
  const turns = logTurns(s);
  const log = useRef<HTMLDivElement>(null);
  const size = turns.reduce((n, t) => n + t.lines.length, 0);
  // Newest last: keep the end in view as entries arrive.
  useEffect(() => {
    const el = log.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [size]);
  // Sessions saved before game totals count from the turn they were opened in.
  const since = stats.since_turn;
  return (
    <div className={styles.panel}>
      <dl className={styles.totals} aria-label={since ? `Game totals since turn ${since}` : "Game totals"}>
        {([["Drawn", "drawn"], ["Lands", "lands"], ["Spells", "spells"]] as const).map(([label, key]) => (
          <div key={key}><dt>{label}</dt><dd>{stats[key]}</dd></div>
        ))}
        {since !== null && <span className={styles.since} title={`Counted since turn ${since}`}>since T{since}</span>}
      </dl>
      <div ref={log} className={styles.log} aria-label="Action log">
        {turns.map((turn) => (
          <section key={`${turn.turn}-${turn.lines[0]!.key}`} className={styles.turn}>
            <h3><span>{turn.label}</span><Counts counts={turn.counts} label={`${turn.label} counts`} /></h3>
            <ol>{turn.lines.map((line) => <li key={line.key}>{line.text}</li>)}</ol>
          </section>
        ))}
      </div>
    </div>
  );
}
