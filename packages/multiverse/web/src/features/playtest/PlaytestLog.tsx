import { useEffect, useRef } from "react";
import type { PlaytestView } from "../../api/client.ts";
import { logTurns, turnStats } from "./playLog.ts";
import styles from "./PlaytestLog.module.css";

/** This turn's and the game's counts above the log, grouped by turn with the
 * newest entry last. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session;
  const turns = logTurns(s), stats = turnStats(s);
  const end = useRef<HTMLDivElement>(null);
  const size = turns.reduce((n, t) => n + t.lines.length, 0);
  useEffect(() => end.current?.scrollIntoView({ block: "end" }), [size]);
  const rows = [["Drawn", "drawn"], ["Lands", "lands"], ["Spells", "spells"]] as const;
  return (
    <div className={styles.panel}>
      <table className={styles.stats}>
        <thead><tr><th scope="col"><span className="visually-hidden">Count</span></th><th scope="col">This turn</th><th scope="col">Game</th></tr></thead>
        <tbody>
          {rows.map(([label, key]) => (
            <tr key={key}><th scope="row">{label}</th><td>{stats.turn[key]}</td><td>{stats.total[key]}</td></tr>
          ))}
        </tbody>
      </table>
      <div className={styles.log} aria-label="Action log">
        {turns.map((turn) => (
          <section key={`${turn.turn}-${turn.lines[0]!.key}`} className={styles.turn}>
            <h3>{turn.label}</h3>
            <ol>{turn.lines.map((line) => <li key={line.key}>{line.text}</li>)}</ol>
          </section>
        ))}
        <div ref={end} />
      </div>
    </div>
  );
}
