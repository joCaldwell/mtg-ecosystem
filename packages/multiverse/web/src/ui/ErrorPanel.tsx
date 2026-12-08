import type { ReactNode } from "react";
import { Button } from "./Button.tsx";
import { Icon } from "./Icon.tsx";
import { cx } from "./internal.ts";
import styles from "./ErrorPanel.module.css";

export interface ErrorPanelProps {
  /** What happened, in plain words ("Couldn't load your decks"). */
  title: ReactNode;
  /** Why, when it helps; muted. Never raw server text or a status code. */
  children?: ReactNode;
  /** The fix, a small button such as "Resume game"; wins over `onRetry`. */
  action?: ReactNode;
  /** Shows the standard "Try again" button. */
  onRetry?: () => void;
  /** When the error is all the page has, its title is the page heading. */
  heading?: "h1" | "h2";
  className?: string;
}

/**
 * Error form B: a neutral panel. The standard surface with the hairline
 * `--edge`; red appears only in the icon. A bold line says what happened, a
 * muted line says why, and the button on the right fixes it.
 *
 * For agents choosing an error form:
 * - Use ErrorPanel when the error belongs to a page or a section: a list,
 *   a panel or a whole page could not load, or a part of the page cannot work
 *   until something is fixed. Give it the fix (usually `onRetry`).
 * - Use ErrorLine for one field or one button row, and inside dialogs.
 * - Use an error toast (`toast(message, { tone: "error" })`) when pressing a
 *   button failed; the page itself stays as it was.
 */
export function ErrorPanel({ title, children, action, onRetry, heading, className }: ErrorPanelProps) {
  const Title = heading ?? "p";
  const fix = action ?? (onRetry ? <Button size="sm" icon={<Icon name="retry" />} onClick={onRetry}>Try again</Button> : null);
  return (
    <div role="alert" className={cx(styles.panel, className)}>
      <Icon name="alert" size={16} className={styles.icon} />
      <div className={styles.message}>
        <Title className={styles.title}>{title}</Title>
        {children ? <p className={styles.why}>{children}</p> : null}
      </div>
      {fix ? <div className={styles.fix}>{fix}</div> : null}
    </div>
  );
}
