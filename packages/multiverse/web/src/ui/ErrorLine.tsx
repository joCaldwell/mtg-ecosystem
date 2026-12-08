import type { ReactNode } from "react";
import { Icon } from "./Icon.tsx";
import { cx } from "./internal.ts";
import styles from "./ErrorLine.module.css";

export interface ErrorLineProps {
  /** What went wrong, in plain words: no status codes or server text. */
  children: ReactNode;
  /** The fix, shown as a link at the end of the sentence ("Try again", "Resume it"). */
  action?: { label: string; onAction: () => void } | { label: string; href: string };
  id?: string;
  className?: string;
}

/**
 * Error form A: one quiet line. A small red alert mark, the message in body
 * text and the fix as an inline link. No box and no coloured outline.
 *
 * For agents choosing an error form:
 * - Use ErrorLine for an error that belongs to one field or one button row:
 *   under a text field, under a dialog's buttons when its submit failed, or
 *   in a tight row or popover where a panel would not fit.
 * - Use ErrorPanel when a page or a section could not load or cannot work.
 * - Use an error toast (`toast(message, { tone: "error" })`) when pressing a
 *   button on the page failed (save, start, delete, import). Inside a modal
 *   dialog use ErrorLine instead: the dialog covers the toast.
 * - Before any of these, prevent the error when the page already knows the
 *   action would fail (disable or replace the action).
 */
export function ErrorLine({ children, action, id, className }: ErrorLineProps) {
  return (
    <p id={id} role="alert" className={cx(styles.line, className)}>
      <Icon name="alert" size={16} className={styles.icon} />
      <span>
        {children}
        {action ? " " : null}
        {action && "href" in action ? <a className={styles.fix} href={action.href}>{action.label}</a>
          : action ? <button type="button" className={styles.fix} onClick={action.onAction}>{action.label}</button> : null}
      </span>
    </p>
  );
}
