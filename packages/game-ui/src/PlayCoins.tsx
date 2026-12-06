import { useId, type CSSProperties } from 'react';
import { coinSummary, type CoinResult } from './coin-result.ts';
import styles from './PlayCoins.module.css';

const TOSS_MS = 900;
export function coinTossDuration(count: number) {
  return TOSS_MS + Math.max(0, count - 1) * 55;
}

function CoinFace({ heads }: { heads: boolean | null }) {
  const rim = useId(), face = useId();
  return <svg viewBox="0 0 100 100" className={styles.face} aria-hidden="true">
    {heads === null ? <>
      <circle cx="50" cy="50" r="46" fill="none" stroke="currentColor" strokeWidth="4" />
      <circle cx="50" cy="50" r="36" fill="none" stroke="currentColor" strokeWidth="2" opacity=".4" />
    </> : <>
      <defs>
        <linearGradient id={rim} x2=".3" y2="1">
          <stop className={styles.bodyLit} /><stop offset="1" className={styles.bodyShade} />
        </linearGradient>
        <linearGradient id={face} x2="0" y2="1">
          <stop className={styles.faceLit} /><stop offset="1" className={styles.bodyLit} />
        </linearGradient>
      </defs>
      <circle cx="50" cy="50" r="47" fill={`url(#${rim})`} />
      <circle cx="50" cy="50" r="47" className={styles.reeds} fill="none" strokeWidth="2.4" strokeDasharray="1.6 2.3" />
      <circle cx="50" cy="50" r="38" fill={`url(#${face})`} stroke="rgb(255 255 255 / .7)" />
      <circle cx="50" cy="50" r="33" className={styles.reeds} fill="none" strokeWidth="1.2" />
      <text x="50" y="52" textAnchor="middle" dominantBaseline="central" className={styles.letter}>{heads ? 'H' : 'T'}</text>
    </>}
  </svg>;
}

/** An idle group or a published result. Key the group by toss to replay it. */
export function PlayCoins({ coins, count = 1, animate = false, landed = true, compact = false }: {
  readonly coins?: readonly CoinResult[] | undefined;
  readonly count?: number;
  readonly animate?: boolean;
  readonly landed?: boolean;
  readonly compact?: boolean;
}) {
  const size = coins?.length || count;
  const summary = coins && coinSummary(coins);
  const individual = coins && size > 1 && coins.some((coin) =>
    (coin.call && !summary?.call) || (coin.won != null && coin.call));
  return <div className={styles.result} data-compact={compact || undefined} data-single={size === 1 || undefined}>
    <div className={styles.coins} style={{ '--game-coin-columns': Math.min(size, 4) } as CSSProperties}>
      {Array.from({ length: size }, (_, index) => {
        const coin = coins?.[index];
        return <div key={index} className={styles.item}>
          <div className={styles.coin} data-toss={animate || undefined} data-outline={!coin || undefined}
            style={{ '--game-coin-delay': `${index * 55}ms`, '--game-coin-duration': `${TOSS_MS}ms` } as CSSProperties}>
            <div className={styles.spin}>
              <CoinFace heads={coin?.heads ?? null} />
              {animate && coin && <div className={styles.reverse}><CoinFace heads={!coin.heads} /></div>}
            </div>
          </div>
          {individual && coin && <small className={styles.details} data-landing={!landed || undefined}>
            {coin.heads ? 'Heads' : 'Tails'}
            {coin.call && !summary?.call && <span>called {coin.call}</span>}
            {coin.won != null && <span className={styles.tag} data-won={coin.won}>{coin.won ? 'Won' : 'Lost'}</span>}
          </small>}
        </div>;
      })}
    </div>
    <div className={styles.labels} data-landing={!landed || undefined} data-idle={!summary || undefined}>
      <strong>{summary?.face ?? '?'}</strong>
      {summary && (summary.call || summary.tags.length > 0) && <div className={styles.details}>
        {summary.call && <span>{summary.call}</span>}
        {summary.tags.map((tag) => <span key={tag.text} className={styles.tag} data-won={tag.won}>{tag.text}</span>)}
      </div>}
    </div>
  </div>;
}
