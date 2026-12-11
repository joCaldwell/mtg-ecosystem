/** Table coordinates are in circumradii. X right, Y toward the hand, Z above the felt. */
export type Vec = [number, number, number];
export const up: Vec = [0, 0, 1];
export const add = (a: Vec, b: Vec): Vec => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const mul = (v: Vec, k: number): Vec => [v[0] * k, v[1] * k, v[2] * k];
export const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec, b: Vec): Vec => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
export const unit = (v: Vec) => mul(v, 1 / (Math.sqrt(dot(v, v)) || 1));

/** Unit quaternion, vector part followed by scalar part. */
export type Rotation = [Vec, number];
export function turn([axis, w]: Rotation, v: Vec): Vec {
  const t = mul(cross(axis, v), 2);
  return add(v, add(mul(t, w), cross(axis, t)));
}
export function spin([v, w]: Rotation, axis: Vec, angle: number): Rotation {
  const s = mul(unit(axis), Math.sin(angle / 2)),
    c = Math.cos(angle / 2);
  return [add(add(mul(v, c), mul(s, w)), cross(s, v)), w * c - dot(s, v)];
}

interface Face {
  points: Vec[];
  normal: Vec;
  center: Vec;
}
export interface Solid {
  vertices: Vec[];
  faces: Face[];
  /** For a tetrahedron the number at the uppermost corner wins. */
  tops: Vec[];
}

function face(points: Vec[], normal: Vec): Face {
  const center = mul(points.reduce(add), 1 / points.length);
  const x = unit(add(points[0]!, mul(center, -1))),
    y = cross(normal, x);
  const angle = (v: Vec) => Math.atan2(dot(v, y) - dot(center, y), dot(v, x) - dot(center, x));
  return { points: points.sort((a, b) => angle(a) - angle(b)), normal, center };
}

// Each supporting plane gives one face, including coplanar groups (the
// pentagons of the d12 and kites of the d10). Built once per shape.
function hull(vertices: Vec[]): Solid {
  const faces: Face[] = [];
  for (const [i, a] of vertices.entries()) {
    for (const [j, b] of vertices.entries()) {
      if (j <= i) continue;
      for (const c of vertices.slice(j + 1)) {
        let n = unit(cross(add(b, mul(a, -1)), add(c, mul(a, -1))));
        if (dot(n, a) < 0) n = mul(n, -1);
        const distance = dot(n, a);
        if (distance < 1e-6 || faces.some((f) => dot(n, f.normal) > 0.999999)) continue;
        if (vertices.some((v) => dot(n, v) > distance + 1e-6)) continue;
        faces.push(
          face(
            vertices.filter((v) => dot(n, v) >= distance - 1e-6),
            n,
          ),
        );
      }
    }
  }
  return { vertices, faces, tops: vertices.length === 4 ? vertices : faces.map((f) => f.normal) };
}

const signs = [-1, 1];
function makeSolid(sides: number): Solid {
  if (sides === 4 || sides === 6) {
    return hull(signs.flatMap((x) => signs.flatMap((y) => (sides === 4 ? [x * y] : signs).map((z) => unit([x, y, z])))));
  }
  if (sides === 8)
    return hull(
      signs.flatMap<Vec>((s) => [
        [s, 0, 0],
        [0, s, 0],
        [0, 0, s],
      ]),
    );
  if (sides === 10) {
    const h = (1 - Math.cos(Math.PI / 5)) / (1 + Math.cos(Math.PI / 5));
    return hull([
      up,
      mul(up, -1),
      ...Array.from({ length: 10 }, (_, i): Vec => [
        0.86 * Math.cos((i * Math.PI) / 5),
        0.86 * Math.sin((i * Math.PI) / 5),
        i % 2 ? -h : h,
      ]),
    ]);
  }
  if (sides === 12 || sides === 20) {
    const phi = (1 + Math.sqrt(5)) / 2;
    const ico = hull(
      signs.flatMap((x) => signs.flatMap((y) => [unit([0, x, y * phi]), unit([x, y * phi, 0]), unit([y * phi, 0, x])])),
    );
    return sides === 20 ? ico : hull(ico.tops);
  }
  // Coins, d2 and unusual host dice use a two-sided numbered counter.
  const faces = signs.map((s) =>
    face(
      Array.from({ length: 32 }, (_, i): Vec => [Math.cos((i * Math.PI) / 16), Math.sin((i * Math.PI) / 16), s * 0.095]),
      mul(up, s),
    ),
  );
  return { faces, vertices: faces.flatMap((f) => f.points), tops: faces.map((f) => f.normal) };
}

const solids = new Map<number, Solid>();
export function solid(sides: number): Solid {
  if (!solids.has(sides)) solids.set(sides, makeSolid(sides));
  return solids.get(sides)!;
}
