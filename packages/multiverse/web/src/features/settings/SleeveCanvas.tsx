import { useRef, useState, type PointerEvent } from "react";
import { clamp, layerSize, sizeRange, turn, type Design, type Layer } from "../../domain/sleeve.ts";
import { placement, sleevePrint } from "../../mtg/SleevePrint.tsx";
import styles from "./Sleeve.module.css";

type Drag = {
  id: number; index: number; layer: Layer; start: DOMPoint; inverse: DOMMatrix;
  mode: string; moved: boolean;
};

function Handles({ layer }: { layer: Layer }) {
  const [w, h] = layerSize(layer);
  const x = Math.max(20, w * layer.size / 200), y = Math.max(20, h * layer.size / 200);
  return <g transform={placement(layer)} className={styles.handles}>
    <path d={`M-${x} -${y}H${x}V${y}H-${x}Z M0 -${y}v-33`} fill="none" pointerEvents="none"/>
    {[-x, x].flatMap(cx => [-y, y].map(cy => <g key={cx + "," + cy} data-handle="resize" transform={`translate(${cx} ${cy})`}>
      <circle r="20" opacity="0"/><rect x="-7" y="-7" width="14" height="14" rx="2"/>
    </g>))}
    <g data-handle="rotate" transform={`translate(0 ${-y - 33})`}>
      <circle r="20" opacity="0"/><circle r="9"/>
    </g>
  </g>;
}

export function SleeveCanvas({ design, index, snap, pick, replace }: {
  design: Design; index: number; snap: boolean; pick: (i: number) => void;
  replace: (i: number, layer: Layer, gesture: object) => void;
}) {
  const drag = useRef<Drag | null>(null);
  const [moving, move] = useState(false);
  const layer = design.layers[index];
  function start(e: PointerEvent<SVGSVGElement>) {
    if (drag.current || e.button !== 0) return;
    e.currentTarget.focus({ preventScroll: true });
    const target = e.target as Element;
    const mode = target.closest<SVGGElement>("[data-handle]")?.dataset.handle;
    const i = mode ? index : Number(target.closest<SVGGElement>("[data-layer]")?.dataset.layer ?? -1);
    pick(i);
    if (i < 0) return;
    const inverse = e.currentTarget.getScreenCTM()!.inverse();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { id: e.pointerId, mode: mode ?? "move", layer: design.layers[i], index: i,
      start: new DOMPoint(e.clientX, e.clientY).matrixTransform(inverse), inverse, moved: false };
  }
  function update(e: PointerEvent<SVGSVGElement>) {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(d.inverse);
    const dx = p.x - d.start.x, dy = p.y - d.start.y;
    if (!d.moved && Math.hypot(dx, dy) < 2) return;
    d.moved = true;
    const l = d.layer, next = { ...l };
    if (d.mode === "resize") {
      const distance = (q: DOMPoint) => Math.hypot(q.x - l.x, q.y - l.y);
      next.size = clamp(Math.round(l.size * distance(p) / distance(d.start)), ...sizeRange(l));
    } else if (d.mode === "rotate") {
      const angle = (q: DOMPoint) => Math.atan2(q.y - l.y, q.x - l.x) * 180 / Math.PI;
      const step = e.shiftKey ? 15 : 1;
      next.rotation = turn(step * Math.round((l.rotation + angle(p) - angle(d.start)) / step));
    } else {
      next.x = clamp(Math.round(l.x + dx), 0, 400);
      next.y = clamp(Math.round(l.y + dy), 0, 560);
      if (snap && !e.altKey) {
        if (Math.abs(next.x - 200) < 7) next.x = 200;
        if (Math.abs(next.y - 280) < 7) next.y = 280;
      }
      move(snap && !e.altKey);
    }
    replace(d.index, next, d);
  }
  function finish(e: PointerEvent<SVGSVGElement>) {
    if (drag.current?.id === e.pointerId) { drag.current = null; move(false); }
  }
  return <svg viewBox="-52 -60 504 680" aria-label="Editable sleeve" tabIndex={0} className={styles.canvas}
    onPointerDown={start} onPointerMove={update} onPointerUp={finish} onPointerCancel={finish} onLostPointerCapture={finish}>
    <svg width="400" height="560">{sleevePrint(design, true)}</svg>
    {layer && !layer.locked && !layer.hidden && <Handles layer={layer}/>}
    {moving && layer && <path className={styles.guides} pointerEvents="none"
      d={(layer.x === 200 ? "M200 -32V592" : "") + (layer.y === 280 ? "M-32 280H432" : "")}/>}
  </svg>;
}
