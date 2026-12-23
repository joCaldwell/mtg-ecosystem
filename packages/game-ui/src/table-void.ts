/** Event horizon: the decision bar's backdrop (TableVoid), a black core
 * whose amber rim breathes (a 3.8 s pulse in brightness and glow spread)
 * while its inner edge drifts by smooth noise, after Josh's approved
 * reference (void-bar/event-horizon-drift-plus.html). The glow is drawn
 * once per size. Each frame, at most 32 a second, redraws the core and the
 * threads, which swirl while embers travel the rim (the top one way, the
 * bottom the other), and sets the pulse's opacity. It opens from the centre with each prompt and
 * closes in reverse; consecutive prompts keep it open, and the drift and
 * pulse keep their phase. It runs only while open, shown and on screen;
 * under reduced motion it is one still frame. */

/** The ends' shape: `compact` caps about 18 px past the controls, or
 * `tapered` points (horizon-felt). */
export type TableVoidEnds = 'compact' | 'tapered';
const ENDS_USED: TableVoidEnds = 'compact';

interface EndShape {
  /** From the content's edge to the end, given half the content's width
   * (narrow under 522 px) and how far up the end the content's corners sit (0–1). */
  reach: (half: number, narrow: boolean, corner: number) => number;
  /** Length of each end's curve from its tip, given the half width R. */
  cap: (r: number) => number;
  /** The tip curve's controls as fractions of the cap: c1 (x, height), c2 (x). */
  c1: readonly [number, number];
  c2: number;
  /** Threads drift at the tips (tapered) or bend along the middle (compact). */
  tipDrift: boolean;
  /** Shines at each end: rx, ry, colour, strength, pulse. */
  tips: readonly (readonly [number, number, string, number, number])[];
}
const ENDS: Record<TableVoidEnds, EndShape> = {
  compact: {
    reach: (_, narrow, k) => Math.max(narrow ? 20 : 34, 8 + 38 * (1 - Math.sqrt(1 - k * k))), cap: (r) => Math.min(r * .48, 38), c1: [0, .5523], c2: .4477, tipDrift: false,
    tips: [[37, 29, '#ff8d32', .19, 0], [4, 21, '#ffbd67', .28, .07]],
  },
  tapered: {
    reach: (half) => half / 4, cap: (r) => r, c1: [.125, 1], c2: .37, tipDrift: true,
    tips: [[55, 12, '#ff7f2e', .4, 0], [48, 1.6, '#ffba5c', .53, .1], [9, 4, '#fff2c2', .65, 0], [64, 35, '#fc902e', .16, 0], [32, 5, '#ffb96b', .31, 0]],
  },
};

const OPEN_MS = 300, CLOSE_MS = 100, GRACE_MS = 60, FADE_MS = 140, FRAME_MS = 1000 / 32, PULSE_S = 3.8;
const DEEP = '#ff7f28', TINT = '#ffcf83', HOT = '#fff4db';
const PAD_Y = 44;

type Seg = [number, number, number, number, number, number, number, number];
type Canvas2D = OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D;

function seeded(seed: number) {
  return () => (seed = seed * 16807 % 2147483647) / 2147483647;
}

// The reference's value noise: periodic along the rim, smooth in time.
const VALUES = (() => { const rnd = seeded(97); return Float32Array.from({ length: 4096 }, () => rnd() * 2 - 1); })();
function noise(pos: number, count: number, time: number) {
  const a = Math.floor(pos), b = Math.floor(time);
  const mix = (x: number, y: number, f: number) => x + (y - x) * f * f * (3 - 2 * f);
  const row = (n: number) => mix(VALUES[(n * 83 + a % count) & 4095]!, VALUES[(n * 83 + (a + 1) % count) & 4095]!, pos - a);
  return mix(row(b), row(b + 1), time - b);
}
/** Drift and pulse time in seconds: it runs only while a void does, and
 * is shared, so a remounted slot carries on where the last one stopped. */
let clock = 0;
const pulseAt = (t: number) => .5 - .5 * Math.cos(t * 2 * Math.PI / PULSE_S);

