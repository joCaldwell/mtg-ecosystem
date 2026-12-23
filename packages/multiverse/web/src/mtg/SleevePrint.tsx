import { useId, type ReactNode } from "react";
import { defaultStroke, dimensions, isLinework, radians, shapes, type Linework, type Design, type Layer, type Motif, type Paint } from "../domain/sleeve.ts";

const repeat = (n: number, draw: (i: number) => ReactNode) => Array.from({ length: n }, (_, i) => <g key={i}>{draw(i)}</g>);
const paths = {
  Crescent: "M34 -88A94 94 0 1 0 84 39A81 81 0 0 1 34 -88Z M45 -58l6 28 28 6-28 6-6 28-6-28-28-6 28-6Z",
  Pine: "M0 -100 -34 -44 -18 -50 -54 1 -29 -6 -80 53 -48 42 -91 76 -7 68 -7 93 7 93 7 68 91 76 48 42 80 53 29 -6 54 1 18 -50 34 -44Z",
  Blade: "M0 -100 15 -63 9 37 48 23 48 43 8 49 8 80 17 87 0 100 -17 87 -8 80 -8 49 -48 43 -48 23 -9 37 -15 -63ZM0 -73 -5 -53 0 28Z",
  Flame: "M-14 -98C56 -62 56 -18 34 0Q63 -13 65 -45C122 43 50 91 1 97Q55 65 2 8Q12 38 -12 45Q-37 43 -36 21Q-63 54 -24 95Q-118 62 -62 -41Q-65 -4 -35 -7Q7 -25 -14 -98",
  Gem: "M0 -99 74 -4 0 99 -74 -4ZM0 -76 26 -5 0 74 -26 -5ZM-47 -5 -19 -50 -32 -5 -19 46ZM47 -5 19 -50 32 -5 19 46Z",
  Star: "M0 -99 21 -21 99 0 21 21 0 99 -21 21 -99 0 -21 -21Z",
  Peak: "M-100 75 0 -88 44 -14 60 -38 100 75ZM0 -55 -41 17 -11 1 4 14 20 -8 34 0Z",
  Eye: "M-100 0Q0 -114 100 0Q0 114 -100 0ZM-83 0Q0 -84 83 0Q0 84 -83 0ZM0 -37a37 37 0 1 0 .1 0M0 -26Q-22 0 0 26Q22 0 0 -26M0 -99 -6 -62H6Z M0 99 -6 62H6Z",
  Crown: "M-83 37 -99 -57 -32 -2 0 -75 32 -2 99 -57 83 37ZM-81 49H81V68H-81Z",
  Diamond: "M0 -100 77 0 0 100 -77 0Z",
  Rectangle: "M-92 -56H92V56H-92Z",
  Pentagon: "M0 -96 91 -30 56 78H-56L-91 -30Z",
  Octagon: "M-38 -92H38L92 -38V38L38 92H-38L-92 38V-38Z",
  Heart: "M0 88C-20 66 -94 18 -94 -31C-94 -85 -34 -101 0 -54C34 -101 94 -85 94 -31C94 18 20 66 0 88Z",
  Shield: "M0 -96Q40 -73 84 -72V-12Q84 56 0 98Q-84 56 -84 -12V-72Q-40 -73 0 -96Z",
  Square: "M-92 -92H92V92H-92Z",
  Triangle: "M0 -99 87 50 -87 50Z",
  Hexagon: "M0 -100 87 -50 87 50 0 100 -87 50 -87 -50Z",
  Spark: "M0 -99 26 -35 93 -30 41 13 58 80 0 43 -58 80 -41 13 -93 -30 -26 -35Z",
};

const strokes: Record<Linework, string> = {
  Line: "M-88 0H88",
  "Dashed line": "M-88 0H88",
  "Dotted line": "M-84 0H84",
  "Double line": "M-88 -16H88M-88 16H88",
  Arc: "M-88 36Q0 -108 88 36",
  Wave: "M-88 0C-24 -128 24 128 88 0",
  Zigzag: "M-88 32 -44 -32 0 32 44 -32 88 32",
  Corner: "M-76 -76V76H76",
  Arrow: "M-88 0H88M50 -38 88 0 50 38",
  "Double arrow": "M-88 0H88M50 -38 88 0 50 38M-50 -38 -88 0 -50 38",
  Chevron: "M-40 -78 40 0 -40 78",
  "Double chevron": "M-80 -74 -6 0 -80 74M6 -74 80 0 6 74",
  "Curved arrow": "M-86 56Q-64 -36 84 -22M40 -58 84 -22 44 18",
  "Turn arrow": "M-84 56V-20H88M50 -58 88 -20 50 18",
  Fork: "M0 88V0L-76 -76M0 0 76 -76M-76 -24V-76H-24M24 -76H76V-24",
  "Feathered arrow": "M-88 0H88M50 -38 88 0 50 38M-88 -30 -58 0 -88 30M-52 -30 -22 0 -52 30",
};

