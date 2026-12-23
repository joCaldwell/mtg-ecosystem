import type { LimitStop, RejectionReason } from '@multiverse/game-server-sdk';
export type { LimitStop, RejectionReason };

/** What the bar above the hand says while a limit holds the game. */
export interface LimitWords { readonly label: string; readonly prompt: string; readonly note: string }

const LAST = 'The game can’t go any further, and nobody wins. You can still look round the table.';

/** The words before a Go on, or for good without one. `card` names what
 * would have passed the limit, when this seat may know it. */
export function limitWords({ limit, number, go_on }: LimitStop, card: string | null): LimitWords {
  const it = card ?? 'This', n = number?.toLocaleString('en-US');
  const most = go_on ? '.' : ', the most a game can hold.';
  const told: Partial<Record<LimitStop['limit'], string>> = n === undefined ? {} : {
    tokens: go_on && card ? `${it} would bring the table past ${n} tokens and copies.` : `${it} would pass ${n} tokens and copies${most}`,
    things_at_once: `${it} would make more than ${n} things happen at once${most}`,
    damage: `${it} would deal damage more than ${n} times at once${most}`,
    tokens_made: `${it} would make more than ${n} tokens in one game, the most it can hold.`,
    effects: `${it} would pass ${n} lasting effects, the most a game can hold.`,
  };
  const prompt = told[limit] ?? {
    view: 'The table has grown too big to send to your screen.', stack: `${it} would put more on the stack than a game can hold.`,
    history: 'This game has grown too long to save.', repeats: `${it} would repeat more times than a game can follow.`,
  }[limit as string] ?? 'This is more than a game can hold.';
  return go_on ? { label: 'Game paused', prompt, note: `Nothing is lost. If you go on, some moments may take ${slow(go_on.to)}.` }
    : { label: 'Game stopped', prompt, note: LAST };
}
/** The words while the game makes the offered room. */
export function goingOnWords(limit: LimitStop['limit'], { to, next }: NonNullable<LimitStop['go_on']>): LimitWords {
  const n = next.toLocaleString('en-US');
  return { label: 'Going on', note: `This may take ${slow(to)}. You can look round the table.`,
    prompt: `Making room for ${n} ${limit === 'damage' ? 'damage events at once' : limit === 'things_at_once' ? 'things at once' : 'tokens and copies'}.` };
}
/** How long a move may take with that much room, as measured. */
const slow = (room: number) => room > 1024 ? 'a minute or more' : 'several seconds';

/** Why a Go on didn't take; null when the host's answer never came. */
export const goOnRefusal = (reason: RejectionReason | null): string => reason === null ? 'Couldn’t reach the game server. Try again.'
  : reason === 'stale_revision' ? 'The game moved on first. Try again.' : reason === 'already_finished' ? 'The game is already over.' : 'The game server refused it. Try again.';
