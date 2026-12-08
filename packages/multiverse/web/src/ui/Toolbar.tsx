import type { ReactNode } from "react";
import { cx } from "./internal.ts";
import styles from "./Toolbar.module.css";

/** Peer actions as one frosted-glass bar, for controls that sit on card art.
 *  Put a primary Button first, ghost Buttons for text actions, then a
 *  ToolbarSeparator and labelled IconButtons. */
export function Toolbar({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return <div role="group" aria-label={label} className={cx(styles.toolbar, className)}>{children}</div>;
}

export function ToolbarSeparator() {
  return <span className={styles.separator} aria-hidden="true" />;
}
