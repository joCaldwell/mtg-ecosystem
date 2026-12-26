import { useLayoutEffect } from 'react';
import { usePlay } from './play-context.ts';
import { linkGroups, type PlayLink } from './play-model.ts';
import { PlayFaceView } from './PlayCardFace.tsx';
import { TableSleeve } from './TableLook.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import styles from './PlayPreview.module.css';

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
