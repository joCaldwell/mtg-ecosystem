import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { usePlay } from './play-context.ts';
import { dragQuiet, LONG_PRESS_MS, useDrop } from './play-drag.tsx';
import type { PlayCandidate } from './play-adapter.ts';
import { FIT } from './play-fit.ts';
import { attachmentTree, encodeHandles } from './play-groups.ts';
import { amountIsZero, type PlayAttack, type PlayAttackCount, spokenMana, type PlayBadge, type PlayCard, type PlayCovered, type PlayDoor, type PlayFace } from './play-model.ts';
import { PlayEffectMarks } from './PlayEffects.tsx';
import { PlayArrow, PlayArrowText } from './PlayArrow.tsx';
import { PlayColorIndicator, PlayManaSymbol, PlayManaText } from './PlayMana.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayAmount } from './PlayAmount.tsx';
import { seenFaceDown } from './play-badges.ts';
import { TableSleeve } from './TableLook.tsx';
import styles from './PlayCard.module.css';

/** How long a face shows only its blank card before falling back to text
 * while its art loads. Art that arrives sooner replaces the blank with no
 * text frame between; 250 ms keeps a slow load from reading as a stall, and
 * is enough for a local or cached image, which takes a few ms. */
export const ART_GRACE_MS = 250;

type ArtPriority = 'high' | 'auto' | 'low';

/** Whether a face shows as text: text cards are on, it has no image, or its
 * image failed, which the PlayFaceView given `onFail` reports. A failed image
 * is asked for again once text cards are switched or a lone card's `image` changes. */
export function useTextFace(image?: string | null) {
  const { settings } = usePlay();
  const [failed, setFailed] = useState<readonly string[]>([]);
  useEffect(() => setFailed((was) => was.length ? [] : was), [settings.textCards, image]);
  return {
    textFace: (face: PlayFace) => settings.textCards || !face.image || failed.includes(face.image),
    onFail: useCallback((src: string) => setFailed((was) => was.includes(src) ? was : [...was, src]), []),
  };
}

/** Prioritise the hand and preview over the board and defer offscreen grid cards. */
/** `onText`: whether the art's text stands in, told as that changes. */
export function PlayFaceView({ face, textOnly = false, className, priority = 'auto', onFail, onText }: {
  face: PlayFace; textOnly?: boolean; className?: string | undefined; priority?: ArtPriority; onFail?: ((src: string) => void) | undefined;
  onText?: ((text: boolean) => void) | undefined;
}) {
  const { renderText } = usePlay();
  const text = <span className={styles.text} data-face-text="">{renderText ? renderText(face) : <DefaultText face={face} />}</span>;
  const cls = `${styles.face} ${className ?? ''}`;
  // Over art, the indicator sits where the print has one, at the type line.
  return !textOnly && face.image ? <ArtFace key={face.image} src={face.image} className={cls} priority={priority} onFail={onFail} onText={onText}>{text}
    {face.colors?.length ? <PlayColorIndicator colors={face.colors} className={styles.artIndicator} hidden /> : null}</ArtFace>
    : <span className={cls}>{text}</span>;
}

/** `wait`: neither text nor art, within the grace period. `text`: the grace
 * ran out first. `art`: decoded and visible. `failed`: text only. */
type ArtPhase = 'wait' | 'text' | 'art' | 'failed';
/** A refused download (the image proxy is busy under a burst of requests)
 * is asked for again after about these delays, spread so a refused board
 * does not return as one burst, then left as text. */
/** Delays before a refused image is asked for again: the image route
 * answers "busy" in bursts. */
export const ART_RETRY_MS = [1000, 3000, 8000];

function ArtFace({ src, className, children, priority, onFail, onText }: { src: string; className: string; children: ReactNode; priority: ArtPriority; onFail?: ((src: string) => void) | undefined; onText?: ((text: boolean) => void) | undefined }) {
  const [phase, setPhase] = useState<ArtPhase>('wait');
  const [attempt, setAttempt] = useState(0);
  const [refused, setRefused] = useState(false);
  const img = useRef<HTMLImageElement>(null);
  // Before the first paint: an image already in memory shows at once.
  useLayoutEffect(() => {
    const el = img.current;
    if (el?.complete) { if (el.naturalWidth > 0) setPhase('art'); else setRefused(true); return; }
    const timer = setTimeout(() => setPhase((p) => p === 'wait' ? 'text' : p), ART_GRACE_MS);
    return () => clearTimeout(timer);
  }, []);
  // The text stands in while a refused download waits to be asked again.
  useEffect(() => {
    if (!refused) return;
    const delay = ART_RETRY_MS[attempt];
    if (delay === undefined) { setPhase('failed'); return; }
    setPhase((p) => p === 'wait' ? 'text' : p);
    const timer = setTimeout(() => { setRefused(false); setAttempt((n) => n + 1); }, delay * (0.5 + Math.random()));
    return () => clearTimeout(timer);
  }, [refused, attempt]);
  useEffect(() => { if (phase === 'failed') onFail?.(src); }, [phase, src, onFail]);
  useEffect(() => onText?.(phase === 'text' || phase === 'failed'), [phase, onText]);
  function loaded() {
    // Decoded before shown, so the art never paints as a blank frame; art
    // that cannot decode falls back to the text.
    img.current?.decode().then(
      () => setPhase('art'),
      () => setPhase('failed'));
  }
  return <span className={className} data-art={phase}>
    {children}
    {phase !== 'failed' && !refused && <img key={attempt} ref={img} className={styles.image}
      loading={priority === 'low' ? 'lazy' : 'eager'} fetchPriority={priority} src={src} alt=""
      draggable={false} referrerPolicy="no-referrer" onLoad={loaded} onError={() => setRefused(true)} />}
  </span>;
}

