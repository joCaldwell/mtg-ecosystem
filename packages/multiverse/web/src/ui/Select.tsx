import { useId, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type KeyboardEvent, type ReactNode } from "react";
import { Button } from "./Button.tsx";
import { Chevron } from "./Chevron.tsx";
import { Icon } from "./Icon.tsx";
import { cx } from "./internal.ts";
import { Popover } from "./Popover.tsx";
import { TextField } from "./TextField.tsx";
import listbox from "./Listbox.module.css";
import styles from "./Select.module.css";

export interface SelectOption {
  value: string;
  label: string;
  title?: string;
  disabled?: boolean;
  /** A status mark before the label, in the list and on the trigger. */
  marker?: ReactNode;
  /** A few words after the label, such as why the option is disabled. */
  detail?: string;
}

export interface SelectProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "value" | "defaultValue" | "onChange" | "children"> {
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
  /** Shown while `value` matches no option. */
  placeholder?: string;
  /** Fit the chosen label in compact filter bars. */
  fitLabel?: boolean;
  /** Highlight an applied filter, leaving sort and grouping choices neutral. */
  filterActive?: boolean;
  invalid?: boolean;
  /** A long list opens with a field that finds by name. */
  find?: boolean;
  /** For the style guide: starts open without taking focus. */
  defaultOpen?: boolean;
}

// Long enough to type a word, short enough that a later letter starts afresh.
const TYPEAHEAD_MS = 500;

/** Picks one of a list, drawn like MultiSelect. This is the WAI-ARIA select-only
 *  combobox: focus stays on the trigger and the list follows through
 *  aria-activedescendant, so a surrounding Dialog keeps its focus trap. With
 *  `find` the focus is in the list's own field while it is open. */
