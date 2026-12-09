import type { ReactNode, UIEventHandler } from "react";
import { cx } from "./internal.ts";
import styles from "./Page.module.css";

export interface PageProps {
  /** Usually a PageHeader. Stays put while the body scrolls. */
  header?: ReactNode;
  children: ReactNode;
  /** md is reading width, lg is wide content, full uses all the room. */
  width?: "md" | "lg" | "full";
  /** False when the body supplies independently scrolling panes. */
  scroll?: boolean;
  className?: string;
  /** Sits under the content, at the bottom of the window when the content is short. */
  footer?: ReactNode;
  onScroll?: UIEventHandler<HTMLDivElement>;
}

export function Page({ header, children, width = "lg", scroll = true, className, footer, onScroll }: PageProps) {
  return (
    <div className={cx(styles.page, styles[width], className)}>
      {header}
      <div className={cx(scroll ? styles.scroll : styles.workspace, footer != null && styles.footed)} onScroll={onScroll}>
        <div className={styles.content}>{children}</div>
        {footer != null && <div className={styles.footer}>{footer}</div>}
      </div>
    </div>
  );
}