/** URLs already requested, oldest first; a failed one may be tried again. */
const preloaded = new Set<string>();
const PRELOAD_MEMORY = 512;
/** Fetch a card's face images ahead of its preview, while the hover delay runs. */
export function preloadFaces(card: PlayCard) {
  for (const face of [card.face, card.otherFace, card.hiddenFace, ...(card.covered ?? []).map((under) => under.hiddenFace ?? under.face)]) {
    const src = face?.image;
    if (!src || preloaded.has(src)) continue;
    preloaded.add(src);
    if (preloaded.size > PRELOAD_MEMORY) preloaded.delete(preloaded.values().next().value!);
    const image = new Image();
    image.referrerPolicy = 'no-referrer';
    image.fetchPriority = face === card.otherFace ? 'low' : 'high';
    image.onerror = () => preloaded.delete(src);
    image.src = src;
  }
}

function DefaultText({ face }: { face: PlayFace }) {
  return <>
    <span className={styles.textName}><span data-face-name="">{face.name}</span>{face.manaCost && <span className={styles.textCost}><PlayManaText text={face.manaCost} /></span>}</span>
    {face.typeLine && <span className={styles.textType}>{face.colors?.length ? <PlayColorIndicator colors={face.colors} className={styles.textIndicator} /> : null}{face.typeLine}</span>}
    {face.text && <span className={styles.textRules} data-play-rules=""><PlayManaText text={face.text} /></span>}
    {face.stats && <span className={styles.textStats} data-printed-stats="">{face.stats}</span>}
  </>;
}

/** The card a mark names: whole, or not shown where a mark of so many letters is wider than its card. */
function Named({ name, letters }: { name: string; letters: number }) {
  return <span className={styles.badgeNamed} style={{ '--game-mark-letters': letters } as CSSProperties}>{`\u00a0${name}`}</span>;
}

/** An attack's few words: the arrow with its seat, or with the planeswalker's
 * name where it fits, else the planeswalker symbol (the title has its name). */
function Aim({ attack }: { attack: PlayAttack }) {
  const short = attack.short, name = /^→ (\D.*)$/u.exec(short)?.[1];
  if (!name) return <PlayArrowText text={short} />;
  return <><PlayArrow /><Named name={name} letters={short.length} />{attack.planeswalker && <span className={styles.badgeWalker}
    style={{ '--game-mark-letters': short.length } as CSSProperties}>{'\u00a0'}<PlayIcon name="walker" /></span>}</>;
}

/** A counter or mark. `focusable` keeps its +/- steps visible and in the tab
 * order, for badges outside a card such as player counters; `hover` shows
 * them only under the pointer, out of the tab order (a panel steps them by
 * keyboard). */
