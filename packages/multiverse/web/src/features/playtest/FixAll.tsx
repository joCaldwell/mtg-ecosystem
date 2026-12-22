import { useEffect, useRef } from "react";
import { Button, Icon } from "../../ui/index.ts";
import type { FixAll } from "./boardFixes.ts";
import styles from "./PlaytestRules.module.css";

const lower = (text: string) => text[0]!.toLowerCase() + text.slice(1);

/** What "Fix all" will change, before it does: read first, then applied or not. */
export function FixAllList({ plan, disabled, onApply, onCancel }: { plan: FixAll; disabled: boolean; onApply: () => void; onCancel: () => void }) {
  const list = useRef<HTMLUListElement>(null);
  // The button that opened it is gone, so the keyboard goes on from the list.
  useEffect(() => { list.current?.focus({ preventScroll: true }); }, []);
  return <>
    <ul ref={list} className={styles.changes} tabIndex={-1} aria-label="Changes to make">
      {plan.lines.map(({ title, label, count, loses }) => <li key={`${title} ${label}`} data-loses={loses || undefined}>
        <Icon name={loses ? "minus" : "check"} size={14} />
        <span>{count > 1 && `${count} × `}<b>{title}</b>: <span>{lower(label)}</span></span>
      </li>)}
    </ul>
    <div className={styles.choice}>
      <Button size="sm" variant="ghost" onClick={onCancel}>Cancel</Button>
      <Button size="sm" disabled={disabled} onClick={onApply}>Apply</Button>
    </div>
  </>;
}
