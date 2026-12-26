import { useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayCandidate } from './play-adapter.ts';
import { amountIsZero, linkLabel, spokenMana, type PlayAttack, type PlayAttackCount, type PlayBadge, type PlayCard, type PlayCovered, type PlayDoor } from './play-model.ts';
import { limitedLine, usedMarks } from './play-badges.ts';
import { PlayEffectMarks } from './PlayEffects.tsx';
import { PlayArrow, PlayArrowText } from './PlayArrow.tsx';
import { PlayManaSymbol, PlayManaText } from './PlayMana.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import type { PlayCardSize } from './PlayCard.tsx';
import styles from './PlayCard.module.css';

/** The card a mark names: whole, or not shown where a mark of so many letters is wider than its card. */
function Named({ name, letters }: { name: string; letters: number }) {
  return <span className={styles.badgeNamed} style={{ '--game-mark-letters': letters } as CSSProperties}>{`\u00a0${name}`}</span>;
}

/** An attack's few words: the arrow with its seat ("You" always shows), a person's name cut to the card
 * or their number where three letters don't fit, or the planeswalker's name where it fits, else the planeswalker symbol (the title has its name). */
function Aim({ attack }: { attack: PlayAttack }) {
  if (attack.number) {
    const person = attack.short.replace(/^→ /, ''), letters = { '--game-mark-letters': Math.min(person.length, 3) + 2 } as CSSProperties;
    return <><PlayArrow /><span className={`${styles.aims} ${styles.aimsLong}`} style={letters}><span className={styles.aimPerson}>{person}</span></span>
      <span className={`${styles.aims} ${styles.aimsShort}`} style={letters}><span>{attack.number}</span></span></>;
  }
  const short = attack.short, name = /^→ (?!(?:You|none)$)(\D.*)$/u.exec(short)?.[1];
  if (!name) return <PlayArrowText text={short} />;
  return <><PlayArrow /><Named name={name} letters={short.length} />{attack.planeswalker && <span className={styles.badgeWalker}
    style={{ '--game-mark-letters': short.length } as CSSProperties}>{'\u00a0'}<PlayIcon name="walker" /></span>}</>;
}

/** One player's share of a stack in words, with the seat number a narrow mark shows for a name. */
const attackWords = ({ attack, count }: PlayAttackCount) => `${count} ${attack.label[0]!.toLowerCase()}${attack.label.slice(1)}${attack.number ? ` (${attack.number})` : ''}`;

/** The players a stack attacks, each in their colour: "All", or their names and, where those differ, how many
 * attack each; their numbers where that doesn't fit. */
function SplitAim({ attacks }: { attacks: readonly PlayAttackCount[] }) {
  if (attacks.length === attacks[0]!.attack.rivals) return <PlayArrowText text="→ All" />;
  const uneven = attacks.some(({ count }) => count !== attacks[0]!.count), word = ({ attack }: PlayAttackCount) => attack.short.replace(/^→ /, '');
  const long = attacks.map((of) => `${word(of)}${uneven ? `\u00a0×${of.count}` : ''}`), short = attacks.map((of) => of.attack.number ?? word(of));
  const letters = { '--game-mark-letters': long.join('  ').length + 2 } as CSSProperties;
  const row = (words: readonly string[], className: string | undefined) => <span className={className} style={letters}>
    {words.map((text, i) => <span key={attacks[i]!.attack.seat} data-tone={attacks[i]!.attack.tone}>{text}</span>)}</span>;
  return <><PlayArrow />{long.join() === short.join() ? row(short, styles.aims) : <>{row(long, `${styles.aims} ${styles.aimsLong}`)}{row(short, `${styles.aims} ${styles.aimsShort}`)}</>}</>;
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
    style={badge.seat !== undefined ? { '--game-seat': `var(--game-seat-${badge.seat})` } as CSSProperties : undefined} data-adjustable={adjust ? '' : undefined} data-struck={badge.struck || undefined} data-wraps={badge.wraps || undefined}
    data-lined={badge.key === 'blocked' || badge.key === 'blocking' && !badge.wraps || undefined}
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
export const coveredName = ({ face, faceDown, hiddenFace }: PlayCovered) => faceDown && hiddenFace ? `${hiddenFace.name} (face down)` : face.name;

/** What an offer says aloud: what choosing it does, then its price. */
export const candidateWords = ({ label, price, dear }: PlayCandidate): string =>
  [label, price && `costs ${spokenMana(price)}`, dear && 'not enough mana'].filter(Boolean).join(', ');

/** An activated ability of the card is switched off (PlayCard.off): a struck-out turn arrow. */
function PlayOffMark() {
  return <span className={styles.off} data-play-off="" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" strokeLinecap="round">
    <path d="M7 9a7 7 0 1 1-1 7M7 4v5h5" stroke="currentColor" strokeWidth="2.6" /><path d="M4 20 20 4" stroke="#ff6a55" strokeWidth="3" />
  </svg></span>;
}

/** The price choosing it makes (PlayCandidate.price). */
export function PlayPrice({ price }: { price: string }) {
  return <span className={styles.price} data-play-price="" aria-hidden="true">{price.match(/[^{}]+(?=})/g)?.map((symbol, i) => <PlayManaSymbol key={i} symbol={symbol} />)}</span>;
}

