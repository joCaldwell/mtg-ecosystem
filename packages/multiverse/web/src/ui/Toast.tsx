import {
  createContext,
  lazy,
  Suspense,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import type { ArtRef } from "./Dialog.tsx";
import styles from "./Toast.module.css";
import type { ToastView as View } from "./ToastView.tsx";

// The pill itself is not needed for first paint; it loads once the page is up.
// If its code cannot load (offline, a replaced deploy), the message still shows.
const loadView = () => import("./ToastView.tsx");
const ToastView = lazy<typeof View>(() => loadView().then(m => ({ default: m.ToastView }), () => ({ default: PlainToast })));

function PlainToast({ message }: ComponentProps<typeof View>) {
  return <div className={styles.toast}>{message}</div>;
}

export interface ToastAction {
  label: string;
  kbd?: string;
  /** The likely choice: a light filled button. */
  main?: boolean;
  onAction: () => void;
}

export interface ToastOptions {
  action?: ToastAction;
  /** A second action after the first, such as showing what was just changed. */
  secondaryAction?: ToastAction;
  /** An offer that stays until taken or dismissed. A passing toast shows in
   * its place meanwhile, and so does a later offer. */
  standing?: boolean;
  /** Also a close button, for a standing offer that can be turned down. */
  close?: boolean;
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
  /** Shows the toast in place of any other (a standing one comes back after it); returns its id for `dismiss`. */
  toast: (message: ReactNode, opts?: ToastOptions) => number;
  /** Removes the current toast, or with an id only that toast if it is still there. */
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
  // The standing offers, oldest first, then at most one passing toast; the last shows.
  const [toasts, setToasts] = useState<readonly Current[]>([]);
  const current = toasts.at(-1) ?? null;
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const region = useRef<HTMLDivElement>(null);

  const toast = useCallback((message: ReactNode, opts: ToastOptions = {}) => {
    const id = nextId++;
    // A new offer waits behind an error still being read.
    setToasts((all) => [...all.filter((t) => t.opts.standing), { id, message, opts }, ...all.filter((t) => opts.standing && !t.opts.standing && t.opts.tone === "error")]);
    return id;
  }, []);
  const dismiss = useCallback((id?: number) => setToasts((all) => id === undefined ? all.slice(0, -1) : all.filter((t) => t.id !== id)), []);
  const api = useMemo(() => ({ toast, dismiss }), [toast, dismiss]);

  // One timer per toast; a replacement toast has a new id, so it restarts.
  const id = current?.id;
  useLayoutEffect(() => {
    // Removing a focused action need not fire blur. Derive pause state from
    // the new toast's actual DOM rather than carrying it across replacements.
    setFocused(region.current?.contains(document.activeElement) ?? false);
    setHovered(region.current?.matches(":hover") ?? false);
  }, [id]);
  const standing = current?.opts.standing ?? false;
  const duration = current?.opts.duration ?? (current?.opts.tone === "error" ? 10000 : 6000);
  useEffect(() => {
    if (id === undefined || standing || hovered || focused) return;
    const t = setTimeout(() => dismiss(id), duration);
    return () => clearTimeout(t);
  }, [id, standing, duration, hovered, focused, dismiss]);

  useEffect(() => { const t = setTimeout(() => void loadView(), 1500); return () => clearTimeout(t); }, []);
  const error = current?.opts.tone === "error";
  const view = current && <Suspense><ToastView key={current.id} id={current.id} message={current.message} opts={current.opts} region={region} dismiss={dismiss} /></Suspense>;
  return (
    <ToastContext.Provider value={api}>
      {children}
      {createPortal(
        <div ref={region} className={styles.region} data-standing={standing || undefined}
          onPointerEnter={() => setHovered(true)} onPointerLeave={() => setHovered(false)}
          onFocus={() => setFocused(true)} onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false); }}
        >
          {/* Two standing live regions: successes are polite, errors assertive. */}
          <div role="status" aria-live="polite" aria-atomic="true">{!error && view}</div>
          <div role="alert" aria-atomic="true">{error && view}</div>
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
