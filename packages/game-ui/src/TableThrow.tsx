import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { drawThrow } from './draw-throw.ts';
import { diceLane, type Lane } from './free-lane.ts';
import { HZ, sceneSize, simulate, type ThrowResult, type ThrowScene } from './table-throw.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayRollNotice.module.css';

interface DiceState {
  current: ThrowResult | null;
  leaving: ThrowResult | null;
}

/** Dice outlive the short result notice, including while a coin flip plays,
 * until Clear dice or the next turn (`turn` changes). They land in the
 * table's largest free lane, its Clear chip at the lane's corner.
 * Only keep the latest outgoing throw if someone rolls in rapid succession. */
export function TableDice({ result, landedId, turn, onLand, onClear }: {
  result: ThrowResult | undefined;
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
    setDice({ current: null, leaving: current });
    onClear(current.id);
  };
  const thrownOn = useRef(turn);
  useLayoutEffect(() => {
    if (thrownOn.current === turn) return;
    thrownOn.current = turn;
    clear();
  }, [turn]); // eslint-disable-line react-hooks/exhaustive-deps

  return <>
    {[leaving, current].map((roll) => roll && (
      <TableThrow key={roll.id} result={roll} leaving={roll === leaving} onLane={roll === current ? setLane : undefined} onFinish={() => {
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
export function TableThrow({ result, onFinish, onLane, fading, leaving = false }: {
  result: ThrowResult;
  onFinish: () => void;
  /** Given, the throw lands in the table's free lane, measured once and told here. */
  onLane?: ((lane: Lane) => void) | undefined;
  fading?: boolean;
  leaving?: boolean;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const initial = useRef(result);
  const playback = useRef<{ scene: ThrowScene; frame: number; view?: { x: number; y: number; unit: number } } | null>(null);
  const laneTo = useRef(onLane);
  const finish = useRef(onFinish);
  useLayoutEffect(() => {
    finish.current = onFinish;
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
      // Dice keep the size a whole-canvas throw gives them; only their walls move.
      const lane = diceLane(el), whole = sceneSize(initial.current, aspect);
      const unit = Math.min(el.clientWidth / (whole.width + 1), el.clientHeight / (whole.height + 1.5));
      laneTo.current(lane);
      return { scene: simulate(initial.current, aspect, { width: Math.max(2.4, lane.w / unit - 1), height: Math.max(2.4, lane.h / unit - 1.5) }),
        frame: 0, view: { x: lane.x + lane.w / 2, y: lane.y + lane.h / 2 + 0.4 * unit, unit } };
    })();
    const end = (state.scene.bodies[0]?.frames.length ?? 1) - 1;
    const reduce = view.matchMedia('(prefers-reduced-motion: reduce)');
    const start = performance.now();
    let exit = 0, ticket = 0;
    let density = 1;
    const draw = () => drawThrow(ctx, state.scene, state.frame, exit, state.view && { x: state.view.x * density, y: state.view.y * density, unit: state.view.unit * density });
    const resize = () => {
      density = Math.min(2, view.devicePixelRatio);
      el.width = Math.round(el.clientWidth * density);
      el.height = Math.round(el.clientHeight * density);
      draw();
    };
    const tick = () => {
      const elapsed = performance.now() - start;
      if (leaving) exit = reduce.matches ? 1 : Math.min(1, elapsed / 360);
      else state.frame = reduce.matches ? end : Math.min(end, Math.floor((elapsed * HZ) / 1000));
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
  }, [leaving]);
  return <canvas ref={canvas} className={styles.throw} aria-hidden="true" data-toss={result.dice ? 'dice' : 'coin'} data-fading={fading || undefined} />;
}
