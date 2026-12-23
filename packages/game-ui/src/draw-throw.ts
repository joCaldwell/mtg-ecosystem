import type { ThrowScene, Pose } from './table-throw.ts';
import { add, cross, dot, mul, spin, turn, unit, type Vec } from './throw-solids.ts';

const finishes = {
  Ivory: null, Obsidian: [225, 13, 21, '#ffe194'], Amber: [29, 94, 47, '#281000'],
  Frost: [195, 77, 76, '#10304a'], Jade: [161, 68, 34, '#fff0ba'], Amethyst: [260, 56, 46, '#fff4ec'],
  Bloodstone: [354, 74, 33, '#ffead0'], Celestial: [225, 63, 31, '#ffe185'],
} as const;
export type DieFinish = keyof typeof finishes;
export const dieFinishes = Object.keys(finishes) as DieFinish[];

type Pen = CanvasRenderingContext2D;
type Body = ThrowScene['bodies'][number];
const camera: Vec = [-0.09, 0.18, 1];
const light = unit([-0.08, -0.11, 1]);
const project = ([x, y, z]: Vec): [number, number] => [x - z * camera[0], y - z * camera[1]];

function polygon(ctx: Pen, points: Vec[]) {
  ctx.beginPath();
  for (const p of points) ctx.lineTo(...project(p));
  ctx.closePath();
  ctx.fill();
  ctx.stroke();
}

function ring(ctx: Pen, radius: number) {
  ctx.beginPath();
  ctx.arc(0, 0, radius, 0, Math.PI * 2);
  ctx.stroke();
}

function mint(ctx: Pen, label: string, coin: boolean) {
  const metal = ctx.createLinearGradient(-0.6, -1, 0.5, 1);
  const colors = coin
    ? ['#fff3b7', '#c48b39', '#ffdf8c', '#fff2c1', '#b57b28']
    : ['#fffefa', '#ada99f', '#fffdf4', '#ebe6d6', '#b2ad9f'];
  colors.forEach((color, i) => metal.addColorStop(i / 4, color));
  ctx.fillStyle = metal;
  ctx.strokeStyle = coin ? '#794715' : '#625e55';
  ctx.lineWidth = 0.025;
  ring(ctx, 0.98);
  ctx.fill();
  ctx.setLineDash([0.028, 0.05]);
  ctx.lineWidth = 0.085;
  ring(ctx, 0.9);
  ctx.setLineDash([]);
  ctx.lineWidth = 0.025;
  ring(ctx, 0.79);
  ctx.strokeStyle = '#fff8';
  ring(ctx, 0.75);
  ctx.fillStyle = coin ? '#573112' : '#24211b';
  ctx.font = 'bold 100px system-ui';
  ctx.scale(0.009, 0.009);
  ctx.fillText(label, 0, 0, 135);
}

