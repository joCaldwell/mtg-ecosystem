import { Fragment, useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject } from "react";
import { Popover } from "../../ui/index.ts";
import styles from "./PlaytestBar.module.css";

/** One row of a bar menu: a command, a toggle, a one-of-a-set row or a rule. */
export type BarItem =
  | { kind: "action"; id: string; label: ReactNode; keys?: readonly string[]; disabled?: boolean; onSelect: () => void }
  | { kind: "check"; id: string; label: ReactNode; checked: boolean; onToggle: () => void }
  /** One of a set that closes the menu, like a select's option. */
  | { kind: "choice"; id: string; label: ReactNode; checked: boolean; onSelect: () => void }
  | { kind: "radio"; id: string; label: string; options: readonly { value: string; label: ReactNode }[]; value: string;
    disabled?: boolean; onChange: (value: string) => void }
  | { kind: "separator"; id: string };

const nativeFocusGroup = () => typeof HTMLElement !== "undefined" && "focusGroup" in HTMLElement.prototype;
const enabledItems = (list: HTMLElement | null) => Array.from(list?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? []);

/** Key caps beside a command. They repeat a key the item already names, so
 * assistive technology skips them. */
export function Keys({ keys, className }: { keys: readonly string[]; className?: string }) {
  return <span className={className ?? styles.keys} aria-hidden="true">{keys.map((k) => <kbd key={k} className={styles.kbd}>{k}</kbd>)}</span>;
}

/** Open state for a bar menu and the props for its trigger: a pointer open
 * leaves focus on the trigger, a keyboard open (Enter, Space, arrows) enters
 * the menu. */
export function useBarMenu() {
  const [open, setOpen] = useState(false);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const enter = useRef<"first" | "last" | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const trigger = {
    ref: setAnchor,
    "aria-haspopup": "menu" as const,
    "aria-expanded": open,
    onClick: (e: MouseEvent<HTMLButtonElement>) => {
      enter.current = e.detail === 0 ? "first" : null;
      setOpen((o) => !o);
    },
    onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => {
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      // Already open from a pointer: focus moves in now, as no open follows.
      if (open) {
        const items = enabledItems(list.current);
        (e.key === "ArrowUp" ? items.at(-1) : items[0])?.focus({ preventScroll: true });
        return;
      }
      enter.current = e.key === "ArrowUp" ? "last" : "first";
      setOpen(true);
    },
  };
  const close = useCallback(() => setOpen(false), []);
  return { open, setOpen, anchor, trigger, menu: { open, anchor, enter, list, onClose: close } };
}

/** A menu in the top layer by its anchor, keyboard-driven like `ui/Menu`
 * (native focusgroup, or one legacy ARIA system), with toggles and
 * one-of-a-set rows besides commands. Commands close it; toggles and choices
 * keep it open so the change shows, except Enter on a toggle (APG). */
export function BarMenu({ label, items, open, anchor, enter, list: shared, onClose, align = "end", placement, className, note, restore }: {
  label: string;
  items: readonly BarItem[];
  open: boolean;
  anchor: HTMLElement | null;
  /** Set before opening from the keyboard: focus enters the menu. */
  enter: { current: "first" | "last" | null };
  /** The item list, shared with the trigger so arrows reach an open menu. */
  list?: RefObject<HTMLDivElement | null>;
  onClose: () => void;
  align?: "start" | "end";
  placement?: "below" | "above";
  className?: string;
  /** A line of plain text above the items, such as why a save failed. */
  note?: ReactNode;
  /** Where focus returns on close; the anchor by default. */
  restore?: () => HTMLElement | null;
}) {
  const own = useRef<HTMLDivElement>(null);
  const list = shared ?? own;
  const id = useId();
  const native = nativeFocusGroup();
  const enabled = () => enabledItems(list.current);

  useEffect(() => {
    if (!open) return;
    const to = enter.current;
    enter.current = null;
    if (to) (to === "last" ? enabled().at(-1) : enabled()[0])?.focus({ preventScroll: true });
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  function finish(reason?: "outside" | "escape") {
    onClose();
    if (reason !== "outside") (restore?.() ?? anchor)?.focus({ preventScroll: true });
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (e.key === "Tab") { (restore?.() ?? anchor)?.focus(); onClose(); return; }
    if (native && ["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
    const els = enabled(), i = els.indexOf(document.activeElement as HTMLElement);
    const next = e.key === "ArrowDown" ? (i + 1) % els.length : e.key === "ArrowUp" ? (i - 1 + els.length) % els.length
      : e.key === "Home" ? 0 : e.key === "End" ? els.length - 1 : -1;
    if (next < 0) return;
    e.preventDefault();
    els[next]?.focus();
  }

  const itemProps = (disabled?: boolean) => ({
    type: "button" as const,
    tabIndex: native ? undefined : -1,
    disabled,
    onPointerMove: (e: React.PointerEvent<HTMLButtonElement>) => { if (!disabled) e.currentTarget.focus({ preventScroll: true }); },
  });

  return (
    <Popover anchor={anchor} open={open} onClose={finish} align={align} placement={placement}
      className={className ? `${styles.menuPanel} ${className}` : styles.menuPanel}>
      {note && <p className={styles.menuNote}>{note}</p>}
      <div ref={list} id={id} {...({ focusgroup: "menu nomemory" } as Record<string, string>)} role={native ? undefined : "menu"}
        aria-label={label} className={styles.menu} onKeyDown={onKeyDown}>
        {items.map((item) => <Fragment key={item.id}>
          {item.kind === "separator" ? <hr className={styles.menuRule} />
            : item.kind === "action" ? (
              <button {...itemProps(item.disabled)} role={native ? undefined : "menuitem"} className={styles.menuItem}
                onClick={() => { finish(); item.onSelect(); }}>
                {item.label}{item.keys && <Keys keys={item.keys} />}
              </button>
            ) : item.kind === "choice" ? (
              <button {...itemProps()} role="menuitemradio" aria-checked={item.checked} className={styles.menuItem}
                onClick={() => { finish(); item.onSelect(); }}>
                <span className={styles.slot} />{item.label}
              </button>
            ) : item.kind === "check" ? (
              <button {...itemProps()} role="menuitemcheckbox" aria-checked={item.checked} className={styles.menuItem}
                onKeyDown={(e) => { if (e.key === " ") { e.preventDefault(); item.onToggle(); } }}
                onClick={(e) => { item.onToggle(); if (e.detail === 0) setTimeout(() => finish(), 300); }}>
                <span className={styles.slot} />{item.label}
              </button>
            ) : (
              <div className={styles.menuRow}>
                <span id={`${id}-${item.id}`}>{item.label}</span>
                <span role="group" aria-labelledby={`${id}-${item.id}`} className={styles.seg}>
                  {item.options.map((o) => (
                    <button key={o.value} {...itemProps(item.disabled)} role="menuitemradio" aria-checked={o.value === item.value}
                      className={styles.segOption} onClick={() => item.onChange(o.value)}>{o.label}</button>
                  ))}
                </span>
              </div>
            )}
        </Fragment>)}
      </div>
    </Popover>
  );
}
