import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drag.tsx';
import { readOnlyAdapter, type PlayCandidate, type PlayMenuItem } from './play-adapter.ts';
import { attachedWords, type PlayAttached } from './play-effect-model.ts';
import { candidateCount, pileCandidates } from './play-groups.ts';
import { amountIsZero, commanderShort, type PlayBadge, type PlaySeat } from './play-model.ts';
import { PlayArrowText } from './PlayArrow.tsx';
import { PlayAttachedMark, PlayAttachedRows } from './PlayAttached.tsx';
import { float } from './FloatPanel.tsx';
import { candidateWords, PlayBadgeView, PlayPrice } from './PlayCardBadges.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { FIT, seatForm } from './play-fit.ts';
import { PlayEffectMarks } from './PlayEffects.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayManaChips, poolHeld, poolWords } from './PlayMana.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import { PlaySeatTags, type PlaySeatTag } from './PlaySeatTags.tsx';
import { focusBoardChoice } from './PlayTableZones.tsx';
import styles from './PlaySeat.module.css';

/** Poison from here on is close to the ten that lose the game (CR 704.5c). */
const POISON_NEAR = 7;

/** A seat candidate's word on its chip: the host's, or "Choose" where that is cut. */
const PLAIN = 'Choose';
/** Whether a bubble can hang from its seat out of the top layer. */
const ANCHORED = typeof CSS !== 'undefined' && CSS.supports?.('position-area: block-end') && typeof HTMLElement !== 'undefined' && Object.hasOwn(HTMLElement.prototype, 'popover');
const raise = (bubble: HTMLElement | null) => { if (bubble?.popover) bubble.togglePopover(true); };
const seatWord = (candidate: PlayCandidate) => candidate.short ?? candidate.label;

/** Whether the band's seats all say PLAIN: one seat with no room for its own
 * word (its name at its narrowest) changes every seat, so they read alike.
 * `layoutKey` changes with the words and the seats' widths, never with a pick. */
export function usePlainSeats(band: RefObject<HTMLElement | null>, layoutKey: string): boolean {
  const [plain, setPlain] = useState(false);
  useLayoutEffect(() => {
    const seats = band.current;
    if (!seats) return;
    const measure = () => setPlain(Array.from(seats.querySelectorAll<HTMLElement>('[data-play-word]')).some((button) => {
      const line = button.parentElement!, gap = parseFloat(getComputedStyle(line).columnGap) || 0;
      const others = Array.from(line.children).filter((el) => el !== button && !['absolute', 'none'].some((off) => [getComputedStyle(el).position, getComputedStyle(el).display].includes(off)));
      const taken = others.reduce((sum, el) => sum + gap + (el.matches('[data-play-name]') ? parseFloat(getComputedStyle(el).minInlineSize) || 0 : el.getBoundingClientRect().width), 0);
      const width = (text: string) => {
        const probe = button.cloneNode() as HTMLElement;
        probe.textContent = text;
        probe.append(...Array.from(button.querySelectorAll('[data-play-price]'), (price) => price.cloneNode(true)));
        line.append(probe);
        const taken = probe.getBoundingClientRect().width;
        probe.remove();
        return taken;
      };
      const word = width(button.dataset['playWord']!);
      // The cell's width: the line itself may shrink to the word it shows now.
      return word > line.parentElement!.clientWidth - taken && width(PLAIN) < word;
    }));
    measure();
    void seats.ownerDocument.fonts?.ready.then(measure);
  }, [band, layoutKey]);
  return plain;
}

/** A player's chip in the band: life first, between its −/+ steps; then
 * the name over counters,
 * commander damage and designations, and the seat's menu. The whole seat is
 * a drop target, `{ zone: seat.id }`, taking a dragged stack whole; what a
 * drop means (an attack) is the host's. A seat that left the game is a
 * narrower faded chip that opens its final totals. With `onShow`, the chip
 * shows the seat's board at full size, and only that chip carries a line of
 * the seat's colour; the player whose turn it is reads amber (`aria-current`),
 * independently of which board shows. While it is not shown, the host's candidates on it are counted on
 * the chip, but not those only optional. `self` is the viewer's own chip: counters and designations step
 * and toggle in place. */
