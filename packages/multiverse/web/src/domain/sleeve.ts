import type { SleeveDesign } from "../api/client.ts";

export type Design = Omit<SleeveDesign, "id">;
export type Paint = Design["background"];
export type Layer = Design["layers"][number];
export type ElementLayer = Exclude<Layer, { kind: "Group" }>;
export type Motif = ElementLayer["kind"];

export const symbols = ["Moth", "Crescent", "Pine", "Sun", "Blade", "Flame", "Lotus", "Gem", "Star", "Peak", "Eye", "Crown"] as const;
export const shapes: readonly Motif[] = ["Circle", "Oval", "Square", "Rectangle", "Triangle", "Diamond", "Pentagon", "Hexagon", "Octagon", "Spark", "Heart", "Shield"];
export const lines = ["Line", "Dashed line", "Dotted line", "Double line", "Arc", "Wave", "Zigzag", "Corner"] as const;
export const arrows = ["Arrow", "Double arrow", "Chevron", "Double chevron", "Curved arrow", "Turn arrow", "Fork", "Feathered arrow"] as const;
export type Linework = typeof lines[number] | typeof arrows[number];
const linework = new Set<Motif>([...lines, ...arrows]);
export const isLinework = (kind: Motif): kind is Linework => linework.has(kind);
export const defaultStroke = 12;
export const frames = ["Filigree", "Orbit", "Halo", "Arch", "Stars", "Mountains", "Forest"] as const;
export const palette = ["#ffdb8e", "#fff5ce", "#f7976c", "#ef6170", "#d399fa", "#8fbef9", "#71e7ce", "#229484", "#132e37", "#0b121b"];

export const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(high, v));
export const radians = (a: number) => a * Math.PI / 180;
export const turn = (a: number) => ((a % 360 + 540) % 360) - 180;
export const paint = (...colors: string[]): Paint => ({ fill: colors.length === 1 ? "Solid" : "Linear", colors, angle: 90 });
export const title = (l: Layer) => l.kind === "Text" ? l.text || "Text" : l.kind;
export const count = (l: Layer) => l.kind === "Group" ? l.children.length : 1;
const center = { x: 200, y: 280, rotation: 0, size: 100, mirror: false, locked: false, hidden: false, opacity: 100 };
export function element(kind: Motif, ink?: Paint, size?: number, y?: number): ElementLayer {
  const [width, height] = dimensions(kind);
  const line = isLinework(kind);
  return { ...center, kind, paint: ink ?? { ...paint("#ffdb8e"), angle: line ? 0 : 90 }, ...(line && { stroke: defaultStroke }),
    size: size ?? (width === 400 || kind === "Text" ? 100 : 55),
    y: y ?? (height === 170 ? 480 : 280), ...(kind === "Text" && { text: "MV", font: "Georgia" }) };
}

const foil = paint("#fff4bc", "#f4af48", "#ffedac");
const frame = element("Filigree", foil);
const stars = element("Stars", paint("#ffebbb"));
const mountains = (color: string, y: number) => element("Mountains", paint(color), 106, y);
const forest = (color: string, y: number) => element("Forest", paint(color), 110, y);
export const templates: Design[] = [
  { name: "Moonveil", background: paint("#041821", "#13545a", "#03242c"), layers: [
    stars, mountains("#0b2a36", 467), forest("#051924", 481), element("Orbit", paint("#ffdf92"), 141, 272),
    { ...element("Crescent", foil, 31, 101), rotation: -33 }, element("Star", foil, 18, 451), element("Moth", foil, 124), frame,
  ] },
  { name: "Canopy", background: paint("#04332d", "#157760", "#031c1c"), layers: [
    stars, mountains("#07332e", 456), forest("#041e1b", 483), element("Halo", foil, 147, 256), element("Pine", foil, 113, 245), frame,
  ] },
  { name: "Daybreak", background: paint("#481429", "#b83627", "#f5a149"), layers: [
    stars, element("Sun", foil, 144, 248), mountains("#461b2d", 400), forest("#220e20", 478), frame,
  ] },
  { name: "Eclipse", background: paint("#100f29", "#393564", "#14102a"), layers: [
    stars, element("Orbit", paint("#afa2ef"), 150), element("Crescent", paint("#fcfffe", "#9ee2fb"), 96), element("Arch", paint("#c6c2ff")),
  ] },
  ...([["Multiverse", "Star", "#281808", "#764931"], ["Obsidian", "Gem", "#101116", "#383841"],
    ["Aether", "Lotus", "#092d50", "#2a8fa4"], ["Wildfire", "Flame", "#300718", "#902327"]] as const)
    .map(([name, kind, base, glow]) => ({ name, background: { ...paint(glow, base), fill: "Radial" as const },
      layers: [stars, element("Orbit", foil, 139), element(kind, foil, 91), frame] })),
  { name: "Solid", background: paint("#22473e"), layers: [] },
  { name: "Gradient", background: { ...paint("#1b3c62", "#982f62"), angle: 45 }, layers: [] },
];

