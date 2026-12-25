import { GameSurface } from "@multiverse/game-ui";
import { useRef, useState, type PointerEvent } from "react";
import type { GameHistoryItem, GameRound } from "../../api/client.ts";
import type { ReplayLink } from "../../app/game-host.ts";
import { seatDeck } from "../../domain/gameHistory.ts";
import { Button, Icon, IconButton, Select } from "../../ui/index.ts";
import styles from "./Recap.module.css";

export const stats = [
  { value: "damage", label: "Damage dealt" }, { value: "drawn", label: "Cards drawn" },
  { value: "spells", label: "Spells cast" }, { value: "gained", label: "Life gained" },
] as const;
export const seatName = (seat: number, fromBoard = false) => !seat ? "You" : fromBoard ? `Seat ${seat + 1}` : `Bot ${seat}`;
const label = (n: number) => n === 0 ? "Opening" : `Round ${n}`;
const seatColor = (seat: number) => `var(--game-seat-${seat})`;

function niceTicks(low: number, high: number) {
  const span = Math.max(1, high - low);
  let mag = Math.max(1, 10 ** Math.floor(Math.log10(span / 5)));
  for (;;) {
    for (const m of mag >= 10 ? [1, 2, 2.5, 5] : [1, 2, 5]) {
      const step = Math.round(m * mag);
      if (step < 1) continue;
      const min = Math.floor(low / step) * step;
      const max = Math.ceil(high / step) * step;
      const count = Math.round((max - min) / step);
      if (count <= 5) return Array.from({ length: count + 1 }, (_, i) => min + i * step);
    }
    mag *= 10;
  }
}

