import type { ReactNode } from "react";
import { Icon, type IconName } from "./Icon.tsx";
import styles from "./EmptyState.module.css";

export interface EmptyStateProps {
  /** The one line: what is (not) here. */
  title: ReactNode;
  /** A quiet mark above the line, when there is no art. */
  icon?: IconName;
  /** Credited art above the line (a DeckArt strip); wins over the icon. */
  art?: ReactNode;
  /** The main action as a button, and at most one quieter one beside it. */
  action?: ReactNode;
  /** When the empty state is all the page has, its title is the page heading. */
  heading?: "h1" | "h2";
}

/** Nothing to show: art or an icon, one line and the action that fills it.
 *  No box around it, so it reads as the page, not a placeholder. */
export function EmptyState({ title, icon, art, action, heading }: EmptyStateProps) {
  const Title = heading ?? "p";
  return (
    <div className={styles.empty}>
      {art ? <div className={styles.art}>{art}</div> : icon ? <span className={styles.icon}><Icon name={icon} size={18} /></span> : null}
      <Title className={styles.title}>{title}</Title>
      {action ? <div className={styles.action}>{action}</div> : null}
    </div>
  );
}