export function dimensions(kind: Motif): [number, number] {
  switch (kind) {
    case "Filigree": case "Arch": case "Stars": return [400, 560];
    case "Forest": case "Mountains": return [400, 170];
    case "Text": return [200, 76];
    case "Line": case "Dashed line": case "Dotted line": case "Double line": return [200, 56];
    case "Arrow": case "Double arrow": case "Feathered arrow": case "Arc": case "Wave": case "Zigzag": return [200, 100];
    case "Oval": case "Rectangle": case "Curved arrow": case "Turn arrow": return [200, 140];
    default: return [200, 200];
  }
}

function bounds(layers: ElementLayer[]) {
  const boxes = layers.map(l => {
    const [w, h] = dimensions(l.kind);
    const c = Math.abs(Math.cos(radians(l.rotation))), s = Math.abs(Math.sin(radians(l.rotation)));
    const dx = (w * c + h * s) * l.size / 200, dy = (h * c + w * s) * l.size / 200;
    return { left: l.x - dx, right: l.x + dx, top: l.y - dy, bottom: l.y + dy };
  });
  const left = Math.min(...boxes.map(b => b.left)), right = Math.max(...boxes.map(b => b.right));
  const top = Math.min(...boxes.map(b => b.top)), bottom = Math.max(...boxes.map(b => b.bottom));
  return { x: (left + right) / 2, y: (top + bottom) / 2, width: right - left, height: bottom - top };
}

export function layerSize(l: Layer): [number, number] {
  if (l.kind !== "Group") return dimensions(l.kind);
  const { width, height } = bounds(l.children);
  return [width, height];
}

export function group(layers: ElementLayer[]): Layer {
  const { x, y } = bounds(layers);
  return { ...center, kind: "Group", x, y, children: layers.map(l => ({ ...l, x: l.x - x, y: l.y - y })) };
}

// Compose child transforms in sleeve coordinates, reflecting the rotation
// as well as the offset when the group has been mirrored.
export function ungroup(l: Extract<Layer, { kind: "Group" }>): ElementLayer[] {
  const f = l.size / 100, sign = l.mirror ? -1 : 1;
  const c = Math.cos(radians(l.rotation)), s = Math.sin(radians(l.rotation));
  return l.children.map(child => ({
    ...child, x: l.x + f * (c * child.x * sign - s * child.y), y: l.y + f * (s * child.x * sign + c * child.y),
    rotation: turn(l.rotation + sign * child.rotation), mirror: l.mirror !== child.mirror, size: child.size * f,
    opacity: child.opacity * l.opacity / 100, hidden: child.hidden || l.hidden,
  }));
}

export function sizeRange(l: Layer) {
  const children = l.kind === "Group" ? l.children.map(c => c.size) : [100];
  return [Math.max(5, Math.ceil(100 / Math.min(...children))), Math.min(240, Math.floor(60000 / Math.max(...children)))] as const;
}