export function PlayBadgeView({ badge, onAdjust, focusable = false, hover = false, className }: {
  badge: PlayBadge;
  onAdjust?: ((delta: number) => void) | undefined;
  focusable?: boolean;
  hover?: boolean;
  className?: string | undefined;
}) {
  const adjust = badge.adjustable && onAdjust, plain = badge.short.replace(/\{[^{}]+\}/g, ''), symbols = badge.short.match(/\{[^{}]+\}/g)?.length ?? 0;
  return <span className={`${styles.badge} ${className ?? ''}`} data-tone={badge.tone ?? 'neutral'} data-seat={badge.seat} data-choice={badge.choice ? '' : undefined}
    style={badge.seat !== undefined ? { '--game-seat': `var(--game-seat-${badge.seat})` } as CSSProperties : undefined} data-adjustable={adjust ? '' : undefined} data-struck={badge.struck || undefined}
    data-persistent={focusable || undefined} data-hover={(hover && !focusable) || undefined} data-zero={(badge.value !== undefined && amountIsZero(badge.value)) || undefined}>
    {adjust && <button type="button" className={styles.step} aria-label={`Remove one: ${badge.label}`} tabIndex={focusable ? 0 : -1}
      onClick={(e) => { e.stopPropagation(); onAdjust(-1); }}><PlayIcon name="minus" /></button>}
    <span className={styles.badgeBody} title={spokenMana(badge.label)}>
      {badge.icon && <PlayIcon name={badge.icon} className={styles.badgeIcon} />}
      {badge.short && <span className={styles.badgeShort} style={symbols ? { '--game-mark-symbols': symbols } as CSSProperties : undefined}><PlayManaText text={badge.short} />
        {/* A symbol is as wide as 3.4 letters. */}
        {badge.named && <Named name={badge.named} letters={`${plain}${badge.named}${badge.value ?? ''}`.length + symbols * 3.4} />}</span>}
      {badge.value !== undefined && <span className={styles.badgeValue}>{badge.value}</span>}
      {badge.short !== badge.label && <span className={styles.hidden}>{badge.label}</span>}
    </span>
    {adjust && <button type="button" className={styles.step} aria-label={`Add one: ${badge.label}`} tabIndex={focusable ? 0 : -1}
      onClick={(e) => { e.stopPropagation(); onAdjust(1); }}><PlayIcon name="plus" /></button>}
  </span>;
}

/** A covered card's name as this viewer may know it. */
const coveredName = ({ face, faceDown, hiddenFace }: PlayCovered) => faceDown && hiddenFace ? `${hiddenFace.name} (face down)` : face.name;

export function cardLabel(card: PlayCard, selected: boolean, count = 1, attacks: readonly PlayAttackCount[] = [], candidate: PlayCandidate | null = null,
  spent = 0, suggest: readonly string[] = []): string {
  return [
    candidate ? candidate.dark ? candidate.label : `${candidate.picked ? 'Chosen' : 'Choosable'}: ${candidate.label}` : null,
    selected ? 'Selected' : null,
    count > 1 ? `${count} × ${card.face.name}` : seenFaceDown(card) ? `${seenFaceDown(card)!.name}, face down` : card.face.name,
    card.onStack ? `controlled by ${card.onStack.controller}` : null,
    spent ? (count > 1 ? `${count - spent} of ${count} untapped` : 'tapped for the cost') : null,
    suggest.length ? `auto-pay would use it for ${[...new Set(suggest.map((s) => /^\d+$/.test(s) ? 'generic' : s))].join(' ')}` : null,
    card.tapped ? 'tapped' : null,
    card.token ? 'token' : null,
    card.covered?.length ? `merged with ${card.covered.map(coveredName).join(', ')}` : null,
    attacks.length > 1 ? attacks.map(({ attack, count: n }) => `${n} ${attack.label.toLowerCase()}`).join(', ')
      : card.attack ? card.attack.label : null,
    ...(card.counters ?? []).map((c) => `${c.value ?? ''} ${c.label}`.trim()),
    ...(card.marks ?? []).map((m) => `${m.label}${m.value !== undefined ? ` ${m.value}` : ''}`),
    ...lockedDoors(card).map((door) => `${door.name} locked`),
    card.manualStats ? `set to ${card.manualStats}` : null,
    // A preview fact can also be a mark, such as Ring-bearer. Speak it once.
    ...(card.facts ?? []).filter((fact) => !card.marks?.some((m) => m.value === undefined && m.label === fact)),
  ].filter(Boolean).join(', ');
}

function lockedDoors(card: PlayCard): readonly PlayDoor[] {
  return card.faceDown ? [] : card.doors?.filter((door) => door.locked) ?? [];
}

/** A Room's locked doors (PlayCard.doors) over its art: each locked half dims
 * under a lock. The left door is the lower half, as a Room's print lies on
 * its side. A half `open` names (PlayAdapter.door) is a button for that. */
export function PlayDoors({ card, open, onOpen }: { card: PlayCard; open?: (half: 0 | 1) => string | null; onOpen?: (half: 0 | 1) => void }) {
  if (!lockedDoors(card).length) return null;
  return <span className={styles.doors}>
    {card.doors!.map((door, i) => {
      if (!door.locked) return null;
      const half = i as 0 | 1, label = open?.(half);
      const lock = <span className={styles.lock} aria-hidden="true"><PlayIcon name="lock" /></span>;
      return label && onOpen
        ? <button key={i} type="button" className={styles.door} data-half={half} tabIndex={-1} aria-label={label} title={label}
          onClick={(e) => { e.stopPropagation(); onOpen(half); }} onDoubleClick={(e) => e.stopPropagation()}>{lock}</button>
        : <span key={i} className={styles.door} data-half={half} title={`${door.name}, locked`}>{lock}</span>;
    })}
  </span>;
}

/** Marks a face-down card shown face up to a viewer who may look at it: a
 * folded corner of its back. */
