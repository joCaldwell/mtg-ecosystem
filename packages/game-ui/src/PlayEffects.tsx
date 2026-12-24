import { useMemo, useState, type CSSProperties } from 'react';
import { groupEffects, markGroups, type PlayEffect } from './play-effect-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayArrow } from './PlayArrow.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { usePlay } from './play-context.ts';
import { PlayImg, PlayPanel, PlayReference, PlayPanelFeed, PlayPanelGroup, PlayPanelWords, panelNames, seatTone } from './PlayPanel.tsx';
import styles from './PlayEffects.module.css';

/** A source's full print, including its credit. Without an image, or once
 * the image is refused, it is empty, never stand-in art. */
export function PlayEffectArt({ image, name, className, style, onError }: { style?: CSSProperties | undefined; image?: string | null | undefined; className?: string | undefined; onError?: (() => void) | undefined;
  /** The text face under the image: its initial shows until the image loads, or when there is none. */
  name?: string | undefined }) {
  return <span className={className ? `${styles.art} ${className}` : styles.art} style={style} aria-hidden="true">
    {name && <span className={styles.artName}>{name.slice(0, 1)}</span>}
    <PlayImg src={image} alt="" loading="lazy" decoding="async" draggable={false} onError={onError} />
  </span>;
}

/** The subline: the source, then what the effect applies to. */
export function effectSubline(effect: PlayEffect): string {
  return effect.affects ? `${effect.source.name} → ${effect.affects}` : effect.source.name;
}

/** The ongoing effects on the table's side panel, grouped by when they end,
 * each group folding under its count. An effect is one line: another
 * player's in their colour first, what it does,
 * its source as a chip, then what it applies to, players in their seat's
 * colour. Pointing at or focusing a line reports it (the host lights it on
 * the table); pressing it reports it to show its board. Alike effects, such
 * as one spell cast three times on one card, share a line with their count;
 * it reports them joined, so the table lights every source and target. A
 * host that keeps effects by hand passes `onRemove`, and each line gets its
 * own end control, which ends one of a line's effects. */
export function PlayEffects({ effects, active, seats, onHover, onShow, onRemove }: {
  effects: readonly PlayEffect[];
  /** The line the table lights. */
  active?: string | null | undefined;
  /** Other players, for their names' colours. */
  seats?: readonly { readonly name: string; readonly tone?: number | undefined }[] | undefined;
  onHover?: ((effect: PlayEffect | null) => void) | undefined;
  onShow?: ((effect: PlayEffect) => void) | undefined;
  onRemove?: ((effect: PlayEffect) => void) | undefined;
}) {
  const { cards } = usePlay();
  const [folded, setFolded] = useState<Record<string, boolean>>({});
  const tones = (seats ?? []).map((seat) => `${seat.name}\u0000${seat.tone ?? 1}`).join('\n');
  const names = useMemo(() => panelNames((seats ?? []).map((seat) => [seat.name, seat.tone ?? 1] as const)), [tones]);
  // With none the open panel says so; a bare box reads as broken.
  if (effects.length === 0) return <p className={styles.empty}>No ongoing effects</p>;
  return <PlayPanel>
    <PlayPanelFeed label="Effects" onPointerLeave={() => onHover?.(null)}>
      {groupEffects(effects).map((group) => {
        const open = !folded[group.label];
        return <PlayPanelGroup key={group.label} aria-label={group.label} label={group.label} open={open}
          onToggle={() => setFolded((f) => ({ ...f, [group.label]: open }))}>
          <ol className={styles.list}>{alike(group.effects, panelLine).map(({ key, effect, count, all }) => {
            const source = effect.source;
            const current = source.id ? cards.get(source.id) : undefined;
            const preview = current?.face.name === source.name ? current : source.image
              ? { id: `effect:${effect.id}`, face: { name: source.name, image: source.image } } : null;
            const target = effect.cards?.length === 1 ? cards.get(effect.cards[0]!) : undefined;
            const by = effect.by ?? 'You';
            return <li key={key} className={onRemove ? styles.removable : undefined}>
              <button type="button" className={styles.effect} data-active={all.some((one) => one.id === active) || undefined} data-effect-id={effect.id}
                onPointerEnter={() => onHover?.(joined(all))} onFocus={() => onHover?.(joined(all))} onBlur={() => onHover?.(null)}
                onClick={() => onShow?.(joined(all))}>
                <span className={styles.source}>
                  {source.name === by && !preview ? <PlayPanelWords text={source.name} names={names} />
                    : <PlayReference card={preview}>{source.name}</PlayReference>}
                  {source.name !== by && <span className={styles.by} style={seatTone(names?.seats.get(by) ?? 0)}>{by}</span>}
                </span>{' '}
                <span className={styles.description}>
                  <PlayManaText text={effect.text} />{count > 1 && ` ×${count}`}{effect.pending && <span className={styles.pending}>Pending</span>}
                  {effect.affects && <>{' '}<span className={styles.affects}><PlayArrow />{' '}{target && target.face.name === effect.affects
                    ? <PlayReference card={target}>{effect.affects}</PlayReference>
                    : <PlayPanelWords text={effect.affects} names={names} />}</span></>}
                </span>
                {effect.unmet && <span className={styles.unmet}>{effect.unmet}</span>}
              </button>
              {onRemove && <button type="button" className={styles.remove} aria-label={`End ${effect.text}`} title="End"
                onClick={() => { onHover?.(null); onRemove(effect); }}><PlayIcon name="close" /></button>}
            </li>;
          })}</ol>
        </PlayPanelGroup>;
      })}
    </PlayPanelFeed>
  </PlayPanel>;
}