export function Select({ options: all, value, onChange, placeholder, fitLabel = false, find = false, filterActive, invalid = false, defaultOpen = false, className, onKeyDown, ...rest }: SelectProps) {
  const [open, setOpen] = useState(defaultOpen);
  const [active, setActive] = useState(-1);
  // Pointer users get the hover look; the focus ring is for keyboard travel.
  const [keyed, setKeyed] = useState(false);
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const [query, setQuery] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const typed = useRef({ text: "", at: 0 });
  const id = useId();
  const listId = `${id}-list`;
  const optionId = (index: number) => `${id}-option-${index}`;
  // Names that start with it come first, so Enter on "rat" picks Rat, not Pirate.
  const matches = (text: string) => {
    const plain = (name: string) => name.toLocaleLowerCase().replaceAll("’", "'"), word = plain(text.trim()), at = (option: SelectOption) => plain(option.label).indexOf(word);
    return word ? all.filter((option) => at(option) >= 0).sort((a, b) => Number(at(a) > 0) - Number(at(b) > 0)) : all;
  };
  const options = matches(query), chosen = all.find((option) => option.value === value);
  const selected = options.findIndex((option) => option.value === value);
  const shown = open && !rest.disabled;
  const enabled = (index: number) => options[index] !== undefined && !options[index].disabled;
  const first = () => options.findIndex((option) => !option.disabled);
  const last = () => options.map((option) => !option.disabled).lastIndexOf(true);

  useLayoutEffect(() => {
    if (shown && active >= 0) document.getElementById(optionId(active))?.scrollIntoView({ block: "nearest" });
  }, [shown, active, query]);
  useLayoutEffect(() => { if (shown && find) field.current?.focus(); }, [shown, find, anchor]);

  function show(index: number, keyboard: boolean, text = "") {
    setQuery(text);
    setActive(index >= 0 ? index : matches(text).findIndex((option) => !option.disabled));
    setKeyed(keyboard);
    setOpen(true);
  }

  function hide() {
    setOpen(false);
    setQuery("");
  }

  function close(reason?: "outside" | "escape") {
    hide();
    if (reason !== "outside") anchor?.focus();
  }

  function commit(index: number) {
    if (!enabled(index)) return;
    close();
    if (options[index].value !== value) onChange(options[index].value);
  }

  // The nearest enabled option at or past `from`, stopping at the list's ends.
  function step(from: number, direction: 1 | -1) {
    for (let index = from; index >= 0 && index < options.length; index += direction) {
      if (enabled(index)) return index;
    }
    return active;
  }

  function typeAhead(key: string, from: number) {
    const now = Date.now();
    const text = (now - typed.current.at < TYPEAHEAD_MS ? typed.current.text + key : key).toLocaleLowerCase();
    typed.current = { text, at: now };
    // Repeating one letter walks through the options that start with it.
    const repeated = [...text].every((letter) => letter === text[0]);
    const query = repeated ? text[0] : text;
    const start = text.length === 1 || repeated ? from + 1 : Math.max(from, 0);
    for (let offset = 0; offset < options.length; offset++) {
      const index = (start + offset) % options.length;
      if (enabled(index) && options[index].label.toLocaleLowerCase().startsWith(query)) return index;
    }
    return -1;
  }

  function handleKey(event: KeyboardEvent<HTMLElement>) {
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229 || event.ctrlKey || event.metaKey) return;
    const { key } = event;
    const typing = key === " " ? Date.now() - typed.current.at < TYPEAHEAD_MS && typed.current.text !== "" : key.length === 1;
    if (!shown) {
      if (typing && find) {
        event.preventDefault();
        show(-1, true, key);
      } else if (typing) {
        event.preventDefault();
        const match = typeAhead(key, selected);
        show(match >= 0 ? match : selected, true);
      } else if (key === "ArrowDown" || key === "ArrowUp" || key === "Enter" || key === " ") {
        event.preventDefault();
        show(selected, true);
      } else if (key === "Home" || key === "End") {
        event.preventDefault();
        show(key === "Home" ? first() : last(), true);
      }
      return;
    }
    // The field keeps its own keys, and only Enter picks from it.
    if (find && (typing || key === " " || key === "Home" || key === "End")) return;
    if (find && key === "Tab") return close();
    if (key === "Tab") {
      // Tab keeps what was highlighted, as a native select does, then moves on.
      hide();
      if (enabled(active) && options[active].value !== value) onChange(options[active].value);
      return;
    }
    // Focus stays on the source button, outside the popover's DOM. Native
    // Escape closes its popup, while parent inspectors must stay open.
    if (key === "Escape") {
      event.stopPropagation();
      // A search field would take the first Escape to clear itself.
      if (find) { event.preventDefault(); close(); }
      return;
    }
    let next = active;
    if (typing) {
      next = typeAhead(key, active);
      if (next < 0) next = active;
    } else if (key === "Enter" || key === " ") {
      event.preventDefault();
      commit(active);
      return;
    } else if (key === "ArrowDown") next = step(active + 1, 1);
    else if (key === "ArrowUp") next = step(active - 1, -1);
    else if (key === "Home") next = first();
    else if (key === "End") next = last();
    else if (key === "PageDown") next = step(Math.min(active + 10, options.length - 1), -1);
    else if (key === "PageUp") next = step(Math.max(active - 10, 0), 1);
    else return;
    event.preventDefault();
    setActive(next);
    setKeyed(true);
  }

  const label = rest["aria-label"] ?? anchor?.labels?.[0]?.textContent ?? undefined;
  return (
    <>
      <Button
        {...rest}
        ref={setAnchor}
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={shown}
        aria-controls={shown ? listId : undefined}
        aria-activedescendant={shown && active >= 0 ? optionId(active) : undefined}
        aria-invalid={invalid || undefined}
        data-value={value}
        data-filter-active={filterActive}
        className={cx(listbox.trigger, styles.trigger, className)}
        onClick={() => (shown ? close() : show(selected, false))}
        onKeyDown={(event) => { onKeyDown?.(event); handleKey(event); }}
        // preventDefault on keydown does not stop every browser's Space click.
        onKeyUp={(event) => { if (event.key === " ") event.preventDefault(); }}
        onBlur={() => { if (!find) hide(); }}
      >
        <span className={styles.value}>
          {/* Every label is laid out unseen, so the trigger keeps one width
              whichever is chosen, as a native select does. */}
          {!fitLabel && [...all.map((option) => option.label), ...(placeholder ? [placeholder] : [])].map((label, index) => (
            <span key={index} className={styles.sizer} aria-hidden="true">{label}</span>
          ))}
          <span className={styles.current}>{chosen?.marker && <span className={styles.marker}>{chosen.marker}</span>}{chosen?.label ?? placeholder}</span>
        </span>
        <Chevron />
      </Button>
      <Popover anchor={anchor} open={shown} onClose={close} fitAnchor className={cx(styles.popover, find && styles.find)}
        onMouseDown={(event) => { if (event.target !== field.current) event.preventDefault(); }}>
        <div className={listbox.panel}>
          {find && <TextField ref={field} type="search" role="combobox" autoComplete="off" autoCorrect="off" autoCapitalize="none" spellCheck={false}
            aria-label={`Find: ${label ?? ""}`} placeholder="Find" aria-autocomplete="list" aria-expanded="true" aria-controls={listId}
            aria-activedescendant={active >= 0 ? optionId(active) : undefined} value={query} onKeyDown={handleKey}
            onChange={(event) => { setQuery(event.target.value); setActive(matches(event.target.value).findIndex((option) => !option.disabled)); setKeyed(true); }}
            onBlur={(event) => { if (event.relatedTarget && event.relatedTarget !== anchor) hide(); }} />}
          <div
            id={listId}
            role="listbox"
            aria-label={label}
            className={cx(listbox.options, keyed && styles.keyed)}
          >
            {options.map((option, index) => (
              <div
                key={option.value}
                id={optionId(index)}
                role="option"
                aria-selected={index === selected}
                aria-disabled={option.disabled || undefined}
                title={option.title}
                data-value={option.value}
                data-active={index === active || undefined}
                className={cx(listbox.option, styles.option)}
                onMouseMove={() => {
                  if (option.disabled) return;
                  setActive(index);
                  setKeyed(false);
                }}
                onClick={() => commit(index)}
              >
                <span className={listbox.tick}>{index === selected && <Icon name="check" size={12} />}</span>{option.marker}{option.label}
                {option.detail && <span className={styles.detail}>{option.detail}</span>}
              </div>
            ))}
          </div>
          {options.length === 0 && <p role="status" className={listbox.empty}>No matching options.</p>}
        </div>
      </Popover>
    </>
  );
}
