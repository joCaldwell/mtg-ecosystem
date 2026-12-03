import { useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { PLAY_DRAG_TYPE, usePlay } from './play-context.ts';
import { attachmentTree, encodeHandles, type PlayBadge, type PlayCard, type PlayFace } from './play-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayCard.module.css';

const LONG_PRESS_MS = 500;

/** One face: its image when permitted and loadable, otherwise its text. */
export function PlayFaceView({ face, textOnly = false, className }: { face: PlayFace; textOnly?: boolean; className?: string | undefined }) {
  const { renderText } = usePlay();
  return <span className={`${styles.face} ${className ?? ''}`}>
    <span className={styles.text}>{renderText ? renderText(face) : <DefaultText face={face} />}</span>
    {!textOnly && face.image && <FaceImage key={face.image} src={face.image} />}
  </span>;
}

function DefaultText({ face }: { face: PlayFace }) {
  return <>
    <span className={styles.textName}>{face.name}{face.manaCost && <span className={styles.textCost}>{face.manaCost}</span>}</span>
    {face.typeLine && <span className={styles.textType}>{face.typeLine}</span>}
    {face.text && <span className={styles.textRules}>{face.text}</span>}
    {face.stats && <span className={styles.textStats}>{face.stats}</span>}
  </>;
}

function FaceImage({ src }: { src: string }) {
  const [state, setState] = useState<'pending' | 'ready' | 'failed'>('pending');
  return state !== 'failed' && <img className={styles.image} data-ready={state === 'ready' || undefined} src={src} alt=""
    decoding="async" draggable={false} referrerPolicy="no-referrer"
    ref={(img) => { if (img?.complete && img.naturalWidth > 0 && state === 'pending') setState('ready'); }}
    onLoad={() => setState('ready')} onError={() => setState('failed')} />;
}

/** A counter or mark. `focusable` keeps its +/- steps visible and in the tab
 * order, for badges outside a card such as player counters. */
export function PlayBadgeView({ badge, onAdjust, focusable = false, className }: {
  badge: PlayBadge;
  onAdjust?: ((delta: number) => void) | undefined;
  focusable?: boolean;
  className?: string | undefined;
}) {
  const adjust = badge.adjustable && onAdjust;
  return <span className={`${styles.badge} ${className ?? ''}`} data-tone={badge.tone ?? 'neutral'} data-adjustable={adjust ? '' : undefined}
    data-persistent={focusable || undefined} data-zero={badge.value === 0 || undefined}>
    {adjust && <button type="button" className={styles.step} aria-label={`Remove one: ${badge.label}`} tabIndex={focusable ? 0 : -1}
      onClick={(e) => { e.stopPropagation(); onAdjust(-1); }}><PlayIcon name="minus" /></button>}
    <span className={styles.badgeBody} title={badge.label}>
      {badge.icon && <PlayIcon name={badge.icon} className={styles.badgeIcon} />}
      {badge.short && <span className={styles.badgeShort}>{badge.short}</span>}
      {badge.value !== undefined && <span className={styles.badgeValue}>{badge.value}</span>}
      <span className={styles.hidden}>{badge.label}</span>
    </span>
    {adjust && <button type="button" className={styles.step} aria-label={`Add one: ${badge.label}`} tabIndex={focusable ? 0 : -1}
      onClick={(e) => { e.stopPropagation(); onAdjust(1); }}><PlayIcon name="plus" /></button>}
  </span>;
}

export function cardLabel(card: PlayCard, selected: boolean, count = 1): string {
  return [
    selected ? 'Selected' : null,
    count > 1 ? `${count} × ${card.face.name}` : card.face.name,
    card.tapped ? 'tapped' : null,
    card.token ? 'token' : null,
    ...(card.counters ?? []).map((c) => `${c.value ?? ''} ${c.label}`.trim()),
    ...(card.marks ?? []).map((m) => `${m.label}${m.value !== undefined ? ` ${m.value}` : ''}`),
    card.manualStats ? `set to ${card.manualStats}` : null,
  ].filter(Boolean).join(', ');
}

export type PlayCardSize = 'field' | 'hand' | 'mini' | 'grid' | 'tucked';

/** An interactive card: gestures go to the host's adapter through PlayTable. */
export function PlayCardView({ card, zone, size = 'field', group, style, children }: {
  card: PlayCard;
  zone: string;
  size?: PlayCardSize;
  /** Every handle in this card's stack, this card last. */
  group?: readonly string[];
  style?: CSSProperties;
  children?: ReactNode;
}) {
  const play = usePlay();
  const ids = group && group.length > 1 ? group : [card.id];
  const selected = ids.some((id) => play.selected.has(id));
  const press = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout> } | null>(null);
  const suppressClick = useRef(false);
  const draggable = play.adapter.canDrag(card.id, zone);
  const showText = play.settings.textCards || !card.face.image;
  const menuIds = () => (play.selected.has(card.id) ? [...play.selected] : [card.id]);
  function openMenu(element: HTMLElement, x: number, y: number) {
    play.hover(null, null);
    play.openMenu({ id: card.id, ids: menuIds(), group: ids, zone }, x, y, element);
  }
  function click(e: MouseEvent<HTMLElement>) {
    if (suppressClick.current) { suppressClick.current = false; return; }
    if (e.ctrlKey || e.metaKey || e.shiftKey) { play.select(ids, 'toggle'); return; }
    // The host decides per zone what a click means; the setting marks which
    // gesture is primary.
    if (play.adapter.activate(card.id, zone, 'click', play.settings.activation === 'click')) return;
    play.select([card.id], 'replace');
  }
  function doubleClick(e: MouseEvent<HTMLElement>) {
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    play.adapter.activate(card.id, zone, 'double', play.settings.activation === 'double');
  }
  function keyDown(e: KeyboardEvent<HTMLElement>) {
    if (e.target !== e.currentTarget) return;
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      e.preventDefault();
      const box = e.currentTarget.getBoundingClientRect();
      openMenu(e.currentTarget, box.left + box.width / 2, box.top + box.height / 2);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (!play.adapter.activate(card.id, zone, play.settings.activation, true)) play.select([card.id], 'replace');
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
  const counters = card.counters ?? [], marks = card.marks ?? [];
  // Attachments tuck under their host on the battlefield, peeking out above
  // it; a chain (A on B on C) tucks every link so each keeps its handle.
  const tucked = size === 'field' ? attachmentTree(card) : [];
  const counterButton = size === 'field' && play.adapter.counterKinds !== undefined;
  function enter(element: HTMLElement) {
    // One card looks active at a time: pointing at a card takes focus off
    // another card, onto the table.
    const active = element.ownerDocument.activeElement;
    if (active instanceof HTMLElement && active !== element && active.hasAttribute('data-play-card'))
      element.closest<HTMLElement>('[data-play-table]')?.focus({ preventScroll: true });
    if (size === 'hand') lift(element);
    play.hover(card, element);
  }
  return <div className={styles.slot} data-size={size} data-tapped={card.tapped || undefined} data-stacked={ids.length > 1 || undefined}
    data-play-slot="" data-play-ids={encodeHandles(ids)} data-play-first={ids[0]}
    style={tucked.length ? { ...style, '--game-tucked': tucked.length } as CSSProperties : style}>
    {tucked.map((attached, index) => <PlayCardView key={attached.id} card={attached} zone={zone} size="tucked"
      style={{ '--game-tuck': tucked.length - index } as CSSProperties} />)}
    {children}
    <div className={styles.card} data-play-card="" data-play-id={card.id} data-selected={selected || undefined} data-text={showText || undefined}
      role="button" tabIndex={0} aria-label={cardLabel(card, selected, ids.length)}
      draggable={draggable}
      onClick={click} onDoubleClick={doubleClick} onKeyDown={keyDown}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); openMenu(e.currentTarget, e.clientX, e.clientY); }}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch') enter(e.currentTarget); }}
      onPointerLeave={() => play.hover(null, null)}
      onFocus={(e) => { if (size === 'hand') lift(e.currentTarget); play.hover(card, e.currentTarget); }}
      onBlur={() => play.hover(null, null)}
      onPointerDown={pointerDown} onPointerUp={() => cancelPress()} onPointerCancel={() => cancelPress()} onPointerMove={cancelPress}
      onDragStart={(e) => {
        cancelPress();
        const moving = play.selected.has(card.id) && play.selected.size > 1 ? [...play.selected] : [card.id];
        e.dataTransfer.setData(PLAY_DRAG_TYPE, JSON.stringify(moving));
        e.dataTransfer.effectAllowed = 'move';
        play.hover(null, null);
        play.setDragging(moving);
      }}
      onDragEnd={() => play.setDragging(null)}>
      <PlayFaceView face={card.face} textOnly={showText} />
      {card.faceDown && <span className={styles.back} aria-hidden="true" />}
    </div>
    {counterButton && <button type="button" className={styles.corner} aria-label={`Counters on ${card.face.name}`} aria-haspopup="dialog"
      onClick={(e) => { e.stopPropagation(); play.hover(null, null); play.openCounters(card.id, e.currentTarget); }}>
      <PlayIcon name="plus" />
    </button>}
    {/* Stack count, token, marks and counters sit together inside the card. */}
    {(ids.length > 1 || card.token || marks.length > 0 || counters.length > 0 || card.manualStats) && <div className={styles.badges}>
      {ids.length > 1 && <span className={`${styles.mark} ${styles.count}`} aria-hidden="true">×{ids.length}</span>}
      {card.token && <span className={styles.mark}>Token</span>}
      {marks.map((badge) => <PlayBadgeView key={badge.key} badge={badge} className={styles.mark} />)}
      {counters.map((badge) => <PlayBadgeView key={badge.key} badge={badge}
        onAdjust={play.adapter.adjustCounter && ((delta) => play.adapter.adjustCounter!(card.id, badge.key, delta))} />)}
      {card.manualStats && <span className={styles.stats} title="Power/toughness set on the table">{card.manualStats}</span>}
    </div>}
  </div>;
}

const LIFT = 1.6;
/** A pointed-at hand card grows in place from its bottom edge, kept inside
 * the table. */
function lift(card: HTMLElement) {
  const slot = card.parentElement, table = card.closest('[data-play-table]');
  if (!slot || !table) return;
  const s = slot.getBoundingClientRect(), t = table.getBoundingClientRect(), edge = 8;
  const scale = Math.max(1, Math.min(LIFT, (s.bottom - t.top - edge) / s.height));
  const width = s.width * scale, left = s.left + s.width / 2 - width / 2;
  const x = Math.max(t.left + edge - left, 0) + Math.min(t.right - edge - (left + width), 0);
  slot.style.setProperty('--game-lift', String(scale));
  slot.style.setProperty('--game-lift-x', `${x}px`);
}
