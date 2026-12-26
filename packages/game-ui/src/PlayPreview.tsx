import { Fragment, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import type { PlayCandidate } from './play-adapter.ts';
import { staticLabel, type PlayEffect } from './play-effect-model.ts';
import { attachmentTree } from './play-groups.ts';
import type { PlayCard } from './play-model.ts';
import { limitedState, limitedText } from './play-badges.ts';
import { PlayFaceView, useTextFace } from './PlayCardFace.tsx';
import { PlayBadgeView, PlayDoors } from './PlayCardBadges.tsx';
import { PlayLinks } from './PlayLinks.tsx';
import { PlayEffectLines } from './PlayEffects.tsx';
import { PlayArrowText } from './PlayArrow.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { FIT } from './play-fit.ts';
import { boxAt, freeSpot, meets, PREVIEW_W, roomUnder, type PreviewBox, type PreviewStage } from './preview-place.ts';
import { TableSleeve } from './TableLook.tsx';
import effectStyles from './PlayEffects.module.css';
import styles from './PlayPreview.module.css';

/** The least size, in px, a preview's rules text steps down to before the face grows taller. */
const TEXT_FLOOR = 11;
/** A text face's font is this share of its width (PlayCard .text). */
const TEXT_SHARE = .085;

/** Fits a text face's whole rules text on the preview's `card`, `width` px
 * wide: its font steps down from the card's own toward TEXT_FLOOR, then the
 * face grows taller than the print. Art faces show the print and are left be. */
function fitText(card: HTMLElement, width: number) {
  card.style.removeProperty('--game-text-w');
  card.style.removeProperty('--game-preview-h');
  delete card.dataset.grow;
  const text = card.querySelector<HTMLElement>('[data-play-rules]')?.parentElement;
  const over = () => Boolean(text && text.scrollHeight > text.clientHeight + 1);
  if (!text || !over()) return;
  const size = (font: number) => card.style.setProperty('--game-text-w', `${font / TEXT_SHARE}px`);
  let fits = Math.min(TEXT_FLOOR, width * TEXT_SHARE), cuts = width * TEXT_SHARE;
  size(fits);
  if (over()) {
    card.dataset.grow = '';
    // The live stats' room grows with the face (PlayPreview .card), so settle on a height that holds both.
    for (let step = 0; step < 3 && over(); step++) card.style.setProperty('--game-preview-h', `${text.scrollHeight}px`);
    return;
  }
  // The largest size that fits, to a few hundredths of a px.
  for (let step = 0; step < 6; step++) {
    const middle = (fits + cuts) / 2;
    size(middle);
    if (over()) cuts = middle; else fits = middle;
  }
  size(fits);
}

/** Where the preview docks inside the table, in px from its top left. */
export interface PreviewDock {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  /** The widest it may be in this window: its lines take it too when they move beside the face. */
  readonly most: number;
  /** Over the decision bar: the preview grew past the room above it. */
  readonly above?: boolean;
  /** Where the decision bar, or the hand's room, begins: covered only for want of other room. */
  readonly floor: number;
  /** The part of the table the window shows: no part of the preview leaves it. */
  readonly bounds: PreviewBox;
  /** The card previewed, kept clear where there is room. */
  readonly card: PreviewBox;
  /** On an open stage: what it keeps clear of, and whether it lies over other choices' faces. */
  readonly stage?: (PreviewStage & { readonly over: boolean }) | undefined;
}

/** On an open stage, places the lines that find no room under the face clear
 * of the choices, else over their faces, the pointed card's last; never over words. With `spare`, clear of the choices or nowhere. */
function placeClear(lines: HTMLElement, { left, top, width, most, card, stage }: PreviewDock, height: number, spare = false) {
  if (!stage) return false;
  const face = boxAt({ left, top }, width, height);
  lines.dataset.beside = '';
  for (const avoid of spare ? [[stage.group]] : [[stage.group], [card], []]) for (const wide of [most, most * .75, most / 2, PREVIEW_W / 2]) {
    lines.style.inlineSize = `${wide}px`;
    const spot = freeSpot(stage.area, [...stage.words, ...avoid, face], wide, lines.offsetHeight, { left: face.right + FIT.rowGap, top }, FIT.rowGap);
    if (!spot) continue;
    lines.style.left = `${spot.left - left}px`;
    lines.style.top = `${spot.top - top}px`;
    if (avoid[0] !== stage.group) lines.dataset.over = '';
    return true;
  }
  return false;
}

/** Places the lines that find no room under the face beside it, on the side
 * with more of the table (toward its middle): level with the face, else just
 * over or under the previewed card where they would cover it, and above the
 * dock's floor where they can be. */
function placeBeside(lines: HTMLElement, { left, top, width, most, floor, bounds, card }: PreviewDock) {
  const gap = FIT.rowGap, high = bounds.top + gap, low = bounds.bottom - gap;
  const before = left - gap - bounds.left, after = bounds.right - left - width - gap, room = Math.max(before, after);
  lines.dataset.beside = '';
  const at = (wide: number) => {
    lines.style.inlineSize = `${wide}px`;
    const tall = lines.offsetHeight, x = before >= after ? left - gap - wide : left + width + gap;
    const level = (end: number) => Math.max(high, Math.min(top, end - tall));
    const off = (y: number) => Math.abs(y + tall / 2 - top - width * .7);
    const spot = (end: number) => [level(end), ...[card.bottom + gap, card.top - gap - tall].sort((a, b) => off(a) - off(b))].find((y) =>
      y >= high && y + tall <= end && (x >= card.right || x + wide <= card.left || y >= card.bottom || y + tall <= card.top));
    const clear = spot(Math.min(floor, low)) ?? spot(low);
    lines.style.left = `${x - left}px`;
    lines.style.top = `${(clear ?? level(low)) - top}px`;
    lines.toggleAttribute('data-over', clear === undefined);
    return { clear: clear !== undefined, fits: tall <= low - high };
  };
  const narrow = Math.min(most, room), first = at(narrow);
  if (first.clear) return;
  // Wider only when that spares the card or the lines need it, else as slim as the space between the card and the face.
  const wide = Math.min(most * 2, room), between = (before >= after ? left - card.right : card.left - left - width) - 2 * gap;
  if (at(wide).clear || (between >= PREVIEW_W / 2 && between < narrow && at(between).clear)) return;
  at(first.fits ? narrow : wide);
}

/** Keep whole rows above the hand and decision bar. An open stage veils the
 * table, so there only its own words, bar and choices are kept clear. If the full list won't fit, try the existing side panel
 * before counting the remaining cards. */
function fitLinks(frame: HTMLElement, lines: HTMLElement, dock: PreviewDock) {
  const list = lines.querySelector<HTMLElement>('[data-links]');
  if (!list) return false;
  const { top, floor, bounds, stage, width } = dock;
  const end = Math.min(bounds.bottom, stage ? roomUnder({ ...stage, words: [...stage.words, stage.group] }, boxAt(dock, width, 0)) : floor);
  const rows = [...list.querySelectorAll<HTMLElement>('[data-link-row]')];
  const more = list.querySelector<HTMLElement>('[data-link-more]')!;
  const total = Number(list.dataset.links);
  const count = () => {
    more.hidden = rows.length === total;
    more.textContent = more.hidden ? '' : `+${total - rows.length} more`;
  };
  if (stage?.over) { list.hidden = true; return false; }
  list.hidden = false;
  delete list.dataset.compact;
  rows.forEach((row) => { row.hidden = false; });
  count();
  const table = frame.closest('[data-play-table]');
  const avoid = stage ? [] : [...table?.querySelectorAll('[data-play-card][data-candidate], [data-play-card][data-linked]') ?? []].map(el => el.getBoundingClientRect());
  const clear = () => {
    const box = list.getBoundingClientRect();
    return !avoid.some(card => meets(box, card));
  };
  const fits = () => top + frame.offsetHeight <= end && clear();
  if (fits()) return true;
  list.dataset.compact = '';
  if (fits()) return true;
  if (stage || !table?.querySelector('[data-play-prompt]')) {
    if (stage) {
      if (placeClear(lines, dock, frame.offsetHeight - lines.offsetHeight, true)) return true;
    } else {
      placeBeside(lines, { ...dock, bounds: { ...bounds, bottom: end } });
      if (!lines.hasAttribute('data-over') && clear()) return true;
    }
    delete lines.dataset.beside;
    delete lines.dataset.over;
    lines.removeAttribute('style');
  }
  while (rows.length > 1) {
    rows.pop()!.hidden = true;
    count();
    if (fits()) return true;
  }
  list.hidden = true;
  return false;
}

/** A large, readable view of the hovered or focused card, placed by PlayTable
 * at its fixed home. Counters and marks sit in a strip under the
 * image, then a block for each card merged under it and the attached cards' names as chips: pointing at either shows
 * that card here until the pointer leaves these lines, and `onHold` keeps the preview open meanwhile. All that is
 * under the image moves beside it when the window ends first. It is not a
 * popover, so host shortcuts keep working on the hovered card. */
export function PlayPreview({ card, covered, dock, alternate, effects, offers, uses, onHold, onMeasure }: {
  card: PlayCard;
  /** Which of its covered cards the keyboard is on. */
  covered?: number | undefined;
  dock: PreviewDock;
  /** Show the other face (Shift held). */
  alternate: boolean;
  /** The table's ongoing effects: those on the shown card, and those it holds on others, are listed. */
  effects?: readonly PlayEffect[] | undefined;
  /** What choosing the card does now, as the host words it (PlayCandidate.offers). */
  offers?: PlayCandidate['offers'];
  /** Its limited abilities choosing it can use now (PlayCandidate.uses). */
  uses?: PlayCandidate['uses'];
  onHold?: ((held: boolean) => void) | undefined;
  /** The height with everything under the face, while it shows `card` itself, before paint. */
  onMeasure?: ((height: number) => void) | undefined;
}) {
  const attached = attachmentTree(card);
  // An attached card's id, or the place of a covered one.
  const [pointed, setFocus] = useState<string | number | null>(null), focus = pointed ?? covered ?? null;
  const current = attached.find((a) => a.id === focus) ?? card;
  // A covered card changes the face alone: the lines stay its permanent's.
  const pile = card.covered ?? [], under = typeof focus === 'number' ? pile[focus] : undefined;
  const shown = (under ?? current).face;
  const face = !under && alternate && current.otherFace ? current.otherFace : shown;
  const counters = current.counters ?? [], marks = (current.marks ?? []).filter((m) => m.key !== 'cost' || current !== card || !offers?.length); // its offer names the cost
  // Several of one keyword need not repeat it: the face above says it.
  const limited = current.limited ?? [], shared = limited.length > 1 && limited.every(({ word }) => word === limited[0]!.word);
  const stats = under ? null : current.liveStats ?? current.manualStats;
  // What it holds on others while something lasts (CR 611.2b), after what is on it.
  const on = effects?.filter((effect) => effect.cards?.includes(current.id)) ?? [];
  const holds = effects?.filter((effect) => effect.ends === 'while' && effect.source.id === current.id && effect.cards?.length && !on.includes(effect)) ?? [];
  const statics = effects?.filter((effect) => effect.source.id === current.id && typeof effect.holds === 'boolean') ?? [];
  // Only rules text and a stack object's modes, X and costs (card and core text)
  // show mana as symbols; other facts can carry a player's own name.
  const rules = new Set([...current.rules ?? [], ...current.onStack?.lines ?? []]);
  // A chosen mode's fact ends with its targets, which stay text.
  const factText = (fact: string) => {
    const mode = current.onStack?.modes?.find(({ text }) => fact.startsWith(`${text} → `))?.text;
    return mode ? <><PlayManaText text={mode} /><PlayArrowText text={fact.slice(mode.length)} /></> : rules.has(fact) ? <PlayManaText text={fact} /> : fact;
  };
  // A face-down card is the real face for a viewer allowed to see it
  // (CR 708.5), otherwise its back; either way marked with the type line and
  // stats the host states for it face down (a 2/2, or a listed Forest land).
  const { faceDown: down, hiddenFace, sleeved } = under ?? current;
  const real = down ? hiddenFace : face;
  // Drawn as text (text cards, no art, or art that failed or is still being asked for), the face prints the line the image fact stands in for.
  const { textFace, onFail } = useTextFace(real?.image), [artText, setArtText] = useState(false), text = !!real && (textFace(real) || artText);
  const facts = (current.facts ?? []).filter((fact) => !(text && real === shown && fact === current.imageFact && !under));
  const frame = useRef<HTMLDivElement>(null), faceBox = useRef<HTMLDivElement>(null), lines = useRef<HTMLDivElement>(null), rows = useRef<HTMLDivElement>(null);
  // While a chip is pointed at, the shorter lines of its card keep the chips where they are.
  const [held, setHeld] = useState<string>();
  const { left, top, width, bounds, stage } = dock, place = [left, top, width, ...Object.values(bounds)].join();
  const besideAt = useRef('');
  // Fitted before the frame is measured, so the dock places its final height,
  // and measured again as the art arrives or fails and the face changes size.
  // Always measured with the lines under the face, so where they go never
  // feeds back; once beside it they stay there while the dock does.
  useLayoutEffect(() => {
    const element = frame.current, under = lines.current;
    if (faceBox.current) fitText(faceBox.current, width);
    if (!element || !under) return;
    const settle = () => {
      delete under.dataset.beside;
      delete under.dataset.over;
      under.removeAttribute('style');
      const linked = fitLinks(element, under, dock);
      const height = element.offsetHeight;
      if (focus === null) onMeasure?.(height);
      // Over other choices, the chips leave them the pointer.
      if (stage?.over) under.dataset.over = '';
      const end = stage ? roomUnder(stage, boxAt(dock, width, 0)) : bounds.bottom;
      if (linked || under.offsetHeight === 0 || (top + height <= end && besideAt.current !== place)) return;
      besideAt.current = place;
      if (!placeClear(under, dock, height - under.offsetHeight)) placeBeside(under, dock);
    };
    settle();
    const observer = new ResizeObserver(settle);
    observer.observe(element);
    observer.observe(under);
    return () => observer.disconnect();
  });
  return <div className={styles.preview} aria-hidden="true" data-play-popup="" data-above={dock.above || undefined}
    style={{ left: dock.left, top: dock.top, '--game-preview-w': `${dock.width}px` } as CSSProperties}>
    <div ref={frame} className={styles.frame}>
      <div ref={faceBox} className={styles.card} data-tapped={!under && current.tapped || undefined}>
        {real ? <PlayFaceView face={real} textOnly={!!real && textFace(real)} className={styles.face} priority="high" onFail={onFail} onText={setArtText} />
          : sleeved ? <TableSleeve /> : <span className={styles.back} />}
        {real && !under && !text && face === shown && <PlayDoors card={current} />}
        {down && <span className={styles.downMark}>Face-down{shown.typeLine && <small>{shown.typeLine}</small>}</span>}
        {stats && (down || face === shown) && <span className={styles.stats}>{stats}</span>}
      </div>
      <div ref={lines} className={styles.lines} data-play-preview-lines="" data-held={pointed !== null ? '' : undefined}
        onPointerEnter={() => { if (rows.current) setHeld(getComputedStyle(rows.current).blockSize); onHold?.(true); }} onPointerLeave={() => { setHeld(undefined); setFocus(null); onHold?.(false); }}>
        <div ref={rows} className={styles.rows} style={held ? { minBlockSize: held } : undefined}>
          {current === card && (offers?.length ?? 0) > 0 && <ul className={styles.offers} data-play-offers="">
            {offers!.map((offer, i) => <li key={i} data-quiet={offer.quiet || undefined}><PlayManaText text={offer.label} /></li>)}
          </ul>}
          {(counters.length > 0 || marks.length > 0) && <div className={styles.state}>
            {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
            {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} />)}
          </div>}
          {!current.faceDown && current.doors?.some((door) => door.locked) && <ul className={styles.facts} aria-label="Doors">
            {current.doors.filter((door) => door.locked).map((door) => <li key={door.name}>
              <PlayManaText text={`${door.name}, locked${door.cost ? ` ${door.cost}` : ''}`} />
            </li>)}
          </ul>}
          {limited.length > 0 && <ul className={styles.limited}>
            {limited.map((ability) => <li key={ability.id} data-used={ability.used || undefined} data-now={(current === card && uses?.includes(ability.id)) || undefined}>
              <span><PlayManaText text={limitedText(shared ? { ...ability, word: undefined } : ability)} /></span>
              <b>{limitedState(ability)}</b>
            </li>)}
          </ul>}
          {facts.length > 0 && <ul className={styles.facts}>
            {facts.map((fact, i) => <li key={i}>{factText(fact)}</li>)}
          </ul>}
          {!under && current.links?.length ? <PlayLinks links={current.links} room={dock.floor - dock.bounds.top} /> : null}
          {statics.length > 0 && <ul className={effectStyles.statics}>
            {statics.map((effect) => <li key={effect.id}><PlayManaText text={staticLabel(effect.text)} />{' '}
              <span className={effectStyles.holds} data-on={effect.holds || undefined}>{effect.holds ? 'on now' : 'not on now'}</span>
            </li>)}
          </ul>}
          {on.length + holds.length > 0 && <PlayEffectLines effects={[...on, ...holds]} card={current.id} className={styles.effects} />}
          {current.otherFace && !current.faceDown && <p className={styles.hint}>{alternate && !under ? `Showing ${face.name}` : `Shift: ${current.otherFace.name}`}</p>}
        </div>
        {pile.length > 0 && <ul className={styles.pile} aria-label="Merged" data-play-chips="">
          {pile.map((part, i) => <li key={i} data-active={focus === i || undefined} onPointerEnter={() => setFocus(i)}>
            {part.faceDown && !part.hiddenFace ? <span className={styles.thumb}>{part.sleeved ? <TableSleeve /> : <span className={styles.back} />}</span>
              : <span className={styles.thumb}><PlayFaceView face={{ ...(part.hiddenFace ?? part.face), text: null, typeLine: null, manaCost: null, stats: null }} /></span>}
            <span className={styles.words}>
              <b>{(part.hiddenFace ?? part.face).name}{[part.hiddenFace && 'Face-down', part.tag].filter(Boolean).map((tag) => <Fragment key={tag as string}> <small>{tag}</small></Fragment>)}</b>
              {part.rules?.map((line, at) => <span key={at}><PlayManaText text={line} /></span>)}
            </span>
          </li>)}
        </ul>}
        {attached.length > 0 && <ul className={styles.attached} aria-label="Attached" data-play-chips="">
          {attached.map((a) => <li key={a.id} className={styles.chip} data-active={focus === a.id || undefined}
            onPointerEnter={() => setFocus(a.id)}>{a.face.name}</li>)}
        </ul>}
      </div>
    </div>
  </div>;
}
