import { useEffect, useRef, type ReactNode } from 'react';
import surface from './surface.module.css';
import styles from './PlayPrompt.module.css';

export interface PlayPromptAction {
  readonly id: string;
  readonly label: string;
  readonly disabled?: boolean;
  /** Why the action is unavailable, or what it does. */
  readonly title?: string;
  /** A toggle, such as a candidate drafted into the answer. */
  readonly pressed?: boolean;
  readonly onSelect: () => void;
}

/** The one prompt bar: what the table asks now, its actions and the primary
 * action Space performs. Space is left to text fields, buttons, links and
 * open menus or dialogs; anywhere else on the page it takes the primary
 * action, even with a card focused. The host decides every action; the bar
 * only shows and forwards them. */
export function PlayPrompt({ title, detail, status, actions, primary, busy = false, label, children }: {
  title: string;
  detail?: ReactNode;
  /** A short state line, such as "Sending…" or a refusal. */
  status?: ReactNode;
  actions: readonly PlayPromptAction[];
  /** The id of the action Space performs. */
  primary?: string | null | undefined;
  /** An answer is on its way: actions wait. */
  busy?: boolean;
  /** The bar's spoken name; the title by default. */
  label?: string;
  /** A compact form the choice needs, under the title. */
  children?: ReactNode;
}) {
  const bar = useRef<HTMLElement>(null);
  const main = actions.find((action) => action.id === primary && !action.disabled);
  const run = useRef<(() => void) | null>(null);
  run.current = main && !busy ? main.onSelect : null;
  useEffect(() => {
    const owner = bar.current?.ownerDocument;
    if (!owner) return;
    function key(e: KeyboardEvent) {
      if (e.key !== ' ' || e.repeat || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || !run.current) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest?.('input, textarea, select, button, a[href], [contenteditable], [role="menu"], [role="dialog"]')) return;
      e.preventDefault();
      e.stopPropagation();
      run.current();
    }
    owner.addEventListener('keydown', key, true);
    return () => owner.removeEventListener('keydown', key, true);
  }, []);
  return <section ref={bar} className={styles.bar} aria-label={label ?? title} aria-busy={busy || undefined} data-play-keep="">
    <div className={styles.head}>
      <h2 className={styles.title}>{title}</h2>
      {detail && <p className={styles.detail}>{detail}</p>}
      {status && <div className={styles.status} role="status">{status}</div>}
    </div>
    {children && <div className={styles.body}>{children}</div>}
    {actions.length > 0 && <div className={styles.actions}>
      {actions.map((action) => <button key={action.id} type="button" className={`${surface.control} ${styles.action}`}
        data-primary={action.id === main?.id || undefined} disabled={busy || action.disabled} title={action.title}
        aria-keyshortcuts={action.id === main?.id ? 'Space' : undefined} aria-pressed={action.pressed}
        data-pressed={action.pressed || undefined} onClick={action.onSelect}>
        {action.label}{action.id === main?.id && <kbd className={styles.key} aria-hidden="true">Space</kbd>}
      </button>)}
    </div>}
  </section>;
}