// Fixed geometry, including every fleck and treetop, across all backs.
const scatter = (i: number) => {
  const n = Math.sin(i * 17.29) * 8351;
  return n - Math.floor(n);
};
const details = {
  Circle: <circle r="98" />,
  Oval: <ellipse rx="94" ry="57" />,
  Moth: <>
    {repeat(2, i => <g transform={i ? "scale(-1 1)" : undefined}>
      <path fillRule="evenodd" d="M3 -9C17 -40 74 -42 100 -78Q100 -36 81 -12Q68 5 37 6Q16 4 3 -9ZM7 2Q35 12 65 5C77 19 62 40 52 41C38 46 52 69 69 81C39 76 38 54 29 42Q16 24 7 2Z M10 -12Q35 -31 54 -34Q33 -22 22 -6ZM24 -5Q54 -42 90 -58Q57 -39 43 -2ZM47 -2Q65 -38 90 -55Q68 -19 68 -9Z M17 11Q36 17 53 12Q29 19 30 30ZM40 35Q43 18 58 15Q60 33 40 35Z" />
      <ellipse cx="71" cy="-31" rx="10" ry="14" transform="rotate(33 71 -31)" fill="#07262d" />
      <circle cx="71" cy="-31" r="5"/><circle cx="50" cy="24" r="3"/>
      <path fill="none" strokeWidth="2" d="M2 -14Q7 -39 27 -47M2 -16Q10 -34 29 -40" />
    </g>)}
    <path d="M0 -23Q12 -14 0 47Q-12 -14 0 -23Z"/><circle cy="-18" r="6"/>
  </>,
  Lotus: <>
    {repeat(2, i => <path transform={i ? "scale(-1 1)" : undefined} d="M6 57Q48 22 100 23Q79 74 6 63M17 42Q41 20 37 -11Q55 -45 80 -52Q81 -8 62 19Q42 22 17 42"/>)}
    <path d="M0 50Q-68 -7 0 -86Q68 -7 0 50"/>
  </>,
  Sun: <><circle r="52"/><circle r="58" fill="none" strokeWidth="2"/>
    {repeat(24, i => <path transform={`rotate(${i * 15})`} d={`M-4 -63 0 ${i % 2 ? -82 : -100} 4 -63Z`}/>)}</>,
  Filigree: <>
    <rect x="-186" y="-266" width="372" height="532" rx="14" fill="none" strokeWidth="2"/>
    <path fill="none" strokeWidth="1" d="M0 -259H143L179 -223V223L143 259H-143L-179 223V-223L-143 -259Z"/>
    {repeat(4, i => <g transform={`scale(${i % 2 ? -1 : 1} ${i < 2 ? 1 : -1})`}>
      <path strokeWidth="1.5" fill="none" d="M88 266Q184 252 186 167M135 266V246H165V215H186M165 246L180 260M105 259L179 185M10 249H69"/>
      <path d="M172 252l3 -12 3 12 -3 9Z M126 255l6 -4 6 4 -6 4Z M174 211l4 -6 4 6 -4 6Z M0 232L4 245 16 249 4 253 0 265Z"/>
      <circle cx="164" cy="244" r="5"/>
    </g>)}
  </>,
  Orbit: <><g fill="none" strokeWidth="1.2"><circle r="94"/><circle r="100"/><circle r="80" strokeDasharray="1.5 4"/><circle r="73"/></g>
    {repeat(80, i => <path strokeWidth={i % 5 ? 1 : 2} transform={`rotate(${i * 4.5})`} d={i % 10 ? "M0 -82V-91" : "M0 -72L-3 -96 0 -107 3 -96Z"}/>)}</>,
  Halo: <><circle r="95" fill="none" strokeWidth="4"/><circle r="83" fill="none" strokeWidth="1"/>
    {repeat(12, i => <circle cy="-89" r="3" transform={`rotate(${i * 30})`}/>)}</>,
  Arch: <path fill="none" strokeWidth="2.5" d="M-170 250V-68Q-170 -193 0 -252Q170 -193 170 -68V250Z M-160 240V-68Q-160 -182 0 -241Q160 -182 160 -68V240Z"/>,
  Stars: repeat(98, i => <g transform={`translate(${Math.round(scatter(i + 1) * 367 - 184)} ${Math.round(scatter(i + 213) * 523 - 261)})`}>
    {i % 8 ? <circle r={i % 3 * .55 + .8} opacity=".6"/> : <path d="M0 -9 2 -2 8 0 2 2 0 9 -2 2 -8 0 -2 -2Z"/>}</g>),
  Mountains: repeat(3, i => <path opacity={[.36, .54, 1][i]} d={`M-200 85L${Array.from({ length: 81 }, (_, j) =>
    `${j * 5 - 200},${Math.round(-56 + i * 33 + Math.sin(j / 4 + i * 11) * 13 + Math.cos(j * .07 + 4) * 20 + Math.sin(j * 17) * 5)}`).join(" ")}L200 85Z`}/>),
  Forest: <><path d="M-200 70H200V90H-200Z"/>{repeat(51, i => <path transform={`translate(${i * 8 - 200} 80) scale(${(.42 + (i * 13 % 23) / 52) * (.65 + Math.abs(i - 25) / 38)})`}
    d="M0 -120 -10 -91 -6 -94 -16 -71 -11 -74 -22 -49 -15 -53 -28 -24 -20 -29 -32 -9 -3 -10 -3 5 3 5 3 -10 32 -9 21 -29 27 -24 16 -53 22 -49 11 -74 16 -71 6 -94 10 -91Z"/>)}</>,
};