function shine(c: Canvas2D, x: number, y: number, rx: number, ry: number, color: string, alpha: number) {
  if (alpha <= 0 || rx <= 0 || ry <= 0) return;
  c.save(); c.translate(x, y); c.scale(rx, ry); c.globalAlpha = Math.min(1, alpha);
  const g = c.createRadialGradient(0, 0, 0, 0, 0, 1);
  g.addColorStop(0, color); g.addColorStop(.32, color + '88'); g.addColorStop(1, color + '00');
  c.fillStyle = g; c.fillRect(-1, -1, 2, 2); c.restore();
}

/** The geometry for one content box. */
interface Geo {
  readonly key: string;
  /** Canvas box, relative to the host, and the core's centre in it. */
  readonly left: number; readonly top: number; readonly w: number; readonly h: number; readonly cx: number;
  /** Half width to the ends, half height of the core, the ends' cap. */
  readonly r: number; readonly v: number; readonly a: number;
  /** The top and bottom rims, for the embers' tracks. */
  readonly rims: readonly [readonly Seg[], readonly Seg[]];
}

/** One rim from the left end to the right: s −1 the top, 1 the bottom. */
function rim(g: Pick<Geo, 'r' | 'v' | 'a'>, s: number, off = 0, drift = 0): Seg[] {
  const e = ENDS[ENDS_USED], { r, a } = g, v = g.v + off;
  const tip = e.tipDrift ? drift : 0, bend = e.tipDrift ? 0 : drift * .5;
  // An end taller than its cap (a stacked bar) straightens into a rounded corner.
  const up = v * (1 - Math.min(1, a / v) * (1 - e.c1[1]));
  const left: Seg = [-r, 0, -r + e.c1[0] * a, s * up + tip, -r + e.c2 * a, s * v, -r + a, s * v];
  const right: Seg = [r - a, s * v, r - e.c2 * a, s * v, r - e.c1[0] * a, s * up - tip, r, 0];
  if (a >= r) return [[...left.slice(0, 6), 0, s * v] as Seg, [0, s * v, ...right.slice(2)] as Seg];
  return [left, [-r + a, s * v, -r * .64, s * (v + bend), -r * .37, s * v, 0, s * v],
    [0, s * v, r * .37, s * v, r * .64, s * (v - bend), r - a, s * v], right];
}
function trace(c: Canvas2D, segs: readonly Seg[], move = true) {
  if (move) c.moveTo(segs[0]![0], segs[0]![1]);
  for (const q of segs) c.bezierCurveTo(q[2], q[3], q[4], q[5], q[6], q[7]);
}
const reverse = (segs: readonly Seg[]) => segs.map((q) => [q[6], q[7], q[4], q[5], q[2], q[3], q[0], q[1]] as Seg).reverse();
function lens(c: Canvas2D, g: Geo) {
  c.beginPath();
  trace(c, g.rims[0]);
  trace(c, reverse(g.rims[1]), false);
  c.closePath();
}
function point(q: Seg, t: number) {
  const u = 1 - t;
  return [u * u * u * q[0] + 3 * u * u * t * q[2] + 3 * u * t * t * q[4] + t * t * t * q[6],
    u * u * u * q[1] + 3 * u * u * t * q[3] + 3 * u * t * t * q[5] + t * t * t * q[7]] as const;
}
/** A point `out` px off a rim, `u` 0–1 from its left end. */
function along(g: Geo, s: number, u: number, out: number) {
  const segs = g.rims[s < 0 ? 0 : 1], f = Math.min(.9999, Math.max(0, u)) * segs.length, q = segs[Math.floor(f)]!;
  const [x, y] = point(q, f % 1), [x1, y1] = point(q, Math.min(1, f % 1 + .01));
  let nx = y1 - y, ny = x - x1;
  const d = Math.hypot(nx, ny) || 1;
  if (ny * s < 0) { nx = -nx; ny = -ny; }
  return [x + nx / d * out, y + ny / d * out] as const;
}

/** The geometry for a content box (x, y, w, h relative to a host `room`
 * px wide) whose bar corner is `radius` px (its `--game-bar-radius`, the
 * rim's least half-height): the glow stops short of the host's sides. */
