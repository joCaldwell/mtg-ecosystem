import { useId } from "react";
import styles from "./PlayDie.module.css";

/** The dice drawn as their own solids; any other die is drawn as a disc. */
export type PlayDieSides = 2 | 4 | 6 | 8 | 10 | 12 | 20 | 100;

/** Each die's silhouette as seen face-on, in a 100-unit box: the body, the
 * face the number sits on, the edges between facets and the number's centre. */
const SHAPES: Record<PlayDieSides, { body: string; face: string; edges: string; cx: number; cy: number; back?: string }> = {
  2: { body: "M50 6a44 44 0 1 1 0 88a44 44 0 1 1 0-88z", face: "M50 16a34 34 0 1 1 0 68a34 34 0 1 1 0-68z", edges: "", cx: 50, cy: 50 },
  4: {
    body: "M50 5L96 88H4z",
    face: "M50 24L81 81H19z",
    edges: "M50 5V24 M96 88L81 81 M4 88L19 81",
    cx: 50, cy: 63,
  },
  6: {
    body: "M20 5H80Q95 5 95 20V80Q95 95 80 95H20Q5 95 5 80V20Q5 5 20 5z",
    face: "M24 15H76Q85 15 85 24V76Q85 85 76 85H24Q15 85 15 76V24Q15 15 24 15z",
    edges: "M8 9L17 18 M92 9L83 18 M92 91L83 82 M8 91L17 82",
    cx: 50, cy: 50,
  },
  8: {
    body: "M50 3L95 50L50 97L5 50z",
    face: "M50 10L86 56H14z",
    edges: "M50 3V10 M95 50L86 56 M5 50L14 56 M86 56L50 97L14 56",
    cx: 50, cy: 42,
  },
  10: {
    body: "M50 3L94 38L50 97L6 38z",
    face: "M50 13L75 41L50 66L25 41z",
    edges: "M50 3V13 M94 38L75 41 M6 38L25 41 M50 66V97",
    cx: 50, cy: 40,
  },
  12: {
    body: "M50 6L94.7 38.5L77.6 91H22.4L5.3 38.5z",
    face: "M50 26L75.7 44.7L65.9 74.8H34.1L24.3 44.7z",
    edges: "M50 6V26 M94.7 38.5L75.7 44.7 M77.6 91L65.9 74.8 M22.4 91L34.1 74.8 M5.3 38.5L24.3 44.7",
    cx: 50, cy: 52,
  },
  20: {
    body: "M50 2L91.6 26V74L50 98L8.4 74V26z",
    face: "M50 25L76 70H24z",
    edges: "M50 2V25 M8.4 26L50 25L91.6 26 M91.6 26L76 70L91.6 74 M76 70L50 98L24 70 M8.4 26L24 70L8.4 74",
    cx: 50, cy: 56,
  },
  // Percentile: a d10 with its tens partner behind it.
  100: {
    back: "M62 2L98 32L62 80L26 32z",
    body: "M44 14L84 45L44 98L4 45z",
    face: "M44 23L66 48L44 70L22 48z",
    edges: "M44 14V23 M84 45L66 48 M4 45L22 48 M44 70V98",
    cx: 44, cy: 47,
  },
};

/** A die face-on. `value` is the number on its face; `null` leaves it blank,
 * and `blurred` dims it while the die tumbles. Decorative: the surrounding
 * control or result names it. */
export function DieShape({ sides, value, variant = "solid", blurred = false, className }: {
  sides: number;
  value: number | null;
  variant?: "solid" | "outline";
  blurred?: boolean;
  className?: string;
}) {
  const shape = SHAPES[sides as PlayDieSides] ?? SHAPES[2];
  // Lit from above: each solid die's faces shade toward the felt.
  const light = `die-${useId().replace(/[^\w-]/g, "")}`;
  const solid = variant === "solid";
  const text = value === null ? "" : String(value);
  const size = sides === 4 || (sides === 20 && text.length > 1) ? (text.length > 1 ? 26 : 32)
    : text.length > 2 ? (sides === 100 ? 22 : 26) : text.length > 1 ? 33 : 38;
  return (
    <svg viewBox="0 0 100 100" aria-hidden="true" focusable="false"
      className={`${styles.die} ${solid ? styles.solid : styles.outline} ${blurred ? styles.blurred : ""} ${className ?? ""}`}>
      {shape.back && (
        <mask id={`${light}-behind`}>
          <rect width="100" height="100" fill="white" /><path d={shape.body} fill="black" stroke="black" strokeWidth="4" />
        </mask>
      )}
      {solid && (
        <defs>
          <linearGradient id={`${light}-body`} x1="0" y1="0" x2="0.35" y2="1">
            <stop offset="0" className={styles.bodyLit} /><stop offset="1" className={styles.bodyShade} />
          </linearGradient>
          <linearGradient id={`${light}-face`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" className={styles.faceLit} /><stop offset="1" className={styles.faceShade} />
          </linearGradient>
        </defs>
      )}
      {shape.back && <path className={`${styles.body} ${styles.back}`} d={shape.back} mask={`url(#${light}-behind)`} fill={solid ? `url(#${light}-body)` : undefined} />}
      <path className={styles.body} d={shape.body} fill={solid ? `url(#${light}-body)` : undefined} />
      <path className={styles.face} d={shape.face} fill={solid ? `url(#${light}-face)` : undefined} />
      {shape.edges && <path className={styles.edges} d={shape.edges} />}
      {text && (
        <text className={`${styles.value} ${sides >= 9 && (value === 6 || value === 9) ? styles.marked : ""}`} x={shape.cx} y={shape.cy} fontSize={size} textAnchor="middle" dominantBaseline="central">
          {text}
        </text>
      )}
    </svg>
  );
}
