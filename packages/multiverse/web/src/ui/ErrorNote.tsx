import type { HTMLAttributes, ReactNode } from "react";
import { cx } from "./internal.ts";
import styles from "./ErrorNote.module.css";

/** What went wrong, in words, with the way to recover (a retry) inside it. */
export function ErrorNote({ className, action, children, ...rest }: HTMLAttributes<HTMLDivElement> & { action?: ReactNode }) {
  return <div role="alert" className={cx(styles.error, action != null && styles.withAction, className)} {...rest}>
    {action != null ? <><span className={styles.message}>{children}</span><span className={styles.action}>{action}</span></> : children}
  </div>;
}