function geometry(x: number, y: number, w: number, h: number, room: number, radius: number): Geo {
  const e = ENDS[ENDS_USED];
  // A tall (stacked) bar gets more room above and below, and enough reach that
  // the content's corners clear the curving ends; no end crosses the host's sides.
  const v = Math.max(radius, h / 2 + (h > 44 ? 10 : 3)), mid = x + w / 2;
  const r = Math.max(w / 2 + 6, Math.min(w / 2 + e.reach(w / 2, w < 522, h / 2 / v), mid - 6, room - mid - 6)), a = Math.min(r, e.cap(r));
  const pad = Math.max(64, r * .16);
  const left = Math.round(mid - r - Math.max(12, Math.min(pad, mid - r))), right = Math.round(mid + r + Math.max(12, Math.min(pad, room - mid - r)));
  const ch = Math.ceil(2 * (v + PAD_Y)), shape = { r, v, a };
  return { key: `${Math.round(x)} ${Math.round(y)} ${Math.round(w)} ${Math.round(h)} ${Math.round(room)} ${radius}`,
    left, top: Math.round(y + h / 2 - ch / 2), w: right - left, h: ch, cx: mid - left, r, v, a, rims: [rim(shape, -1), rim(shape, 1)] };
}
/** The layers, bottom up, as TableVoid renders their canvases: the shadow
 * and the rim's glow at the pulse's low; what the pulse adds at its high;
 * the threads and embers; the drifting core; the light at its ends. Soft
 * layers draw at 1x; threads and core are redrawn each frame. */
export const VOID_LAYERS = ['base', 'pulse', 'threads', 'core', 'tips'] as const;
type Layer = (typeof VOID_LAYERS)[number];
const SOFT = new Set<Layer>(['base', 'pulse']);

function stroke(c: Canvas2D, color: string, alpha: number, width: number, blur = 0) {
  c.globalAlpha = alpha; c.strokeStyle = color; c.lineWidth = width; c.shadowBlur = blur; c.shadowColor = color;
  c.stroke(); c.shadowBlur = 0;
}

/** A still layer: `low` 1 for the pulse's low, 0 for what its high adds. */
function draw(layer: 'base' | 'pulse' | 'tips', c: Canvas2D, g: Geo) {
  const { r, v } = g;
  c.globalCompositeOperation = 'lighter';
  if (layer === 'base' || layer === 'pulse') {
    const low = layer === 'base';
    if (low) {
      c.globalCompositeOperation = 'source-over';
      lens(c, g); c.shadowColor = '#000'; c.shadowBlur = 24; c.fillStyle = '#000'; c.fill(); c.shadowBlur = 0;
      c.globalCompositeOperation = 'lighter';
    }
    for (const s of [-1, 1]) {
      shine(c, 0, s * v, r * 1.13, low ? 45 : 59, '#e48938', low ? .10 : .12);
      shine(c, s * r * .62, s * v * .9, r * .51, 49, '#ffa557', low ? .10 : .09);
      if (low) shine(c, -s * r * .62, s * v * .9, r * .49, 50, '#e17c2b', .13);
      c.beginPath(); trace(c, g.rims[s < 0 ? 0 : 1]);
      stroke(c, '#ff4b09', low ? .09 : .10, 11, 28); stroke(c, '#ff801e', low ? .31 : .18, 3, 12);
      shine(c, s * r * .93, 0, 80, 47, '#ff8228', low ? .22 : .12);
    }
  } else {
    for (const s of [-1, 1]) for (const [rx, ry, color, alpha] of ENDS[ENDS_USED].tips) shine(c, s * r, 0, rx, ry, color, alpha);
  }
}

/** The rim's threads, its tinted line and its embers at `time` (s), at
 * the pulse's `pulse` (0–1): the threads swirl and the embers travel, the
 * top rim's rightward and the bottom's leftward. */