export function cardLabel(card: PlayCard, selected: boolean, count = 1, attacks: readonly PlayAttackCount[] = [], candidate: PlayCandidate | null = null,
  spent = 0, suggest: readonly string[] = [], chosen?: string, downName?: string): string {
  return [
    candidate ? candidate.dark ? candidate.label : `${candidate.picked ? 'Chosen' : 'Choosable'}: ${candidateWords(candidate)}` : null,
    selected ? 'Selected' : null,
    count > 1 ? `${count} × ${card.face.name}` : downName ? `${downName}, face down` : card.face.name,
    chosen ?? null,
    card.onStack ? `controlled by ${card.onStack.controller}` : null,
    spent ? (count > 1 ? `${count - spent} of ${count} untapped` : 'tapped for the cost') : null,
    suggest.length ? `auto-pay would use it for ${[...new Set(suggest.map((s) => /^\d+$/.test(s) ? 'generic' : s))].join(' ')}` : null,
    card.tapped ? 'tapped' : null,
    card.token ? 'token' : null,
    card.covered?.length ? `merged with ${card.covered.map(coveredName).join(', ')}` : null,
    attacks.length > 1 ? attacks.map(attackWords).join(', ')
      : card.attack ? card.attack.label : null,
    ...(card.fights ?? []),
    ...(card.counters ?? []).map((c) => `${c.value ?? ''} ${c.label}`.trim()),
    ...(card.marks ?? []).map((m) => `${m.label}${m.value !== undefined ? ` ${m.value}` : ''}`),
    ...(card.limited ?? []).map(limitedLine),
    ...lockedDoors(card).map((door) => `${door.name} locked`),
    card.manualStats ? `set to ${card.manualStats}` : null,
    linkLabel(card),
    // A preview fact can also be a mark, such as Ring-bearer. Speak it once.
    ...(card.facts ?? []).filter((fact) => !card.marks?.some((m) => m.value === undefined && m.label === fact)),
  ].filter(Boolean).join(', ');
}

