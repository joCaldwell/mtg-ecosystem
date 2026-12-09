import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { PlayCoins, coinSummary, coinTossDuration, type CoinFace, type CoinResult } from "@multiverse/game-ui";
import { createPortal } from "react-dom";
import {
  addDie, decodePool, DIE_SIDES, poolDice, poolNotation, poolSize, removeDie, rollPool, subtotals,
  type DicePool, type Die, type DieSides,
} from "../../domain/dice.ts";
import { parseRange, rollInRange } from "../../domain/random.ts";
import { ErrorLine, Icon, IconButton, pressesFocusedControl, useLocalStorage } from "../../ui/index.ts";
import { DieShape } from "./Die.tsx";
import styles from "./RollDialog.module.css";

/** A table roll: dice, a coin flip or an inclusive number range. Rolls stay in the browser:
 * they are table aids, not game actions, so they are not saved with the
 * session and game undo cannot reroll them. */
export type TableRoll =
  | { kind: "dice"; id: number; pool: DicePool; dice: Die[]; total: number }
  | { kind: "number"; id: number; min: number; max: number; value: number }
  | { kind: "coin"; id: number; call: CoinFace | null; coins: CoinResult[] };

type Mode = TableRoll["kind"];

interface Saved { mode: Mode; pool: DicePool; call: CoinFace | null; count: number }
const DEFAULT_SAVED: Saved = { mode: "dice", pool: { 6: 1 }, call: null, count: 1 };
const DEFAULT_RANGE = { lower: "1", upper: "6" };

/** How long one die tumbles, and the most the whole pool's stagger adds. */
const TUMBLE_MS = 820;
const STAGGER_SPAN_MS = 360;
const NUMBER_MS = 620;

let lastRollId = 0;

function decodeSaved(raw: string | null): Saved {
  try {
    const value = raw ? JSON.parse(raw) : null;
    return {
      mode: value?.mode === "number" || value?.mode === "coin" ? value.mode : "dice",
      call: value?.call === "heads" || value?.call === "tails" ? value.call : null,
      count: Number.isInteger(value?.count) && value.count >= 1 && value.count <= 8 ? value.count : 1,
      pool: value && "pool" in value ? decodePool(value.pool) : DEFAULT_SAVED.pool,
    };
  } catch {
    return DEFAULT_SAVED;
  }
}

function coinNotation(count: number, call: CoinFace | null) {
  return `${count} ${count === 1 ? "coin" : "coins"}${call ? ` · call ${call}` : ""}`;
}

function decodeRange(raw: string | null) {
  try {
    const v = raw ? JSON.parse(raw) : null;
    return typeof v?.lower === "string" && typeof v?.upper === "string" ? { lower: v.lower as string, upper: v.upper as string } : DEFAULT_RANGE;
  } catch {
    return DEFAULT_RANGE;
  }
}

/** A small deterministic generator for the animation's look only: where each
 * die enters and how it spins. Outcomes never come from here. */
