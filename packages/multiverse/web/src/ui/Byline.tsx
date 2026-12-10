import type { ReactNode } from "react";
import { cx } from "./internal.ts";
import styles from "./Byline.module.css";

/** Who did something, in words. An agent's name ("deckhelper for rowan")
 *  follows a small square frame, the one agent glyph; no colour says "agent". */
export function Byline({ agent, children, className }: { agent?: boolean; children: ReactNode; className?: string }) {
  return <span className={cx(styles.byline, className)}>
    {agent && <svg className={styles.glyph} viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
      <rect x="1.5" y="1.5" width="13" height="13" rx="2.5" stroke="currentColor" strokeWidth="1.4" />
      <rect x="5.5" y="5.5" width="5" height="5" rx="1" fill="currentColor" />
    </svg>}
    {children}
  </span>;
}
