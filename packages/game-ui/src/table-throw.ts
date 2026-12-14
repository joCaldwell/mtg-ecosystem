import type { CoinResult } from './coin-result.ts';
import { add, cross, dot, mul, solid, spin, turn, unit, up, type Rotation, type Solid, type Vec } from './throw-solids.ts';

export interface ThrowResult {
  readonly id: number;
  readonly coins: readonly CoinResult[];
  readonly dice?: readonly { readonly sides: number; readonly value: number }[] | undefined;
}

interface Piece {
  shape: Solid;
  labels: string[];
  coin: boolean;
}

function pieces({ dice, coins }: ThrowResult): Piece[] {
  function die(sides: number, value: number, percentile = ''): Piece {
    const shape = solid(sides);
    const labels = shape.tops.map((_, i) => {
      const n = ((value + i - 1) % sides) + 1;
      return percentile ? String(n % 10) + (percentile === 'tens' ? '0' : '') : String(n);
    });
    return { shape, labels, coin: false };
  }
  if (dice)
    return dice.flatMap(({ sides, value }) =>
      sides === 100
        ? [die(10, Math.floor(value / 10) || 10, 'tens'), die(10, value % 10 || 10, 'ones')]
        : [die(sides, value)],
    );
  return coins.map(({ heads }) => ({ shape: solid(2), coin: true, labels: heads ? ['H', 'T'] : ['T', 'H'] }));
}

export interface Pose {
  position: Vec;
  rotation: Rotation;
}
interface Body extends Pose, Piece {
  velocity: Vec;
  angular: Vec;
  frames: Pose[];
}
export const HZ = 120;
const STEPS = 156;
const SETTLE = 24;

function bottom(body: Body): Vec {
  const [axis, w] = body.rotation;
  const vertical = turn([mul(axis, -1), w], up);
  const lowest = body.shape.vertices.reduce((a, b) => (dot(a, vertical) < dot(b, vertical) ? a : b));
  return turn(body.rotation, lowest);
}

function advance(body: Body) {
  const dt = 1 / HZ;
  const speed = Math.sqrt(dot(body.angular, body.angular));
  body.rotation = spin(body.rotation, body.angular, speed * dt);
  body.velocity[2] -= 48 * dt;
  body.position = add(body.position, mul(body.velocity, dt));
  const r = bottom(body);
  if (body.position[2] + r[2] > 0) return;
  body.position[2] = -r[2];

  // Normal impulse at the lowest vertex, including its angular velocity.
  // Unit mass and a scalar approximation to inverse rotational inertia.
  const inverseI = 3;
  const contact = add(body.velocity, cross(body.angular, r));
  const lever = cross(r, up);
  const disc = body.shape.faces.length === 2;
  const bounce = contact[2] < -3 ? (disc ? 0.26 : 0.46) : 0;
  const normal = (Math.max(0, -contact[2]) * (1 + bounce)) / (1 + inverseI * dot(lever, lever));
  const slide: Vec = [contact[0], contact[1], 0];
  const friction = Math.min(0.36 * normal, Math.sqrt(dot(slide, slide)) / (1 + inverseI * dot(r, r)));
  const impulse = add(mul(up, normal), mul(unit(slide), -friction));
  body.velocity = mul(add(body.velocity, impulse), 0.957);
  body.angular = mul(add(body.angular, mul(cross(r, impulse), inverseI)), disc ? 0.81 : 0.946);
}

// Circular footprints keep even a large pool readable. Resolve impacts in
// the plane of the table; pieces can pass over one another in flight.
function collide(bodies: Body[], width: number, height: number) {
  for (const [i, a] of bodies.entries()) {
    for (let j = 0; j < i; j++) {
      const b = bodies[j]!;
      const dx = b.position[0] - a.position[0],
        dy = b.position[1] - a.position[1];
      if (dx * dx + dy * dy >= 4 || Math.abs(a.position[2] - b.position[2]) > 1.5) continue;
      const d = Math.sqrt(dx * dx + dy * dy);
      const n: Vec = d ? [dx / d, dy / d, 0] : [1, 0, 0];
      const impulse = 0.79 * Math.max(0, dot(a.velocity, n) - dot(b.velocity, n));
      a.position = add(a.position, mul(n, d / 2 - 1));
      b.position = add(b.position, mul(n, 1 - d / 2));
      a.velocity = add(a.velocity, mul(n, -impulse));
      b.velocity = add(b.velocity, mul(n, impulse));
    }
    for (const k of [0, 1] as const) {
      const edge = (k ? height : width) / 2 - 1.12;
      if (Math.abs(a.position[k]) <= edge) continue;
      const sign = Math.sign(a.position[k]);
      a.position[k] = edge * sign;
      if (sign * a.velocity[k] > 0) a.velocity[k] *= -0.55;
    }
  }
}