function scatter(seed: number) {
  let t = seed >>> 0;
  return () => {
    t = (t + 0x6d2b79f5) >>> 0;
    let x = Math.imul(t ^ (t >>> 15), 1 | t);
    x ^= x + Math.imul(x ^ (x >>> 7), 61 | x);
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}

function reducedMotion() {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Milliseconds since `id`'s roll began, or Infinity once it has landed. */
function useRollClock(id: number | null, duration: number): number {
  const [clock, setClock] = useState<{ id: number | null; elapsed: number }>({ id: null, elapsed: Infinity });
  useLayoutEffect(() => {
    if (id === null || duration <= 0) return;
    const start = performance.now();
    let frame = 0;
    setClock({ id, elapsed: 0 });
    const tick = (now: number) => {
      const elapsed = now - start;
      setClock({ id, elapsed: elapsed >= duration ? Infinity : elapsed });
      if (elapsed < duration) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [id, duration]);
  return clock.id === id ? clock.elapsed : Infinity;
}

interface Choreography {
  delays: number[];
  /** When each die first strikes the felt and shows its number. */
  lands: number[];
  duration: number;
  style: CSSProperties[];
}

function choreograph(id: number, count: number): Choreography {
  const random = scatter(id * 7919 + count);
  const step = count > 1 ? Math.min(70, STAGGER_SPAN_MS / (count - 1)) : 0;
  // Dice leave the hand in a shuffled order, not left to right.
  const order = Array.from({ length: count }, (_, i) => i).sort(() => random() - 0.5);
  const delays = new Array<number>(count);
  order.forEach((die, rank) => { delays[die] = Math.round(rank * step); });
  const lands = delays.map((d) => d + TUMBLE_MS * 0.45);
  // Thrown from the player's side of the tray: in from below, high (large)
  // and spinning, then down onto the felt.
  const style = delays.map((delay) => {
    const side = random() < 0.5 ? -1 : 1;
    return {
      "--delay": `${delay}ms`,
      "--dx": `${Math.round(side * (40 + random() * 160))}%`,
      "--dy": `${Math.round(150 + random() * 110)}%`,
      "--turn": `${Math.round(-side * (360 + random() * 360))}deg`,
      "--rz": `${((random() - 0.5) * 16).toFixed(1)}deg`,
    } as CSSProperties;
  });
  return { delays, lands, duration: Math.max(0, ...delays) + TUMBLE_MS, style };
}

/** A face shown mid-tumble; changes every 70 ms. */
function blur(id: number, index: number, elapsed: number, min: number, max: number) {
  const random = scatter(id * 104729 + index * 7 + Math.floor(elapsed / 70));
  return min + Math.floor(random() * (max - min + 1));
}

/** Rows and the largest die size for a pool, so the dice fill the felt in
 * balanced rows; the felt's width can shrink each die further (CSS). */
function layout(count: number): CSSProperties {
  const [rows, size] = count <= 4 ? [1, 5.5] : count <= 6 ? [1, 4] : count <= 12 ? [2, 3.5] : count <= 20 ? [3, 2.6] : [3, 2.35];
  return { "--cols": Math.max(1, Math.ceil(count / rows)), "--die-max": `${size}rem` } as CSSProperties;
}

export function RollDialog({ rolls, onRoll, onClose }: {
  rolls: TableRoll[];
  onRoll: (roll: TableRoll) => void;
  onClose: () => void;
}) {
  const panel = useRef<HTMLDialogElement>(null);
  const rangeForm = useId();
  const rollButton = useRef<HTMLButtonElement>(null);
  const addButtons = useRef(new Map<DieSides, HTMLButtonElement>());
  const pressedOutside = useRef(false);
  const [saved, setSaved] = useLocalStorage("playtest.dice", decodeSaved, (v) => JSON.stringify(v));
  const [savedRange, setSavedRange] = useLocalStorage("playtest.randomRange", decodeRange, (v) => JSON.stringify(v));
  const [lower, setLower] = useState(savedRange.lower), [upper, setUpper] = useState(savedRange.upper);
  const [rolling, setRolling] = useState<{ id: number; plan: Choreography } | null>(null);
  const { mode, pool, call, count } = saved;
  const range = parseRange(lower, upper);
  const notation = poolNotation(pool);

  useLayoutEffect(() => {
    const dialog = panel.current;
    if (!dialog) return;
    dialog.showModal();
    // The tray itself takes focus: Enter, Space and R roll from anywhere in
    // it, and no control wears a focus ring until the keyboard moves.
    dialog.focus();
    return () => dialog.close();
  }, []);

  // The roll on the felt: the latest of this mode's, while the pool or range
  // still matches it. Anything else is only history.
  const latest = rolls.find((r) => r.kind === mode);
  const stage = !latest ? null
    : latest.kind === "dice" ? (poolNotation(latest.pool) === notation ? latest : null)
    : latest.kind === "coin" ? latest.coins.length === count && latest.call === call ? latest : null
    : !("error" in range) && latest.min === range.min && latest.max === range.max ? latest : null;
  const history = rolls.filter((r) => r !== stage);
  const plan = rolling && stage?.id === rolling.id ? rolling.plan : null;
  const elapsed = useRollClock(plan ? rolling!.id : null, plan?.duration ?? 0);
  const landed = !plan || elapsed === Infinity;
  // A finished throw is over: coming back to it later shows it at rest.
  useEffect(() => {
    if (plan && elapsed === Infinity) setRolling(null);
  }, [plan, elapsed]);

  function setMode(next: Mode) {
    if (next !== mode) setSaved({ ...saved, mode: next });
  }
  function setPool(next: DicePool) {
    if (next !== pool) setSaved({ ...saved, pool: next });
  }
  // The order dice went into the pool, for Backspace. A pool restored from
  // storage or a past roll has none; its largest dice go first.
  const added = useRef<DieSides[]>([]);
  function add(sides: DieSides) {
    const next = addDie(pool, sides);
    if (next !== pool) added.current.push(sides);
    setPool(next);
  }
  function forget(sides: DieSides) {
    const at = added.current.lastIndexOf(sides);
    if (at >= 0) added.current.splice(at, 1);
  }
  function clear() {
    added.current = [];
    setPool({});
  }
  function removeLast() {
    const sides = added.current.at(-1) ?? poolDice(pool).at(-1);
    if (sides !== undefined) remove(sides);
  }

  function start(roll: TableRoll, count: number) {
    onRoll(roll);
    if (reducedMotion()) {
      setRolling(null);
      return;
    }
    const plan = roll.kind === "dice" ? choreograph(roll.id, count)
      : { delays: [0], lands: [], duration: roll.kind === "coin" ? coinTossDuration(count) : NUMBER_MS, style: [] };
    setRolling({ id: roll.id, plan });
  }

  function rollDice(next: DicePool = pool) {
    if (poolSize(next) === 0) return;
    if (next !== pool) added.current = [];
    if (next !== pool || mode !== "dice") setSaved({ ...saved, mode: "dice", pool: next });
    const result = rollPool(next);
    start({ kind: "dice", id: ++lastRollId, ...result }, result.dice.length);
  }

  function rollNumber(min: number, max: number) {
    start({ kind: "number", id: ++lastRollId, min, max, value: rollInRange({ min, max }) }, 1);
  }

  function flipCoins(amount = count, called = call) {
    const coins = Array.from({ length: amount }, (): CoinResult => {
      const heads = rollInRange({ min: 0, max: 1 }) === 1;
      return called ? { heads, call: called, won: heads === (called === "heads") } : { heads };
    });
    start({ kind: "coin", id: ++lastRollId, call: called, coins }, amount);
  }

  function roll() {
    if (mode === "dice") rollDice();
    else if (mode === "coin") flipCoins();
    else if (!("error" in range)) {
      setSavedRange({ lower, upper });
      rollNumber(range.min, range.max);
    }
  }

  function again(r: TableRoll) {
    if (r.kind === "dice") rollDice(r.pool);
    else if (r.kind === "coin") {
      setSaved({ ...saved, mode: "coin", count: r.coins.length, call: r.call });
      flipCoins(r.coins.length, r.call);
    } else {
      setLower(String(r.min));
      setUpper(String(r.max));
      setSavedRange({ lower: String(r.min), upper: String(r.max) });
      if (mode !== "number") setSaved({ ...saved, mode: "number" });
      rollNumber(r.min, r.max);
    }
  }

  function remove(sides: DieSides) {
    const next = removeDie(pool, sides);
    if (next !== pool) forget(sides);
    // The minus button leaves with the last die of its type; keep focus on the die.
    if (!next[sides] && panel.current?.contains(document.activeElement)
      && document.activeElement?.getAttribute("data-remove") === String(sides))
      addButtons.current.get(sides)?.focus();
    setPool(next);
  }

  function onKeyDown(e: globalThis.KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target instanceof HTMLInputElement) return;
    if (e.key === "Enter" || e.key === " ") {
      // A focused control's own Enter/Space comes first (the Roll button rolls).
      if (pressesFocusedControl(e)) return;
      e.preventDefault();
      roll();
      return;
    }
    const key = e.key.toLowerCase();
    const digit = /^Digit([1-8])$/.exec(e.code);
    if (key === "r") roll();
    else if (key === "d") setMode("dice");
    else if (key === "n") setMode("number");
    else if (key === "c") setMode("coin");
    else if (mode === "dice" && digit) {
      const sides = DIE_SIDES[Number(digit[1]) - 1];
      if (e.shiftKey) remove(sides);
      else add(sides);
    } else if (mode === "dice" && e.key === "Backspace") removeLast();
    else if (mode === "dice" && e.key === "Delete") clear();
    else return;
    e.preventDefault();
  }
  // The dialog owns the keyboard while open, wherever focus sits within it.
  const keys = useRef(onKeyDown);
  useLayoutEffect(() => { keys.current = onKeyDown; });
  useEffect(() => {
    const listener = (e: globalThis.KeyboardEvent) => keys.current(e);
    document.addEventListener("keydown", listener);
    return () => document.removeEventListener("keydown", listener);
  }, []);

  function outside(event: PointerEvent<HTMLDialogElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    return event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom;
  }

  const ready = mode === "dice" ? poolSize(pool) > 0 : mode === "coin" || !("error" in range);
  const announce = !stage || !landed ? ""
    : stage.kind === "dice" ? `${poolNotation(stage.pool)}: ${stage.total}`
    : stage.kind === "coin" ? coinSummary(stage.coins).text : `${stage.min} to ${stage.max}: ${stage.value}`;

  return createPortal(
    <dialog
      ref={panel}
      aria-label={mode === "dice" ? "Dice" : mode === "coin" ? "Coin" : "Random number"}
      {...({ closedby: "any" } as Record<string, string>)}
      className={styles.tray}
      data-mode={mode}
      tabIndex={-1}
      onCancel={(event) => { event.preventDefault(); onClose(); }}
      onClose={(event) => { if (!event.currentTarget.open) onClose(); }}
      onPointerDown={(event) => { pressedOutside.current = !("closedBy" in event.currentTarget) && outside(event); }}
      onPointerUp={(event) => {
        if (pressedOutside.current && outside(event)) onClose();
        pressedOutside.current = false;
      }}
      onPointerCancel={() => { pressedOutside.current = false; }}
    >
      <div className={styles.top}>
        <div className={styles.modes} role="group" aria-label="Roll">
          <button type="button" className={styles.mode} aria-pressed={mode === "dice"} aria-keyshortcuts="D" onClick={() => setMode("dice")}>
            <svg viewBox="0 0 16 16" aria-hidden="true" className={styles.modeIcon}>
              <rect x="2" y="2" width="12" height="12" rx="3" fill="none" stroke="currentColor" strokeWidth="1.4" />
              <circle cx="5.5" cy="5.5" r="1.1" fill="currentColor" /><circle cx="8" cy="8" r="1.1" fill="currentColor" />
              <circle cx="10.5" cy="10.5" r="1.1" fill="currentColor" />
            </svg>
            Dice
          </button>
          <button type="button" className={styles.mode} aria-pressed={mode === "number"} aria-keyshortcuts="N" onClick={() => setMode("number")}>
            <svg viewBox="0 0 16 16" aria-hidden="true" className={styles.modeIcon}>
              <path d="M6.5 2.5L5 13.5 M11 2.5L9.5 13.5 M2.5 5.75h11 M2 10.25h11" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
            Number
          </button>
          <button type="button" className={styles.mode} aria-pressed={mode === "coin"} aria-keyshortcuts="C" onClick={() => setMode("coin")}>
            <svg viewBox="0 0 16 16" aria-hidden="true" className={styles.modeIcon}>
              <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="1.4" />
              <circle cx="8" cy="8" r="3.3" fill="none" stroke="currentColor" strokeWidth="1.1" opacity=".6" />
            </svg>
            Coin
          </button>
        </div>
        <IconButton label="Close" size="sm" className={styles.close} onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      </div>

      <div className={styles.felt} data-mode={mode}>
        {mode === "dice" ? (
          stage?.kind === "dice" ? (
            <div className={styles.result}>
              <ul className={styles.dice} style={layout(stage.dice.length)} aria-label="Dice" aria-hidden={!landed || undefined}>
                {stage.dice.map((die, i) => {
                  const tumbling = plan && elapsed < plan.lands[i];
                  return (
                    <li key={`${stage.id}-${i}`} className={`${styles.die} ${plan ? styles.thrown : ""}`} style={plan?.style[i]}>
                      <span className="visually-hidden">d{die.sides}: {die.value}</span>
                      <span className={styles.shadow} />
                      <span className={styles.spin}>
                        <DieShape sides={die.sides} value={tumbling ? blur(stage.id, i, elapsed, 1, die.sides) : die.value} blurred={Boolean(tumbling)} />
                      </span>
                    </li>
                  );
                })}
              </ul>
              <Total roll={stage} landed={landed} />
            </div>
          ) : (
            poolSize(pool) ? (
              <ul className={`${styles.dice} ${styles.waiting}`} style={layout(poolSize(pool))} aria-hidden="true">
                {poolDice(pool).map((sides, i) => (
                  <li key={`${sides}-${i}`} className={styles.die}>
                    <DieShape sides={sides} value={null} variant="outline" />
                  </li>
                ))}
              </ul>
            ) : (
              <span className={styles.vacant} aria-hidden="true"><DieShape sides={20} value={null} variant="outline" /></span>
            )
          )
        ) : mode === "coin" ? (
          <PlayCoins key={stage?.id ?? "idle"} coins={stage?.kind === "coin" ? stage.coins : undefined}
            count={count} animate={Boolean(plan)} landed={landed} />
        ) : (
          <NumberResult roll={stage?.kind === "number" ? stage : null} elapsed={plan ? elapsed : Infinity} />
        )}
      </div>

      <div className={styles.controls}>
        <div className={styles.rack} role="group" aria-label="Dice pool" inert={mode !== "dice"}>
          {DIE_SIDES.map((sides, i) => {
            const count = pool[sides] ?? 0;
            return (
              <div key={sides} className={styles.slot} data-picked={count > 0 || undefined}>
                <button type="button" className={styles.pick}
                  ref={(el) => { if (el) addButtons.current.set(sides, el); else addButtons.current.delete(sides); }}
                  aria-label={count ? `Add a d${sides}, ${count} in the pool` : `Add a d${sides}`} aria-keyshortcuts={String(i + 1)}
                  onClick={() => add(sides)}
                  onContextMenu={(e) => { e.preventDefault(); remove(sides); }}>
                  <DieShape sides={sides} value={sides} variant={count ? "solid" : "outline"} />
                </button>
                {count > 0 && <span className={styles.count} aria-hidden="true">{count}</span>}
                {count > 0 && (
                  <button type="button" className={styles.minus} data-remove={sides} aria-label={`Remove a d${sides}`}
                    aria-keyshortcuts={`Shift+${i + 1}`} onClick={() => remove(sides)}>
                    <Icon name="minus" />
                  </button>
                )}
              </div>
            );
          })}
        </div>
        {mode === "coin" && <div className={styles.coinControls}>
          <div className={styles.call}>
            <span>Call</span>
            <div className={styles.modes} role="group" aria-label="Call">
              {([null, "heads", "tails"] as const).map((face) => <button key={face ?? "none"} type="button"
                className={styles.mode} aria-pressed={call === face} onClick={() => setSaved({ ...saved, call: face })}>
                {face === "heads" ? "Heads" : face === "tails" ? "Tails" : "None"}
              </button>)}
            </div>
          </div>
          <div className={styles.stepper} role="group" aria-label="Coin count">
            <button type="button" aria-label="Remove a coin" aria-disabled={count === 1}
              onClick={() => { if (count > 1) setSaved({ ...saved, count: count - 1 }); }}>−</button>
            <span>{coinNotation(count, null)}</span>
            <button type="button" aria-label="Add a coin" aria-disabled={count === 8}
              onClick={() => { if (count < 8) setSaved({ ...saved, count: count + 1 }); }}>+</button>
          </div>
        </div>}
        <form id={rangeForm} className={styles.range} inert={mode !== "number"} onSubmit={(e) => { e.preventDefault(); roll(); }}>
          <input className={styles.bound} aria-label="Lowest number" inputMode="numeric" autoComplete="off" spellCheck={false}
            value={lower} aria-invalid={"error" in range} onChange={(e) => setLower(e.target.value)} />
          <span className={styles.dash} aria-hidden="true">–</span>
          <input className={styles.bound} aria-label="Highest number" inputMode="numeric" autoComplete="off" spellCheck={false}
            value={upper} aria-invalid={"error" in range} onChange={(e) => setUpper(e.target.value)} />
          {mode === "number" && "error" in range && <ErrorLine className={styles.error}
            action={"error" in parseRange(upper, lower) ? undefined : { label: "Swap them", onAction: () => { setLower(upper); setUpper(lower); } }}>{range.error}</ErrorLine>}
        </form>
      </div>

      <div className={styles.actions}>
        {mode === "dice" && (
          <IconButton label="Clear the pool" className={styles.clear} disabled={!poolSize(pool)} aria-keyshortcuts="Delete"
            onClick={() => { clear(); addButtons.current.get(6)?.focus(); }}>
            <Icon name="trash" />
          </IconButton>
        )}
        {/* In Number mode Roll is the range form's submit button, so Enter in
            either field rolls. */}
        <button ref={rollButton} className={styles.roll} aria-disabled={!ready || undefined} aria-keyshortcuts="R"
          {...(mode === "number" ? { type: "submit" as const, form: rangeForm } : { type: "button" as const, onClick: roll })}>
          <span>{mode === "coin" ? "Flip" : "Roll"}</span>
          <span className={styles.rollWhat}>
            {mode === "dice" ? notation : mode === "coin" ? coinNotation(count, call) : "error" in range ? "" : `${range.min}–${range.max}`}
          </span>
        </button>
      </div>

      {history.length > 0 && (
        <ol className={styles.history} aria-label="Earlier rolls">
          {history.map((r) => {
            const what = r.kind === "dice" ? poolNotation(r.pool) : r.kind === "coin" ? coinNotation(r.coins.length, r.call) : `${r.min}–${r.max}`;
            const value = r.kind === "dice" ? r.total : r.kind === "coin" ? coinSummary(r.coins).text : r.value;
            return (
              <li key={r.id}>
                <button type="button" className={styles.past} aria-label={`${r.kind === "coin" ? "Flip" : "Roll"} ${what} again (last ${value})`} onClick={() => again(r)}>
                  <span className={styles.pastWhat}>{what}</span>
                  <span className={styles.pastValue}>{value}</span>
                </button>
              </li>
            );
          })}
        </ol>
      )}

      <p className="visually-hidden" role="status" aria-live="polite">{announce}</p>
    </dialog>,
    document.body,
  );
}

function Total({ roll, landed }: { roll: Extract<TableRoll, { kind: "dice" }>; landed: boolean }) {
  const parts = subtotals(roll.dice);
  return (
    <div className={styles.sum} data-landed={landed || undefined}>
      <span className={styles.total}>{landed ? roll.total : ""}</span>
      {parts.length > 1 && (
        <span className={styles.parts}>
          {parts.map((p) => (
            <span key={p.sides}><span className={styles.partWhat}>{p.count}d{p.sides}</span> {p.total}</span>
          ))}
        </span>
      )}
    </div>
  );
}

function NumberResult({ roll, elapsed }: { roll: Extract<TableRoll, { kind: "number" }> | null; elapsed: number }) {
  if (!roll) return <span className={`${styles.number} ${styles.numberIdle}`} aria-hidden="true">?</span>;
  const landed = elapsed === Infinity;
  const width = Math.max(String(roll.min).length, String(roll.max).length);
  return (
    <span key={roll.id} className={`${styles.number} ${landed ? styles.numberLanded : styles.numberRolling}`}
      style={{ "--digits": width } as CSSProperties} aria-hidden="true">
      {landed ? roll.value : blur(roll.id, 0, elapsed, roll.min, roll.max)}
    </span>
  );
}
