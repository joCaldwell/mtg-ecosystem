import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { PlayCardView } from './PlayCard.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import type { PlayCard } from './play-model.ts';
import styles from './PlayZoneView.module.css';

/** Zones short enough to read at a glance get no search. */
const SEARCH_FROM = 8;

/** A zone's cards in a panel beside its pile, sized to them up to a cap: a
 * graveyard, an exile, a searched library or any pick among cards. Cards
 * select, drag and open their menus through PlayTable's adapter like any
 * table card; the host adds a line under each card and controls under the
 * grid. It takes focus when it opens and hands it back to its pile when it
 * closes with focus inside. Escape clears the search, then closes it. */
export function PlayZoneView({ label, cards, zone, pile, search, caption, footer, onClose }: {
  readonly label: string;
  /** In the order shown. */
  readonly cards: readonly PlayCard[];
  /** The zone the cards' gestures name, as PlayCardView's. */
  readonly zone: string;
  /** The PlayPile id it opened from. */
  readonly pile?: string | undefined;
  /** A find-by-name field; by default from 8 cards. */
  readonly search?: boolean | undefined;
  /** A line under a card, such as its library position. */
  readonly caption?: ((card: PlayCard) => ReactNode) | undefined;
  /** Controls under the grid, given the cards the search leaves, even none. */
  readonly footer?: ((shown: readonly PlayCard[]) => ReactNode) | undefined;
  readonly onClose: () => void;
}) {
  const [query, setQuery] = useState('');
  const root = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const element = root.current!;
    element.focus({ preventScroll: true });
    return () => {
      const doc = element.ownerDocument;
      if (!pile || !element.contains(doc.activeElement)) return;
      // Once the panel is gone, focus it held goes back to its pile, unless
      // the press that closed it put focus somewhere else.
      requestAnimationFrame(() => {
        if (doc.activeElement && doc.activeElement !== doc.body) return;
        Array.from(doc.querySelectorAll<HTMLElement>('[data-play-pile]')).find((el) => el.dataset.playPile === pile)
          ?.querySelector('button')?.focus({ preventScroll: true });
      });
    };
  }, [pile]);
  const searchable = (search ?? cards.length >= SEARCH_FROM) || query !== '';
  const needle = query.trim().toLocaleLowerCase();
  // A face-down card is found by the face its viewer may see.
  const shown = needle ? cards.filter((card) => [card.face.name, card.hiddenFace?.name]
    .some((name) => name?.toLocaleLowerCase().includes(needle))) : cards;
  return <section ref={root} tabIndex={-1} className={styles.viewer} aria-label={`${label}, ${cards.length} ${cards.length === 1 ? 'card' : 'cards'}`}
    data-empty={cards.length === 0 || undefined} style={{ '--game-cols': Math.min(Math.max(shown.length, 1), 5) } as CSSProperties}
    onKeyDown={(e) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      if (query && e.target === e.currentTarget.querySelector('header input')) setQuery('');
      else onClose();
    }}>
    <header className={styles.head}>
      <h2 className={styles.title}>{label}<span className={styles.count}>{cards.length}</span></h2>
      {searchable && <label className={styles.search}>
        <PlayIcon name="search" />
        <input type="search" aria-label={`Search ${label}`} placeholder="Find by name" value={query}
          onChange={(e) => setQuery(e.target.value)} />
      </label>}
      <button type="button" className={styles.close} aria-label={`Close ${label}`} onClick={onClose}><PlayIcon name="close" /></button>
    </header>
    {shown.length ? <ol className={styles.grid}>
      {shown.map((card) => <li key={card.id} className={styles.cell}>
        <PlayCardView card={card} zone={zone} size="grid" />
        {caption?.(card)}
      </li>)}
    </ol> : <p className={styles.empty}>{cards.length ? 'No cards match' : 'Empty'}</p>}
    {footer && <footer className={styles.footer}>{footer(shown)}</footer>}
  </section>;
}
