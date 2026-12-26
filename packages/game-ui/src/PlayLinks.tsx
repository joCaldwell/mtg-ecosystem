import { useLayoutEffect, useRef } from 'react';
import { usePlay } from './play-context.ts';
import { linkGroups, type PlayLink } from './play-model.ts';
import { PlayFaceView } from './PlayCardFace.tsx';
import { TableSleeve } from './TableLook.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayPreview.module.css';

/** Shows as many of a list's rows as `fits` allows: all, all in compact form,
 * all where `beside` puts them, names alone, else fewer and how many more. One row always
 * stays; false where even that does not fit. */
export function fitLinkRows(list: HTMLElement, fits: () => boolean, beside: () => boolean = () => false) {
  const rows = [...list.querySelectorAll<HTMLElement>('[data-link-row]')];
  const more = list.querySelector<HTMLElement>('[data-link-more]')!, total = Number(list.dataset.links);
  const count = () => {
    more.hidden = rows.length === total;
    more.textContent = more.hidden ? '' : `+${total - rows.length} more`;
  };
  list.hidden = false;
  delete list.dataset.compact;
  delete list.dataset.names;
  rows.forEach((row) => { row.hidden = false; });
  count();
  if (fits()) return true;
  list.dataset.compact = '';
  if (fits() || beside()) return true;
  // The whole rule remains in Effects.
  list.dataset.names = '';
  if (fits()) return true;
  while (rows.length > 1) {
    rows.pop()!.hidden = true;
    count();
    if (fits()) return true;
  }
  return false;
}

/** The links in a panel of their own, as many as its room holds; `className` gives it that room. */
export function PlayLinksPanel({ links, className }: { links: readonly PlayLink[]; className?: string | undefined }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = box.current, list = element?.querySelector<HTMLElement>('[data-links]');
    if (!element || !list) return;
    const fit = () => {
      list.hidden = true;
      const room = element.clientHeight;
      fitLinkRows(list, () => list.offsetHeight <= room);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(element.parentElement!);
    return () => observer.disconnect();
  }, [links]);
  // The row pointed at speaks them (linkLabel).
  return <div ref={box} className={className} aria-hidden="true">
    {links.length > 0 && <PlayLinks links={links} room={600} />}
  </div>;
}

/** The light lives exactly as long as this face in the preview, including
 * a change of face while pointing at one of the attachment chips. */
export function PlayLinks({ links, room }: { links: readonly PlayLink[]; room: number }) {
  const { settings, setLinked } = usePlay();
  useLayoutEffect(() => {
    if (!setLinked) return;
    setLinked(new Set(links.map((link) => link.id)));
    return () => setLinked(null);
  }, [links, setLinked]);

  // Even compact portraits need 28px. Don't mount a whole exile pile's art.
  let left = Math.ceil(room / 28);
  return <div className={styles.links} data-links={links.length}>
    {linkGroups(links).map((group) => {
      if (left <= 0) return null;
      const first = group[0]!, { kind, place, player, owner, consequence } = first;
      const shown = group.slice(0, left);
      left -= shown.length;
      return <section key={first.id}>
        <div className={styles.linkTitle}>
          <PlayIcon name="link" />{kind}{group.length > 1 && ` · ${group.length}`}
          <span>{player && <><span style={{ color: `var(--game-seat-${player.tone})` }}>{player.name}</span> · </>}{place}{owner && <> · {owner}</>}</span>
        </div>
        {shown.map(({ id, face, faceDown }) => <div key={id} className={styles.linkRow} data-link-row="">
          {faceDown ? <span className={styles.portrait}>{player ? <span className={styles.back} /> : <TableSleeve />}</span>
            : face.image && !settings.textCards && <span className={styles.portrait}><PlayFaceView face={face} /></span>}
          <strong>{face.name}</strong>
        </div>)}
        {(consequence || first.duration) && <div className={styles.consequence}>{consequence || (first.duration && "Exiled " + first.duration + ".")}</div>}
      </section>;
    })}
    <div data-link-more="" hidden />
  </div>;
}
