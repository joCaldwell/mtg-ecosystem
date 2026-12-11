import type { ReactNode } from "react";
import styles from "./PageHeader.module.css";

export interface PageHeaderProps {
  title: ReactNode;
  /** Navigation already names this section. Only its controls need space. */
  hideTitle?: boolean;
  /** Compact state beside the title, rather than explanatory heading copy. */
  meta?: ReactNode;
  actions?: ReactNode;
}

export function PageHeader({ title, meta, actions, hideTitle }: PageHeaderProps) {
  if (hideTitle) return <>
    <h1 className="visually-hidden">{title}</h1>
    {(meta || actions) && <header className={styles.header}>
      <div className={styles.controls}>
        {meta && <div className={styles.text}>{meta}</div>}
        {actions && <div className={styles.actions}>{actions}</div>}
      </div>
    </header>}
  </>;
  return (
    <header className={styles.header}>
      <div className={styles.frame}>
        <div className={styles.text}>
          <div className={styles.heading}>
            <h1 className={styles.title}>{title}</h1>
            {meta ? <div className={styles.meta}>{meta}</div> : null}
          </div>
        </div>
        {actions ? <div className={styles.actions}>{actions}</div> : null}
      </div>
    </header>
  );
}
