import { useId, useRef, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { usePlay } from './play-context.ts';
import { dragQuiet, LONG_PRESS_MS, useDrop } from './play-drag.tsx';
import { FIT } from './play-fit.ts';
import { attachmentTree, encodeHandles } from './play-groups.ts';
import { spokenMana, type PlayAttackCount, type PlayCard } from './play-model.ts';
import { PlayManaSymbol } from './PlayMana.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayAmount } from './PlayAmount.tsx';
import { seenFaceDown } from './play-badges.ts';
import { TableSleeve } from './TableLook.tsx';
import { PlayFaceView, useTextFace } from './PlayCardFace.tsx';
import { cardLabel, coveredName, FaceDownMark, PlayCardOverlays, PlayDoors, PlayFights, PlayHiddenName, PlayPrice } from './PlayCardBadges.tsx';
import styles from './PlayCard.module.css';

export { PlayFaceView } from './PlayCardFace.tsx';
export { FaceDownMark, PlayBadgeView } from './PlayCardBadges.tsx';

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
  // The back names a card for its own player only, whatever else the preview may show.
  const downName = card.faceDown && (peek || play.mine(card.seat)) ? card.hiddenFace?.name : undefined;
  const ids = group && group.length > 1 ? group : [card.id];
  const selected = ids.some((id) => play.selected.has(id));
  const linked = play.linked;
  const lit = play.lit ? ids.map(play.lit).find(Boolean) : undefined;
  // The host's offer for its current choice, such as a legal target. A
  // stack that does not split for it offers any copy that has one.
  const offer = (id: string) => play.adapter.candidate?.(id) ?? null;
  const offers = ids.map(offer);
  // The face spends the next copy not yet picked. Each used copy's symbol takes that copy back.
  // Copies all used: one whose mana can move. One that asks for its own cost comes first, so a click undoes that.
  const asking = offers.findIndex((o) => o?.asking), movable = offers.findIndex((o) => o?.pays && !o.quiet && !o.dark);
  const chosen = asking >= 0 ? ids[asking]! : ids.reduce((last, id, i) => offers[i] && offers[i]?.pays === undefined && !offers[i]?.picked ? id : last, ids[movable] ?? card.id);
  const candidate = offers[ids.indexOf(chosen)] ?? offers.find((o) => o && play.adapter.pile?.(card.id)) ?? null;
  // A stack with a copy picked shows it while it still offers another.
  const copyPicked = ids.length > 1 && offers.some((o) => o?.picked && !o.quiet && o.pays === undefined);
  // A split's amount, on a card alone (candidateSplit), or how many of a stack are chosen.
  const amount = play.adapter.amount?.(card.id, ids) ?? null;
  // The parts of a cost its copies pay, and those the host suggests, over the whole stack.
  // A land used before the source it will fund pays none yet, and still needs its way back out of a stack.
  const staged = offers.flatMap((o, i) => o?.pays?.length || (o?.pays === null && ids.length > 1) ? [{ ...o, id: ids[i]!, pays: o.pays }] : []);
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
  const drop = useDrop({ zone, card: card.id }, false, play.adapter.cardDrops === 'stack', size === 'field' && zone === 'battlefield' && !!play.adapter.cardDrops);
  const { textFace, onFail } = useTextFace((peek ?? card.face).image), showText = textFace(peek ?? card.face);
  const menuIds = () => (play.selected.has(card.id) ? [...play.selected] : [card.id]);
  // The host's own menu on a stack object replaces the card menu there.
  const stackMenu = zone === play.stackZone && (play.adapter.stackMenu?.has(card.id) ?? false);
  /** With `id`, the menu of that one candidate's choices, not the selection's. */
  function openMenu(element: HTMLElement, x: number, y: number, id?: string, longPress = false) {
    play.hover(null, null);
    if (stackMenu) { play.adapter.stackMenu!.open(card.id, element); return; }
    play.openMenu({ id: id ?? card.id, ids: id ? [id] : menuIds(), group: ids, zone, name: card.face.name }, x, y, element, longPress);
  }
  function click(e: MouseEvent<HTMLElement>) {
    if (suppressClick.current) { suppressClick.current = false; return; }
    if (candidate) { if (play.adapter.choose?.(chosen, ids) === 'menu') openMenu(e.currentTarget, e.clientX, e.clientY, chosen); return; }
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
      if (candidate) { if (play.adapter.choose?.(chosen, ids) === 'menu') { const box = e.currentTarget.getBoundingClientRect(); openMenu(e.currentTarget, box.left, box.top, chosen); } }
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
      openMenu(element, x, y, undefined, !!card.links?.length);
    }, LONG_PRESS_MS) };
  }
  function cancelPress(e?: PointerEvent<HTMLElement>) {
    const p = press.current;
    if (!p || (e && e.type === 'pointermove' && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 10)) return;
    clearTimeout(p.timer);
    press.current = null;
  }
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
  const point = (element: HTMLElement) => play.hover(card, element, false, undefined, attacks?.map(({ attack: { seat } }) => seat));
  function enter(element: HTMLElement) {
    missed.current = dragQuiet(element) || play.yields(element);
    if (missed.current) return;
    // One card looks active at a time: pointing at a card takes focus off
    // another card or its controls, onto the table.
    const active = element.ownerDocument.activeElement;
    const slot = active instanceof HTMLElement ? active.closest('[data-play-slot]') : null;
    if (slot && slot !== element.parentElement)
      element.closest<HTMLElement>('[data-play-table]')?.focus({ preventScroll: true });
    point(element);
  }
  const attack = card.attack, several = attacks && attacks.length > 1 ? attacks : null;
  // The player it is attached to wears the attack's place when it attacks no one.
  const enchanting = attack ? null : card.enchanting;
  // A hand card carries its badges inside it, so they turn and rise with
  // the card in a fanned hand.
  const overlays = <PlayCardOverlays card={card} size={size} ids={ids} attacks={attacks} spent={spent} edge={edge} showText={showText}
    coveredCount={covered.length} tuckedCount={tucked.length} counterButton={counterButton} counting={counting} editCounters={editCounters} cardRef={cardRef} />;
  return <div className={styles.slot} data-size={size} data-tapped={card.tapped || undefined} data-edge={edge || undefined} data-stacked={ids.length > 1 || undefined}
    data-committed={card.committed || undefined} data-face-down={card.faceDown || undefined} data-set-aside={card.setAside || undefined} data-phased-out={card.phasedOut || undefined} data-attacking={attack ? '' : undefined} data-side={card.side ? '' : undefined}
    // A stack attacking several players has no one's colour, but the viewer's where one attacks them.
    data-tone={several ? several.some(({ attack: a }) => !a.tone) ? 0 : 'mixed' : (attack ?? enchanting ?? card.side)?.tone ?? card.onStack?.tone} data-casting={card.onStack?.casting || undefined} data-lifted={lifted || undefined}
    data-play-slot="" data-play-ids={encodeHandles(ids)} data-play-first={ids[0]}
    style={tucked.length || slivers.length ? { ...style, ...(tucked.length ? { '--game-tucked': tucked.length } : {}), ...(slivers.length ? { '--game-slivers': slivers.length } : {}) } as CSSProperties : style}>
    {tucked.map((attached, index) => <PlayCardView key={attached.id} card={attached} zone={zone} size="tucked"
      style={{ '--game-tuck': tucked.length - index } as CSSProperties} />)}
    {children}
    {offerList && <span id={offersId} hidden>{offerList}</span>}
    <div className={styles.card} data-play-card="" data-play-id={card.id} data-selected={selected || undefined} data-text={showText || undefined}
      data-quiet={candidate?.quiet && !candidate.dear || undefined} data-dear={candidate?.dear || undefined} data-candidate={candidate?.picked || copyPicked ? 'picked' : candidate && !candidate.quiet && !candidate.dark ? '' : undefined} data-dark={candidate?.dark || undefined} data-asking={candidate?.asking} aria-disabled={candidate?.dark || undefined} data-suggested={suggest.length ? '' : undefined}
      data-linked={linked && ids.some((id) => linked.has(id)) || undefined}
      data-counting={counting || undefined} data-lit={lit} data-current={card.current || undefined} ref={(el) => { cardRef.current = el; drop.ref.current = el; }}
      {...drop.state}
      role="button" tabIndex={0} aria-label={cardLabel(card, selected, ids.length, attacks, candidate, spent, suggest, amount?.pile?.said, downName)}
      aria-describedby={offerList ? offersId : undefined}
      data-drag={draggable || undefined}
      onClick={click} onDoubleClick={doubleClick} onKeyDown={keyDown}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); openMenu(e.currentTarget, e.clientX, e.clientY); }}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch') enter(e.currentTarget); }}
      onPointerLeave={(e) => { missed.current = false; if (!play.yields(e.currentTarget)) play.hover(null, null); }}
      onFocus={(e) => point(e.currentTarget)}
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
      {body ?? <PlayFaceView face={peek ?? card.face} textOnly={showText} priority={size === 'hand' ? 'high' : size === 'grid' ? 'low' : 'auto'} onFail={onFail} />}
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
    {staged.length > 0 && <span className={styles.used} data-play-paid="" data-free={staged.length < ids.length || undefined}>
      {staged.map(({ id, pays, locked, label }) => {
        // More of one mana than fit side by side are its symbol and how many.
        const many = pays && pays.length > 5 && pays.every((symbol) => symbol === pays[0]);
        const mark = <>{locked && <PlayIcon name="lock" />}{pays ? (many ? pays.slice(0, 1) : pays).map((symbol, i) => <PlayManaSymbol key={i} symbol={symbol} />) : <PlayIcon name="close" />}{many && <b>×{pays.length}</b>}</>;
        // A card alone is its own way back; in a stack each copy's symbol is.
        const size = (pays?.length ?? 0) > 2 || undefined;
        return ids.length === 1 ? <span key={id} data-many={size}>{mark}</span>
          : <button type="button" key={id} data-many={size} aria-label={label} title={label} onClick={() => play.adapter.choose?.(id)}>{mark}</button>;
      })}
    </span>}
    {/* What the host suggests it for, over the top edge. */}
    {suggest.length > 0 && <span className={styles.plan} data-play-paid="">
      {offers.some(o => o?.locked && o.suggest) && <PlayIcon name="lock" />}
      {suggest.map((color, i) => <PlayManaSymbol key={i} symbol={color} />)}
    </span>}
    {candidate?.price && !edge && <PlayPrice price={candidate.price} />}
    {size === 'field' && !edge && downName && !peek && <PlayHiddenName name={downName} />}
    {size === 'field' && !edge && !showText && !!card.fights?.length && <PlayFights names={card.fights} />}
    {size !== 'hand' && size !== 'row' && overlays}
    {amount && size !== 'tucked' && <PlayAmount id={card.id} group={ids} step={amount} />}
  </div>;
}
