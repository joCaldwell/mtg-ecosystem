import { useEffect, useMemo, useState, type KeyboardEvent } from 'react';
import { Gallery } from './Gallery.tsx';
import type { GalleryDisplay } from './gallery-display.ts';
import { PlayContext, usePlay } from './play-context.ts';
import type { PlayCard } from './play-model.ts';

/** What the host found for a typed text. */
export interface NamesFound {
  /** Every name that fits, also those not in `cards`. */
  readonly total: number;
  /** One card per name; its face's name is the answer. */
  readonly cards: readonly PlayCard[];
  /** Why the nearest name doesn't fit, such as "Command Tower is a land". */
  readonly misfit?: string | null | undefined;
}
export type NameSearch = (text: string, signal: AbortSignal) => Promise<NamesFound | null>;

/** A pause in typing before the host is asked. */
const TYPING_MS = 120;

/** "Name a card" (NAME-CARD-MOCK, option A): any card's name, found by the
 * host as it is typed. Before that, `quick` offers cards the viewer can see.
 * Space types a space, so Enter confirms the picked name. */
export function NameCards({ rule, only, quick, captions, search, picked, onPick, onConfirm, display, onDisplay }: {
  /** What may be named, such as "Any nonland card, in this game or not". */
  readonly rule: string;
  /** Said under why a name doesn't fit, such as "Phyrexian Revoker can only name a nonland card." */
  readonly only?: string | undefined;
  readonly quick: readonly PlayCard[];
  /** Whose each quick pick is, by card id. */
  readonly captions?: ReadonlyMap<string, string> | undefined;
  readonly search: NameSearch;
  readonly picked: string | null;
  readonly onPick: (name: string | null) => void;
  readonly onConfirm: () => void;
  readonly display: GalleryDisplay;
  readonly onDisplay: (next: GalleryDisplay) => void;
}) {
  const play = usePlay();
  const [text, setText] = useState('');
  // The last answer stays up until the next one: the grid never blinks.
  const [found, setFound] = useState<{ readonly text: string; readonly names: NamesFound | null } | null>(null);
  const asked = text.trim();
  useEffect(() => {
    if (!asked) { setFound(null); return; }
    const stop = new AbortController();
    const timer = setTimeout(() => {
      const show = (names: NamesFound | null) => { if (!stop.signal.aborted) setFound({ text: asked, names }); };
      search(asked, stop.signal).then(show, () => show(null));
    }, TYPING_MS);
    return () => { clearTimeout(timer); stop.abort(); };
  }, [asked, search]);
  const names = asked ? found?.names ?? null : null;
  const failed = !!asked && found?.text === asked && !found.names;
  const cards = !asked ? quick : names?.cards ?? [];

  const naming = useMemo(() => {
    const names = new Map(cards.map((card) => [card.id, card.face.name]));
    return { ...play, adapter: { ...play.adapter,
      candidate: (id: string) => names.has(id) ? { label: `Name ${names.get(id)}`, picked: names.get(id) === picked } : null,
      choose: (id: string) => { const name = names.get(id); if (name !== undefined) onPick(name === picked ? null : name); },
      canDrag: () => false,
    } };
  }, [play, cards, picked, onPick]);

  const key = (e: KeyboardEvent) => {
    if (e.key !== 'Enter' || e.repeat || e.nativeEvent.isComposing || picked === null) return;
    const on = (e.target as HTMLElement).closest<HTMLElement>('input, [data-play-card]');
    if (!on || (on.dataset.playCard !== undefined && on.dataset.candidate !== 'picked')) return;
    e.preventDefault();
    e.stopPropagation();
    onConfirm();
  };
  const count = !asked ? `${cards.length} ${cards.length === 1 ? 'card' : 'cards'} you can see`
    : !names ? '' : `${names.total > cards.length ? `${cards.length} of ` : ''}${names.total} ${names.total === 1 ? 'name' : 'names'}`;
  const none = !asked ? <p>Type the name of any card.</p>
    : failed ? <p>The search didn’t answer. Type again to retry.</p>
    : !names ? null
    : names.misfit ? <><p>{names.misfit}</p>{only && <p>{only}</p>}</>
    : <p>No card has “{found!.text}” in its name.</p>;
  return <PlayContext.Provider value={naming}>
    <div style={{ display: 'contents' }} onKeyDownCapture={key}>
      <Gallery title="Name a card" detail={rule} cards={cards} zone="pick" search display={display} onDisplay={onDisplay}
        finder={{ text, onText: (next) => { setText(next); if (picked !== null) onPick(null); }, placeholder: 'Type a card name', count, none, captions: asked ? undefined : captions }} />
    </div>
  </PlayContext.Provider>;
}
