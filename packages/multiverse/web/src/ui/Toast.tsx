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
  /** Milliseconds before it goes away. Default 6000. */
  duration?: number;
  /** The credited art of the one deck or card the toast is about. */
  art?: ArtRef;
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
  const duration = current?.opts.duration ?? 6000;
  useEffect(() => {
    if (id === undefined || hovered || focused) return;
    const t = setTimeout(() => setCurrent((c) => (c?.id === id ? null : c)), duration);
    return () => clearTimeout(t);
  }, [id, duration, hovered, focused]);

  const actions = [current?.opts.action, current?.opts.secondaryAction].filter((a): a is ToastAction => !!a);
  const art = current?.opts.art;
  return (
    <ToastContext.Provider value={api}>
      {children}
      {createPortal(
        <div ref={region} className={styles.region} role="status" aria-live="polite" aria-atomic="true"
          onPointerEnter={() => setHovered(true)} onPointerLeave={() => setHovered(false)}
          onFocus={() => setFocused(true)} onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false); }}
        >
          {current ? (
            <div key={current.id} className={styles.toast}>
              {/* JSON quoting keeps the URL one CSS string. */}
              <span className={styles.mark} aria-hidden="true"
                style={art && { backgroundImage: `url(${JSON.stringify(art.image_art_crop)})` }} />
              {/* The credit is text, so a finger and a screen reader get it too. */}
              <span className={styles.message}>{current.message}{art && <small className={styles.credit}>Art by {art.artist}</small>}</span>
              {actions.length > 0 ? (
                <span className={styles.actions}>
                  {actions.map((action) => (
                    <Button
                      key={action.label}
                      variant="ghost"
                      size="sm"
                      kbd={action.kbd}
                      onClick={() => {
                        action.onAction();
                        dismiss(current.id);
                      }}
                    >
                      {action.label}
                    </Button>
                  ))}
                </span>
              ) : null}
            </div>
          ) : null}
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
