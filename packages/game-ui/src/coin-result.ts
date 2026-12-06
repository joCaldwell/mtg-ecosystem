export type CoinFace = 'heads' | 'tails';

export interface CoinResult {
  readonly heads: boolean;
  readonly call?: CoinFace | null;
  readonly won?: boolean | null;
}

export function coinSummary(coins: readonly CoinResult[]) {
  const heads = coins.filter((coin) => coin.heads).length;
  const tails = coins.length - heads;
  const face = coins.length === 1 ? heads ? 'Heads' : 'Tails'
    : `${heads} ${heads === 1 ? 'head' : 'heads'} · ${tails} ${tails === 1 ? 'tail' : 'tails'}`;
  const calls = [...new Set(coins.flatMap((coin) => coin.call ? [coin.call] : []))];
  const call = calls.length === 1 && coins.every((coin) => coin.call === calls[0]) ? `called ${calls[0]}` : '';
  const won = coins.filter((coin) => coin.won === true).length;
  const lost = coins.filter((coin) => coin.won === false).length;
  const allDecided = won + lost === coins.length && coins.length > 1;
  const tags = [
    ...(won || allDecided ? [{ won: true, text: coins.length === 1 ? 'Won' : `${won} won` }] : []),
    ...(lost || allDecided ? [{ won: false, text: coins.length === 1 ? 'Lost' : `${lost} lost` }] : []),
  ];
  return { face, call, tags, text: [face, call, ...tags.map((tag) => tag.text)].filter(Boolean).join(' · ') };
}
