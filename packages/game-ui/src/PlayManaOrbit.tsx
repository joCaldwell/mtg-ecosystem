import type { CSSProperties } from 'react';
import { PlayManaSymbol, PlayManaText } from './PlayMana.tsx';
import { spokenMana, type PlayManaColor } from './play-model.ts';
import styles from './PlayManaOrbit.module.css';

/** Design B "Orbit" (Josh 2026-12-14): a loose arc of round mana symbols over
 * the source, each with its shortcut under it. Only for simple choices, one
 * distinct symbol each; the table's card overlay keeps it on the field, and
 * when that puts it under the source the arc turns over to face the card. */
export function PlayManaOrbit({ options, count, says }: {
  options: readonly { readonly mana: PlayManaColor; readonly choose: () => void }[];
  count: string | undefined;
  /** What every one of them does besides. */
  says?: string | undefined;
}) {
  const middle = (options.length - 1) / 2;
  return <div className={styles.orbit} role="group" aria-label={says ? spokenMana(says) : 'Mana options'}
    style={{ '--game-orbit-drop': `${middle ** 2 * .49}em` } as CSSProperties}>
    {(count || says) && <div className={styles.amount}><strong><PlayManaText text={[count, says].filter(Boolean).join(' · ')} /></strong></div>}
    {options.map((option, i) => <button type="button" key={option.mana} autoFocus={!i} aria-keyshortcuts={option.mana} aria-label={count ? `${count} ${option.mana}` : option.mana}
      onClick={option.choose} style={{ '--game-orbit-lift': `${(i - middle) ** 2 * .49}em` } as CSSProperties}>
      <PlayManaSymbol symbol={option.mana} /><kbd>{option.mana}</kbd>
    </button>)}
  </div>;
}
