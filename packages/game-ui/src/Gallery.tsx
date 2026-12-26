import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type KeyboardEvent as KeyEvent, type ReactNode } from 'react';
import { PlayCardView } from './PlayCard.tsx';
import { PlayFaceView } from './PlayCardFace.tsx';
import { FloatSelect } from './FloatSelect.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayLinksPanel } from './PlayLinks.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { PlayContext, usePlay } from './play-context.ts';
import { useDrop } from './play-drag.tsx';
import { writing } from './play-dismiss.ts';
import { seenFaceDown } from './play-badges.ts';
import type { PlayCard } from './play-model.ts';
import { TableAction, TableDecisionBar } from './TableActions.tsx';
import { fitGallerySize, galleryCols, GALLERY_SIZES, type GalleryDisplay } from './gallery-display.ts';
import styles from './Gallery.module.css';

// Printed card types, in the type sort's order (CR 300.1).
const TYPES = ['Artifact', 'Battle', 'Creature', 'Enchantment', 'Instant', 'Kindred', 'Land', 'Planeswalker', 'Sorcery'] as const;
/** The face the viewer sees: a card exiled face down that they may look at shows it here too. */
const faceOf = (card: PlayCard) => seenFaceDown(card) ?? card.face;
const typesOf = (card: PlayCard) => {
  const line = (faceOf(card).typeLine ?? '').split('—')[0]!;
  return TYPES.filter((type) => line.includes(type));
};
const NO_LINKS: NonNullable<PlayCard['links']> = [];
type Sort = 'order' | 'name' | 'type';
const SORTS = [{ value: 'order', label: 'Zone order' }, { value: 'name', label: 'A–Z' }, { value: 'type', label: 'Type' }] as const;

/** A search the host answers (NameCards): `cards` are its results, so the
 * Gallery filters, sorts and counts nothing itself. */
export interface GalleryFinder {
  readonly text: string;
  readonly onText: (text: string) => void;
  readonly placeholder: string;
  /** The heading's count, such as "16 names". */
  readonly count: string;
  /** What stands in the cards' place when there are none. */
  readonly none: ReactNode;
  /** Said under a card, by id. */
  readonly captions?: ReadonlyMap<string, string> | undefined;
}
/** Cards a finder's grid fits, however many it finds, so typing never resizes them. */
const FINDER_FIT = 18;

/** A zone's cards over the blurred table (PlayTable's `stage`), from the
 * pile it opened from: a library search, a graveyard or exile, a large pick
 * (unified-gallery.html). A grid or a list with a preview, found by name,
 * type and order. Cards act through PlayTable's adapter like any table card:
 * the host's candidates pick, the rest select, drag and open menus. With
 * `eligible`, only those cards act; the others dim and inspect. With
 * `ordered`, a drag reorders the zone. It holds no rules: what is legal,
 * how many and where come from the host. Hidden, it keeps its search,
 * filters and scroll. */
