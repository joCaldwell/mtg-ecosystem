import { useEffect, useRef } from 'react';
import { PlayManaSymbol } from './PlayMana.tsx';
import type { PlayManaColor } from './play-model.ts';
import styles from './PlayMana.module.css';

export interface PlayManaChoice {
  mana: readonly PlayManaColor[];
  label: string;
  choose: () => void;
}

/** Offered productions, ordered by need, in the table's card overlay. */
export function PlayManaChooser({ choices }: { choices: readonly PlayManaChoice[] }) {
  const panel = useRef<HTMLDivElement>(null);
  const shortcut = (choice: PlayManaChoice) => choice.mana.length === 1 &&
    choices.filter((other) => other.mana.length === 1 && other.mana[0] === choice.mana[0]).length === 1 ? choice.mana[0] : undefined;
  useEffect(() => {
    const owner = panel.current!.ownerDocument;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.ctrlKey || e.altKey || e.metaKey ||
        (e.target as Element)?.closest('input, textarea, [contenteditable], dialog, [role="menu"]')) return;
      const match = choices.find((choice) => shortcut(choice) === e.key.toUpperCase());
      if (match) { e.preventDefault(); match.choose(); }
    };
    owner.addEventListener('keydown', key);
    return () => owner.removeEventListener('keydown', key);
  }, [choices]);
  return <div ref={panel} className={styles.chooser} role="group" aria-label="Mana options">
    {choices.map((choice, i) => {
      const key = shortcut(choice);
      return <button type="button" key={i} autoFocus={!i} aria-keyshortcuts={key}
        aria-label={[...choice.mana, choice.label].filter(Boolean).join(' ')} onClick={choice.choose}>
        {choice.mana.map((color, j) => <PlayManaSymbol key={j} symbol={color} />)}
        {choice.label}{key && <kbd>{key}</kbd>}
      </button>;
    })}
  </div>;
}