/** The felt a throw gets on a whole canvas of this aspect, in scene units. */
export function sceneSize(result: ThrowResult, aspect: number) {
  const height = Math.max(11.5, Math.sqrt((pieces(result).length * 12) / aspect), 8 / aspect);
  return { width: height * aspect, height };
}

/** Simulate before drawing so the already-decided result can be engraved
 * on the winning face from frame one. Only the motion uses this seed.
 * `box` sets the walls instead, such as a free lane of the table. */
export function simulate(result: ThrowResult, aspect: number, box?: { width: number; height: number }) {
  let seed = Math.imul(result.id, 2654435761);
  const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296;
  const items = pieces(result);
  const { width, height } = box ?? sceneSize(result, aspect);
  const columns = Math.max(1, Math.min(items.length, Math.floor(width / 2.1)));
  const drift = (random() - 0.5) * Math.min(width - columns * 2.05, 4);
  const bodies = items.map((piece, i): Body => {
    const flip = piece.shape.faces.length === 2;
    const x = ((i % columns) - (Math.min(columns, items.length - Math.floor(i / columns) * columns) - 1) / 2) * 2.05;
    const y = 0.39 * height - Math.floor(i / columns) * 2.05;
    return {
      ...piece,
      frames: [],
      position: [x + drift, y - random() * 0.65, 1.1 + random() * 1.2],
      rotation: spin([[0, 0, 0], 1], [random(), random(), random()], random() * (flip ? 0.4 : 6)),
      velocity: [
        (random() - 0.5) * 9 - x * 0.28,
        -height * (0.31 + random() * 0.22) + Math.floor(i / columns) * 1.1,
        (flip ? 12 : 7) + random() * 3,
      ],
      angular: [flip ? 32 + random() * 10 : 12 + random() * 10, (random() - 0.5) * (flip ? 6 : 32), (random() - 0.5) * 14],
    };
  });
  for (let step = 0; step < STEPS; step++) {
    bodies.forEach(advance);
    collide(bodies, width, height);
    for (const body of bodies) body.frames.push({ position: body.position, rotation: body.rotation });
  }
  for (const body of bodies) {
    // Finish the last rock flush with the felt, even for an edge landing.
    const { rotation, shape, labels } = body;
    const normals = shape.tops.map((v) => turn(rotation, v));
    const top = normals.reduce((a, b) => (a[2] > b[2] ? a : b));
    const index = normals.indexOf(top);
    // On a cube, put the complementary pip count across from each face.
    if (labels.length === 6) {
      const order = [index, ...normals.keys()];
      const unused = new Set(labels);
      body.labels = [];
      for (const i of order) {
        if (body.labels[i]) continue;
        const opposite = normals.findIndex((n) => dot(normals[i]!, n) < -0.999);
        const value = unused.values().next().value!;
        const other = String(7 - Number(value));
        body.labels[i] = value;
        body.labels[opposite] = other;
        unused.delete(value);
        unused.delete(other);
      }
    } else {
      body.labels = labels.map((_, i) => labels[(i + labels.length - index) % labels.length]!);
    }
    for (let i = 1; i <= SETTLE; i++) {
      const t = 1 - (1 - i / SETTLE) ** 3;
      body.rotation = spin(rotation, cross(top, up), Math.acos(Math.min(1, top[2])) * t);
      const floor = -bottom(body)[2];
      const [x, y, z] = body.position;
      body.frames.push({ position: [x, y, Math.max(floor, z + (floor - z) * t)], rotation: body.rotation });
    }
  }
  return { width, height, bodies };
}

export type ThrowScene = ReturnType<typeof simulate>;
