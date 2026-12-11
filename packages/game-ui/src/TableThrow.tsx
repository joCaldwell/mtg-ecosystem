import { useLayoutEffect, useRef, useState } from 'react';
import { drawThrow } from './draw-throw.ts';
import { HZ, simulate, type ThrowResult, type ThrowScene } from './table-throw.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayRollNotice.module.css';

interface DiceState {
  current: ThrowResult | null;
  leaving: ThrowResult | null;
}

/** Dice outlive the short result notice, including while a coin flip plays.
 * Only keep the latest outgoing throw if someone rolls in rapid succession. */
export function TableDice({ result, landedId, onLand, onClear }: {
  result: ThrowResult | undefined;
  landedId: number | null;
  onLand: (id: number) => void;
  onClear: (id: number) => void;
}) {
  const [{ current, leaving }, setDice] = useState<DiceState>({ current: null, leaving: null });
  const id = result?.id, dice = result?.dice;
  useLayoutEffect(() => {
    if (id === undefined || !dice || current?.id === id) return;
    setDice({ current: { id, dice, coins: [] }, leaving: current });
  }, [id, dice, current]);

  return <>
    {[leaving, current].map((roll) => roll && (
      <TableThrow key={roll.id} result={roll} leaving={roll === leaving} onFinish={() => {
        if (roll === leaving) setDice((old) => old.leaving === roll ? { ...old, leaving: null } : old);
        else onLand(roll.id);
      }} />
    ))}
    {current && landedId === current.id && (
      <button type="button" className={styles.clear} onClick={() => {
        setDice({ current: null, leaving: current });
        onClear(current.id);
      }}>
        <PlayIcon name="close" /> Clear dice
      </button>
    )}
  </>;
}

/** Keyed by publication. Resize and removal resume the displayed pose. */
export function TableThrow({ result, onFinish, fading, leaving = false }: {
  result: ThrowResult;
  onFinish: () => void;
  fading?: boolean;
  leaving?: boolean;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const initial = useRef(result);
  const playback = useRef<{ scene: ThrowScene; frame: number } | null>(null);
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
    const state = playback.current ??= {
      scene: simulate(initial.current, Math.max(0.45, Math.min(3, el.clientWidth / (el.clientHeight || 1)))),
      frame: 0,
    };
    const end = (state.scene.bodies[0]?.frames.length ?? 1) - 1;
    const reduce = view.matchMedia('(prefers-reduced-motion: reduce)');
    const start = performance.now();
    let exit = 0, ticket = 0;
    const draw = () => drawThrow(ctx, state.scene, state.frame, exit);
    const resize = () => {
      const density = Math.min(2, view.devicePixelRatio);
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
