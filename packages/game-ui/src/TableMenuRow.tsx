import { useState, type ComponentPropsWithoutRef, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { TableBarIcon, TableKeys } from './TableBar.tsx';
import styles from './TableBar.module.css';

/** One row of a table menu: a command, a toggle, a switch, a one-of-a-set
 * row, a rule or a settings section heading. */
export type TableMenuItem =
  | { kind: 'action'; id: string; label: ReactNode; keys?: readonly string[]; disabled?: boolean;
    /** Quiet text at the row's end, such as the current value; `link` draws
     * it as the row's command, such as Remove. */
    detail?: ReactNode; detailTone?: 'link' | undefined;
    /** A small image before the label. */
    media?: ReactNode;
    /** A quiet second line under the label. */
    sub?: ReactNode;
    /** Keep the menu open when changing its contents. */
    stays?: boolean | undefined; onSelect: () => void }
  | { kind: 'disclosure'; id: string; label: string; items: readonly TableMenuItem[] }
  | { kind: 'check'; id: string; label: ReactNode; checked: boolean; onToggle: () => void }
  /** An on/off setting drawn as a switch at the row's end. */
  | { kind: 'switch'; id: string; label: ReactNode; checked: boolean; disabled?: boolean; sub?: ReactNode; stays?: boolean; onToggle: () => void }
  /** Independent settings sharing a row label. */
  | { kind: 'switches'; id: string; label: ReactNode; options: readonly {
    name: string; title?: string | undefined; checked: boolean; onToggle: () => void;
  }[] }
  /** A row that only says something, such as what a menu acts on. */
  | { kind: 'text'; id: string; label: ReactNode; media?: ReactNode; sub?: ReactNode }
  /** A menu's closing command, drawn as a button at the end. */
  | { kind: 'button'; id: string; label: ReactNode; disabled?: boolean; onSelect: () => void }
  /** One of a set that closes the menu, like a select's option. */
  | { kind: 'choice'; id: string; label: ReactNode; checked: boolean; onSelect: () => void }
  | { kind: 'radio'; id: string; label: string; options: readonly { value: string; label: ReactNode }[]; value: string;
    disabled?: boolean; onChange: (value: string) => void }
  | { kind: 'separator'; id: string }
  /** A group's title in a settings menu; the rows keep their own names. */
  | { kind: 'heading'; id: string; label: ReactNode };

/** A row's label, with its quiet second line when it has one. */
function lines(label: ReactNode, sub: ReactNode) {
  return sub == null ? label : <span className={styles.lines}><span>{label}</span><span className={styles.sub}>{sub}</span></span>;
}

type Heading = Extract<TableMenuItem, { kind: 'heading' }>;
/** Items split at headings: each heading takes the rows after it up to the
 * next separator or heading. Other rows stand alone. */
export function sections(items: readonly TableMenuItem[]) {
  const out: { heading?: Heading; items: TableMenuItem[] }[] = [];
  let group: { heading: Heading; items: TableMenuItem[] } | undefined;
  for (const item of items) {
    if (item.kind === 'heading') out.push(group = { heading: item, items: [] });
    else if (group && item.kind !== 'separator') group.items.push(item);
    else { group = undefined; out.push({ items: [item] }); }
  }
  return out;
}

/** Keep occasional actions in the same keyboard order, resetting on dismissal. */
function Disclosure({ label, children, ...props }: ComponentPropsWithoutRef<'button'> & { label: string }) {
  const [open, setOpen] = useState(false);
  return <>
    <button {...props} role="menuitem" className={styles.menuItem} aria-expanded={open} onClick={() => setOpen(!open)}>
      {label}<TableBarIcon name="down" className={styles.disclosure} />
    </button>
    {open && <div role="group" aria-label={label} className={styles.disclosed}>{children}</div>}
  </>;
}

export interface TableMenuRowContext {
  menuId: string;
  native: boolean;
  finish: (reason?: 'outside' | 'escape' | 'command') => void;
}

/** Renders one TableMenuItem according to its kind. */
export function TableMenuRow({ item, menuId, native, finish }: { item: TableMenuItem } & TableMenuRowContext) {
  const itemProps = (disabled?: boolean) => ({
    type: 'button' as const,
    tabIndex: native ? undefined : -1,
    disabled,
    onPointerMove: (e: PointerEvent<HTMLButtonElement>) => { if (!disabled) e.currentTarget.focus({ preventScroll: true }); },
  });
  const toggle = (onToggle: () => void) => ({
    onKeyDown: (e: KeyboardEvent) => { if (e.key === ' ') { e.preventDefault(); onToggle(); } },
    onClick: (e: MouseEvent) => { onToggle(); if (e.detail === 0) setTimeout(() => finish(), 300); },
  });

  switch (item.kind) {
    case 'separator':
      return <hr className={styles.menuRule} />;
    case 'heading':
      return null;
    case 'disclosure':
      return <Disclosure {...itemProps()} label={item.label}>
        {item.items.map((child) => <TableMenuRow key={child.id} item={child} menuId={menuId} native={native} finish={finish} />)}
      </Disclosure>;
    case 'action':
      return <button {...itemProps(item.disabled)} role="menuitem" className={styles.menuItem}
        data-tall={item.sub != null || undefined} onClick={() => { if (!item.stays) finish('command'); item.onSelect(); }}>
        {item.media != null && <span className={styles.media}>{item.media}</span>}
        {lines(item.label, item.sub)}
        {item.detail != null && <span className={styles.detail} data-tone={item.detailTone}>{item.detail}</span>}
        {item.keys && <TableKeys keys={item.keys} />}
      </button>;
    case 'text':
      return <div className={styles.menuRow} data-text="">
        {item.media != null && <span className={styles.media}>{item.media}</span>}
        {lines(item.label, item.sub)}
      </div>;
    case 'button':
      return <div className={styles.menuEnd}>
        <button {...itemProps(item.disabled)} role="menuitem" className={styles.menuButton}
          onClick={() => { finish('command'); item.onSelect(); }}>{item.label}</button>
      </div>;
    case 'choice':
      return <button {...itemProps()} role="menuitemradio" aria-checked={item.checked} className={styles.menuItem}
        onClick={() => { finish('command'); item.onSelect(); }}>
        <span className={styles.slot} />{item.label}
      </button>;
    case 'check':
      return <button {...itemProps()} role="menuitemcheckbox" aria-checked={item.checked} className={styles.menuItem} {...toggle(item.onToggle)}>
        <span className={styles.slot} />{item.label}
      </button>;
    case 'switches':
      return <div className={styles.switchRow}>
        {item.label}
        {item.options.map(option => (
          <button key={option.name} {...itemProps()} role="menuitemcheckbox" aria-label={option.name}
            aria-checked={option.checked} title={option.title} className={styles.menuItem} onClick={option.onToggle}>
            <span className={styles.switch} />
          </button>
        ))}
      </div>;
    case 'switch':
      return <button {...itemProps(item.disabled)} role="menuitemcheckbox" aria-checked={item.checked} className={styles.menuItem}
        data-tall={item.sub != null || undefined} {...(item.stays ? { onClick: item.onToggle } : toggle(item.onToggle))}>
        {lines(item.label, item.sub)}<span className={styles.switch} />
      </button>;
    case 'radio':
      return <div className={styles.menuRow}>
        <span id={`${menuId}-${item.id}`}>{item.label}</span>
        <span role="group" aria-labelledby={`${menuId}-${item.id}`} className={styles.seg}>
          {item.options.map((o) => (
            <button key={o.value} {...itemProps(item.disabled)} role="menuitemradio" aria-checked={o.value === item.value}
              className={styles.segOption} onClick={() => item.onChange(o.value)}>{o.label}</button>
          ))}
        </span>
      </div>;
  }
}
