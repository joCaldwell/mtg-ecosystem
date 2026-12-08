import type { ReactNode } from "react";
import { Dot } from "./Dot.tsx";
import { cx } from "./internal.ts";
import styles from "./Byline.module.css";

/** Who did something. Neutral text; an agent's name carries a small violet
 *  mark instead of violet words, so a feed of agent rows stays quiet. */
export function Byline({ agent, children, className }: { agent?: boolean; children: ReactNode; className?: string }) {
  return <span className={cx(styles.byline, className)}>{agent && <Dot tone="agent" aria-hidden="true" />}{children}</span>;
}
