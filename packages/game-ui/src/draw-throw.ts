import type { ThrowScene, Pose } from './table-throw.ts';
import { add, cross, dot, mul, turn, unit, type Vec } from './throw-solids.ts';

type Pen = CanvasRenderingContext2D;
type Body = ThrowScene['bodies'][number];
const camera: Vec = [-0.12, 0.24, 1];
const light = unit([-0.4, -0.5, 1]);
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

function drawBody(ctx: Pen, body: Body, pose: Pose) {
  const { shape, labels, coin } = body;
  const sides = shape.faces.length;
  const rotate = (v: Vec) => turn(pose.rotation, v);
  const [x, y, z] = pose.position;
  ctx.save();
  ctx.translate(x + 0.23 * z, y + 0.34 * z);
  ctx.scale(1.08 + z * 0.17, 0.95 + z * 0.15);
  const shadow = ctx.createRadialGradient(0, 0, 0.25, 0, 0, 1.22);
  shadow.addColorStop(0, `rgba(0,0,0,${1 / (1 + 0.42 * z)})`);
  shadow.addColorStop(1, 'transparent');
  ctx.fillStyle = shadow;
  ctx.fillRect(-1.25, -1.25, 2.5, 2.5);
  ctx.restore();

  ctx.save();
  ctx.translate(...project(pose.position));
  ctx.scale(1 + z * 0.095, 1 + z * 0.095);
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
    const shade = Math.round(57 + 32 * dot(light, n) + 10 * n[2]);
    const ivory = ctx.createLinearGradient(-0.4, -1, 0.4, 1);
    ivory.addColorStop(0, `hsl(44 40% ${shade + 6}%)`);
    ivory.addColorStop(1, `hsl(39 24% ${shade - 7}%)`);
    ctx.fillStyle = ctx.strokeStyle = ivory;
    ctx.lineWidth = sides === 6 ? 0.085 : 0.038;
    polygon(ctx, points);
    ctx.lineWidth = 0.016;
    ctx.strokeStyle = '#fff9';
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
    ctx.fillStyle = n[2] > 0.95 ? '#161410' : '#3d3329';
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

export function drawThrow(ctx: Pen, scene: ThrowScene, frame: number) {
  const { width, height } = ctx.canvas;
  const scale = Math.min(width / (scene.width + 1), height / (scene.height + 1.5));
  ctx.resetTransform();
  ctx.clearRect(0, 0, width, height);
  ctx.setTransform(scale, 0, 0, scale, width / 2, height / 2 + 0.4 * scale);
  const bodies = scene.bodies.map((body) => ({ body, pose: body.frames[frame] ?? body.frames.at(-1)! }));
  bodies.sort((a, b) => a.pose.position[2] - b.pose.position[2]);
  for (const { body, pose } of bodies) drawBody(ctx, body, pose);
}
