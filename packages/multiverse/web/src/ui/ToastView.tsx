import { useEffect, type ReactNode, type RefObject } from "react";
import { Button } from "./Button.tsx";
import type { ArtRef } from "./Dialog.tsx";
import { Icon } from "./Icon.tsx";
import { IconButton } from "./IconButton.tsx";
import type { ToastAction, ToastOptions } from "./Toast.tsx";
import styles from "./Toast.module.css";

/** The toast's pill, loaded after first paint (Toast.tsx preloads it): the
 * provider and its live regions stay in the shell. */
export function ToastView({ id, message, opts, region, dismiss }: {
  id: number; message: ReactNode; opts: ToastOptions; region: RefObject<HTMLDivElement | null>; dismiss: (id: number) => void;
}) {
  const actions = [opts.action, opts.secondaryAction].filter((a): a is ToastAction => !!a);
  const failed = opts.tone === "error", art: ArtRef | undefined = failed ? undefined : opts.art;
  // Alt+T reaches the first action from anywhere; Escape inside dismisses.
  // Focus returns to where it was when the toast goes.
  useEffect(() => {
    let returnTo: HTMLElement | null = null;
    const inside = () => region.current?.contains(document.activeElement);
    const onKey = (event: KeyboardEvent) => {
      if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyT") {
        const target = region.current?.querySelector<HTMLElement>("button");
        if (!target) return;
        event.preventDefault();
        if (!inside()) returnTo = document.activeElement as HTMLElement | null;
        target.focus();
      } else if (event.key === "Escape" && inside()) {
        event.preventDefault();
        dismiss(id);
      }
    };
    addEventListener("keydown", onKey);
    return () => {
      removeEventListener("keydown", onKey);
      requestAnimationFrame(() => { if (document.activeElement === document.body) returnTo?.focus(); });
    };
  }, [id, region, dismiss]);
  return (
    <div className={styles.toast} aria-keyshortcuts={actions.length ? "Alt+T" : undefined}>
      {failed ? <span className={styles.mark} data-tone="error"><Icon name="alert" size={14} /></span>
        /* JSON quoting keeps the URL one CSS string. */
        : <span className={styles.mark} aria-hidden="true" data-art={art && true} style={art && { backgroundImage: `url(${JSON.stringify(art.image_art_crop)})` }} />}
      {/* The credit is text, so a finger and a screen reader get it too. */}
      <span className={styles.message}>{message}{art && <small className={styles.credit}>Art by {art.artist}</small>}</span>
      {actions.length > 0 && <span className={styles.actions}>
        {actions.map((action, index) => (
          <Button key={action.label} variant={failed && index === 0 ? "primary" : action.main ? "default" : "ghost"} className={action.main ? styles.main : undefined} size="sm" kbd={action.kbd}
            onClick={() => { action.onAction(); dismiss(id); }}>
            {action.label}
          </Button>
        ))}
        {opts.close && <IconButton label="Dismiss" size="sm" onClick={() => dismiss(id)}><Icon name="close" size={12} /></IconButton>}
      </span>}
    </div>
  );
}