export function RecapGraph({ rounds, seats, fromBoard, replay }: {
  rounds: GameRound[];
  seats?: GameHistoryItem["seats"];
  fromBoard?: boolean;
  replay?: ReplayLink;
}) {
  const [metric, setMetric] = useState("life");
  const [focus, setFocus] = useState<number | null>(null);
  const [at, setAt] = useState<number | null>(null);
  const [pinned, setPinned] = useState(false);
  const gesture = useRef<{ id: number; x: number; y: number; mode: "pending" | "scrub" } | null>(null);
  const sampleRounds = Array.from(new Set(rounds.map(r => r.round))).sort((a, b) => a - b);
  const first = sampleRounds[0]!, last = sampleRounds.at(-1)!;
  const span = Math.max(1, last - first);
  const round = at !== null && sampleRounds.includes(at) ? at : last;
  const roundIndex = sampleRounds.indexOf(round);
  const options = [{ value: "life", label: "Life totals" }, ...(rounds.some(r => r.seats.some(s => s.totals)) ? stats : [])];
  const series = Array.from(new Set(rounds.flatMap(r => r.seats.map(s => s.seat)))).map(seat => {
    const points = new Map<number, number>();
    let eliminatedAt: number | undefined;
    let finalValue: number | undefined;
    for (const r of rounds) {
      const player = r.seats.find(p => p.seat === seat);
      if (!player) continue;
      const v = metric === "life" ? player.life : player.totals?.[metric as typeof stats[number]["value"]];
      if (v !== undefined) points.set(r.round, v);
      if (player.out) {
        finalValue = v;
        eliminatedAt = r.round;
        break;
      }
    }
    return { seat, points, eliminatedAt, finalValue };
  });
  const legendValue = (s: typeof series[number]) =>
    s.points.get(round) ?? (metric !== "life" && s.eliminatedAt !== undefined && round > s.eliminatedAt ? s.finalValue : undefined);
  const values = series.flatMap(s => [...s.points.values()]);
  const low = Math.min(0, ...values), high = Math.max(1, ...values);
  const ticks = niceTicks(low, high);
  const bottom = ticks[0]!, top = ticks.at(-1)!;
  const x = (n: number) => (n - first) / span * 100;
  const y = (v: number) => 100 - (v - bottom) * 100 / Math.max(1, top - bottom);
  const nearest = (target: number) => sampleRounds.reduce((best, r) => Math.abs(r - target) < Math.abs(best - target) ? r : best, first);
  const pin = (n: number) => { setPinned(true); setAt(n); };
  const stepRound = (delta: number) => {
    const next = sampleRounds[Math.max(0, Math.min(sampleRounds.length - 1, roundIndex + delta))];
    if (next !== undefined) pin(next);
  };
  function roundAt(e: PointerEvent<HTMLDivElement>) {
    const box = e.currentTarget.getBoundingClientRect();
    if (!box.width) return round;
    const ratio = Math.max(0, Math.min(1, (e.clientX - box.left) / box.width));
    return nearest(first + span * ratio);
  }
  const replayable = !!replay?.rounds.includes(round);
  return <GameSurface role="region" className={styles.chart} aria-label="Game trends">
    <div className={styles.heading}>
      <Select fitLabel aria-label="Graph statistic" options={options} value={metric} onChange={setMetric} />
      <div className={styles.nav}>
        <IconButton label="Previous round" disabled={roundIndex <= 0} onClick={() => stepRound(-1)}><Icon name="back" /></IconButton>
        <output>{label(round)}</output>
        <IconButton label="Next round" disabled={roundIndex >= sampleRounds.length - 1} onClick={() => stepRound(1)}><Icon className={styles.up} name="back" /></IconButton>
        {replay && <Button size="sm" disabled={!replayable} title={!replayable ? "Not included in this recording" : undefined} onClick={() => replay.watch(round)}>
          <Icon name="play" />{round ? `Watch round ${round}` : "Watch opening"}
        </Button>}
      </div>
    </div>
    <div className={styles.plot} role="slider" tabIndex={0} aria-label="Round" aria-valuemin={first} aria-valuemax={last}
      aria-valuenow={round} aria-valuetext={[label(round), ...series.map(s => seatName(s.seat, fromBoard) + " " + (legendValue(s) ?? "unavailable"))].join(", ")}
      onPointerDown={e => {
        if (e.pointerType === "mouse") {
          if (e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          gesture.current = { id: e.pointerId, x: e.clientX, y: e.clientY, mode: "scrub" };
          pin(roundAt(e));
        } else {
          gesture.current = { id: e.pointerId, x: e.clientX, y: e.clientY, mode: "pending" };
        }
      }}
      onPointerMove={e => {
        if (gesture.current?.id === e.pointerId) {
          if (gesture.current.mode === "scrub") {
            setAt(roundAt(e));
          } else {
            const dx = Math.abs(e.clientX - gesture.current.x), dy = Math.abs(e.clientY - gesture.current.y);
            if (dy > 8 && dy > dx) { gesture.current = null; }
            else if (dx > 8 && dx >= dy) {
              gesture.current.mode = "scrub";
              e.currentTarget.setPointerCapture(e.pointerId);
              pin(roundAt(e));
            }
          }
        } else if (e.pointerType === "mouse" && !pinned) {
          setAt(roundAt(e));
        }
      }}
      onPointerUp={e => {
        if (gesture.current?.id !== e.pointerId) return;
        if (gesture.current.mode === "pending") pin(roundAt(e));
        gesture.current = null;
      }}
      onPointerCancel={e => { if (gesture.current?.id === e.pointerId) gesture.current = null; }}
      onKeyDown={e => {
        if (e.key === "ArrowLeft" || e.key === "ArrowDown") { e.preventDefault(); stepRound(-1); }
        else if (e.key === "ArrowRight" || e.key === "ArrowUp") { e.preventDefault(); stepRound(1); }
        else if (e.key === "Home") { e.preventDefault(); pin(first); }
        else if (e.key === "End") { e.preventDefault(); pin(last); }
      }}>
      {ticks.map(v => <span key={v} className={styles.grid} style={{ top: y(v) + "%" }}><span>{v}</span></span>)}
      <span className={styles.guide} style={{ left: x(round) + "%" }} />
      {series.map(({ seat, points }) => <div key={seat} className={styles.line} style={{ color: seatColor(seat), opacity: focus === null || focus === seat ? 1 : 0.12 }}>
        <svg aria-hidden="true" viewBox="0 0 100 100" preserveAspectRatio="none">
          <path stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" fill="none" strokeLinejoin="round"
            d={[...points].map(([n, v]) => `${points.has(n - 1) ? "L" : "M"}${x(n)} ${y(v)}`).join(" ")} />
        </svg>
        {[...points].map(([n, v]) => (n === round || !points.has(n + 1) || !points.has(n - 1)) &&
          <i key={n} data-current={n === round || undefined} style={{ left: x(n) + "%", top: y(v) + "%" }} />)}
      </div>)}
      <span className={styles.axis}>{label(first)}</span><span className={styles.axis}>{label(last)}</span>
    </div>
    <div className={styles.keys}>{series.map(s => {
      const { seat } = s;
      const value = legendValue(s);
      const deck = seatDeck(seats?.[seat]);
      return <button key={seat} aria-pressed={focus === seat} title={deck || undefined}
        onClick={() => setFocus(focus === seat ? null : seat)}>
        <i style={{ color: seatColor(seat) }} />
        <span>{seatName(seat, fromBoard)}{deck && <span className="visually-hidden"> ({deck})</span>}</span>
        <strong>{value ?? "—"}</strong>
      </button>;
    })}</div>
  </GameSurface>;
}
