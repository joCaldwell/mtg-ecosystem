import { useLayoutEffect, useRef } from 'react';
import { drawThrow } from './draw-throw.ts';
import { HZ, simulate, type ThrowResult } from './table-throw.ts';
import styles from './PlayRollNotice.module.css';

/** Keyed by publication. A live view can replace its objects repeatedly
 * during one throw. Resizing reprojects the same motion without replay. */
export function TableThrow({ result, onLand, fading }: { result: ThrowResult; onLand: () => void; fading: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const initial = useRef(result);
  const landed = useRef(onLand);
  useLayoutEffect(() => {
    landed.current = onLand;
  });
  useLayoutEffect(() => {
    const el = canvas.current,
      ctx = el?.getContext('2d');
    const view = el?.ownerDocument.defaultView;
    if (!el || !ctx || !view) {
      landed.current();
      return;
    }
    const scene = simulate(initial.current, Math.max(0.45, Math.min(3, el.clientWidth / (el.clientHeight || 1))));
    const end = (scene.bodies[0]?.frames.length ?? 1) - 1;
    const reduce = view.matchMedia('(prefers-reduced-motion: reduce)');
    const start = performance.now();
    let frame = 0,
      ticket = 0;
    const resize = () => {
      const density = Math.min(2, view.devicePixelRatio);
      el.width = Math.round(el.clientWidth * density);
      el.height = Math.round(el.clientHeight * density);
      drawThrow(ctx, scene, frame);
    };
    const tick = () => {
      frame = reduce.matches ? end : Math.min(end, Math.floor(((performance.now() - start) * HZ) / 1000));
      drawThrow(ctx, scene, frame);
      if (frame === end) landed.current();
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
  }, []);
  return <canvas ref={canvas} className={styles.throw} aria-hidden="true" data-toss="" data-fading={fading || undefined} />;
}