export function lockedDoors(card: PlayCard): readonly PlayDoor[] {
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

/** The keywords that decide the fight a card is in, along its top: those that
 * fit in its width, then how many more, whose names the title holds. Where not
 * even the first fits beside that number, the first that fits alone shows under it. */
export function PlayFights({ names }: { names: readonly string[] }) {
  const row = useRef<HTMLSpanElement>(null);
  const [{ from, to, alone }, setShown] = useState({ from: 0, to: names.length, alone: false });
  const all = names.join();
  useLayoutEffect(() => {
    const el = row.current!;
    function fit() {
      const marks = [...el.querySelectorAll<HTMLElement>('[data-fight]')], gap = parseFloat(getComputedStyle(el).columnGap) || 0;
      const more = el.querySelector<HTMLElement>('[data-more]')!.offsetWidth + gap, room = el.clientWidth + .5;
      // The one shown alone is .4em narrower than it is in the row.
      const slack = (mark: HTMLElement) => parseFloat(getComputedStyle(mark).fontSize) * .4;
      const wide = (mark: HTMLElement) => mark.offsetWidth + (mark.dataset.alone === undefined ? 0 : slack(mark));
      let used = -gap, n = 0;
      for (const mark of marks) {
        used += wide(mark) + gap;
        if (used + (n + 1 < marks.length ? more : 0) > room) break;
        n++;
      }
      const one = n ? -1 : marks.findIndex((mark) => wide(mark) - slack(mark) <= room);
      const next = one < 0 ? { from: 0, to: n, alone: false } : { from: one, to: one + 1, alone: true };
      setShown((was) => was.from === next.from && was.to === next.to && was.alone === next.alone ? was : next);
    }
    fit();
    const resize = new ResizeObserver(fit);
    resize.observe(el);
    return () => resize.disconnect();
  }, [all]);
  const rest = names.filter((_, i) => i < from || i >= to);
  return <span className={styles.fights} ref={row} data-play-fights="" aria-hidden="true">
    {names.map((name, i) => <span key={name} data-fight="" data-alone={alone && i === from || undefined} data-over={i < from || i >= to || undefined}>{name}</span>)}
    <span data-more="" data-over={!rest.length || undefined} data-above={alone || undefined} title={rest.join(', ')}>+{rest.length || 1}</span>
  </span>;
}

/** The name in two lines, split where the longer one is shortest. */
function twoLines(name: string): readonly [string, string] {
  const words = name.split(' ');
  const splits = words.map((_, i): [string, string] => [words.slice(0, i).join(' '), words.slice(i).join(' ')]);
  return splits.reduce((best, split) => Math.max(...split.map((s) => s.length)) < Math.max(...best.map((s) => s.length)) ? split : best);
}

/** The name of a face-down card on its back, for a viewer the host lets see
 * it. The letters size it to the card, on one line or, on a small card or for
 * a long name, two. */
export function PlayHiddenName({ name }: { name: string }) {
  const lines = twoLines(name);
  return <span className={styles.downName} data-play-hidden="" data-long={name.length > 18 || undefined} title="Face down: only you can see it" aria-hidden="true"
    style={{ '--game-name-letters': name.length, '--game-line-letters': Math.max(...lines.map((line) => line.length)) } as CSSProperties}>
    <span>{lines[0] && <><span>{lines[0]}</span>{' '}</>}<span>{lines[1]}</span></span>
  </span>;
}

/** Measures a card's badge strip (text-face row, art-face column, or split
 * edge column) and marks overflowing badges `[data-over]` for the fold chip. */
function useCardBadgesFit(
  badgesRef: RefObject<HTMLDivElement | null>,
  folds: boolean,
  column: boolean,
  edge: boolean,
  badgeKey: string,
  stats: string | null | undefined,
): number {
  const [folded, setFolded] = useState(0);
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
      const kept = items.filter((item) => aim(item) || item.hasAttribute('data-merged') || item.hasAttribute('data-identity') || (!edge && item.hasAttribute('data-choice')) || item.dataset.tone === 'loyalty');
      const rest = items.filter((item) => !kept.includes(item));
      let over: HTMLElement[], tall = false, tops = false;
      if (column) {
        // A column (an art face's, or the edge's): its count and aim (and on
        // an art face the decision's marks) show; another badge (on the edge the power/toughness too) wider than
        // the column folds (never a loyalty), and from the first that passes its height (less the
        // chip's, a badge high), the rest.
        const high = parseFloat(style.maxBlockSize) + .5;
        const fits = (room: number) => {
          let used = kept.reduce((sum, item) => sum + item.offsetHeight + gap, -gap);
          return rest.filter((item) => item.offsetWidth > wide || (used += item.offsetHeight + gap) > room);
        };
        over = fits(high);
        tops = kept.length > 1 && kept.reduce((sum, item) => sum + item.offsetHeight + gap, -gap) > high;
        if (over.length) {
          const room = high - gap - Math.max(...items.map((item) => item.offsetHeight));
          over = fits(room);
          tall = kept.reduce((sum, item) => sum + item.offsetHeight + gap, -gap) > room;
        }
      } else {
        const widths = rest.map((item) => item.offsetWidth);
        let used = kept.reduce((sum, item) => sum + item.offsetWidth + gap, 0), shown = rest.length;
        if (widths.reduce((sum, w) => sum + w, used + gap * (rest.length - 1)) > wide) {
          for (shown = 0; shown < rest.length && used + widths[shown]! + chip <= wide; shown++) used += widths[shown]! + gap;
        }
        over = rest.slice(shown);
      }
      for (const item of over) item.setAttribute('data-over', '');
      // The chip then stands above the column's room, where a small tapped card has its fight's keywords: they start after it.
      row.toggleAttribute('data-tall', tall);
      // What always shows passes the column's room by itself.
      row.toggleAttribute('data-high', tops);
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
  return folded;
}

/** Card corner marks, badges (aim, stack count, counters, marks, effects,
 * attachments, fold chip) and power/toughness pill. */
export function PlayCardOverlays({ card, size, ids, attacks, spent, edge, showText, coveredCount, tuckedCount, counterButton, counting, editCounters, cardRef }: {
  card: PlayCard;
  size: PlayCardSize;
  ids: readonly string[];
  attacks?: readonly PlayAttackCount[] | undefined;
  spent: number;
  edge: boolean;
  showText: boolean;
  coveredCount: number;
  tuckedCount: number;
  counterButton: boolean;
  counting: boolean;
  editCounters: () => void;
  cardRef: RefObject<HTMLDivElement | null>;
}) {
  const play = usePlay();
  // A text face has no halves to dim: each locked door is a mark instead.
  const doorMarks = showText ? lockedDoors(card).map((door): PlayBadge => ({ key: `door:${door.name}`, short: door.name, icon: 'lock', label: `${door.name}, locked` })) : [];
  // A text face and a split's edge hold the fight's keywords among their badges, an art face along its top (PlayFights).
  const fights = showText || edge ? (card.fights ?? []).map((name): PlayBadge => ({ key: `fight:${name}`, short: name, label: name })) : [];
  // Effect marks for every card in the stack, each effect once.
  const effects = play.marks ? [...new Set(ids.flatMap(play.marks.card))] : [];
  const counters = card.counters ?? [], marks = [...fights, ...play.settings.cardMarks === false ? [] : [...(card.marks ?? []).filter((m) => !effects.some((e) => e.id === m.effect)), ...usedMarks(card.limited)], ...doorMarks];
  const mark = (badge: PlayBadge) => <PlayBadgeView key={badge.key} badge={badge} className={styles.mark} />;
  const stats = card.liveStats ?? card.manualStats;
  // Standing art keeps its lower-left corner free for it; elsewhere it is one of the marks, and folds with them.
  const off = !!card.off && play.settings.cardMarks !== false && size !== 'tucked', offInRow = off && (showText || edge || !!card.tapped);
  const attack = card.attack;
  // The player it is attached to wears the attack's place when it attacks no one.
  const enchanting = attack ? null : card.enchanting;
  const aim = attacks && attacks.length > 1
    ? <span className={styles.attack} data-aim="" data-split={attacks.length === attacks[0]!.attack.rivals ? undefined : ''} title={attacks.map(attackWords).join(', ')}>
      <span aria-hidden="true"><SplitAim attacks={attacks} /></span>
    </span>
    : attack ? <span className={styles.attack} data-aim="" title={attack.number ? `${attack.label} (${attack.number})` : attack.label}><span aria-hidden="true"><Aim attack={attack} /></span></span>
      : enchanting ? <span className={styles.attack} data-aim="" data-attached="" title={enchanting.label}>
        <PlayIcon name="link" /><span aria-hidden="true">{enchanting.short}</span>
      </span> : null;
  // A text-only face holds its badges in one row in its foot, an art face in
  // a column under its top, and a split's tapped part in a column on its edge:
  // the ones that do not fit, from the end, fold into a "⋯N" chip that opens
  // the preview, so marks (such as tax) give way before counters, and those before the decision's own, which an art face's column keeps. The seat it attacks (or the player it is attached to) folds only as a split aim too wide for the badges.
  const badgesRef = useRef<HTMLDivElement>(null);
  // The sizes whose badges sit beside the card (not in it, not hidden).
  const beside = size !== 'mini' && size !== 'hand' && size !== 'row' && size !== 'tucked';
  const oneRow = showText && beside, column = !showText && beside || edge;
  const folds = oneRow || column;
  const badgeKey = [aim ? `${attack?.short}|${enchanting?.short}|${attacks?.map((a) => `${a.attack.short}${a.count}`).join()}` : '', coveredCount, tuckedCount, ids.length, spent,
    marks.map((m) => `${m.key}:${m.value}`).join(), effects.map((e) => e.id).join(), counterButton, counters.map((c) => `${c.key}:${c.value}`).join(), offInRow].join('/');
  const folded = useCardBadgesFit(badgesRef, folds, column, edge, badgeKey, stats);
  // On a split's edge the power/toughness is the column's first badge, folding like the rest.
  const statsPill = stats && <span className={styles.stats} data-play-stats="" title={card.manualStats ? 'Power/toughness set on the table' : 'Current power/toughness'}>{stats}</span>;
  return <>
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
    {((edge && stats) || coveredCount > 0 || aim || tuckedCount > 0 || ids.length > 1 || marks.length > 0 || effects.length > 0 || counters.length > 0 || offInRow) && <div className={styles.badges} data-play-badges="" data-above={stats && !edge ? '' : undefined} ref={badgesRef}>
      {edge && statsPill}
      {coveredCount > 0 && <span className={styles.chain} data-merged="" title={`${coveredCount + 1} cards merged`} aria-hidden="true">
        <PlayIcon name="layers" />{coveredCount + 1}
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
      {offInRow && <PlayOffMark />}
      {marks.filter((m) => !m.choice).map(mark)}
      {effects.length > 0 && <PlayEffectMarks effects={effects} place="card"
        onTip={(group, element) => play.tip(group ? { cards: ids, group } : null, element)} />}
      {tuckedCount > 0 && <span className={styles.chain} title={`${tuckedCount} attached`} aria-hidden="true">
        <PlayIcon name="link" />{tuckedCount}
      </span>}
      {folds && folded > 0 && <button type="button" className={`${styles.mark} ${styles.fold}`} data-fold="" tabIndex={-1}
        aria-label={`${folded} more on ${card.face.name}`} title={`${folded} more`}
        onClick={(e) => { e.stopPropagation(); if (cardRef.current) play.inspect(card, cardRef.current); }}>
        <PlayIcon name="more" />{folded}
      </button>}
    </div>}
    {!edge && statsPill}
    {off && !offInRow && <PlayOffMark />}
  </>;
}
