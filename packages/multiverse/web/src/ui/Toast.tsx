import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button.tsx";
import type { ArtRef } from "./Dialog.tsx";
import { Icon } from "./Icon.tsx";
import styles from "./Toast.module.css";

export interface ToastAction {
  label: string;
  kbd?: string;
  onAction: () => void;
}

export interface ToastOptions {
  action?: ToastAction;
  /** A second action after the first, such as showing what was just changed. */
  secondaryAction?: ToastAction;
  /** Milliseconds before it goes away. Default 6000; 10000 for an error. */
  duration?: number;
  /** The credited art of the one deck or card the toast is about. */
  art?: ArtRef;
  /**
   * Error form C: a button press failed (save, start, delete, import). The
   * toast shows a red alert mark instead of art, is announced assertively and
   * its action, the fix ("Try again", "Resume"), is the primary. Page and
   * section errors use ErrorPanel; field, row and in-dialog errors ErrorLine.
   */
  tone?: "error";
}

interface ToastApi {
  /** Shows the toast in place of any other; returns its id for `dismiss`. */
  toast: (message: ReactNode, opts?: ToastOptions) => number;
  /** Removes the current toast, or with an id only that toast if it still shows. */
  dismiss: (id?: number) => void;
}

interface Current {
  id: number;
  message: ReactNode;
  opts: ToastOptions;
}

const ToastContext = /* @__PURE__ */ createContext<ToastApi | null>(null);

let nextId = 1;

export function ToastProvider({ children }: { children: ReactNode }) {
  const [current, setCurrent] = useState<Current | null>(null);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const region = useRef<HTMLDivElement>(null);

  const toast = useCallback((message: ReactNode, opts: ToastOptions = {}) => {
    const id = nextId++;
    setCurrent({ id, message, opts });
    return id;
  }, []);
  const dismiss = useCallback((id?: number) => setCurrent((c) => (id === undefined || c?.id === id ? null : c)), []);
  const api = useMemo(() => ({ toast, dismiss }), [toast, dismiss]);

  // One timer per toast; a replacement toast has a new id, so it restarts.
  const id = current?.id;
  useLayoutEffect(() => {
    // Removing a focused action need not fire blur. Derive pause state from
    // the new toast's actual DOM rather than carrying it across replacements.
    setFocused(region.current?.contains(document.activeElement) ?? false);
    setHovered(region.current?.matches(":hover") ?? false);
  }, [id]);
  const duration = current?.opts.duration ?? (current?.opts.tone === "error" ? 10000 : 6000);
  useEffect(() => {
    if (id === undefined || hovered || focused) return;
    const t = setTimeout(() => setCurrent((c) => (c?.id === id ? null : c)), duration);
    return () => clearTimeout(t);
  }, [id, duration, hovered, focused]);

  // Alt+T reaches the toast's first action from anywhere; Escape inside it
  // dismisses it. Focus returns to where it was.
  const returnTo = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (id === undefined) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyT") {
        const target = region.current?.querySelector<HTMLElement>("button");
        if (!target) return;
        event.preventDefault();
        if (!region.current?.contains(document.activeElement)) returnTo.current = document.activeElement as HTMLElement | null;
        target.focus();
      } else if (event.key === "Escape" && region.current?.contains(document.activeElement)) {
        event.preventDefault();
        dismiss(id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [id, dismiss]);
  useEffect(() => {
    if (id !== undefined || !returnTo.current) return;
    if (document.activeElement === document.body) returnTo.current.focus();
    returnTo.current = null;
  }, [id]);

  const actions = [current?.opts.action, current?.opts.secondaryAction].filter((a): a is ToastAction => !!a);
  const art = current?.opts.art;
  const error = current?.opts.tone === "error";
  function toastView(shown: Current, list: ToastAction[], credited: ArtRef | undefined, failed: boolean) {
    return (
      <div key={shown.id} className={styles.toast} aria-keyshortcuts={list.length ? "Alt+T" : undefined}>
        {failed ? <span className={styles.mark} data-tone="error"><Icon name="alert" size={14} /></span>
          /* JSON quoting keeps the URL one CSS string. */
          : <span className={styles.mark} aria-hidden="true"
            style={credited && { backgroundImage: `url(${JSON.stringify(credited.image_art_crop)})` }} />}
        {/* The credit is text, so a finger and a screen reader get it too. */}
        <span className={styles.message}>{shown.message}{credited && !failed && <small className={styles.credit}>Art by {credited.artist}</small>}</span>
        {list.length > 0 ? (
          <span className={styles.actions}>
            {list.map((action, index) => (
              <Button
                key={action.label}
                variant={failed && index === 0 ? "primary" : "ghost"}
                size="sm"
                kbd={action.kbd}
                onClick={() => {
                  action.onAction();
                  dismiss(shown.id);
                }}
              >
                {action.label}
              </Button>
            ))}
          </span>
        ) : null}
      </div>
    );
  }

  return (
    <ToastContext.Provider value={api}>
      {children}
      {createPortal(
        <div ref={region} className={styles.region}
          onPointerEnter={() => setHovered(true)} onPointerLeave={() => setHovered(false)}
          onFocus={() => setFocused(true)} onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false); }}
        >
          {/* Two standing live regions: successes are polite, errors assertive. */}
          <div role="status" aria-live="polite" aria-atomic="true">{current && !error ? toastView(current, actions, art, false) : null}</div>
          <div role="alert" aria-atomic="true">{current && error ? toastView(current, actions, art, true) : null}</div>
        </div>,
        document.body,
      )}
    </ToastContext.Provider>
  );
}

export function useToast(): ToastApi {
  const api = useContext(ToastContext);
  if (!api) throw new Error("useToast needs a <ToastProvider> above it");
  return api;
}