export function PlaySeatView({ seat, onDragSeat, visible = false, width, cells, plain = false, lit = false, self = false, attached = [], shown: showing = false, onShow, readOnly = false, handle = self ? undefined : seat.id }: {
  seat: PlaySeat;
  /** The viewer's own chip. */
  self?: boolean;
  /** The cards attached to this player. */
  attached?: readonly PlayAttached[];
  /** The seat handle its edits name; undefined edits the viewer's own side.
   * By default the seat's id, or none for the viewer's chip. */
  handle?: string | undefined;
  /** This seat's board is the one shown at full size. */
  shown?: boolean;
  /** The battlefield is on a mat, but its piles are not on the rail. */
  visible?: boolean;
  onDragSeat?: ((id: string | null) => void) | undefined;
  onShow?: (() => void) | undefined;
  /** The viewer may not act for this seat: its cards and totals only show. */
  readOnly?: boolean;
  /** The seat's fitted width, its share of its row. */
  width?: number | undefined;
  /** The band holds compact cells (FitResult.seatCells): see seatForm. */
  cells?: boolean | undefined;
  /** The seat's candidate word reads "Choose" (usePlainSeats); its title and name keep the host's. */
  plain?: boolean;
  /** A card attacking this seat is pointed at or focused. */
  lit?: boolean;
}) {
  const { adapter: host, marks: effectMarks, tip, hover } = usePlay();
  const effects = effectMarks?.seat(seat.id) ?? [];
  // Drops (attacks) are the viewer's own act; edits are the seat's.
  const drop = useDrop({ zone: seat.id }, false, true);
  const adapter = readOnly ? readOnlyAdapter(host) : host;
  const [editing, setEditing] = useState(false);
  // An edit ended by Enter or Escape hands focus back to the life total.
  const lifeButton = useRef<HTMLButtonElement>(null), refocus = useRef(false);
  useEffect(() => { if (!editing && refocus.current) { refocus.current = false; lifeButton.current?.focus(); } }, [editing]);
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; element: HTMLElement } | null>(null);
  const opened = useRef<HTMLButtonElement>(null);
  // The commander's full name shows while it fits the name's room (the free
  // space after it included), else its short name, else none (the title
  // keeps it whole): never an ellipsis. The Acting tag follows, in the
  // free space the commander leaves, or is hidden (the hairline and a
  // hidden label stay): the table waiting on one seat, then the next,
  // moves no name, mark or line.
  // For one room, text and font the choice only ever shortens, so a
  // measure that shifts with what it shows settles instead of looping.
  const nameRef = useRef<HTMLElement>(null);
  const [brief, setBrief] = useState<0 | 1 | 2>(0);
  const [tag, setTag] = useState(false);
  const [, remeasure] = useState(0);
  const settled = useRef('');
  // What a probe measured holds while the name's font does: probing on every render would lay the table out anew each time.
  const probed = useRef({ font: '', widths: new Map<string, number>() });
  const fitted = (!!seat.commander || !!seat.acting) && !seat.out;
  useEffect(() => {
    const top = nameRef.current?.parentElement;
    if (!top || !fitted) return;
    const observer = new ResizeObserver(() => remeasure((n) => n + 1));
    observer.observe(top);
    void top.ownerDocument.fonts?.ready.then(() => remeasure((n) => n + 1));
    return () => observer.disconnect();
  }, [fitted]);
  useLayoutEffect(() => {
    const name = nameRef.current, mark = name?.querySelector<HTMLElement>('[data-play-commander]');
    if (!name || !fitted) return;
    const marked = !!mark && getComputedStyle(mark).display !== 'none';
    const full = seat.commander ?? '', tiers = [full, commanderShort(full)];
    const page = name.ownerDocument;
    const font = [getComputedStyle(name).font, page.fonts?.status].join('|');
    if (font !== probed.current.font) probed.current = { font, widths: new Map() };
    const { widths } = probed.current;
    // Probes in the name's own styles measure what is not shown.
    const span = (className: string, text: string) => {
      const known = widths.get(`${className}|${text}`);
      if (known !== undefined) return known;
      const probe = page.createElement('span');
      probe.className = className;
      probe.textContent = text;
      name.append(probe);
      const taken = probe.getBoundingClientRect().width + (parseFloat(getComputedStyle(probe).marginInlineStart) || 0);
      probe.remove();
      widths.set(`${className}|${text}`, taken);
      return taken;
    };
    // The seat's name, which neither the commander nor the tag changes.
    const rest = span('', seat.name);
    const room = name.getBoundingClientRect().width + (parseFloat(getComputedStyle(name).marginInlineEnd) || 0);
    let next = brief;
    if (marked) {
      const fits = tiers.findIndex((text) => rest + span(styles.commander!, text) <= room);
      const key = [room, seat.name, full, page.fonts?.status].join('|');
      next = Math.max(fits < 0 ? 2 : fits, key === settled.current ? brief : 0) as 0 | 1 | 2;
      settled.current = key;
      if (next !== brief) setBrief(next);
    }
    const words = marked ? [...tiers, ''][next]! : '';
    const shows = !!seat.acting && form !== 'stack' && rest + (words ? span(styles.commander!, words) : 0) + span(styles.acting!, 'Acting') <= room;
    if (shows !== tag) setTag(shows);
  });
  // A compact cell drops its life steps (the total still edits on click).
  const form = seatForm(cells, width);
  const anchor = `--game-bubble-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  const tone = { ...(seat.bubble && { anchorName: anchor }), '--game-seat': `var(--game-seat-${self ? seat.tone ?? 0 : seat.tone ?? 1})`, ...(width ? { inlineSize: `${width}px`, flex: 'none' } : {}) } as CSSProperties;
  const keywords = seat.keywords ?? [];
  const keywordList = keywords.map((badge) => badge.label).join(', ');
  // In the top layer, over a stage's blur and any open menu; the name shows only where the seat itself is blurred.
  const bubble = seat.bubble && <span key={seat.bubble.id} ref={raise} popover={ANCHORED ? 'manual' : undefined} className={styles.bubble} style={{ positionAnchor: anchor } as CSSProperties}
    data-play-bubble="" aria-hidden="true"><span className={styles.who}>{seat.name}: </span>{seat.bubble.text}</span>;
  const outItems = self ? host.seatMenu?.(seat.id) ?? [] : [];
  if (seat.out) return <section className={styles.seat} style={tone} aria-label={seat.out.label} data-play-seat={seat.id} data-out="" data-form={form} data-lit={lit || undefined}>
    <button ref={opened} type="button" className={styles.final} title={seat.out.label} aria-label={`${seat.out.label}: final totals`}
      aria-haspopup="dialog" aria-expanded={panel !== null} onClick={(e) => { setMenu(null); setPanel(panel ? null : e.currentTarget); }}>
      <LifeTotal life={seat.life} low={seat.low} out><span className={styles.lifeValue}>{seat.life}</span></LifeTotal>
      <span className={styles.name}>{seat.out.short}</span>
    </button>
    {outItems.length > 0 && <button type="button" className={styles.more} aria-label={`${seat.name}: actions`}
      title="Actions" aria-haspopup="menu" aria-expanded={menu !== null}
      onClick={(e) => { if (menu) { setMenu(null); return; } setPanel(null); const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.bottom + 4); }}>
      <PlayIcon name="more" />
    </button>}
    {menu && outItems.length > 0 && <PlayMenu key={`${menu.x}:${menu.y}`} label={seat.name} items={outItems} x={menu.x} y={menu.y} returnFocus={menu.element}
      onClose={() => setMenu(null)} />}
    {bubble}
    {panel && <PlayCounterPanel title={seat.out.label} keywords={keywordList} anchor={panel} readOnly
      rows={[{ key: 'life', label: 'Life', short: 'Life', value: seat.life }, ...seat.counters, ...seat.damage]}
      onClose={() => setPanel(null)} />}
  </section>;
  // An exact string total is shown as given and never stepped.
  const setLife = typeof seat.life === 'number' ? adapter.setLife : undefined;
  const shown = [...seat.counters, ...seat.damage].filter((badge) => !amountIsZero(badge.value));
  const active = seat.designations.filter((d) => d.active);
  const attackers = seat.attackers ?? 0;
  // The host's offer, such as this player as a target; the viewer's own act.
  const candidate = host.candidate?.(seat.id) ?? null;
  // A decision's candidates on a board, or in piles, the field does not show: the chip shows it.
  const choices = onShow && !showing && !host.optional ? (visible ? 0 : candidateCount(seat.cards, host)) + pileCandidates(seat.piles, host) : 0;
  // A narrow seat gives its life steps' room to its name and choices. The
  // total still edits on click. The name may still be cut short: its title
  // holds it whole.
  const narrow = width !== undefined && width < FIT.seatNamed;
  const forecast = seat.forecast;
  const whole = seat.commander ? `${seat.name} (${seat.commander})` : narrow ? seat.name : undefined;
  const tight = width !== undefined && (narrow || (width < FIT.seatSteps && (candidate !== null || choices > 0)));
  // Beside the seat's own choice a narrow seat counts its board's below the name, so neither is cut.
  // Its row there always stands, so the name and choice hold still as the count comes and goes.
  const below = candidate !== null && narrow;
  const count = choices > 0 && <button type="button" className={styles.choices} title={`${choices} to choose on this board: show it`}
    aria-label={`${choices} to choose on ${self ? 'your' : `${seat.name}'s`} board. Show it`} onClick={showChoices}>
    <PlayIcon name="target" />{choices}
  </button>;
  const add = adapter.addToSeat && (() => adapter.addToSeat!(seat.id));
  // The seat menu (such as attacking this player) is the host's, read-only or not.
  const seatItems = host.seatMenu?.(seat.id) ?? [];
  // Where the card's surface chooses the seat, its board still shows from here.
  const showItem: PlayMenuItem[] = candidate?.surface && onShow && !showing
    ? [{ id: 'seat-show', label: self ? 'Show your board' : `Show ${seat.name}'s board`, onSelect: onShow }] : [];
  const menuItems: PlayMenuItem[] = [
    ...showItem,
    ...seatItems,
    { id: 'seat-counters', label: 'Counters and designations…', separated: seatItems.length + showItem.length > 0,
      onSelect: () => { if (opened.current) setPanel(opened.current); } },
  ];
  // A click on the card shows its board. Only a host that says so has it choose the seat instead
  // (PlayCandidate.surface); while a question is open or the seat can be chosen, a board already in view stays.
  const press = candidate?.surface ? () => host.choose?.(seat.id) : (host.deciding || candidate) && (showing || visible) ? undefined : onShow;
  // The count leaves once its board shows.
  function showChoices() {
    const table = drop.ref.current?.closest<HTMLElement>('[data-play-table]');
    onShow?.();
    requestAnimationFrame(() => focusBoardChoice(table));
  }
  function openMenu(element: HTMLElement, x: number, y: number) { setPanel(null); setMenu({ x, y, element }); }
  const step = (delta: 1 | -1) => setLife && <button type="button" className={styles.step} aria-label={`${seat.name}: ${delta < 0 ? 'lose' : 'gain'} one life`}
    onClick={() => setLife(Number(seat.life) + delta, handle)}><PlayIcon name={delta < 0 ? 'minus' : 'plus'} /></button>;
  const revealed = seat.revealed ?? [];
  const held = seat.counters.find((badge) => badge.key === 'hand')?.value;
  const revealedLabel = `${seat.name}: ${revealed.length} of ${held} in hand revealed: ${revealed.map((card) => card.face.name).join(', ')}`;
  const peek = (element: HTMLElement) => hover(revealed[0]!, element);
  // Laid over the hand count, in its box, so a reveal starting or ending
  // moves nothing on the chip. Pointing at it previews the first card; the
  // card's id keeps that preview through table updates, and a click's dropped
  // focus (TableActions) leaves it while the pointer still rests here.
  const revealedMark = revealed.length > 0 && <button type="button" className={styles.revealed} aria-label={revealedLabel} title={revealedLabel}
    data-play-revealed="" data-play-id={revealed[0]!.id} onPointerEnter={(e) => { if (e.pointerType !== 'touch') peek(e.currentTarget); }}
    onPointerLeave={() => hover(null, null)} onFocus={(e) => peek(e.currentTarget)}
    onBlur={(e) => { if (!e.currentTarget.matches(':hover')) hover(null, null); }} onClick={(e) => peek(e.currentTarget)}>
    <PlayIcon name="eye" /><span>{revealed.length}<span className={styles.revealedOf}>/{held}</span></span>
  </button>;
  // The commander follows the name, quieter: whole, short or none (see brief),
  // then the Acting tag where it fits (see tag).
  const named = <>{seat.name}{seat.commander && <span className={styles.commander} data-play-commander="">{[seat.commander, commanderShort(seat.commander), ''][brief]}</span>}
    {seat.acting && <span className={tag ? styles.acting : styles.hidden}>Acting</span>}</>;
  // A row of tags, the hand count first so nothing moves it, then who is the monarch or has the
  // initiative and what may soon end the game, whatever the seat's width, then the cards attached to
  // the player, then the rest; a compact seat's most telling ones before its counters, as fewer fit
  // (PlaySeatTags). The wide skips come after poison and crowns on every seat, so they fold first.
  const glyph = form === 'stack' ? width! < FIT.seatWords : narrow && !!forecast;
  const badgeTag = (badge: PlayBadge): PlaySeatTag => ({ key: badge.key, label: `${badge.label}: ${badge.value}`, view: () => {
    const hand = badge.key === 'hand';
    // An icon stands for its counter's name, which stays its label. The viewer's own step on hover where there is room.
    const shown = hand && glyph ? { ...badge, icon: 'hand' as const, short: '' } : badge.icon ? { ...badge, short: '' } : badge;
    const view = <PlayBadgeView badge={shown} className={styles.counter} hover={self && !form}
      onAdjust={self && !form && adapter.adjustPlayer ? (delta) => adapter.adjustPlayer!(badge.key, delta, handle) : undefined} />;
    return hand && revealed.length ? <span className={styles.revealing} data-glyph={glyph || undefined}>{view}{revealedMark}</span> : view;
  } });
  const isHand = (badge: PlayBadge) => badge.key === 'hand', isPoison = (badge: PlayBadge) => badge.key === 'poison';
  const isDeadly = (badge: PlayBadge) => isPoison(badge) ? Number(badge.value) >= POISON_NEAR : badge.tone === 'bad' && seat.damage.includes(badge);
  const isTitle = ({ key }: { key: string }) => key === 'monarch' || key === 'initiative';
  const crownTag = (d: PlaySeat['designations'][number]): PlaySeatTag => ({ key: `designation:${d.key}`, label: d.label,
    view: () => self ? <button type="button" className={styles.designation} data-play-title={isTitle(d) ? d.key : undefined} data-play-first={d.key} aria-pressed="true"
      title={d.label} aria-label={d.label} disabled={!adapter.toggleDesignation} onClick={() => adapter.toggleDesignation?.(d.key, handle)}>
      {d.icon && <PlayIcon name={d.icon} />}
    </button> : <span className={styles.designation} data-play-title={isTitle(d) ? d.key : undefined} data-play-first={d.key} title={d.label}>
      {d.icon && <PlayIcon name={d.icon} />}<span className={styles.hidden}>{d.label}</span>
    </span> });
  const titles = active.filter(isTitle).map(crownTag), crowns = active.filter((d) => !isTitle(d)).map(crownTag);
  const mana: PlaySeatTag[] = seat.pool && poolHeld(seat.pool) ? [{ key: 'pool', label: poolWords(seat.pool), view: () => <PlayManaChips pool={seat.pool} owner={seat.name} /> }] : [];
  const deadly = shown.filter(isDeadly), others = shown.filter((badge) => !isHand(badge) && !isDeadly(badge)), skips = seat.skips ?? [];
  const skipTags = skips.map((words): PlaySeatTag => ({ key: `skip:${words}`, label: words, view: () => <span className={styles.counter}><span>{words}</span></span> }));
  const tags: PlaySeatTag[] = [
    ...seat.counters.filter(isHand).map(badgeTag),
    ...(seat.note ? [{ key: 'note', label: seat.note.label, view: () => <span className={styles.played} data-away={seat.note!.away || undefined}>{seat.note!.view}</span> }] : []), ...titles, ...deadly.map(badgeTag),
    ...(attached.length ? [{ key: 'attached', label: attachedWords(attached), view: (bare: boolean) => <PlayAttachedMark name={seat.name} cards={attached} bare={bare} /> }] : []),
    ...(form ? [...crowns, ...others.filter(isPoison).map(badgeTag), ...skipTags, ...mana, ...others.filter((badge) => !isPoison(badge)).map(badgeTag)]
      : [...others.map(badgeTag), ...mana, ...crowns, ...skipTags]),
  ];
  return <section ref={drop.ref} className={styles.seat} style={tone} aria-label={seat.name} data-play-seat={seat.id} data-play-keep=""
    data-lit={lit || undefined} data-attacked={attackers > 0 || undefined} data-show={press ? '' : undefined}
    data-shown={showing || undefined} data-self={self || undefined} data-candidate={candidate ? '' : undefined} data-choices={choices > 0 || undefined} data-acting={seat.acting || undefined} data-away={seat.note?.away || undefined} data-tight={tight || undefined} data-form={form} aria-current={seat.active || undefined} {...drop.state}
    onClick={(e) => {
      // Only the chip's own surface answers: not its controls, nor a panel
      // or menu whose events bubble here through React.
      const target = e.target as HTMLElement;
      if (!e.currentTarget.contains(target) || target.closest('button, input, [role="dialog"], [role="menu"]')) return;
      press?.();
    }}
    onContextMenu={(e) => {
      e.preventDefault();
      openMenu(e.currentTarget, e.clientX, e.clientY);
    }}>
    {step(-1)}
    <LifeTotal life={seat.life} low={seat.low}>
      {editing && setLife ? <input className={styles.lifeInput} aria-label={`${seat.name} life total`} type="number" inputMode="numeric" defaultValue={seat.life}
        ref={(el) => { el?.focus(); el?.select(); }}
        onBlur={(e) => { const n = Number(e.currentTarget.value); if (Number.isInteger(n) && n !== seat.life) setLife(n, handle); setEditing(false); }}
        onKeyDown={(e) => {
          e.stopPropagation();
          // Enter's default would press the life button that takes focus back; Space would empty the field.
          if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); refocus.current = true; e.currentTarget.blur(); }
          if (e.key === 'Escape') { e.preventDefault(); refocus.current = true; e.currentTarget.value = String(seat.life); e.currentTarget.blur(); }
        }} />
        : <button ref={lifeButton} type="button" className={styles.lifeValue} aria-label={`${seat.name} life ${seat.life}. Set life`} disabled={!setLife}
          onClick={() => setEditing(true)}>{seat.life}</button>}
      {effects.length > 0 && <span className={styles.lifeMarks}><PlayEffectMarks effects={effects} place="seat"
        onTip={(group, element) => tip(group ? { seat: seat.id, group } : null, element)} /></span>}
      {/* A player's keywords are one mark in the total's corner, whatever the seat's width: it takes no
          line and no room, so one gained or lost moves nothing. It names them; a press lists them. */}
      {keywords.length > 0 && <button type="button" className={styles.keywords} title={keywordList} data-play-keywords=""
        aria-label={`${seat.name}: ${keywordList}`} aria-haspopup="dialog" aria-expanded={panel !== null}
        onClick={(e) => { setMenu(null); setPanel(panel ? null : e.currentTarget); }}>
        <PlayIcon name="shield" />{keywords.length > 1 && <span>{keywords.length}</span>}
      </button>}
    </LifeTotal>
    {step(1)}
    <div className={styles.id}>
      <div className={styles.top}>
        {onShow && !candidate?.surface ? <button ref={nameRef as RefObject<HTMLButtonElement>} type="button" className={styles.name} data-play-name="" aria-pressed={showing}
          aria-label={self ? `Show your board` : `Show ${seat.name}'s board`}
          title={[whole, seat.hint ? `Show board (${seat.hint})` : 'Show board'].filter(Boolean).join('\n')}
          draggable={!!onDragSeat} onDragStart={e => {
            e.dataTransfer.effectAllowed = 'move';
            e.dataTransfer.setData('application/x-play-seat', seat.id);
            onDragSeat?.(seat.id);
          }} onDragEnd={() => onDragSeat?.(null)}
          onClick={onShow}>{named}</button>
          : <span ref={nameRef} className={styles.name} data-play-name="" title={whole}>{named}</span>}
        {attackers > 0 && <span className={styles.hidden}>{attackers} attacking</span>}
        {candidate && <button type="button" className={styles.choose} data-play-word={seatWord(candidate)} title={candidateWords(candidate)} aria-pressed={candidate.picked ?? false}
          data-dear={candidate.dear || undefined} aria-label={`${candidateWords(candidate)}: ${seat.name}`} onClick={() => host.choose?.(seat.id)}>{plain ? PLAIN : seatWord(candidate)}{candidate.price && <PlayPrice price={candidate.price} />}</button>}
        {!below && count}
        {add && <button type="button" className={styles.add} aria-label={`Create a token for ${seat.name}`}
          title="Create a token" aria-haspopup="dialog" aria-expanded={adapter.addingTo === seat.id} data-play-add="" onClick={add}><PlayIcon name="token" /></button>}
      </div>
      {/* Always there, so the name holds still as the first tag comes and the last one goes. */}
      <div className={styles.line}>
        {tags.length > 0 && <PlaySeatTags name={seat.name} tags={tags} expanded={panel !== null}
          onMore={(element) => { setMenu(null); setPanel(panel ? null : element); }} />}
        {below && count}
      </div>
    </div>
    {forecast && <div className={styles.forecast} title={forecast.label} data-lethal={forecast.lethal || undefined}>
      <span className={styles.hidden}>{forecast.label}</span>
      <span aria-hidden="true" className={styles.total}>{forecast.lead && <span className={styles.lead} data-word={/\w/.test(forecast.lead) || undefined}><PlayArrowText text={forecast.lead} /></span>}{forecast.total}</span>
      <span aria-hidden="true" className={styles.note} data-words={forecast.note.includes(' · ') ? undefined : ''}>{forecast.note.includes(' · ') ? forecast.note : forecast.note.split(' ').map((word, i) => <span key={i}>{word}</span>)}</span>
    </div>}
    <button ref={opened} type="button" className={styles.more} aria-label={`${seat.name}: actions, counters and designations`}
      title="Actions" aria-haspopup="menu" aria-expanded={menu !== null || panel !== null}
      onClick={(e) => { if (panel || menu) { setPanel(null); setMenu(null); return; }
        const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.bottom + 4); }}>
      <PlayIcon name="more" />
    </button>
    {menu && <PlayMenu key={`${menu.x}:${menu.y}`} label={seat.name} items={menuItems} x={menu.x} y={menu.y} returnFocus={menu.element}
      onClose={() => setMenu(null)} />}
    {panel && <PlayCounterPanel title={`${seat.name}: counters`} keywords={keywordList} anchor={opened.current ?? panel} opener={panel} rows={[...seat.counters, ...seat.damage]}
      onStep={adapter.adjustPlayer && ((key, delta) => adapter.adjustPlayer!(key, delta, handle))}
      toggles={seat.designations.map((d) => ({ key: d.key, label: d.short, icon: d.icon, active: d.active }))}
      onToggle={adapter.toggleDesignation && ((key) => adapter.toggleDesignation!(key, handle))}
      onClose={() => setPanel(null)}>
      {seat.pool && poolHeld(seat.pool) && <div className={float.line}><span>Floating mana</span><PlayManaChips pool={seat.pool} owner={seat.name} /></div>}
      {skips.map((words) => <div key={words} className={float.line}>{words}</div>)}
      {attached.length > 0 && <><hr className={float.rule} /><div className={styles.attached}>{attachedWords(attached)}</div><PlayAttachedRows cards={attached} /></>}
    </PlayCounterPanel>}
    {bubble}
  </section>;
}

/** The life total in a fixed box (any total holds still): red numerals at
 * or below `low`, faded once the player is out. A string that is not
 * a whole number is shown as given. Effect marks sit around the box. */
function LifeTotal({ life, low, out = false, children }: { life: PlaySeat['life']; low: number | undefined; out?: boolean; children: ReactNode }) {
  const total = typeof life === 'number' ? life : /^-?\d+$/.test(life) ? Number(life) : NaN;
  const chars = String(life).length;
  return <span className={styles.life} data-play-life="" data-low={(!out && Number.isFinite(total) && low !== undefined && total <= low) || undefined} data-out={out || undefined}
    data-long={chars > 4 ? '5' : chars > 3 ? '4' : undefined}>
    {children}
  </span>;
}
