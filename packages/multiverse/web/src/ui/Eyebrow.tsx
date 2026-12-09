import type { HTMLAttributes } from "react";
import { cx } from "./internal.ts";
import styles from "./Eyebrow.module.css";

/** A section's head: sentence case at the body's colour, never an all-caps label. */
export function Eyebrow({ as: Tag = "div", className, ...rest }: HTMLAttributes<HTMLElement> & { as?: "div" | "h2" | "h3" | "h4" }) {
  return <Tag className={cx(styles.eyebrow, className)} {...rest} />;
}
