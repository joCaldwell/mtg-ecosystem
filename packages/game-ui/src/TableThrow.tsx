import { useContext, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { TableLookContext } from './TableLook.tsx';
import { spin } from './throw-solids.ts';
import { drawThrow, type DieFinish } from './draw-throw.ts';
import { diceLane, type Lane } from './free-lane.ts';
import { HZ, sceneSize, simulate, type ThrowResult, type ThrowScene } from './table-throw.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayRollNotice.module.css';

export { dieFinishes } from './draw-throw.ts';

interface DiceState {
  current: ThrowResult | null;
  leaving: ThrowResult | null;
}

/** Dice outlive the short result notice, including while a coin flip plays,
 * until Clear dice or the next turn (`turn` changes). They land in the
 * table's largest free lane, its Clear chip at the lane's corner.
 * Only keep the latest outgoing throw if someone rolls in rapid succession. */
export function TableDice({ result, landedId, turn, onLand, onClear, instant }: {
  result: ThrowResult | undefined;
  instant?: boolean;
  landedId: number | null;
  turn?: unknown;
  onLand: (id: number) => void;
  onClear: (id: number) => void;
}) {
  const [{ current, leaving }, setDice] = useState<DiceState>({ current: null, leaving: null });
  const [lane, setLane] = useState<Lane | null>(null);
  const id = result?.id, dice = result?.dice;
  useLayoutEffect(() => {
    if (id === undefined || !dice || current?.id === id) return;
    setDice({ current: { id, dice, coins: [] }, leaving: current });
  }, [id, dice, current]);
  const clear = () => {
    if (!current) return;
    const gone = current;
    // A roll thrown in the same render already set these dice leaving.
    setDice((old) => old.current === gone ? { current: null, leaving: gone } : old);
    onClear(gone.id);
  };
  // Landed dice clear at the next turn; dice still in the air stay for it.
  const thrownOn = useRef(turn);
  useLayoutEffect(() => {
    if (thrownOn.current === turn) return;
    thrownOn.current = turn;
    if (current && landedId === current.id) clear();
  }, [turn]); // eslint-disable-line react-hooks/exhaustive-deps

  return <>
    {[leaving, current].map((roll) => roll && (
      <TableThrow key={roll.id} result={roll} instant={!!instant && roll.id === id} leaving={roll === leaving} onLane={roll === current ? setLane : undefined} onFinish={() => {
        if (roll === leaving) setDice((old) => old.leaving === roll ? { ...old, leaving: null } : old);
        else onLand(roll.id);
      }} />
    ))}
    {current && landedId === current.id && (
      <button type="button" className={styles.clear} onClick={clear}
        style={lane ? { insetInlineEnd: 'auto', insetBlockEnd: 'auto', left: lane.x + lane.w - 6, top: lane.y + lane.h - 6, translate: '-100% -100%' } as CSSProperties : undefined}>
        <PlayIcon name="close" /> Clear dice
      </button>
    )}
  </>;
}

/** Keyed by publication. Resize and removal resume the displayed pose. */
export function TableThrow({ result, onFinish, onLane, fading, leaving = false, instant = false }: {
  result: ThrowResult;
  onFinish: () => void;
  /** Given, the throw lands in the table's free lane, measured once and told here. */
  onLane?: ((lane: Lane) => void) | undefined;
  fading?: boolean;
  leaving?: boolean;
  instant?: boolean;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const initial = useRef(result);
  const skin = useRef(useContext(TableLookContext).dice);
  const playback = useRef<{ scene: ThrowScene; frame: number; lane?: Lane; unit?: number } | null>(null);
  const laneTo = useRef(onLane);
  const finish = useRef(onFinish);
  useLayoutEffect(() => {
    finish.current = onFinish;
    laneTo.current = onLane;
  });
  useLayoutEffect(() => {
    const el = canvas.current,
      ctx = el?.getContext('2d');
    const view = el?.ownerDocument.defaultView;
    if (!el || !ctx || !view) {
      finish.current();
      return;
    }
    const aspect = Math.max(0.45, Math.min(3, el.clientWidth / (el.clientHeight || 1)));
    const state = playback.current ??= (() => {
      if (!laneTo.current) return { scene: simulate(initial.current, aspect), frame: 0 };
      // Dice keep the size a whole-canvas throw gives them, shrunk only when
      // the lane lacks about 6 square units per die; their walls move to it.
      const lane = diceLane(el), whole = sceneSize(initial.current, aspect);
      let unit = Math.min(el.clientWidth / (whole.width + 1), el.clientHeight / (whole.height + 1.5));
      const room = () => ({ width: lane.w / unit - 1, height: lane.h / unit - 1.5 });
      const need = 6 * Math.max(1, initial.current.dice?.length ?? 0), has = Math.max(0.05, room().width) * Math.max(0.05, room().height);
      if (has < need) unit *= Math.sqrt(has / need);
      const box = room();
      return { scene: simulate(initial.current, aspect, { width: Math.max(2.4, box.width), height: Math.max(2.4, box.height) }), frame: 0, lane, unit };
    })();
    // The lane moves (never re-lays out) to stay inside a canvas that shrinks.
    let at: Lane | undefined;
    const end = (state.scene.bodies[0]?.frames.length ?? 1) - 1;
    const reduce = view.matchMedia('(prefers-reduced-motion: reduce)');
    const start = performance.now();
    let exit = 0, ticket = 0;
    let density = 1;
    const draw = () => drawThrow(ctx, state.scene, state.frame, exit, at && state.unit
      ? { x: (at.x + at.w / 2) * density, y: (at.y + at.h / 2 + 0.4 * state.unit) * density, unit: state.unit * density } : undefined, skin.current);
    const resize = () => {
      const lane = state.lane;
      if (lane) {
        const w = Math.min(lane.w, el.clientWidth), h = Math.min(lane.h, el.clientHeight);
        const moved = { x: Math.max(0, Math.min(lane.x, el.clientWidth - w)), y: Math.max(0, Math.min(lane.y, el.clientHeight - h)), w, h };
        if (!at || moved.x !== at.x || moved.y !== at.y || w !== at.w || h !== at.h) {
          at = moved;
          laneTo.current?.(moved);
        }
      }
      density = Math.min(2, view.devicePixelRatio);
      el.width = Math.round(el.clientWidth * density);
      el.height = Math.round(el.clientHeight * density);
      draw();
    };
    const tick = () => {
      const elapsed = performance.now() - start;
      if (leaving) exit = reduce.matches ? 1 : Math.min(1, elapsed / 360);
      else if (state.frame !== end) state.frame = instant || reduce.matches ? end : Math.min(end, Math.floor((elapsed * HZ) / 1000));
      draw();
      if (leaving ? exit === 1 : state.frame === end) finish.current();
      else ticket = view.requestAnimationFrame(tick);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    resize();
    tick();
    return () => {
      observer.disconnect();
      view.cancelAnimationFrame(ticket);
    };
  }, [leaving, instant]);
  return <canvas ref={canvas} className={styles.throw} aria-hidden="true" data-toss={result.dice ? 'dice' : 'coin'} data-fading={fading || undefined} />;
}

// All finish samples show the same settled face, using the table renderer.
let sample: ThrowScene | undefined;
export function DieSample({ finish }: { finish: DieFinish }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const ctx = canvas.current?.getContext('2d');
    if (!ctx) return;
    if (!sample) {
      sample = simulate({ id: 129, coins: [], dice: [{ sides: 20, value: 20 }] }, 1);
      const body = sample.bodies[0]!;
      body.frames = [{ position: [0, 0, .92], rotation: spin(body.frames.at(-1)!.rotation, [-.7, .68, .25], .2) }];
    }
    drawThrow(ctx, sample, 0, 0, { unit: 112, x: 118, y: 152 }, finish);
  }, [finish]);
  return <canvas ref={canvas} width={256} height={256} aria-hidden="true" />;
}
