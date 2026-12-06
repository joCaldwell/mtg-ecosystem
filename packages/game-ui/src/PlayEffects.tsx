import type { CSSProperties } from 'react';
import { groupEffects, markGroups, type PlayEffect } from './play-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayEffects.module.css';

/** A source's art, cropped from its card image to the art box. Without an
 * image it is a blank tile, never stand-in art. */
export function PlayEffectArt({ image, className }: { image?: string | null | undefined; className?: string | undefined }) {
  return <span className={className ? `${styles.art} ${className}` : styles.art} aria-hidden="true">
    {image && <img src={image} alt="" loading="lazy" decoding="async" draggable={false} />}
  </span>;
}

/** The subline: the source, then what the effect applies to. */
export function effectSubline(effect: PlayEffect): string {
  return effect.affects ? `${effect.source.name} → ${effect.affects}` : effect.source.name;
}

/** The ongoing effects, grouped by when they end. Pointing at or focusing a
 * row reports it (the host lights it on the table); pressing it reports it
 * to show its board. */
export function PlayEffects({ effects, active, onHover, onShow }: {
  effects: readonly PlayEffect[];
  /** The row the table lights. */
  active?: string | null | undefined;
  onHover?: ((effect: PlayEffect | null) => void) | undefined;
  onShow?: ((effect: PlayEffect) => void) | undefined;
}) {
  if (effects.length === 0) return <p className={styles.empty}>None</p>;
  return <div className={styles.list} onPointerLeave={() => onHover?.(null)}>
    {groupEffects(effects).map((group) => <section key={group.label} className={styles.group} aria-label={group.label}>
      <h3 className={styles.heading}>{group.label}</h3>
      <ul className={styles.rows}>
        {group.effects.map((effect) => <li key={effect.id}>
          <button type="button" className={styles.row} data-active={active === effect.id || undefined} data-effect-id={effect.id}
            onPointerEnter={() => onHover?.(effect)} onFocus={() => onHover?.(effect)} onBlur={() => onHover?.(null)}
            onClick={() => onShow?.(effect)}>
            <PlayEffectArt image={effect.source.image} />
            <span className={styles.body}>
              <span className={styles.text}>{effect.text}{effect.pending && <span className={styles.pending}>Pending</span>}</span>
              <span className={styles.sub}>{effectSubline(effect)}</span>
            </span>
          </button>
        </li>)}
      </ul>
    </section>)}
  </div>;
}

/** A card's effects, for its preview: art, text, then source and duration. */
export function PlayEffectLines({ effects, className }: { effects: readonly PlayEffect[]; className?: string | undefined }) {
  return <ul className={className ? `${styles.lines} ${className}` : styles.lines} aria-label="Effects">
    {effects.map((effect) => <li key={effect.id} className={styles.line}>
      <PlayEffectArt image={effect.source.image} />
      <span className={styles.body}>
        <span className={styles.text}>{effect.text}{effect.pending && <span className={styles.pending}>Pending</span>}</span>
        <span className={styles.sub}>{effect.source.name} · {effect.duration}</span>
      </span>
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

/** A table-wide effect in the band over the board: its glyph, text and when it ends. */
export function PlayEffectRule({ effect, onTip }: { effect: PlayEffect; onTip: Tip }) {
  const mark = effect.mark ?? { icon: 'more', tone: 'neutral' };
  return <span className={styles.rule} data-tone={mark.tone} data-effect-mark={effect.id} tabIndex={0}
    onPointerEnter={(e) => onTip(effect.id, e.currentTarget)} onPointerLeave={() => onTip(null)}
    onFocus={(e) => onTip(effect.id, e.currentTarget)} onBlur={() => onTip(null)}>
    <PlayIcon name={mark.icon} />{effect.text}<span className={styles.ruleEnds}>· {effect.duration}</span>
  </span>;
}

/** The tip for a pointed-at mark: each source's art and name over its
 * effects' lines, then when they end. */
export function PlayEffectTip({ effects, style }: { effects: readonly PlayEffect[]; style?: CSSProperties | undefined }) {
  const groups = new Map<string, PlayEffect[]>();
  for (const effect of effects) {
    const key = `${effect.source.id ?? effect.source.name}\u0000${effect.duration}`;
    groups.set(key, [...groups.get(key) ?? [], effect]);
  }
  return <div className={styles.tip} role="tooltip" style={style}>
    {[...groups.entries()].map(([key, [first, ...rest]]) => first && <section key={key} className={styles.tipGroup}>
      <header className={styles.tipHead}><PlayEffectArt image={first.source.image} />{first.source.name}</header>
      <ul className={styles.tipLines}>{[first, ...rest].map((effect) => <li key={effect.id}>
        {effect.text}{effect.pending && <span className={styles.pending}>Pending</span>}
      </li>)}</ul>
      <p className={styles.tipEnds}>{capital(first.duration)}</p>
    </section>)}
  </div>;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
