import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { CenterStage, Gallery, NameCards, nameRule, placeAll, placementSteps, type GalleryDisplay, type LibraryPlacement, type PlayCard, type PlayPile, type PlayStage } from '@multiverse/game-ui';
import type { DecisionCompletion, DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { castPool, emptyLook, emptySearch, evenSplit, libraryCards, pickedPlaces, pickFromHand, searchedCards, stagedOrder, type LibraryLayout, type StagedLibrary } from '../../decisions/library-view.ts';
import type { AutoPayRun, paymentSources } from '../../decisions/payment.ts';
import { askedPrompt, choiceNote, listNote, seatHandle, type TableDraft, type TablePick } from '../../decisions/table-choice.ts';
import type { TablePairing } from '../../decisions/table-pairing.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import type { FindNames } from '../../presentation/live-names.ts';
import type { View } from '../../presentation/live-printings.ts';
import { NO_CARDS, sourceName, type BrowseState } from './live-table-model.ts';
import styles from './LivePlayTable.module.css';

/** Off-table cards to pick from open in a grid from this many. */
const GALLERY_FROM = 5;

export interface LiveStageInput {
  readonly model: LiveTableModel;
  /** The viewer's hand, in the order they keep it. */
  readonly hand: readonly PlayCard[];
  readonly view: View;
  readonly request: DecisionRequest | null;
  readonly asked: DecisionRequest | null;
  readonly explanation: DecisionContext | null;
  readonly current: boolean;
  readonly identity: string;
  readonly requestKey: string;
  readonly library: LibraryLayout | null;
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  readonly passing: boolean;
  readonly forcing: boolean;
  readonly sources: ReturnType<typeof paymentSources>;
  readonly running: AutoPayRun | null;
  readonly aliases: ReadonlyMap<string, string>;
  readonly reachable: ReadonlySet<string>;
  readonly cards: ReadonlyMap<string, PlayCard>;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly focus: string | null;
  readonly gallery: GalleryDisplay;
  readonly onGalleryChange?: ((display: GalleryDisplay) => void) | undefined;
  readonly browse: BrowseState | null;
  readonly setBrowse: (next: BrowseState | null) => void;
  readonly findNames?: FindNames | undefined;
  readonly send: (picks: TableDraft) => boolean;
  readonly respond: (response: DecisionCompletion['response']) => boolean;
}

/** Library CenterStage, decision Gallery and browsed pile views. */
export function useLiveStage({
  model, hand, view, request, asked, explanation, current, identity, requestKey, library, pick, pairing,
  passing, forcing, sources, running, aliases, reachable, cards, cardAt, chipNames, focus,
  gallery, onGalleryChange, browse, setBrowse, findNames, send, respond,
}: LiveStageInput) {
  const pileCards = model.pileCards;
  // The library panel's arrangement or chosen cards, and whether it is
  // set aside to show the table.
  const [shelf, setShelf] = useState<{ identity: string; placement: LibraryPlacement; past: readonly LibraryPlacement[]; chosen: readonly string[]; hidden: boolean } | null>(null);
  const shelved = library ? shelf?.identity === identity ? shelf
    : { identity, placement: library.mode === 'arrange' ? library.start : {}, past: [], chosen: [], hidden: false } : null;
  const shelfDraft = library && shelved ? library.mode === 'arrange' ? library.draft(shelved.placement) : library.draft(shelved.chosen) : null;
  // A partition's arrangement answers core's follow-up orders of its top
  // and bottom groups when their cards are exactly those groups: each group
  // once, and a refused attempt (`tried`) leaves that order to the player.
  const kept = useRef<{ staged: StagedLibrary; tried: string } | null>(null);
  const carried = current && asked && kept.current && kept.current.tried !== requestKey ? stagedOrder(asked, kept.current.staged) : null;
  // One of two equal cards enters without a question; a refused attempt asks it.
  const evened = useRef('');
  const even = asked && (evened.current !== requestKey || !current) ? evenSplit(asked, (id) => view.objects.find((o) => o.handle === id && o.zone.zone === 'library')?.oracle_id) : null;

  useEffect(() => {
    if (!current || !asked) return;
    if (even) {
      evened.current = requestKey;
      respond(even);
    } else if (carried) {
      const group = asked.reason.reason === 'order_library_top' ? 'top' : 'bottom';
      kept.current = { staged: { ...kept.current!.staged, [group]: [] }, tried: requestKey };
      respond(carried);
    } else if (asked.reason.reason !== 'library_partition' && kept.current?.tried !== requestKey) kept.current = null;
  });

  /** Sends the panel's answer, or a stage's lone card's placement. */
  function libraryDone(placement?: LibraryPlacement) {
    if (!library || !shelved || !shelfDraft) return;
    const arranged = placement ?? (library.mode === 'arrange' ? shelved.placement : null);
    const staged = library.mode === 'arrange' && arranged ? library.staged(arranged) : null;
    kept.current = staged && { staged, tried: '' };
    if (!send(library.mode === 'arrange' && arranged ? library.draft(arranged) : shelfDraft)) kept.current = null;
  }

  // Scry, surveil, orders and a few looked-at cards show on the centred
  // stage, titled by count or by core's prompt; the table, set aside, keeps the draft.
  // Answered, it closes: the draft outlives its decision while another player acts.
  const stageAs = library?.stage && shelved && request && !even ? library.stage : null;
  const onStage = stageAs && library;
  const stageAsked = stageAs ? stageAs.heading ?? stageAs.title ?? (explanation && askedPrompt(request!, explanation)) ?? '' : '';
  const stageTitle = stageAs?.of ? `${stageAs.of} library · ${stageAsked.charAt(0).toLowerCase()}${stageAsked.slice(1)}` : stageAsked;
  const stageDetail = onStage && explanation ? choiceNote(request!, explanation) : null;
  // A lone card whose every row has a move takes it straight from the bar.
  const lone = onStage?.mode === 'arrange' && onStage.rows.length > 1 && onStage.rows.every((row) => row.put)
    ? onStage.rows.flatMap((row) => shelved!.placement[row.id] ?? []) : [];
  const toggleStage = () => { if (shelved) setShelf({ ...shelved, hidden: !shelved.hidden }); };
  // A look that moves every card at once keeps its steps: Undo, and Esc while
  // it shows, take the last back; with none left, Esc sets the stage aside.
  const allMove = onStage?.mode === 'arrange' ? placeAll(onStage.rows, shelved!.placement) : null;
  const arrange = (placement: LibraryPlacement) => setShelf({ ...shelved!, placement, past: allMove ? placementSteps(shelved!.past, shelved!.placement, placement) : [] });
  const unarrange = current && !carried && shelved?.past.length ? () => setShelf({ ...shelved, placement: shelved.past.at(-1)!, past: shelved.past.slice(0, -1) }) : null;
  // A large hand's cards are picked in the Gallery, by a click each (read by the adapter).
  const large = onStage?.mode === 'arrange' ? onStage.picks?.large : undefined;
  const handRows = large && onStage?.mode === 'arrange' ? onStage.rows : null;
  const handPlaces = useMemo(() => handRows && shelved ? pickedPlaces(handRows[0]!, shelved.placement) : null, [handRows, shelved]);
  const handPick = handRows && handPlaces && shelved && current && !carried ? {
    candidate: (id: string) => handPlaces.has(id) ? { label: handPlaces.get(id)!, picked: true }
      : pickFromHand(handRows, shelved.placement, id) ? { label: onStage!.mode === 'arrange' ? onStage!.picks!.submit : '' } : null,
    choose: (id: string) => { const next = pickFromHand(handRows, shelved.placement, id); if (next) arrange(next); },
  } : null;
  const handCards = useMemo(() => handRows && library?.mode === 'arrange' ? hand.filter((card) => Object.values(library.start).some((ids) => ids.includes(card.id))) : NO_CARDS, [handRows, library, hand]);
  const stageSource = onStage ? explanation?.name ?? sourceName(explanation?.source?.object ? cardAt(explanation.source.object)?.face.name : undefined) ?? null : null;

  if (browse?.served && browse.served !== requestKey) setBrowse(null);
  // A browsed pile belongs to the board it was opened on.
  useEffect(() => setBrowse(null), [focus]);
  // The decision whose Gallery is set aside to show the table.
  const [galleryAway, setGalleryAway] = useState<string | null>(null);
  // The open Gallery's tile copies, by member (read by the adapter).
  const tileCopies = useRef<ReadonlyMap<string, readonly string[]>>(new Map());

  const allPiles = useMemo(() => [...model.piles, ...(model.opponents ?? []).flatMap((seat) => seat.piles ?? [])], [model]);
  const pileTitle = (pile: PlayPile) => pile.seat ? `${chipNames.get(pile.seat) ?? 'Seat'}, ${pile.label}` : pile.label;
  const browsed = browse ? allPiles.find((pile) => pile.id === browse.pile) ?? null : null;
  // The cards an offer to cast is over open in the Gallery, however few.
  const pooled = useMemo(() => asked ? castPool(asked, explanation, (id) => reachable.has(id), (id) => !!cardAt(id)) : [], [asked, explanation, reachable, cards]);
  const galleryIds = useMemo(() => {
    if (!(pick || pairing?.role === 'pair') || !asked || !request || asked.reason.reason === 'priority' || passing || forcing || sources || running) return [];
    const seen = new Set<string>(emptyLook(asked) ? libraryCards(view, (id) => !!cardAt(id)) : asked.candidates.length ? pooled : emptySearch(asked, view, (id) => !!cardAt(id)));
    for (const c of asked.candidates) {
      const id = c.candidate === 'object' ? aliases.get(c.object) ?? c.object : null;
      if (id && !reachable.has(id) && cardAt(id)) seen.add(id);
    }
    // A search whose every choice is outside the library still shows the library.
    const inLibrary = (id: string) => view.objects.some((o) => o.handle === id && o.zone.zone === 'library');
    if (asked.reason.reason === 'search_library' && seen.size && ![...seen].some(inLibrary)) for (const id of searchedCards(view, (h) => !!cardAt(h))) seen.add(id);
    return [...seen];
  }, [pick, asked, request, passing, forcing, pairing, sources, running, aliases, reachable, cards]);
  // Core's identical search candidates (one oracle card and face) show as
  // one tile ×N, the group's first; a pick takes any copy.
  const galleryGroups = useMemo(() => {
    const groups = new Map<string, string[]>();
    for (const [i, c] of asked?.candidates.entries() ?? []) {
      const set = explanation?.candidates?.[i]?.group, first = asked!.candidates[set?.first ?? -1];
      if (!set || c.candidate !== 'object' || first?.candidate !== 'object') continue;
      const tile = aliases.get(first.object) ?? first.object, id = aliases.get(c.object) ?? c.object;
      const members = groups.get(tile) ?? [];
      if (id !== tile) members.push(id);
      groups.set(tile, members);
    }
    return new Map([...groups].map(([tile, members]) => [tile, [...members, tile]]));
  }, [asked, explanation, aliases]);
  const galleryCopies = useMemo(() => new Map([...galleryGroups.values()].flatMap((ids) => ids.map((id) => [id, ids] as const))), [galleryGroups]);
  // A search, five or more off-table candidates, or a look that took in five
  // or more cards. The candidates' zone when they share one: a library shows
  // every card core lets the viewer see in it, those it does not offer dimmed,
  // as does another player's revealed hand; a public pile in its own order.
  // Named by the zone and its owner.
  const searching = asked?.reason.reason === 'search_library';
  const galleryShown = useMemo(() => {
    if (!galleryIds.length) return null;
    const homeOf = (o: View['objects'][number]) => o.owner === view.viewer ? o.zone.zone : `${seatHandle(o.owner)}:${o.zone.zone}`;
    const homes = new Set(galleryIds.map((id) => { const o = view.objects.find((x) => x.handle === id); return o ? homeOf(o) : ''; }));
    const home = homes.size === 1 ? [...homes][0]! : '';
    const pile = home ? allPiles.find((p) => p.id === home) : undefined;
    const hand = home.endsWith(':hand') ? home.slice(0, -':hand'.length) : null;
    // From several piles, yours first and each card marked with whose, or which, pile it is in.
    const from = homes.size > 1 ? allPiles.filter((p) => homes.has(p.id)) : [], seats = new Set(from.map((p) => p.seat)).size > 1;
    const inPile = (p: PlayPile, card: PlayCard): PlayCard => ({ ...card, marks: [...card.marks ?? [], { key: 'pile', label: pileTitle(p), choice: true,
      short: !seats ? p.label : p.seat ? chipNames.get(p.seat) ?? 'Seat' : 'You', seat: model.opponents?.find((x) => x.id === p.seat)?.tone ?? 0 }] });
    const whole = !pile && !hand ? [...galleryIds].map((id) => ({ card: cardAt(id)!, at: from.findIndex((p) => p.id === homeOf(view.objects.find((x) => x.handle === id)!)) }))
      .sort((a, b) => a.at - b.at).map(({ card, at }) => at < 0 ? card : inPile(from[at]!, card))
      // A library's browse list holds backs; a decision shows core's objects.
      : (home.endsWith('library') ? undefined : pileCards.get(home)) ?? view.objects.flatMap((o) => homeOf(o) === home && cardAt(o.handle) ? [cardAt(o.handle)!] : []);
    // An offer shows the cards it is over and no others of their zone.
    const shown = pooled.length ? whole.filter((card) => galleryIds.includes(card.id)) : whole;
    if (!searching && !pooled.length && galleryIds.length < GALLERY_FROM && !(home.endsWith('library') && shown.length >= GALLERY_FROM)) return null;
    const tucked = new Set([...galleryGroups.values()].flatMap((ids) => ids.slice(0, -1)));
    const looked = pooled.length > 0 && home.endsWith('library');
    const part = pooled.length > 0 && shown.length < whole.length;
    // The whole library, still shown for a choice that is no search: it is among the cards a search found.
    const owner = view.objects.find((x) => x.handle === galleryIds[0])?.owner;
    const found = !searching && home.endsWith('library') && whole.length === view.players.find((p) => p.player === owner)?.library_count;
    return { found, title: looked ? 'Cards you looked at' : part ? 'Cards offered' : pile ? pileTitle(pile) : hand ? `${chipNames.get(hand) ?? 'Seat'}, Hand` : from.length && from.every((p) => p.label === 'Graveyard') ? 'Graveyards' : 'Cards', noun: pile && !looked && !part ? pile.label.toLowerCase() : 'cards', origin: pile?.id ?? null,
      cards: tucked.size ? shown.filter((card) => !tucked.has(card.id)) : shown };
  }, [galleryIds, galleryGroups, searching, pileCards, view, chipNames, cards]);
  const galleryOn = !!galleryShown;
  tileCopies.current = galleryOn ? galleryCopies : new Map();
  const galleryOpen = galleryOn && galleryAway !== requestKey;
  const eligible = useMemo(() => new Set((pick?.options ?? pairing?.slots.flatMap((slot) => slot.allowed) ?? [])
    .flatMap((option) => option.handle ? [aliases.get(option.handle) ?? option.handle] : [])), [pick, pairing, aliases]);
  const toggleGallery = () => setGalleryAway(galleryAway === requestKey ? null : requestKey);
  // The decision's Gallery stays mounted, hidden, under a browsed pile: Close
  // finds its search, filters and scroll as they were.
  const decisionGallery = galleryShown && !onStage ? <div key="decision" className={styles.held} data-held={browsed ? '' : undefined} inert={!!browsed}>
    <Gallery key={requestKey} title={galleryShown.title} detail={asked && explanation && listNote(asked, explanation)} cards={galleryShown.cards} zone={galleryShown.origin?.split(':').at(-1) ?? 'pick'}
      search={searching} narrow={galleryShown.found} eligible={eligible} groups={galleryGroups} display={gallery} onDisplay={onGalleryChange ?? (() => {})} onView={() => setGalleryAway(requestKey)} /></div> : null;

  // CR 201.4: a card's name, any there is. The cards core suggests are ones
  // every player sees, or this one's own.
  const naming = asked?.shape.shape === 'name' && explanation ? asked.shape : null;
  const [named, setNamed] = useState<{ key: string; name: string | null } | null>(null);
  const picked = naming && named?.key === requestKey ? named.name : null;
  const namingOpen = !!naming && galleryAway !== requestKey;
  const nameIt = () => { if (current && picked !== null) respond({ answer: 'name', name: picked }); };
  const suggested = useMemo(() => {
    const captions = new Map<string, string>();
    const cards = (naming?.suggestions ?? []).flatMap(({ candidate, name }, i): PlayCard[] => {
      const c = asked!.candidates[candidate], object = c?.candidate === 'object' ? view.objects.find((o) => o.handle === c.object) : undefined;
      const card = object && cardAt(object.handle);
      if (!card) return [];
      captions.set(`name:${i}`, object.controller === view.viewer ? 'You' : chipNames.get(seatHandle(object.controller)) ?? 'Seat');
      return [{ id: `name:${i}`, face: { ...card.face, name }, ...(card.otherFace ? { otherFace: card.otherFace } : {}) }];
    });
    return { cards, captions };
  }, [naming, view, cards, chipNames]);
  const rule = naming ? nameRule(naming.filter) : '';
  const search = useCallback((text: string, signal: AbortSignal) => naming && findNames ? findNames(text, naming.filter, signal) : Promise.resolve(null), [naming, findNames]);
  const nameStage = naming && <NameCards key={requestKey} rule={`Any ${rule}, in this game or not`} only={`${explanation!.name || 'This'} can only name a ${rule}.`}
    quick={suggested.cards} captions={suggested.captions} search={search} picked={picked} onPick={(name) => setNamed({ key: requestKey, name })} onConfirm={nameIt}
    display={gallery} onDisplay={onGalleryChange ?? (() => {})} />;

  const buildStage = (stackStage: PlayStage | null): PlayStage | null =>
    browse && browsed ? { open: browse.open, onToggle: () => setBrowse(null), origin: browsed.id,
      content: <><Gallery key={`browse ${browsed.id}`} title={pileTitle(browsed)} cards={pileCards.get(browsed.id) ?? NO_CARDS} zone={browsed.id.split(':').at(-1)!}
        display={gallery} onDisplay={onGalleryChange ?? (() => {})} onView={() => setBrowse({ ...browse, open: false })} />{decisionGallery}</> }
    : onStage && shelved ? { open: !shelved.hidden, onToggle: !shelved.hidden && unarrange || toggleStage,
      content: large ? <Gallery key={identity} title={large.title} detail={large.detail} cards={handCards} zone="hand" order="Hand order" places={handPlaces!}
          display={gallery} onDisplay={onGalleryChange ?? (() => {})} onView={toggleStage} />
        : onStage.mode === 'arrange'
        ? <CenterStage key={identity} title={stageTitle} source={stageSource} detail={stageDetail} card={(id) => cardAt(id)!} busy={!current || !!carried}
          rows={onStage.rows} grouped={!!onStage.piles} placement={shelved.placement} onChange={arrange} />
        : <CenterStage key={identity} title={stageTitle} source={stageSource} detail={stageDetail} card={(id) => cardAt(id)!} busy={!current || !!carried} {...onStage.piles}
          choose={{ ids: onStage.ids, off: onStage.off, max: onStage.max, chosen: shelved.chosen, onChoose: (chosen) => setShelf({ ...shelved, chosen }) }} /> }
    : naming ? { open: namingOpen, onToggle: toggleGallery, origin: null, content: nameStage }
    : stackStage ?? (galleryShown ? { open: galleryOpen, onToggle: toggleGallery, origin: galleryShown.origin, content: <>{decisionGallery}</> } : null);

  return {
    handPick, handPlaces, shelved, setShelf, shelfDraft, carried, even, libraryDone, stageAs, onStage, stageSource, lone, toggleStage, allMove, arrange, unarrange,
    pileTitle, browsed, pooled, galleryIds, galleryShown, galleryOn, galleryOpen, toggleGallery, tileCopies, buildStage,
    naming: naming && { open: namingOpen, picked, nameIt },
  };
}

export type LiveStage = ReturnType<typeof useLiveStage>;