function threads(c: Canvas2D, g: Geo, time: number, pulse: number) {
  const rnd = seeded(221), strength = .64 + .42 * pulse;
  for (const s of [-1, 1]) {
    for (let j = 0; j < 23; j++) {
      const wave = time * (.5 + rnd() * .65) + j * 1.9, off = rnd() * 9 - 2 + Math.sin(wave) * 3;
      c.beginPath(); trace(c, rim(g, s, off, (rnd() * 22 + 7 + Math.cos(wave) * 8) * s));
      stroke(c, j % 5 ? '#f75b14' : TINT, (.035 + rnd() * .115) * strength, rnd() * 1.3);
    }
    // A blur each frame would cost several times the rest: a wide faint stroke is its glow.
    c.beginPath(); trace(c, rim(g, s, 3 + 2 * Math.sin(time * 1.5), (20 + 6 * Math.cos(time)) * s));
    stroke(c, TINT, (.32 + .20 * pulse) * .22, 3.4); stroke(c, TINT, .32 + .20 * pulse, .8);
    for (let n = 0; n < 29; n++) {
      const u = (rnd() + time * (.045 + .21 * rnd())) % 1, out = rnd() ** 2 * 18 + 1 + Math.sin(time * 1.7 + n) * 3;
      const tail = Math.max(0, u - (rnd() ** 4 * 6 + .55) / (2 * g.r)), at = (k: number) => s > 0 ? 1 - k : k;
      const [x0, y0] = along(g, s, at(u), out), [x1, y1] = along(g, s, at(tail), out + .2);
      c.beginPath(); c.moveTo(x0, y0); c.lineTo(x1, y1);
      stroke(c, n % 3 ? DEEP : HOT, (.22 + .18 * Math.sin(time * 2.9 + n)) * Math.sin(Math.PI * u) ** .35, rnd() * 1.1 + .2);
    }
  }
}

/** Fades a layer's canvas at every side, so no edge of it shows. */
function fade(c: Canvas2D, w: number, h: number) {
  c.globalCompositeOperation = 'destination-in'; c.globalAlpha = 1;
  const sides = c.createLinearGradient(0, 0, w, 0), soft = Math.min(.25, 40 / w);
  sides.addColorStop(0, '#0000'); sides.addColorStop(soft, '#000'); sides.addColorStop(1 - soft, '#000'); sides.addColorStop(1, '#0000');
  c.fillStyle = sides; c.fillRect(0, 0, w, h);
  const ends = c.createLinearGradient(0, 0, 0, h), top = 34 / h;
  ends.addColorStop(0, '#0000'); ends.addColorStop(top, '#000'); ends.addColorStop(1 - top, '#000'); ends.addColorStop(1, '#0000');
  c.fillStyle = ends; c.fillRect(0, 0, w, h);
}

/** The core canvas's margin past the rim: its line, and the drift. */
const CORE_M = 6;

/** The core's outline sampled as the reference samples it, 145 points a
 * side, each with how far the drift moves it (x in the caps, y by height)
 * and where it sits on the loop (0–1, clockwise from the left end). */
function outline(g: Geo) {
  const { r, v, a } = g, n = 145, out = new Float32Array(n * 2 * 5);
  let i = 0;
  for (const s of [-1, 1]) {
    const segs = g.rims[s < 0 ? 0 : 1], caps = segs.length === 4;
    for (let k = 0; k < n; k++) {
      const q = k / (n - 1), f = s < 0 ? q : 1 - q;
      const [x, z] = !caps ? point(segs[f < .5 ? 0 : 1]!, f < .5 ? f * 2 : f * 2 - 1)
        : f < .125 ? point(segs[0]!, f / .125) : f > .875 ? point(segs[3]!, (f - .875) / .125)
          : [-(r - a) + (f - .125) / .75 * 2 * (r - a), s * v] as const;
      out.set([x, z, Math.sign(x) * Math.max(0, Math.abs(x) - r + a) / (a || 1), z / v, (s < 0 ? q : 1 + q) * .5], i);
      i += 5;
    }
  }
  return out;
}

/** The black core, its edge and the sharp rim line, drifted at `time`. */
function drawCore(c: CanvasRenderingContext2D, g: Geo, pts: Float32Array, edge: CanvasGradient, time: number, k: number) {
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.clearRect(0, 0, c.canvas.width, c.canvas.height);
  c.setTransform(k, 0, 0, k, (g.r + CORE_M) * k, (g.v + CORE_M) * k);
  c.beginPath();
  for (let i = 0; i < pts.length; i += 5) {
    const u = pts[i + 4]!;
    const d = time < 0 ? 0 : 1.47 * noise(u * 17 + time * .41, 17, time * .79) + .51 * noise(u * 39 + time * .93, 39, time * 1.13 + 72);
    c.lineTo(pts[i]! + d * pts[i + 2]!, pts[i + 1]! + d * pts[i + 3]!);
  }
  c.closePath();
  c.globalAlpha = .31 + .18 * pulseAt(Math.max(0, time)); c.strokeStyle = '#ff801e'; c.lineWidth = 3; c.stroke();
  c.globalAlpha = 1; c.fillStyle = '#000'; c.fill();
  c.globalAlpha = .7; c.strokeStyle = edge; c.lineWidth = 1; c.stroke();
}