export function motif(kind: Motif, stroke?: number, text = "T", font = "Georgia") {
  if (isLinework(kind)) {
    const dash = kind === "Dashed line" ? "23 28" : kind === "Dotted line" ? "0 28" : undefined;
    return <path d={strokes[kind]} fill="none" strokeWidth={stroke ?? defaultStroke}
      strokeLinecap="round" strokeLinejoin="round" strokeDasharray={dash}/>;
  }
  if (kind === "Text") return <text textAnchor="middle" y="21" fontFamily={font} fontSize="66" fontWeight="bold"
    textLength={Math.min(200, 44 * Array.from(text).length)} lengthAdjust="spacingAndGlyphs">{text}</text>;
  const shape = (paths as Partial<Record<Motif, string>>)[kind];
  const drawing = shape ? <path d={shape} fillRule="evenodd"/> : details[kind as keyof typeof details];
  return stroke && shapes.includes(kind)
    ? <g fill="none" strokeWidth={stroke} strokeLinejoin="round">{drawing}</g> : drawing;
}

function Ink({ paint, kind, children }: { paint: Paint; kind?: Motif; children: ReactNode }) {
  const id = useId();
  const { fill, colors, angle } = paint;
  const x = Math.cos(radians(angle)) / 2, y = Math.sin(radians(angle)) / 2;
  const stops = colors.map((color, i) => <stop key={i} offset={i / Math.max(1, colors.length - 1)} stopColor={color}/>);
  // Horizontal paths have zero height, so an object-bounding-box gradient disappears.
  const [w, h] = kind ? dimensions(kind) : [0, 0];
  const units = kind && isLinework(kind) ? { gradientUnits: "userSpaceOnUse",
    gradientTransform: `translate(${-w / 2} ${-h / 2}) scale(${w} ${h})` } : {};
  const ink = fill === "Solid" ? colors[0] : `url(#${id})`;
  return <g fill={ink} stroke={ink} strokeWidth="0">
    {fill !== "Solid" && <defs>{fill === "Linear"
      ? <linearGradient id={id} {...units} x1={.5 - x} x2={.5 + x} y1={.5 - y} y2={.5 + y}>{stops}</linearGradient>
      : <radialGradient id={id} {...units} cx=".5" cy=".5" r=".65">{stops}</radialGradient>}</defs>}
    {children}
  </g>;
}

export const placement = (l: Layer) => `translate(${l.x} ${l.y}) rotate(${l.rotation})`;

function printLayer(l: Layer, i: number, edit: boolean, grouped = false): ReactNode {
  if (l.hidden) return null;
  const mark = l.kind !== "Group" && motif(l.kind, l.stroke, l.text, l.font);
  return <g key={i} transform={`${placement(l)} scale(${(l.mirror ? -1 : 1) * l.size / 100} ${l.size / 100})`}
    opacity={l.opacity / 100} data-layer={edit && !grouped && !l.locked ? i : undefined} pointerEvents={edit && l.locked ? "none" : undefined}>
    {l.kind === "Group" ? l.children.map((child, j) => printLayer(child, j, edit, true))
      : <Ink paint={l.paint} kind={l.kind}>
        {edit && l.stroke && <g data-grab="" opacity="0">{mark}</g>}
        {mark}
      </Ink>}
  </g>;
}

export function sleevePrint({ background, layers }: Pick<Design, "background" | "layers">, edit = false) {
  return <svg width="100%" height="100%" viewBox="0 0 400 560" preserveAspectRatio="none" aria-hidden="true">
    <Ink paint={background}><rect width="400" height="560"/></Ink>
    {layers.map((l, i) => printLayer(l, i, edit))}
  </svg>;
}
