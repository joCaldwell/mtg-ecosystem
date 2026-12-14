import { useEffect, useRef } from 'react';
import { float } from './FloatPanel.tsx';
import { PlayManaSymbol, PlayManaText } from './PlayMana.tsx';
import { PlayManaOrbit } from './PlayManaOrbit.tsx';
import type { PlayManaColor } from './play-model.ts';
import styles from './PlayMana.module.css';

export interface PlayManaChoice {
  mana: readonly PlayManaColor[];
  /** What else the host says the option costs or does; empty for a plain production. */
  label: string;
  choose: () => void;
}

/** Offered productions, ordered by need, in the table's card overlay. When
 * every option is one plain symbol, each a different one, they show as an
 * Orbit; otherwise (costs, restrictions, effects, bundles, repeats) as Float
 * rows. Each unrepeated single symbol is also its key. */
export function PlayManaChooser({ choices, amount }: { choices: readonly PlayManaChoice[]; amount?: string | undefined }) {
  const count = amount === '1' ? undefined : amount;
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
  const orbit = choices.every((choice) => !choice.label && shortcut(choice));
  return <div ref={panel} className={orbit ? undefined : `${float.surface} ${styles.chooser}`} role={orbit ? undefined : 'group'}
    aria-label={orbit ? undefined : 'Mana options'}>
    {orbit ? <PlayManaOrbit count={count} options={choices.map((choice) => ({ mana: choice.mana[0]!, choose: choice.choose }))} />
      : choices.map((choice, i) => {
        const key = shortcut(choice);
        return <button type="button" key={i} className={float.row} autoFocus={!i} aria-keyshortcuts={key}
          aria-label={[count, ...choice.mana, choice.label].filter(Boolean).join(' ')} onClick={choice.choose}>
          {choice.mana.length > 0 && <span className={styles.chooserMana}>{count}{choice.mana.map((color, j) => <PlayManaSymbol key={j} symbol={color} />)}</span>}
          <span className={`${float.label} ${styles.chooserLabel}`}><PlayManaText text={choice.label} /></span>{key && <kbd className={float.kbd}>{key}</kbd>}
        </button>;
      })}
  </div>;
}
