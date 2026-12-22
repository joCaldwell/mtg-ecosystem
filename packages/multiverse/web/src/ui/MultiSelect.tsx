import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Button } from "./Button.tsx";
import { Chevron } from "./Chevron.tsx";
import { Icon } from "./Icon.tsx";
import { cx } from "./internal.ts";
import { Popover } from "./Popover.tsx";
import { TextField } from "./TextField.tsx";
import listbox from "./Listbox.module.css";
import checkbox from "./Checkbox.module.css";
import styles from "./MultiSelect.module.css";

export interface MultiSelectProps {
  label: string;
  placeholder?: string;
  options: Array<{ value: string; label: string }>;
  value: string[];
  /** Controlled selection; async writes keep controls disabled until they settle. */
  onChange: (value: string[]) => void | Promise<unknown>;
  emptyText?: string;
  /** Keep selection in the trigger rather than adding rows of chips beneath it. */
  compact?: boolean;
  /** Override the compact trigger's selection summary, e.g. for an inverted filter. */
  summary?: string;
  /** Optional controls inside the dropdown, before Done. */
  footer?: ReactNode;
  disabled?: boolean;
  /** The list opens with a field that finds by name. */
  find?: boolean;
  /** Other answers, always in sight below the options: picking one closes the list at once. */
  actions?: Array<{ label: string; onSelect: () => void }>;
  /** The list was closed, other than by an action. */
  onClose?: () => void;
}

/** A searchable checkbox dropdown with optional compact selection display. */
export function MultiSelect({ label, placeholder = "Select…", options, value, onChange, emptyText = "No options available.", compact = false, summary, footer, disabled = false, find = true, actions = [], onClose }: MultiSelectProps) {
  const [opened, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const panel = useRef<HTMLDivElement>(null);
  const pending = useRef(false);
  const restoreFocus = useRef<HTMLElement | null>(null);
  const id = useId();
  const open = opened && !disabled;
  const selected = options.filter((option) => value.includes(option.value));
  const triggerText = compact && selected.length > 0
    ? summary ?? (selected.length === 1 ? selected[0].label : `${selected.length} selected`)
    : placeholder;
  const visible = options.filter((option) => option.label.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));

  useEffect(() => {
    if (open) panel.current?.querySelector("input")?.focus();
    else setQuery("");
  }, [open]);

  useEffect(() => {
    if (!busy && open && restoreFocus.current) {
      restoreFocus.current.focus();
      restoreFocus.current = null;
    }
  }, [busy, open]);

  function close(reason?: "outside" | "escape") {
    if (reason !== "outside") anchor?.focus();
    if (!open) return;
    setOpen(false);
    onClose?.();
  }

  async function toggle(option: string) {
    if (pending.current) return;
    const result = onChange(value.includes(option) ? value.filter((v) => v !== option) : [...value, option]);
    if (!result) return;
    const focused = document.activeElement as HTMLElement;
    if (panel.current?.contains(focused)) restoreFocus.current = focused;
    pending.current = true;
    setBusy(true);
    try {
      await result;
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }

  return (
    <div className={styles.control} aria-busy={busy}>
      <Button
        ref={setAnchor}
        className={cx(listbox.trigger, styles.trigger)}
        data-filter-active={compact && selected.length > 0}
        aria-label={`${triggerText}, ${label}`}
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        disabled={disabled}
        onClick={() => open ? close() : setOpen(true)}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className={compact ? styles.summary : undefined}>
          {triggerText}
        </span>
        <Chevron />
      </Button>
      {!compact && selected.length > 0 && (
        <div className={styles.selected} aria-label={`${label}: selected`}>
          {selected.map((option) => (
            <button
              key={option.value}
              type="button"
              className={styles.chip}
              disabled={busy}
              aria-label={`${option.label}, remove from ${label.toLowerCase()}`}
              onClick={() => void toggle(option.value)}
            >
              <span>{option.label}</span><Icon name="close" size={12} />
            </button>
          ))}
        </div>
      )}
      <Popover anchor={anchor} open={open} onClose={close} className={styles.popover}>
        <div
          ref={panel}
          id={id}
          role="group"
          aria-label={label}
          className={listbox.panel}
          onBlur={(event) => {
            // Disabling a focused checkbox during a write can blur it with
            // no next target. Keep the dropdown open for further selections.
            if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget) && !anchor?.contains(event.relatedTarget)) close("outside");
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 || event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
            const inputs = Array.from(panel.current?.querySelectorAll<HTMLElement>('input:not(:disabled), button[data-action]') ?? []);
            const current = inputs.indexOf(document.activeElement as HTMLElement);
            event.preventDefault();
            inputs[(current + (event.key === "ArrowDown" ? 1 : inputs.length - 1)) % inputs.length]?.focus();
          }}
        >
          {find && <TextField type="search" autoCorrect="off" autoCapitalize="none" spellCheck={false} aria-label={`Search ${label.toLowerCase()}`} placeholder="Search…" value={query} onChange={(event) => setQuery(event.target.value)} />}
          <div className={listbox.options} id={`${id}-choices`} role="group" aria-label={`${label} choices`}>
            {visible.map((option) => (
              <label key={option.value} className={listbox.option}>
                <input type="checkbox" className={checkbox.input} checked={value.includes(option.value)} disabled={busy} onChange={() => void toggle(option.value)} />
                {option.label}
              </label>
            ))}
            {visible.length === 0 && <p className={listbox.empty}>{options.length ? "No matching options." : emptyText}</p>}
          </div>
          {actions.length > 0 && <div>{actions.map(({ label, onSelect }) => (
            <button key={label} type="button" data-action="" className={cx(listbox.option, styles.action)} onClick={() => { setOpen(false); anchor?.focus(); onSelect(); }}>{label}</button>
          ))}</div>}
          {footer}
          <Button size="sm" variant="ghost" onClick={() => close()}>Done</Button>
        </div>
      </Popover>
    </div>
  );
}