/** What the effect gives that the first of these cards to miss it does not have now. */
function Unmet({ effect, cards }: { effect: PlayEffect; cards: readonly string[] }) {
  const text = cards.map((card) => effect.unmetOn?.[card]).find(Boolean);
  return text ? <span className={styles.unmet}><PlayManaText text={text} /></span> : null;
}

/** Effects that share a source and a duration, in order: each group is told once. */
function bySource(effects: readonly PlayEffect[]): readonly (readonly [PlayEffect, ...PlayEffect[]])[] {
  const groups = new Map<string, [PlayEffect, ...PlayEffect[]]>();
  for (const effect of effects) {
    const key = `${effect.source.id ?? effect.source.name}\u0000${effect.duration}`, group = groups.get(key);
    if (group) group.push(effect); else groups.set(key, [effect]);
  }
  return [...groups.values()];
}

/** A card's effects, for its preview: each source's art over its effects'
 * lines, what the card lacks of them now, then the source and duration. One
 * it holds on something else names that. */
export function PlayEffectLines({ effects, card, className }: { effects: readonly PlayEffect[]; card: string; className?: string | undefined }) {
  const held = (effect: PlayEffect) => !effect.cards?.includes(card) && effect.affects || '';
  return <ul className={className ? `${styles.lines} ${className}` : styles.lines} aria-label="Effects">
    {bySource(effects).map((group) => <li key={group[0].id} className={styles.line}>
      <PlayEffectArt image={group[0].source.image} />
      <span className={styles.body}>
        {alike(group, held).map(({ effect, count }) => <span key={effect.id} className={styles.text}>
          <PlayManaText text={effect.text} />{held(effect) && <>{' '}<PlayArrow />{' '}{held(effect)}</>}{count > 1 && ` ×${count}`}{effect.pending && <span className={styles.pending}>Pending</span>}
        </span>)}
        {alike(group).map(({ effect }) => <Unmet key={effect.id} effect={effect} cards={[card]} />)}
      </span>
      <span className={styles.sub}>{group[0].source.name}, {group[0].duration}</span>
    </li>)}
  </ul>;
}

/** Shows the tip for a mark group (by key), or hides it with null. */
type Tip = (group: string | null, element?: HTMLElement | null) => void;

/** The marks for the effects on one card or player: one pill per glyph and
 * tone, counted when several effects share it. Pointing at or focusing a
 * pill shows the table's tip; the card's preview lists the same effects. */
