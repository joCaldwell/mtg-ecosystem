import styles from './PlayArrow.module.css';

/** A "→" whose middle is at half the height of the capitals and figures beside it. */
export function PlayArrow() {
  return <span className={styles.arrow}>
    <svg className={styles.drawn} viewBox="0 -100 100 100" preserveAspectRatio="xMinYMax slice" aria-hidden="true"><path d="M20 0H78M65-12Q69-3 79 0Q69 3 65 12" /></svg>
    <span className={styles.glyph}>→</span>
  </span>;
}

/** Text with each "→" drawn as `PlayArrow`; the rest stays as written. */
export function PlayArrowText({ text }: { text: string }) {
  return <>{text.split(/(→)/).map((part, i) => i % 2 ? <PlayArrow key={i} /> : part)}</>;
}
