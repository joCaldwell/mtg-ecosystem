import { useState, type PointerEvent } from "react";
import type { GameRound } from "../../api/client.ts";
import type { ReplayLink } from "../../app/game-host.ts";
import { Button, Icon, IconButton, Select } from "../../ui/index.ts";
import styles from "./Recap.module.css";

export const stats = [
  { value: "damage", label: "Damage dealt" }, { value: "drawn", label: "Cards drawn" },
  { value: "spells", label: "Spells cast" }, { value: "gained", label: "Life gained" },
] as const;
export const seatName = (seat: number) => seat ? `Seat ${seat + 1}` : "You";
const label = (n: number) => n === 0 ? "Opening" : `Round ${n}`;
const colors = ["var(--brand)", "var(--identity-g)", "var(--mana-b-ring)", "var(--identity-r)"];

export function RecapGraph({ rounds, replay }: { rounds: GameRound[]; replay?: ReplayLink }) {
  const [metric, setMetric] = useState("life");
  const [focus, setFocus] = useState<number | null>(null);
  const [at, setAt] = useState<number | null>(null);
  const first = rounds[0]!.round, last = rounds.at(-1)!.round;
  const round = at ?? last;
  const options = [{ value: "life", label: "Life totals" }, ...(rounds.some(r => r.seats.some(s => s.totals)) ? stats : [])];
  const series = Array.from(new Set(rounds.flatMap(r => r.seats.map(s => s.seat)))).map(seat => {
    const points = new Map<number, number>();
    for (const r of rounds) {
      const player = r.seats.find(p => p.seat === seat);
      if (!player) continue;
      const v = metric === "life" ? player.life : player.totals?.[metric as typeof stats[number]["value"]];
      if (v !== undefined) points.set(r.round, v);
      if (player.out) break;
    }
    return { seat, points };
  });
  const values = series.flatMap(s => [...s.points.values()]);
  const low = Math.min(0, ...values), high = Math.max(1, ...values);
  const step = Math.max(1, Math.ceil((high - low) / 4));
  const ticks = Array.from({ length: Math.ceil((high - low) / step) + 1 }, (_, i) => low + i * step);
  const x = (n: number) => (n - first) / (last - first) * 100;
  const y = (v: number) => 100 - (v - low) * 100 / (ticks.at(-1)! - low);
  const move = (n: number) => setAt(Math.max(first, Math.min(last, n)));
  function scrub(e: PointerEvent<HTMLDivElement>) {
    const box = e.currentTarget.getBoundingClientRect();
    move(Math.round(first + (last - first) * (e.clientX - box.left) / box.width));
  }
  return <section className={styles.chart} aria-label="Game trends">
    <div className={styles.heading}>
      <Select fitLabel aria-label="Graph statistic" options={options} value={metric} onChange={setMetric} />
      {replay && <Button size="sm" disabled={!replay.rounds.includes(round)} onClick={() => replay.watch(round)}>
        <Icon name="play" />{round ? `Watch round ${round}` : "Watch opening"}
      </Button>}
      <div className={styles.nav}>
        <IconButton label="Previous round" disabled={round === first} onClick={() => move(round - 1)}><Icon name="back" /></IconButton>
        <output>{label(round)}</output>
        <IconButton label="Next round" disabled={round === last} onClick={() => move(round + 1)}><Icon className={styles.up} name="back" /></IconButton>
      </div>
    </div>
    <div className={styles.plot} role="slider" tabIndex={0} aria-label="Round" aria-valuemin={first} aria-valuemax={last}
      aria-valuenow={round} aria-valuetext={[label(round), ...series.map(s => seatName(s.seat) + " " + (s.points.get(round) ?? "unavailable"))].join(", ")}
      onPointerDown={e => { e.currentTarget.setPointerCapture(e.pointerId); scrub(e); }}
      onPointerMove={e => { if (e.pointerType === "mouse" || e.currentTarget.hasPointerCapture(e.pointerId)) scrub(e); }}
      onKeyDown={e => {
        const next = ({ ArrowLeft: round - 1, ArrowDown: round - 1, ArrowRight: round + 1, ArrowUp: round + 1, Home: first, End: last } as Record<string, number>)[e.key];
        if (next !== undefined) { e.preventDefault(); move(next); }
      }}>
      {ticks.map(v => <span key={v} className={styles.grid} style={{ top: y(v) + "%" }}><span>{v}</span></span>)}
      <span className={styles.guide} style={{ left: x(round) + "%" }} />
      {series.map(({ seat, points }) => <div key={seat} className={styles.line} style={{ color: colors[seat], opacity: focus === null || focus === seat ? 1 : 0.12 }}>
        <svg aria-hidden="true" viewBox="0 0 100 100" preserveAspectRatio="none">
          <path stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" fill="none" strokeLinejoin="round"
            d={[...points].map(([n, v]) => `${points.has(n - 1) ? "L" : "M"}${x(n)} ${y(v)}`).join(" ")} />
        </svg>
        {[...points].map(([n, v]) => (n === round || !points.has(n + 1) || !points.has(n - 1)) &&
          <i key={n} data-current={n === round || undefined} style={{ left: x(n) + "%", top: y(v) + "%" }} />)}
      </div>)}
      <span className={styles.axis}>{label(first)}</span><span className={styles.axis}>{label(last)}</span>
    </div>
    <div className={styles.keys}>{series.map(({ seat, points }) =>
      <button key={seat} aria-pressed={focus === seat} onClick={() => setFocus(focus === seat ? null : seat)}>
        <i style={{ color: colors[seat] }} />{seatName(seat)}<strong>{points.get(round) ?? "—"}</strong>
      </button>)}</div>
  </section>;
}