function pips(ctx: Pen, value: number) {
  function pip(x: number, y: number) {
    ctx.beginPath();
    ctx.arc(x, y, 0.103, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }
  ctx.strokeStyle = '#fff7';
  ctx.lineWidth = 0.015;
  if (value % 2) pip(0, 0);
  for (const k of [-0.32, 0.32]) {
    if (value >= 2) pip(k, k);
    if (value >= 4) pip(k, -k);
    if (value === 6) pip(k, 0);
  }
}

type Point = [number, number];

// Trace both halves of the convex silhouette cast onto the table.
function outline(points: Point[]) {
  const edge = () => {
    const chain: Point[] = [];
    for (const p of points) {
      while (chain.length >= 2) {
        const a = chain.at(-2)!;
        const b = chain.at(-1)!;
        if ((b[0] - a[0]) * (p[1] - a[1]) > (b[1] - a[1]) * (p[0] - a[0])) break;
        chain.pop();
      }
      chain.push(p);
    }
    chain.pop();
    return chain;
  };
  points.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const lower = edge();
  points.reverse();
  return lower.concat(edge());
}

function drawShadow(ctx: Pen, body: Body, pose: Pose) {
  const vertices = body.shape.vertices.map((v) => add(pose.position, turn(pose.rotation, v)));
  // Clearance, unlike center height, is zero when any corner touches down.
  const gap = Math.max(0, Math.min(...vertices.map((v) => v[2])));
  const shadow = vertices.map<Point>(([x, y, z]) => [x - (z * light[0]) / light[2], y - (z * light[1]) / light[2]]);
  ctx.save();
  ctx.beginPath();
  for (const point of outline(shadow)) ctx.lineTo(...point);
  ctx.closePath();
  ctx.lineJoin = 'round';
  ctx.fillStyle = ctx.strokeStyle = '#090704';
  ctx.globalAlpha = 0.43 / (1 + 2 * gap);
  ctx.fill();
  for (const width of [0.07, 0.16, 0.32, 0.56]) {
    ctx.globalAlpha *= 0.67;
    ctx.lineWidth = width * (1 + gap);
    ctx.stroke();
  }
  ctx.restore();
  return gap;
}

function drawBody(ctx: Pen, body: Body, pose: Pose, gap: number, finish: DieFinish) {
  const { shape, labels, coin } = body;
  const sides = shape.faces.length;
  const rotate = (v: Vec) => turn(pose.rotation, v);
  ctx.save();
  ctx.translate(...project(pose.position));
  ctx.scale(1 + gap * 0.095, 1 + gap * 0.095);
  ctx.lineJoin = 'round';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  if (sides === 2) {
    // The reeded edge stays visible even when the coin is edge-on.
    const rim = shape.faces[0]!.points;
    for (const [i, a] of rim.entries()) {
      const b = rim[(i + 1) % rim.length]!;
      const normal = rotate([a[0], a[1], 0]);
      if (dot(camera, normal) < -0.12) continue;
      const shade = 35 + 40 * dot(light, normal);
      ctx.fillStyle = coin ? `hsl(37 67% ${shade}%)` : `hsl(45 8% ${shade}%)`;
      ctx.strokeStyle = '#331a0666';
      ctx.lineWidth = 0.018;
      polygon(ctx, [a, b, add(b, [0, 0, 0.19]), add(a, [0, 0, 0.19])].map(rotate));
    }
  }
  for (const [i, face] of shape.faces.entries()) {
    const n = rotate(face.normal);
    if (dot(camera, n) <= 0) continue;
    const points = face.points.map(rotate);
    const center = rotate(face.center);
    const palette = sides === 2 ? null : finishes[finish];
    const gradient = ctx.createLinearGradient(-0.4, -1, 0.4, 1);
    if (palette) {
      const [hue, saturation, lightness] = palette;
      const facing = Math.max(0, dot(light, n));
      const tint = (offset: number) => `hsl(${hue} ${saturation}% ${lightness * (.38 + .67 * facing) + offset * facing}%)`;
      gradient.addColorStop(0, tint(12));
      gradient.addColorStop(.39, tint(2));
      gradient.addColorStop(.65, tint(-5));
      gradient.addColorStop(1, tint(12));
    } else {
      const shade = Math.round(46 + 33 * dot(light, n) + 14 * n[2]);
      gradient.addColorStop(0, `hsl(44 40% ${shade + 6}%)`);
      gradient.addColorStop(1, `hsl(39 24% ${shade - 7}%)`);
    }
    ctx.fillStyle = ctx.strokeStyle = gradient;
    ctx.lineWidth = sides === 6 ? 0.085 : 0.038;
    polygon(ctx, points);
    ctx.lineWidth = 0.016;
    ctx.strokeStyle = '#fff5';
    ctx.stroke();
    if (dot(camera, n) < 0.08) continue;

    // Project the face's tangent axes along with the engraving. Choose
    // upright type in its resting orientation, fixed to the solid in flight.
    const [axis, w] = body.rotation;
    const right = turn([mul(axis, -1), w], [1, 0, 0]);
    const localY = unit(cross(face.normal, right));
    const across = sides === 6 ? unit(add(points[1]!, mul(points[0]!, -1))) : rotate(cross(localY, face.normal));
    const down = cross(n, across);
    ctx.save();
    ctx.clip();
    ctx.transform(...project(across), ...project(down), ...project(center));
    ctx.fillStyle = palette?.[3] ?? (n[2] > 0.95 ? '#161410' : '#3d3329');
    const label = labels[i]!;
    if (sides === 2) mint(ctx, label, coin);
    else if (sides === 6) pips(ctx, Number(label));
    else if (sides === 4) {
      for (const [j, point] of points.entries()) {
        const v = add(point, mul(center, -1));
        ctx.save();
        ctx.rotate(Math.atan2(dot(down, v), dot(across, v)) + Math.PI / 2);
        ctx.scale(0.0038, 0.0038);
        ctx.font = 'bold 100px system-ui';
        ctx.fillText(labels[shape.vertices.indexOf(face.points[j]!)]!, 0, -129);
        ctx.restore();
      }
    } else {
      const size = sides === 20 ? 0.43 : sides === 10 ? 0.5 : 0.62;
      ctx.scale(size / 100, size / 100);
      ctx.font = 'bold 100px system-ui';
      ctx.fillText(label, 0, 0, 112);
      if (sides >= 10 && (label === '6' || label === '9')) ctx.fillRect(-18, 40, 36, 6);
    }
    ctx.restore();
  }
  ctx.restore();
}

/** `view` places the scene's centre at a canvas point, `unit` pixels to a
 * scene unit; by default the scene fills the canvas. */
export function drawThrow(ctx: Pen, scene: ThrowScene, frame: number, exit: number, view?: { x: number; y: number; unit: number }, finish: DieFinish = 'Ivory') {
  const { width, height } = ctx.canvas;
  const scale = view?.unit ?? Math.min(width / (scene.width + 1), height / (scene.height + 1.5));
  const top = view ? view.y / scale : height / (2 * scale);
  ctx.resetTransform();
  ctx.clearRect(0, 0, width, height);
  ctx.setTransform(scale, 0, 0, scale, view?.x ?? width / 2, view?.y ?? height / 2 + 0.4 * scale);
  const bodies = scene.bodies.map((body, i) => {
    let pose = body.frames[frame] ?? body.frames.at(-1)!;
    if (exit > 0) {
      // Lift, then sweep over the far edge. Stagger the pickup across the pool.
      const [x, y, z] = pose.position;
      const t = Math.max(0, Math.min(1, (exit - 0.14 * (i % 5) / 4) / 0.86));
      const sweep = t * t;
      pose = {
        position: [x + (scene.width * 0.3 - x) * sweep, y - (y + top + 3) * sweep, z + 3 * t],
        rotation: spin(pose.rotation, [0.4, 1, i % 2 ? 0.6 : -0.6], t * 2.4),
      };
    }
    return { body, pose, gap: drawShadow(ctx, body, pose) };
  });
  bodies.sort((a, b) => a.pose.position[2] - b.pose.position[2]);
  for (const { body, pose, gap } of bodies) drawBody(ctx, body, pose, gap, finish);
}