export function Gallery({ title, detail, cards, zone, eligible, groups, ordered = false, search = false, narrow, order = 'Zone order', places, finder, display, onDisplay, onView }: {
  readonly title: string;
  /** The host's line under the title, verbatim, such as where found cards go; nothing when absent. */
  readonly detail?: string | null | undefined;
  /** In zone order: a pile's top first. */
  readonly cards: readonly PlayCard[];
  /** The zone the cards' gestures name, as PlayCardView's. */
  readonly zone: string;
  /** The cards the host's decision may take; absent, every card acts. */
  readonly eligible?: ReadonlySet<string> | undefined;
  /** Identical cards shown as one tile ×N, by tile id: every handle, the
   * tile last (PlayCardView.group). A pick takes any copy. */
  readonly groups?: ReadonlyMap<string, readonly string[]> | undefined;
  /** A drag inside it reorders the zone (PlayPlace.ordered). */
  readonly ordered?: boolean | undefined;
  /** A library search: it opens with the cursor in its search box, on the eligible cards when there are any. */
  readonly search?: boolean | undefined;
  /** It opens on the eligible cards when there are any, as a search does. */
  readonly narrow?: boolean | undefined;
  /** The unsorted order's name. */
  readonly order?: string | undefined;
  /** Said over a picked card, by id: where it goes ("Next draw"). */
  readonly places?: ReadonlyMap<string, string> | undefined;
  /** The host finds the cards; always a grid, and it leaves the filters out. */
  readonly finder?: GalleryFinder | undefined;
  readonly display: GalleryDisplay;
  readonly onDisplay: (next: GalleryDisplay) => void;
  /** Shows the table; the host keeps the Gallery to return to. Absent, only the bar does. */
  readonly onView?: (() => void) | undefined;
}) {
  const play = usePlay();
  const [typed, setTyped] = useState('');
  const query = finder?.text ?? typed, setQuery = finder?.onText ?? setTyped;
  const [type, setType] = useState('');
  const [sort, setSort] = useState<Sort>('order');
  const [only, setOnly] = useState(() => (search || narrow) && cards.some((card) => eligible?.has(card.id)));
  const [current, setCurrent] = useState<string | null>(null);
  const [end, setEnd] = useState(true);
  const [fit, setFit] = useState(7);
  const root = useRef<HTMLDivElement>(null);
  const find = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement | null>(null);
  const off = (id: string) => eligible !== undefined && !eligible.has(id);
  const types = useMemo(() => TYPES.filter((t) => cards.some((card) => typesOf(card).includes(t))), [cards]);
  const needle = finder ? '' : query.trim().toLocaleLowerCase();
  const shown = useMemo(() => {
    // A face-down card is found by the face its viewer may see.
    const found = cards.filter((card) => (!only || !off(card.id)) && (!type || typesOf(card).includes(type as never))
      && (!needle || [card.face.name, card.hiddenFace?.name].some((name) => name?.toLocaleLowerCase().includes(needle))));
    if (sort === 'order') return found;
    const rank = (card: PlayCard) => { const at = TYPES.indexOf(typesOf(card)[0]!); return at < 0 ? TYPES.length : at; };
    return [...found].sort((a, b) => (sort === 'type' ? rank(a) - rank(b) : 0) || faceOf(a).name.localeCompare(faceOf(b).name));
  }, [cards, only, type, needle, sort, eligible]);
  const some = eligible !== undefined && cards.some((card) => off(card.id));
  const view = finder ? 'grid' : display.view, list_ = view === 'list';
  const sized = finder ? FINDER_FIT : cards.length;
  const previewed = shown.find((card) => card.id === current) ?? shown[0] ?? null;
  // Only a whole zone in its own order reorders.
  const drop = useDrop({ zone, ordered: true }, true, false, ordered && sort === 'order' && !needle && !type && !only);

  // It opens with the keys on its cards, a search with them in its box; `/`
  // finds while it is shown.
  useEffect(() => { if (!writing(root.current?.ownerDocument)) (search ? find.current : root.current)?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!doc) return;
    const key = (e: KeyboardEvent) => {
      const target = e.target as Element | null;
      if (e.key !== '/' || e.defaultPrevented || root.current?.closest('[inert]')
        || target?.closest?.('input, textarea, [role="menu"], [role="dialog"]')) return;
      e.preventDefault();
      find.current?.focus();
    };
    doc.addEventListener('keydown', key);
    return () => doc.removeEventListener('keydown', key);
  }, []);
  const fade = () => { const el = list.current; if (el) setEnd(el.scrollTop + el.clientHeight >= el.scrollHeight - 2); };
  useEffect(() => {
    const el = list.current;
    fade();
    if (!el || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(fade);
    watch.observe(el);
    return () => watch.disconnect();
  }, [shown.length, view, display.cardSize, fit]);

  // Without a chosen size, the cards shrink until two whole rows fit; the
  // zone's count, not the filtered one, so typing never resizes them.
  const auto = !list_ && display.cardSize === null;
  useLayoutEffect(() => {
    const el = list.current;
    if (!auto || !el || typeof ResizeObserver === 'undefined') return;
    const measure = () => {
      const tile = el.querySelector('[data-play-slot]')?.getBoundingClientRect();
      if (!tile?.width) return;
      const css = getComputedStyle(el);
      const px = (value: string) => parseFloat(value) || 0;
      // Above the list's bottom fade, its last 5%.
      setFit(fitGallerySize(el.clientWidth - px(css.paddingLeft) - px(css.paddingRight),
        el.clientHeight * .95 - px(css.paddingTop), px(css.rowGap), tile.height / tile.width, sized));
    };
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, [auto, shown.length > 0, sized]);
  const size = display.cardSize ?? fit;

  // A card the decision may not take inspects instead of acting.
  const byId = useMemo(() => new Map(cards.map((card) => [card.id, card])), [cards]);
  const guard = (e: MouseEvent<HTMLElement> | KeyEvent<HTMLElement>) => {
    if ('key' in e && e.key !== 'Enter' && e.key !== ' ') return;
    const el = (e.target as HTMLElement).closest<HTMLElement>('[data-play-card]');
    const card = el && byId.get(el.dataset.playId!);
    if (!card || !off(card.id)) return;
    e.preventDefault();
    e.stopPropagation();
    play.inspect(card, el);
  };
  // In the list the hovered or focused card shows in the preview, not over it,
  // and ends the look a click on the last one opened. Its links light nothing on the table under it.
  const listPlay = useMemo(() => ({ ...play, setLinked: undefined, hover: (card: PlayCard | null) => { if (card) { setCurrent(card.id); play.hover(null, null); } } }), [play]);

  // Any card's links give the panel its two parts for every card, so none moves the face.
  const linked = list_ && cards.some((card) => card.links?.length);

  const clear = () => { setQuery(''); setType(''); setOnly(false); };
  const over = (card: PlayCard) => <>{off(card.id) && <span data-gallery-off="" hidden />}
    {places?.has(card.id) && <span className={styles.place} data-stage-words="" aria-hidden="true">{places.get(card.id)}</span>}</>;
  const cardsShown = shown.map((card) => {
    const tile = list_
      ? <PlayCardView key={card.id} card={card} zone={zone} size="row" group={groups?.get(card.id)} body={<span className={styles.row}>
        <span className={styles.art} style={faceOf(card).image ? { backgroundImage: `url("${faceOf(card).image}")` } : undefined} />
        <span className={styles.caption} data-stage-words=""><b data-card-reference="">{faceOf(card).name}{(groups?.get(card.id)?.length ?? 0) > 1 && ` ×${groups!.get(card.id)!.length}`}</b><small>{faceOf(card).typeLine}</small></span>
      </span>}>{over(card)}</PlayCardView>
      : <PlayCardView key={card.id} card={card} zone={zone} size="grid" group={groups?.get(card.id)}>{over(card)}</PlayCardView>;
    const caption = finder?.captions?.get(card.id);
    if (finder) return [<div key={card.id} className={styles.found}>{tile}{caption && <small>{caption}</small>}</div>];
    return drop.before === card.id ? [<span key={`gap ${card.id}`} className={styles.gap}>{drop.gap}</span>, tile] : [tile];
  }).flat();
  // Counts cards, not tiles: a grouped tile is all its copies.
  const count = (list: readonly PlayCard[]) => list.reduce((n, card) => n + Math.max(1, groups?.get(card.id)?.length ?? 1), 0);
  const total = count(cards), found = count(shown);
  const body: ReactNode = shown.length
    ? <div ref={(el) => { list.current = el; drop.ref.current = el; }} className={styles.list} role="group" aria-label={`${title}, ${found} shown`}
      data-end={end || undefined} onScroll={fade} onClickCapture={guard} onKeyDownCapture={guard} {...drop.state}>
      {cardsShown}{drop.before === null && <span className={styles.gap}>{drop.gap}</span>}
    </div>
    : <div className={styles.empty}>{finder ? finder.none : cards.length ? <>No matching cards<TableAction tone="plain" onClick={clear}>Clear filters</TableAction></> : 'Empty'}</div>;

  return <div ref={root} tabIndex={-1} className={styles.gallery} data-view={view} data-finder={finder ? '' : undefined} aria-label={title}
    style={{ '--game-gallery-cols': galleryCols(size) } as CSSProperties}>
    <header className={styles.heading} data-stage-words="">
      <h2>{title}</h2>
      <small>{finder ? finder.count : <>{found === total ? '' : `${found} of `}{total} {total === 1 ? 'card' : 'cards'}</>}</small>
      {detail && <p className={styles.detail}><PlayManaText text={detail} /></p>}
      {some && <button type="button" className={styles.only} aria-pressed={only} onClick={() => setOnly(!only)}>Eligible only</button>}
      {onView && <button type="button" className={styles.peek} onClick={onView}><PlayIcon name="eye" />View table</button>}
    </header>
    <div className={styles.tools} data-stage-words="">
      <label className={styles.find}>
        <PlayIcon name="search" />
        <input ref={find} type="search" aria-label={finder?.placeholder ?? 'Search cards'} placeholder={finder?.placeholder ?? 'Search cards'} value={query} onChange={(e) => setQuery(e.target.value)}
          data-search={search || undefined} data-esc-stage={(search && !query) || undefined} onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            const first = list.current?.querySelector<HTMLElement>('[data-play-card]');
            // Down goes to the cards; Enter takes the only one found, and never gives it back.
            if (first && (e.key === 'ArrowDown' || e.key === 'Enter' && query && shown.length === 1)) {
              e.preventDefault();
              if (e.key === 'ArrowDown') first.focus();
              else if (!e.repeat && first.dataset.candidate !== 'picked') first.click();
              return;
            }
            // A search's empty box leaves Escape to the stage, which closes it.
            if (e.key !== 'Escape' || (search && !query)) return;
            e.preventDefault();
            if (query) setQuery('');
            else root.current?.focus({ preventScroll: true });
          }} />
      </label>
      {!finder && <><FloatSelect label="Card type" className={styles.pick} value={type} onChange={setType}
        options={[{ value: '', label: 'All types' }, ...types.map((t) => ({ value: t, label: t }))]} />
      <FloatSelect<Sort> label="Sort cards" className={styles.pick} value={sort} onChange={setSort} options={SORTS.map((by) => by.value === 'order' ? { value: by.value, label: order } : by)} />
      <label className={styles.size} title="Card size" hidden={list_}>
        <input aria-label="Card size" type="range" min={GALLERY_SIZES.min} max={GALLERY_SIZES.max} step={1} value={size}
          onChange={(e) => onDisplay({ ...display, cardSize: Number(e.target.value) })} />
      </label>
      <div className={styles.display} role="group" aria-label="Layout">
        <button type="button" aria-label="Grid" title="Grid" aria-pressed={!list_} onClick={() => onDisplay({ ...display, view: 'grid' })}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2 2h6v6H2zM12 2h6v6h-6zM2 12h6v6H2zM12 12h6v6h-6z" /></svg>
        </button>
        <button type="button" aria-label="List" title="List" aria-pressed={list_} onClick={() => onDisplay({ ...display, view: 'list' })}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2 4h1m4 0h11M2 10h1m4 0h11M2 16h1m4 0h11" /></svg>
        </button>
      </div></>}
    </div>
    <div className={styles.body}>
      {list_ ? <PlayContext.Provider value={listPlay}>{body}</PlayContext.Provider> : body}
      {list_ && previewed && <aside className={styles.preview} aria-label="Preview" data-linked-pile={linked || undefined}>
        <div>
          <button type="button" data-play-id={previewed.id} aria-label={`Inspect ${faceOf(previewed).name}`} onClick={(e) => play.inspect(previewed, e.currentTarget)}>
            <PlayFaceView face={faceOf(previewed)} textOnly={!faceOf(previewed).image} />
          </button>
          {linked && <PlayContext.Provider value={listPlay}><PlayLinksPanel links={previewed.links ?? NO_LINKS} className={styles.links} /></PlayContext.Provider>}
        </div>
      </aside>}
    </div>
  </div>;
}