/** The open/close scale, sampled so the width leads the height (void.html). */
const OPENING = Array.from({ length: 9 }, (_, i) => {
  const u = i / 8, t = u * u * (3 - 2 * u);
  return { x: Math.max(.002, t ** .77), y: Math.max(.002, t ** 1.25), opacity: Math.min(1, t * 4) };
});
const MOTION: Keyframe[] = OPENING.map(({ x, y, opacity }) => ({ transform: `scale(${x}, ${y})`, opacity }));
/** The bar's words, cut to the rim meanwhile. */
const WORDS: Keyframe[] = OPENING.map(({ x, y }) => ({ clipPath: `inset(${50 - 50 * y}% ${50 - 50 * x}%)` }));

/** The backdrop's lifecycle: bars attach while they show. */
export class TableVoidEngine {
  private readonly root: HTMLElement;
  private readonly canvases: HTMLCanvasElement[];
  private readonly targets: { readonly element: HTMLElement; readonly steady: boolean }[] = [];
  private readonly resize: ResizeObserver;
  private readonly seen: IntersectionObserver;
  private readonly reduce: MediaQueryList | undefined;
  private geo: Geo | null = null;
  private core: { pts: Float32Array; edge: CanvasGradient; k: number } | null = null;
  private threads: CanvasRenderingContext2D | null = null;
  /** Reduced motion, as the query's change events report it. */
  private reduced: boolean;
  private dpr = 1;
  private open = false;
  private onScreen = true;
  private motion: Animation | null = null;
  private closing: ReturnType<typeof setTimeout> | undefined;
  /** The last bar's look, fading out before the rim closes. */
  private ghost: { el: HTMLElement; fade: Animation } | null = null;
  private frame = 0;
  private last = 0;
  private dead = false;

  constructor(root: HTMLElement) {
    this.root = root;
    this.canvases = [...root.querySelectorAll('canvas')];
    const view = root.ownerDocument.defaultView;
    this.reduce = view?.matchMedia('(prefers-reduced-motion: reduce)');
    // Read once: in Chromium, reading `matches` between a change and its
    // event swallows the event, and the frames would read it.
    this.reduced = !!this.reduce?.matches;
    this.resize = new ResizeObserver(() => this.measure());
    this.seen = new IntersectionObserver((entries) => { this.onScreen = !!entries.at(-1)?.isIntersecting; this.sync(); });
    this.seen.observe(root);
    root.ownerDocument.addEventListener('visibilitychange', this.sync);
    this.reduce?.addEventListener('change', this.restyle);
  }

  /** A bar shows: open (or stay open) behind it. Returns its detach. */
  attach(target: HTMLElement, steady = false): () => void {
    clearTimeout(this.closing);
    this.drop();
    const entry = { element: target, steady };
    this.targets.push(entry);
    // A bar replacing another in an open void swaps in at once (set before
    // anything reads its style); otherwise its words come with the rim.
    if ((this.open && !this.motion) || this.still) target.dataset.voidShown = '';
    this.resize.observe(target);
    const host = this.root.offsetParent;
    // Its border box: a tray opening or closing changes only its padding.
    if (host) this.resize.observe(host, { box: 'border-box' });
    this.measure();
    // A live bar can replace a steady one during the close delay. Restart
    // its pulse even if the rim is already open and the size hasn't changed.
    if (!this.open || this.still) this.show(true);
    else this.sync();
    this.reveal(target);
    return () => {
      // A parent's cleanup can dispose the engine before its bar detaches.
      if (this.dead) return;
      this.resize.unobserve(target);
      const index = this.targets.indexOf(entry);
      if (index >= 0) this.targets.splice(index, 1);
      if (this.targets.length) { this.measure(); this.paint(); this.sync(); return; }
      // The content fades out first; another bar replacing this one keeps the void open.
      if (!steady && this.open && !this.motion && target.dataset.voidShown !== undefined) this.fadeOut(target);
      this.closing = setTimeout(() => {
        if (this.targets.length) return;
        const fade = this.ghost?.fade;
        if (!fade || fade.playState === 'finished') { this.drop(); this.show(false, steady); return; }
        fade.onfinish = () => { if (this.targets.length) return; this.drop(); this.show(false, steady); };
      }, GRACE_MS);
    };
  }