export function PlayEffectMarks({ effects, place, onTip }: { effects: readonly PlayEffect[]; place: 'card' | 'seat'; onTip: Tip }) {
  return <>{markGroups(effects).map((group) => <span key={group.key} className={styles.mark} data-place={place} data-tone={group.mark.tone}
    data-effect-mark={group.effects.map((effect) => effect.id).join(' ')} tabIndex={0}
    role="img" aria-label={`Effects: ${group.effects.map((effect) => effect.text).join('; ')}`}
    onPointerEnter={(e) => onTip(group.key, e.currentTarget)} onPointerLeave={() => onTip(null)}
    onFocus={(e) => onTip(group.key, e.currentTarget)} onBlur={() => onTip(null)}>
    <PlayIcon name={group.mark.icon} />
    {group.effects.length > 1 && <span className={styles.markCount} aria-hidden="true">{group.effects.length}</span>}
  </span>)}</>;
}

/** The tip for a pointed-at mark: each source's art and name over its
 * effects' lines, then when they end. */
export function PlayEffectTip({ effects, cards, style }: { effects: readonly PlayEffect[]; cards: readonly string[]; style?: CSSProperties | undefined }) {
  return <div className={styles.tip} role="tooltip" style={style}>
    {bySource(effects).map((group) => <section key={group[0].id} className={styles.tipGroup}>
      <header className={styles.tipHead}><PlayEffectArt image={group[0].source.image} />{group[0].source.name}</header>
      <ul className={styles.tipLines}>{alike(group).map(({ effect, count }) => <li key={effect.id}>
        <PlayManaText text={effect.text} />{count > 1 && ` ×${count}`}{effect.pending && <span className={styles.pending}>Pending</span>}
        <Unmet effect={effect} cards={cards} />
      </li>)}</ul>
      <p className={styles.tipEnds}>{capital(group[0].duration)}</p>
    </section>)}
  </div>;
}

/** A source's effects that read alike (the same words, both pending or
 * not, and the same `more`), such as one trigger resolved three times: one
 * line with its count. */
function alike(group: readonly PlayEffect[], more: (effect: PlayEffect) => string = () => ''): { key: string; effect: PlayEffect; count: number; all: PlayEffect[] }[] {
  const lines = new Map<string, { key: string; effect: PlayEffect; count: number; all: PlayEffect[] }>();
  for (const effect of group) {
    const key = alikeKey(effect, more), line = lines.get(key);
    if (line) { line.count += 1; line.all.push(effect); } else lines.set(key, { key, effect, count: 1, all: [effect] });
  }
  return [...lines.values()];
}
const alikeKey = (effect: PlayEffect, more: (effect: PlayEffect) => string) => `${effect.text}\u0000${effect.pending ? 1 : 0}\u0000${more(effect)}`;

/** The rest of what a side panel line shows: alike there means the same whole line. */
const panelLine = (effect: PlayEffect) => [effect.by, effect.source.id ?? effect.source.name, effect.affects, effect.unmet].join('\u0000');

/** The side panel line holding effect `id`, as it is now, its alike effects
 * joined: what the table lights while that line is pointed at. Null once
 * the effect has gone. */
export function effectLine(effects: readonly PlayEffect[], id: string): PlayEffect | null {
  const one = effects.find((effect) => effect.id === id);
  if (!one) return null;
  const key = alikeKey(one, panelLine);
  return joined(effects.filter((effect) => effect.ends === one.ends && effect.endsLabel === one.endsLabel && alikeKey(effect, panelLine) === key));
}

/** A line's effects as one, applying to all their cards and players. */
function joined(all: readonly PlayEffect[]): PlayEffect {
  const [first] = all;
  if (all.length === 1) return first!;
  return { ...first!, cards: [...new Set(all.flatMap((effect) => effect.cards ?? []))], seats: [...new Set(all.flatMap((effect) => effect.seats ?? []))],
    table: all.some((effect) => effect.table) };
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