export function FaceDownMark() {
  return <span className={styles.downMark} title="Face down: only you can see it" aria-hidden="true" />;
}

/** `banner` is the top of the stack section as its art, `stack` that top as
 * a card when it has no art, `row` one of its rows. */
export type PlayCardSize = 'field' | 'hand' | 'mini' | 'grid' | 'tucked' | 'banner' | 'stack' | 'row';

/** An interactive card: gestures go to the host's adapter through PlayTable. */
export function PlayCardView({ card, zone, size = 'field', group, attacks, lifted = false, spent = 0, edge = false, style, body, children }: {
  card: PlayCard;
  zone: string;
  size?: PlayCardSize;
  /** Every handle in this card's stack, this card last. */
  group?: readonly string[] | undefined;
  /** The stack's attackers by seat, when they attack more than one. */
  attacks?: readonly PlayAttackCount[];
  /** Held over its own row during a drag: its place closes up. */
  lifted?: boolean;
  /** How many of its stack are committed to a cost being paid. */
  spent?: number;
  /** The tapped part of a partly tapped stack: only its edge shows, behind
   * the untapped part, and holds its badges in a column. */
  edge?: boolean;
  style?: CSSProperties;
  /** Drawn in place of the card's face, such as a stack row. */
  body?: ReactNode;
  children?: ReactNode;
}) {
  const play = usePlay();
  const peek = seenFaceDown(card);
  const ids = group && group.length > 1 ? group : [card.id];
  const selected = ids.some((id) => play.selected.has(id));
  const lit = play.lit ? ids.map(play.lit).find(Boolean) : undefined;
  // The host's offer for its current choice, such as a legal target. A
  // stack that does not split for it offers any copy that has one.
  const offer = (id: string) => play.adapter.candidate?.(id) ?? null;
  const offers = ids.map(offer);
  // The face spends the next copy not yet picked. Each used copy's symbol takes that copy back.
  const chosen = ids.reduce((last, id, i) => offers[i] && offers[i]?.pays === undefined && !offers[i]?.picked ? id : last, card.id);
  const candidate = offers[ids.indexOf(chosen)] ?? offer(chosen);
  // A stack with a copy picked shows it while it still offers another.
  const copyPicked = ids.length > 1 && offers.some((o) => o?.picked && !o.quiet && o.pays === undefined);
  // A card holding an amount stands alone (candidateSplit).
  const amount = play.adapter.amount?.(card.id) ?? null;
  // The parts of a cost its copies pay, and those the host suggests, over the whole stack.
  // A land used before the source it will fund pays none yet, and still needs its way back out of a stack.
  const staged = offers.flatMap((o, i) => o?.pays || (o?.pays === null && ids.length > 1) ? [{ ...o, id: ids[i]!, pays: o.pays }] : []);
  const suggest = offers.flatMap((o) => o?.suggest ?? []);
  // What choosing it does, for assistive tech: the hover list is hidden from it.
  const offersId = useId();
  const offerList = candidate?.offers?.map((item) => item.label).join('; ');
  const press = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout> } | null>(null);
  const suppressClick = useRef(false);
  const cardRef = useRef<HTMLDivElement>(null);
  const draggable = play.adapter.canDrag(card.id, zone);
  // A battlefield card takes drops where the host asks for them, such as a
  // blocker dropped on the attacker it blocks.
  const drop = useDrop({ zone, card: card.id }, false, false, size === 'field' && zone === 'battlefield' && !!play.adapter.cardDrops);
  const { textFace, onFail } = useTextFace(card.face.image), showText = textFace(card.face);
  const menuIds = () => (play.selected.has(card.id) ? [...play.selected] : [card.id]);
  // The host's own menu on a stack object replaces the card menu there.
  const stackMenu = zone === play.stackZone && (play.adapter.stackMenu?.has(card.id) ?? false);
  /** With `id`, the menu of that one candidate's choices, not the selection's. */
  function openMenu(element: HTMLElement, x: number, y: number, id?: string) {
    play.hover(null, null);
    if (stackMenu) { play.adapter.stackMenu!.open(card.id, element); return; }
    play.openMenu({ id: id ?? card.id, ids: id ? [id] : menuIds(), group: ids, zone, name: card.face.name }, x, y, element);
  }
  function click(e: MouseEvent<HTMLElement>) {
    if (suppressClick.current) { suppressClick.current = false; return; }
    if (candidate) { if (play.adapter.choose?.(chosen) === 'menu') openMenu(e.currentTarget, e.clientX, e.clientY, chosen); return; }
    if (e.ctrlKey || e.metaKey || e.shiftKey) { play.select(ids, 'toggle'); return; }
    // The host decides per zone what a click means; the setting marks which
    // gesture is primary.
    if (play.adapter.activate(card.id, zone, 'click', play.settings.activation === 'click')) return;
    play.select([card.id], 'replace');
  }
  function doubleClick(e: MouseEvent<HTMLElement>) {
    if (candidate) return;
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    const acted = play.adapter.activate(card.id, zone, 'double', play.settings.activation === 'double');
    // The clicks before it selected a card that has now left its pile.
    if (acted && zone !== 'battlefield') play.select([], 'replace');
  }
  function keyDown(e: KeyboardEvent<HTMLElement>) {
    if (e.target !== e.currentTarget) return;
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      e.preventDefault();
      const box = e.currentTarget.getBoundingClientRect();
      openMenu(e.currentTarget, box.left + box.width / 2, box.top + box.height / 2);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (candidate) { if (play.adapter.choose?.(chosen) === 'menu') { const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.top, chosen); } }
      // Enter on a stack object opens its menu: its actions are never one key away.
      else if (zone === play.stackZone) { const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.bottom); }
      else if (!play.adapter.activate(card.id, zone, play.settings.activation, true)) play.select([card.id], 'replace');
    } else if (e.key === ' ') {
      e.preventDefault();
      play.select(ids, 'toggle');
    }
  }
  function pointerDown(e: PointerEvent<HTMLElement>) {
    if (e.pointerType !== 'touch') return;
    const element = e.currentTarget, x = e.clientX, y = e.clientY;
    press.current = { x, y, timer: setTimeout(() => {
      press.current = null;
      suppressClick.current = true;
      openMenu(element, x, y);
    }, LONG_PRESS_MS) };
  }
  function cancelPress(e?: PointerEvent<HTMLElement>) {
    const p = press.current;
    if (!p || (e && e.type === 'pointermove' && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 10)) return;
    clearTimeout(p.timer);
    press.current = null;
  }
  // A text face has no halves to dim: each locked door is a mark instead.
  const doorMarks = showText ? lockedDoors(card).map((door): PlayBadge => ({ key: `door:${door.name}`, short: door.name, icon: 'lock', label: `${door.name}, locked` })) : [];
  const counters = card.counters ?? [], marks = [...play.settings.cardMarks === false ? [] : card.marks ?? [], ...doorMarks];
  const mark = (badge: PlayBadge) => <PlayBadgeView key={badge.key} badge={badge} className={styles.mark} />;
  // Effect marks for every card in the stack, each effect once.
  const effects = play.marks ? [...new Set(ids.flatMap(play.marks.card))] : [];
  const stats = card.liveStats ?? card.manualStats;
  // Attachments tuck under their host on the battlefield, peeking out above
  // it; a chain (A on B on C) tucks every link so each keeps its handle.
  const tucked = size === 'field' ? attachmentTree(card) : [];
  // The other cards of a merged permanent stick out on its left, whole in number only on its badge.
  const covered = card.covered ?? [], slivers = size === 'field' ? covered.slice(0, FIT.slivers) : [];
  const counterButton = size === 'field' && !stackMenu && play.adapter.counterKinds !== undefined && play.actable(card.id);
  const counting = play.counting === card.id;
  function editCounters() {
    play.hover(null, null);
    if (cardRef.current) play.openCounters(card.id, cardRef.current);
  }
  // A card under a card just dropped, or under a still pointer while the
  // keyboard is on another, shows nothing until the pointer moves on.
  const missed = useRef(false);
  function enter(element: HTMLElement) {
    missed.current = dragQuiet(element) || play.yields(element);
    if (missed.current) return;
    // One card looks active at a time: pointing at a card takes focus off
    // another card or its controls, onto the table.
    const active = element.ownerDocument.activeElement;
    const slot = active instanceof HTMLElement ? active.closest('[data-play-slot]') : null;
    if (slot && slot !== element.parentElement)
      element.closest<HTMLElement>('[data-play-table]')?.focus({ preventScroll: true });
    play.hover(card, element);
  }
  const attack = card.attack;
  // The player it is attached to wears the attack's place when it attacks no one.
  const enchanting = attack ? null : card.enchanting;
  const aim = attacks && attacks.length > 1
    ? <span className={styles.attack} data-aim="" data-split="" title={attacks.map(({ attack: a, count }) => `${count} ${a.label.toLowerCase()}`).join(', ')}>
      {attacks.map(({ attack: a, count }) => <span key={a.seat} data-tone={a.tone} aria-hidden="true">
        <PlayArrowText text={a.short.replace(/\s+/g, '')} /> ×{count}
      </span>)}
    </span>
    : attack ? <span className={styles.attack} data-aim="" title={attack.label}><span aria-hidden="true"><Aim attack={attack} /></span></span>
      : enchanting ? <span className={styles.attack} data-aim="" data-attached="" title={enchanting.label}>
        <PlayIcon name="link" /><span aria-hidden="true">{enchanting.short}</span>
      </span> : null;
  // A text-only face holds its badges in one row in its foot, an art face in
  // a column under its top, and a split's tapped part in a column on its edge:
  // the ones that do not fit, from the end, fold into a "⋯N" chip that opens
  // the preview, so marks (such as tax) give way before counters, and those before the decision's own, which an art face's column keeps. The seat it attacks (or the player it is attached to) folds only as a split aim too wide for the badges.
  const badgesRef = useRef<HTMLDivElement>(null);
  const [folded, setFolded] = useState(0);
  // The sizes whose badges sit beside the card (not in it, not hidden).
  const beside = size !== 'mini' && size !== 'hand' && size !== 'row' && size !== 'tucked';
  const oneRow = showText && beside, column = !showText && beside || edge;
  const folds = oneRow || column;
  const badgeKey = [aim ? `${attack?.short}|${enchanting?.short}|${attacks?.length}` : '', covered.length, tucked.length, ids.length, spent,
    marks.map((m) => `${m.key}:${m.value}`).join(), effects.map((e) => e.id).join(), counterButton, counters.map((c) => `${c.key}:${c.value}`).join()].join('/');
  useLayoutEffect(() => {
    const row = badgesRef.current;
    if (!folds || !row) { setFolded(0); return; }
    function fit(row: HTMLElement) {
      // Each counter folds on its own, not the counters button whole.
      for (const item of row.querySelectorAll('[data-over]')) item.removeAttribute('data-over');
      const items = [...row.children].flatMap((item) => item.hasAttribute('data-counters') ? [...item.children] : [item])
        .filter((item): item is HTMLElement => item instanceof HTMLElement && !item.hasAttribute('data-fold'));
      const style = getComputedStyle(row), gap = parseFloat(style.columnGap) || 0;
      // The fold chip's width is fixed (.fold), so each fit needs one pass.
      const wide = (column ? parseFloat(style.maxInlineSize) : row.clientWidth) + .5, chip = parseFloat(style.fontSize) * 2.6 + gap;
      // The aim stays out; only a split aim too wide for the badges beside the chip folds like the rest.
      const aim = (item: HTMLElement) => item.hasAttribute('data-aim') && (!item.hasAttribute('data-split') || item.offsetWidth <= (column ? wide : wide - chip));
      const kept = items.filter((item) => aim(item) || item.hasAttribute('data-merged') || (column && (item.hasAttribute('data-identity') || (!edge && item.hasAttribute('data-choice')))));
      const rest = items.filter((item) => !kept.includes(item));
      let over: HTMLElement[];
      if (column) {
        // A column (an art face's, or the edge's): its count and aim (and on
        // an art face the decision's marks) show; another badge (on the edge the power/toughness too) wider than
        // the column folds, and from the first that passes its height (less the
        // chip's, a badge high), the rest.
        const high = parseFloat(style.maxBlockSize) + .5;
        const fits = (room: number) => {
          let used = kept.reduce((sum, item) => sum + item.offsetHeight + gap, -gap);
          return rest.filter((item) => item.offsetWidth > wide || (used += item.offsetHeight + gap) > room);
        };
        over = fits(high);
        if (over.length) over = fits(high - gap - Math.max(...items.map((item) => item.offsetHeight)));
      } else {
        const widths = rest.map((item) => item.offsetWidth);
        let used = kept.reduce((sum, item) => sum + item.offsetWidth + gap, 0), shown = rest.length;
        if (widths.reduce((sum, w) => sum + w, used + gap * (rest.length - 1)) > wide) {
          for (shown = 0; shown < rest.length && used + widths[shown]! + chip <= wide; shown++) used += widths[shown]! + gap;
        }
        over = rest.slice(shown);
      }
      for (const item of over) item.setAttribute('data-over', '');
      for (const group of row.querySelectorAll(':scope > [data-counters]')) if (![...group.children].some((c) => !c.hasAttribute('data-over'))) group.setAttribute('data-over', '');
      setFolded(over.length);
    }
    fit(row);
    const resize = new ResizeObserver(() => fit(row));
    resize.observe(row.parentElement!);
    return () => {
      resize.disconnect();
      for (const item of row.querySelectorAll('[data-over]')) item.removeAttribute('data-over');
    };
  }, [folds, column, edge, badgeKey, stats]);
  // On a split's edge the power/toughness is the column's first badge, folding like the rest.
  const statsPill = stats && <span className={styles.stats} title={card.manualStats ? 'Power/toughness set on the table' : 'Current power/toughness'}>{stats}</span>;
  // A hand card carries its badges inside it, so they turn and rise with
  // the card in a fanned hand.
  const overlays = <>
    {/* Badges have one place each, clear of the name line. Bottom-right:
        power/toughness. Lower-left, in one column that starts above the
        power/toughness line: how many cards are merged, the seat this card attacks (or the player it
        is attached to), the stack count, the decision's marks, counters (the
        counter pills open the counter panel), other marks, then how many cards are attached,
        which peek out above it anyway. A
        token is a small mark in the top-right corner's notch; a card another
        seat owns, a dot in that seat's colour in the top-left corner. */}
    {card.token && <span className={styles.token} title="Token" aria-hidden="true" />}
    {card.owner && !edge && <span className={styles.owner} style={{ '--game-owner': `var(--game-seat-${card.owner.tone})` } as CSSProperties} aria-hidden="true" />}
    {((edge && stats) || covered.length > 0 || aim || tucked.length > 0 || ids.length > 1 || marks.length > 0 || effects.length > 0 || counters.length > 0) && <div className={styles.badges} data-play-badges="" data-above={stats && !edge ? '' : undefined} ref={badgesRef}>
      {edge && statsPill}
      {covered.length > 0 && <span className={styles.chain} data-merged="" title={`${covered.length + 1} cards merged`} aria-hidden="true">
        <PlayIcon name="layers" />{covered.length + 1}
      </span>}
      {aim}
      {ids.length > 1 && <span className={styles.mark} data-identity="">
        <span className={styles.count} aria-hidden="true">{spent ? `${ids.length - spent}/${ids.length}` : `×${ids.length}`}</span>
      </span>}
      {marks.filter((m) => m.choice).map(mark)}
      {counters.length > 0 && (counterButton
        ? <button type="button" className={styles.counters} data-counters="" aria-haspopup="dialog" aria-expanded={counting} tabIndex={-1}
          aria-label={`Counters on ${card.face.name}: ${counters.map((c) => `${c.value ?? ''} ${c.label}`.trim()).join(', ')}`}
          onClick={(e) => { e.stopPropagation(); editCounters(); }}>
          {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
        </button>
        : <span className={styles.counters} data-counters="">{counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}</span>)}
      {marks.filter((m) => !m.choice).map(mark)}
      {effects.length > 0 && <PlayEffectMarks effects={effects} place="card"
        onTip={(group, element) => play.tip(group ? { cards: ids, group } : null, element)} />}
      {tucked.length > 0 && <span className={styles.chain} title={`${tucked.length} attached`} aria-hidden="true">
        <PlayIcon name="link" />{tucked.length}
      </span>}
      {folds && folded > 0 && <button type="button" className={`${styles.mark} ${styles.fold}`} data-fold="" tabIndex={-1}
        aria-label={`${folded} more on ${card.face.name}`} title={`${folded} more`}
        onClick={(e) => { e.stopPropagation(); if (cardRef.current) play.inspect(card, cardRef.current); }}>
        <PlayIcon name="more" />{folded}
      </button>}
    </div>}
    {!edge && statsPill}
  </>;
  return <div className={styles.slot} data-size={size} data-tapped={card.tapped || undefined} data-edge={edge || undefined} data-stacked={ids.length > 1 || undefined}
    data-committed={card.committed || undefined} data-face-down={card.faceDown || undefined} data-set-aside={card.setAside || undefined} data-phased-out={card.phasedOut || undefined} data-attacking={attack ? '' : undefined}
    data-tone={(attack ?? enchanting)?.tone ?? card.onStack?.tone} data-casting={card.onStack?.casting || undefined} data-lifted={lifted || undefined}
    data-play-slot="" data-play-ids={encodeHandles(ids)} data-play-first={ids[0]}
    style={tucked.length || slivers.length ? { ...style, ...(tucked.length ? { '--game-tucked': tucked.length } : {}), ...(slivers.length ? { '--game-slivers': slivers.length } : {}) } as CSSProperties : style}>
    {tucked.map((attached, index) => <PlayCardView key={attached.id} card={attached} zone={zone} size="tucked"
      style={{ '--game-tuck': tucked.length - index } as CSSProperties} />)}
    {children}
    {offerList && <span id={offersId} hidden>{offerList}</span>}
    <div className={styles.card} data-play-card="" data-play-id={card.id} data-selected={selected || undefined} data-text={showText || undefined}
      data-quiet={candidate?.quiet || undefined} data-candidate={candidate?.picked || copyPicked ? 'picked' : candidate && !candidate.quiet && !candidate.dark ? '' : undefined} data-dark={candidate?.dark || undefined} aria-disabled={candidate?.dark || undefined} data-suggested={suggest.length ? '' : undefined}
      data-counting={counting || undefined} data-lit={lit} data-current={card.current || undefined} ref={(el) => { cardRef.current = el; drop.ref.current = el; }}
      {...drop.state}
      role="button" tabIndex={0} aria-label={cardLabel(card, selected, ids.length, attacks, candidate, spent, suggest)}
      aria-describedby={offerList ? offersId : undefined}
      data-drag={draggable || undefined}
      onClick={click} onDoubleClick={doubleClick} onKeyDown={keyDown}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); openMenu(e.currentTarget, e.clientX, e.clientY); }}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch') enter(e.currentTarget); }}
      onPointerLeave={(e) => { missed.current = false; if (!play.yields(e.currentTarget)) play.hover(null, null); }}
      onFocus={(e) => play.hover(card, e.currentTarget)}
      onBlur={(e) => { if (!e.currentTarget.matches(':hover')) play.hover(null, null); }}
      onPointerDown={(e) => {
        pointerDown(e);
        if (!draggable) return;
        // Only cards the viewer may act on travel, whatever the selection holds.
        const moving = (play.selected.has(card.id) && play.selected.size > 1 ? [...play.selected] : [card.id]).filter(play.actable);
        play.beginDrag(e, moving, moving.length === 1 && ids.length > 1 ? ids : null);
      }}
      onPointerUp={() => cancelPress()} onPointerCancel={() => cancelPress()}
      onPointerMove={(e) => { cancelPress(); if (missed.current) enter(e.currentTarget); }}>
      {body ?? <PlayFaceView face={peek ?? card.face} textOnly={showText || !!peek && !peek.image} priority={size === 'hand' ? 'high' : size === 'grid' ? 'low' : 'auto'} onFail={onFail} />}
      {!body && !showText && <PlayDoors card={card} open={(half) => play.actable(card.id) ? play.adapter.door?.(card.id, half) ?? null : null}
        onOpen={(half) => play.adapter.openDoor?.(card.id, half)} />}
      {card.faceDown && (peek ? <FaceDownMark /> : card.sleeved ? <TableSleeve /> : <span className={styles.back} aria-hidden="true" />)}
      {size === 'hand' && overlays}
      {/* Inside the card, so they turn, dim, drag and take the pointer with it. */}
      {slivers.map((under, i) => <span key={i} className={styles.under} style={{ '--game-under': i + 1 } as CSSProperties} aria-hidden="true">
        {under.faceDown ? (under.sleeved ? <TableSleeve /> : <span className={styles.back} />) : <PlayFaceView face={{ name: '', image: under.face.image ?? null }} textOnly={play.settings.textCards} />}
      </span>)}
    </div>
    {/* The keyboard's way to each covered card: in the tab order while its permanent holds focus. */}
    {size === 'field' && covered.map((under, i) => {
      const show = (inspect: boolean) => { if (cardRef.current) { if (inspect) play.inspect(card, cardRef.current, i); else play.hover(card, cardRef.current, false, i); } };
      return <button key={i} type="button" className={styles.reach} onFocus={() => show(false)} onBlur={() => play.hover(null, null)} onClick={() => show(true)}>
        {[`${coveredName(under)}, merged under ${card.face.name}`, under.tag, ...(under.rules ?? []).map(spokenMana)].filter(Boolean).join('. ')}
      </button>;
    })}
    {counterButton && <button type="button" className={styles.corner} aria-label={`Counters on ${card.face.name}`} aria-haspopup="dialog"
      aria-expanded={counting} onClick={(e) => { e.stopPropagation(); editCounters(); }}>
      <PlayIcon name="plus" />
    </button>}
    {stackMenu && <button type="button" className={styles.corner} data-more="" aria-label={`Options for ${card.face.name}`} aria-haspopup="menu"
      onClick={(e) => { e.stopPropagation(); play.hover(null, null); play.adapter.stackMenu!.open(card.id, e.currentTarget); }}>
      <PlayIcon name="more" />
    </button>}
    {/* What it pays of a cost: in the middle, or on the top edge while the stack holds a free copy, clear of the next click. */}
    {staged.length > 0 && <span className={styles.used} data-free={staged.length < ids.length || undefined}>
      {staged.map(({ id, pays, locked, label }) => {
        const mark = <>{locked && <PlayIcon name="lock" />}{pays ? <PlayManaSymbol symbol={pays} /> : <PlayIcon name="close" />}</>;
        // A card alone is its own way back; in a stack each copy's symbol is.
        return ids.length === 1 ? <span key={id}>{mark}</span>
          : <button type="button" key={id} aria-label={label} title={label} onClick={() => play.adapter.choose?.(id)}>{mark}</button>;
      })}
    </span>}
    {/* What the host suggests it for, over the top edge. */}
    {suggest.length > 0 && <span className={styles.plan}>
      {offers.some(o => o?.locked && o.suggest) && <PlayIcon name="lock" />}
      {suggest.map((color, i) => <PlayManaSymbol key={i} symbol={color} />)}
    </span>}
    {size !== 'hand' && size !== 'row' && overlays}
    {amount && size !== 'tucked' && <PlayAmount id={card.id} step={amount} />}
  </div>;
}
