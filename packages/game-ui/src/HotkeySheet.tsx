import { useEffect, useId, useRef, type ReactNode } from 'react';
import { GameSurface } from './GameSurface.tsx';
import styles from './TablePrompts.module.css';

type HotkeySheetProps = {
  groups: readonly { title: string; keys: readonly (readonly [string, string])[] }[];
} & ({ onClose: () => void } | { renderDialog: (title: string, contents: ReactNode) => ReactNode });

/** Hosts with a wide dialog can supply its frame and dismissal controls. */
export function HotkeySheet(props: HotkeySheetProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => { const el = dialog.current; if (el && !el.open) el.showModal(); }, []);
  const title = 'Keyboard shortcuts';
  const sections = props.groups.map((group) => <section key={group.title}>
    <h3 className={styles.group}>{group.title}</h3>
    <dl className={styles.list}>{group.keys.map(([key, label]) => <div key={key} className={styles.entry}>
      <dt><kbd className={styles.kbd}>{key}</kbd></dt><dd>{label}</dd>
    </div>)}</dl>
  </section>);
  if ('renderDialog' in props) return props.renderDialog(title, <GameSurface className={styles.sheet}>{sections}</GameSurface>);
  const { onClose } = props;
  return <dialog ref={dialog} className={styles.keys} aria-labelledby={id} onClose={onClose} onCancel={(e) => { e.preventDefault(); onClose(); }}>
    <h2 id={id} className={styles.keysTitle}>{title}</h2>
    {sections}
    <footer className={styles.foot}><button type="button" className={styles.go} onClick={onClose}>Done</button></footer>
  </dialog>;
}