  /** The bar's words show inside the rim as it opens, never a ring without them. */
  private reveal(target: HTMLElement) {
    const motion = this.motion;
    if (!motion || !this.open || target.dataset.voidShown !== undefined) return;
    target.dataset.voidShown = 'fade';
    const words = target.querySelector(':scope > [data-flow]')?.animate(WORDS, { duration: OPEN_MS });
    if (words) words.currentTime = motion.currentTime;
  }

  /** A still copy of the leaving bar, over its place, fading out. */
  private fadeOut(target: HTMLElement) {
    const box = target.getBoundingClientRect(), at = this.root.getBoundingClientRect();
    if (!box.width || this.still) return;
    const el = target.cloneNode(true) as HTMLElement, s = el.style;
    el.inert = true;
    s.position = 'absolute'; s.margin = '0'; s.pointerEvents = 'none';
    s.left = `${box.left - at.left}px`; s.top = `${box.top - at.top}px`; s.width = `${box.width}px`; s.height = `${box.height}px`;
    this.root.append(el);
    this.ghost = { el, fade: el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: FADE_MS, easing: 'ease-in', fill: 'forwards' }) };
  }

  private drop() {
    this.ghost?.fade.cancel();
    this.ghost?.el.remove();
    this.ghost = null;
  }

  dispose() {
    this.dead = true;
    clearTimeout(this.closing);
    this.drop();
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.motion?.cancel();
    this.motion = null;
    this.resize.disconnect();
    this.seen.disconnect();
    this.root.ownerDocument.removeEventListener('visibilitychange', this.sync);
    this.reduce?.removeEventListener('change', this.restyle);
  }

  private get steady() { return !!this.targets.at(-1)?.steady; }
  private get still() { return this.reduced || this.steady || typeof this.root.animate !== 'function'; }

  private measure() {
    const target = this.targets.at(-1)?.element, host = this.root.offsetParent;
    if (!target || !host) return;
    const box = target.getBoundingClientRect(), at = host.getBoundingClientRect(), css = getComputedStyle(target);
    const px = (k: 'paddingLeft' | 'paddingRight' | 'paddingTop' | 'paddingBottom') => parseFloat(css[k]) || 0;
    const w = box.width - px('paddingLeft') - px('paddingRight'), h = box.height - px('paddingTop') - px('paddingBottom');
    if (w <= 0 || h <= 0) return;
    const s = this.root.style, g = geometry(box.left + px('paddingLeft') - at.left, box.top + px('paddingTop') - at.top, w, h, at.width, parseFloat(css.borderTopLeftRadius) || 0);
    const dpr = Math.min(2, this.root.ownerDocument.defaultView?.devicePixelRatio ?? 1);
    // From the slot's foot, where it stands: as it closes up after a tall bar,
    // the void and the leaving bar's copy stay in place.
    s.bottom = `${at.height - g.top - g.h}px`;
    if (g.key === this.geo?.key && dpr === this.dpr) return;
    this.geo = g; this.dpr = dpr;
    s.left = `${g.left}px`; s.width = `${g.w}px`; s.height = `${g.h}px`;
    s.transformOrigin = `${g.cx}px 50%`;
    VOID_LAYERS.forEach((layer, i) => {
      const canvas = this.canvases[i];
      if (!canvas) return;
      if (layer === 'core') {
        // Only the core is redrawn each frame, so its canvas is just the core's box.
        const cw = 2 * (g.r + CORE_M), ch = 2 * (g.v + CORE_M), cs = canvas.style;
        cs.left = `${g.cx - g.r - CORE_M}px`; cs.top = `${g.h / 2 - g.v - CORE_M}px`; cs.width = `${cw}px`; cs.height = `${ch}px`;
        canvas.width = Math.round(cw * dpr); canvas.height = Math.round(ch * dpr);
        const c = canvas.getContext('2d');
        if (!c) return;
        const edge = c.createLinearGradient(-g.r, 0, g.r, 0);
        [HOT, DEEP, TINT, DEEP, HOT].forEach((color, n) => edge.addColorStop(n / 4, color));
        this.core = { pts: outline(g), edge, k: dpr };
        return;
      }
      const k = SOFT.has(layer) ? 1 : dpr;
      canvas.width = Math.round(g.w * k); canvas.height = Math.round(g.h * k);
      const c = canvas.getContext('2d');
      if (layer === 'threads') this.threads = c;
      // The threads' edge fade is the stylesheet's mask: per frame it would cost more than they do.
      if (!c || layer === 'threads') return;
      c.setTransform(k, 0, 0, k, g.cx * k, g.h * k / 2);
      draw(layer as 'base' | 'pulse' | 'tips', c, g);
      c.setTransform(k, 0, 0, k, 0, 0);
      fade(c, g.w, g.h);
    });
    this.paint();
  }

  /** The moving parts at the clock: the drifted core, the threads and
   * embers, and the pulse; under reduced motion, one still frame. */
  private paint() {
    const g = this.geo, core = this.core, canvas = this.canvases[VOID_LAYERS.indexOf('core')], c = canvas?.getContext('2d');
    const still = this.still, pulse = this.steady ? 0 : still ? .5 : pulseAt(clock);
    if (core && c && g) drawCore(c, g, core.pts, core.edge, still ? -1 : clock, core.k);
    const t = this.threads;
    if (t && g) {
      const k = this.dpr;
      t.setTransform(1, 0, 0, 1, 0, 0);
      t.clearRect(0, 0, t.canvas.width, t.canvas.height);
      t.setTransform(k, 0, 0, k, g.cx * k, g.h * k / 2);
      // Source-over, not lighter: as faint as the threads are, it looks the
      // same and rasterizes several times faster (the canvas still adds to the table).
      t.globalCompositeOperation = 'source-over';
      threads(t, g, still ? 0 : clock, pulse);
    }
    const glow = this.canvases[VOID_LAYERS.indexOf('pulse')];
    if (glow) glow.style.opacity = String(pulse);
  }

  private show(open: boolean, instant = false) {
    this.open = open;
    const m = this.motion, root = this.root;
    if (this.still || instant) {
      m?.cancel(); this.motion = null;
      if (open) root.dataset.open = ''; else delete root.dataset.open;
      if (open) for (const { element } of this.targets) element.dataset.voidShown = '';
      this.paint();
      this.sync();
      return;
    }
    const rate = open ? 1 : -OPEN_MS / CLOSE_MS;
    if (m) { m.updatePlaybackRate(rate); return; }
    if (!open && root.dataset.open === undefined) return;
    root.dataset.open = '';
    const motion = root.animate(MOTION, { duration: OPEN_MS, fill: 'both' });
    motion.playbackRate = rate;
    if (!open) motion.currentTime = OPEN_MS;
    motion.onfinish = () => {
      if (motion.playbackRate < 0) delete root.dataset.open;
      motion.cancel();
      if (this.motion === motion) this.motion = null;
      this.sync();
    };
    this.motion = motion;
    this.sync();
  }

  /** Reduced motion turned on or off: repaint (a still frame when on), then run or stop. */
  private readonly restyle = (event: MediaQueryListEvent) => { this.reduced = event.matches; this.paint(); this.sync(); };

  /** Runs the drift, the pulse and the threads only while the void
   * is open, shown and on screen; `data-run` on the root marks it running. */
  private readonly sync = () => {
    const run = this.root.dataset.open !== undefined && this.onScreen && this.root.ownerDocument.visibilityState === 'visible' && !this.still;
    if (run) this.root.dataset.run = ''; else delete this.root.dataset.run;
    if (run === !!this.frame) return;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    if (!run) return;
    this.last = performance.now();
    const tick = (now: number) => {
      if (now - this.last >= FRAME_MS - 1) {
        clock += Math.min(.15, (now - this.last) / 1000);
        this.last = now;
        this.paint();
      }
      this.frame = requestAnimationFrame(tick);
    };
    this.frame = requestAnimationFrame(tick);
  };
}
