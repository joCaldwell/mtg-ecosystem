import { groupEffects, type PlayEffect } from './play-model.ts';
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
