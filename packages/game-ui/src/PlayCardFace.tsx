import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayCard, PlayFace } from './play-model.ts';
import { PlayColorIndicator, PlayManaText } from './PlayMana.tsx';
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
export function PlayFaceView({ face, textOnly = false, className, priority = 'auto', textFirst, onFail, onText }: {
  face: PlayFace; textOnly?: boolean; className?: string | undefined; priority?: ArtPriority; onFail?: ((src: string) => void) | undefined;
  /** The text shows from the first paint until the art is there, for a card too brief to wait blank. */
  textFirst?: boolean | undefined;
  onText?: ((text: boolean) => void) | undefined;
}) {
  const { renderText } = usePlay();
  const text = <span className={styles.text} data-face-text="">{renderText ? renderText(face) : <DefaultText face={face} />}</span>;
  const cls = `${styles.face} ${className ?? ''}`;
  // Over art, the indicator sits where the print has one, at the type line.
  return !textOnly && face.image ? <ArtFace key={face.image} src={face.image} fallback={face.fallbackImage} className={cls} priority={priority} textFirst={textFirst} onFail={onFail} onText={onText}>{text}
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

function ArtFace({ src, fallback, className, children, priority, textFirst, onFail, onText }: { src: string; fallback?: string | null | undefined; className: string; children: ReactNode; priority: ArtPriority; textFirst?: boolean | undefined; onFail?: ((src: string) => void) | undefined; onText?: ((text: boolean) => void) | undefined }) {
  const [phase, setPhase] = useState<ArtPhase>(textFirst ? 'text' : 'wait');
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
  // Keep loading the chosen printing over the ordinary one in the same slot.
  const [backup, setBackup] = useState<'ready' | 'failed'>();
  const waiting = phase === 'text' || phase === 'failed';
  const showBackup = waiting && fallback && backup !== 'failed';
  const showingText = waiting && !(showBackup && backup === 'ready');
  useEffect(() => { if (phase === 'failed' && !showBackup) onFail?.(src); }, [phase, showBackup, src, onFail]);
  useEffect(() => onText?.(showingText), [showingText, onText]);
  function loaded() {
    // Decoded before shown, so the art never paints as a blank frame; art
    // that cannot decode falls back to the text.
    img.current?.decode().then(
      () => setPhase('art'),
      () => setPhase('failed'));
  }
  return <span className={className} data-art={showBackup && backup === 'ready' ? 'fallback' : phase}>
    {children}
    {showBackup && <img className={styles.image} data-fallback="" src={fallback} alt="" draggable={false} referrerPolicy="no-referrer"
      loading={priority === 'low' ? 'lazy' : 'eager'} onLoad={() => setBackup('ready')} onError={() => setBackup('failed')} />}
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