/** The Gallery's way between it and the table. */
function GalleryToggle({ open, noun, onToggle }: { readonly open: boolean; readonly noun: string; readonly onToggle: () => void }) {
  const back = `Return to ${noun}`;
  return <TableAction aria-pressed={!open} onClick={onToggle}>
    {open ? 'View table' : back}
  </TableAction>;
}

/** The decision bar while a pile is browsed: its name and count, the
 * show/hide toggle and Close; `options` adds the host's own, such as moves.
 * It answers nothing. */
export function GalleryBar({ title, noun = title.toLocaleLowerCase(), count, selected, open, options, onToggle, onClose, className }: {
  readonly title: string;
  /** What the toggle returns to, such as "graveyard" for "Opal, Graveyard". */
  readonly noun?: string | undefined;
  readonly count: number;
  /** How many cards are selected, when the host moves them. */
  readonly selected?: number | undefined;
  readonly open: boolean;
  readonly options?: ReactNode;
  readonly onToggle: () => void;
  readonly onClose: () => void;
  readonly className?: string | undefined;
}) {
  return <TableDecisionBar className={className} label={`Browsing ${title}`} layoutKey={`gallery:${title}`}
    name="Browsing" progress={selected ? `${selected} selected` : `${count} ${count === 1 ? 'card' : 'cards'}`} prompt={title}
    options={<>{options}<GalleryToggle open={open} noun={noun} onToggle={onToggle} /></>}
    commits={<TableAction tone="go" onClick={onClose}>Close</TableAction>} stack />;
}
