import type { PlayIconName as Name } from './play-model.ts';

// Simple decorative glyphs; every badge also carries its name in text.
const PATHS: Record<Name, string | { readonly d: string; readonly evenodd: true }> = {
  poison: 'M12 2.5c-2.9 4.1-6 7.6-6 11.2a6 6 0 0 0 12 0c0-3.6-3.1-7.1-6-11.2Zm-2 12.3a1.6 1.6 0 1 1 0-3.2 1.6 1.6 0 0 1 0 3.2Zm4 0a1.6 1.6 0 1 1 0-3.2 1.6 1.6 0 0 1 0 3.2Zm-3.2 2.4h2.4v1.4h-2.4z',
  energy: 'M13.5 2 5 13.5h5.8L9.8 22 19 9.8h-6z',
  experience: 'm12 2.8 2.7 5.9 6.4.6-4.8 4.3 1.4 6.3L12 16.6l-5.7 3.3 1.4-6.3-4.8-4.3 6.4-.6z',
  rad: 'M12 10.2a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6ZM10.3 8.9 7 3.4A9.6 9.6 0 0 0 2.4 11.4h6.4a3.4 3.4 0 0 1 1.5-2.5Zm3.4 0a3.4 3.4 0 0 1 1.5 2.5h6.4A9.6 9.6 0 0 0 17 3.4Zm.3 6.1a3.4 3.4 0 0 1-4 0l-3.2 5.5a9.6 9.6 0 0 0 10.4 0z',
  monarch: 'M3 8.5 7.5 12 12 5l4.5 7L21 8.5 19 18H5zM5 19.5h14V21H5z',
  citys_blessing: 'M2 21V10h4v3h2V8l4-6 4 6v5h2v-3h4v11h-8v-4a2 2 0 0 0-4 0v4z',
  initiative: 'M5 21V4h1.6v1h11.9l-2.6 4 2.6 4H6.6v8z',
  tax: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm1 4v1.3c1.4.3 2.4 1.2 2.6 2.5h-1.9c-.1-.6-.7-1-1.7-1-1 0-1.6.4-1.6 1 0 .5.4.8 1.9 1.1 2.2.5 3.4 1.2 3.4 2.9 0 1.4-1 2.4-2.7 2.7V18h-2v-1.4c-1.6-.3-2.7-1.3-2.8-2.8h1.9c.1.8.8 1.2 1.9 1.2 1.1 0 1.7-.4 1.7-1.1 0-.6-.5-.9-2-1.2-2.1-.4-3.3-1.2-3.3-2.8 0-1.3 1-2.3 2.6-2.6V7z',
  plus: 'M11 5h2v6h6v2h-6v6h-2v-6H5v-2h6z',
  minus: 'M5 11h14v2H5z',
  close: 'm6.4 5 5.6 5.6L17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4-5.6-5.6L6.4 19 5 17.6l5.6-5.6L5 6.4z',
  // A planeswalker's loyalty: a raised arrow, distinct from the shield counter.
  loyalty: 'M12 2.5 3.5 11H9v10.5h6V11h5.5z',
  shield: 'M12 2.5 4 5.5v6c0 4.6 3.4 8.3 8 10 4.6-1.7 8-5.4 8-10v-6z',
  day: 'M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Zm-1-5h2v3h-2zm0 17h2v3h-2zM2 11h3v2H2zm17 0h3v2h-3zM4.2 5.6l1.4-1.4 2.1 2.1-1.4 1.4zm12.1 12.1 1.4-1.4 2.1 2.1-1.4 1.4zM4.2 18.4l2.1-2.1 1.4 1.4-2.1 2.1zM16.3 6.3l2.1-2.1 1.4 1.4-2.1 2.1z',
  night: 'M20.5 14.6A8.5 8.5 0 0 1 9.4 3.5a8.5 8.5 0 1 0 11.1 11.1Z',
  eye: 'M12 5C6.5 5 2.7 9.2 1.5 12c1.2 2.8 5 7 10.5 7s9.3-4.2 10.5-7C21.3 9.2 17.5 5 12 5Zm0 11.5a4.5 4.5 0 1 1 0-9 4.5 4.5 0 0 1 0 9Zm0-2.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
  // A sword, point up-left: attacking.
  attack: 'M3 3h6.5l9.3 9.3 1.5-1.5 1.4 1.4-2.3 2.3 2.8 2.8a1.5 1.5 0 0 1-2.1 2.1l-2.8-2.8-2.3 2.3-1.4-1.4 1.5-1.5L3 9.5zm2 2v3.7l8.6 8.6 3.7-3.7L8.7 5z',
  // A bullseye: choices waiting on a board not shown.
  target: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm0 2a8 8 0 1 1 0 16 8 8 0 0 1 0-16Zm0 3a5 5 0 1 0 0 10 5 5 0 0 0 0-10Zm0 2a3 3 0 1 1 0 6 3 3 0 0 1 0-6Zm0 1.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z',
  more: 'M5 10a2 2 0 1 1 0 4 2 2 0 0 1 0-4Zm7 0a2 2 0 1 1 0 4 2 2 0 0 1 0-4Zm7 0a2 2 0 1 1 0 4 2 2 0 0 1 0-4Z',
  // A card outline with a plus: put a card or token here.
  token: 'M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Zm0 2v16h10V4zm4 4h2v3h3v2h-3v3h-2v-3H8v-2h3z',
  // Two held cards: a hand count where there is no room for the word.
  hand: 'm1.9 7.5 6.8-1.8a.9.9 0 0 1 1.1.6l3.1 11.6a.9.9 0 0 1-.6 1.1l-6.8 1.8a.9.9 0 0 1-1.1-.6L1.3 8.6a.9.9 0 0 1 .6-1.1ZM12 4.2h8.6a.9.9 0 0 1 .9.9v12.4a.9.9 0 0 1-.9.9h-6z',
  link: 'M11 17H7q-2.075 0-3.537-1.463T2 12t1.463-3.537T7 7h4v2H7q-1.25 0-2.125.875T4 12t.875 2.125T7 15h4zm-3-4v-2h8v2zm5 4v-2h4q1.25 0 2.125-.875T20 12t-.875-2.125T17 9h-4V7h4q2.075 0 3.538 1.463T22 12t-1.463 3.538T17 17z',
  // Ongoing effects: helps, hinders, locked abilities, a combat ban, no life
  // gain, a damage rule, a play permission and a changed object or move.
  up: 'M11 20V7.8l-5.6 5.6L4 12l8-8 8 8-1.4 1.4L13 7.8V20z',
  down: 'M13 4v12.2l5.6-5.6L20 12l-8 8-8-8 1.4-1.4 5.6 5.6V4z',
  lock: 'M7 10V8a5 5 0 0 1 10 0v2h1a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1Zm2 0h6V8a3 3 0 0 0-6 0z',
  ban: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm0 2a8 8 0 0 1 6.3 12.9L7.1 5.7A8 8 0 0 1 12 4ZM4 12a8 8 0 0 1 1.7-4.9l11.2 11.2A8 8 0 0 1 4 12Z',
  nolife: { d: 'M12 21 10.6 19.7C5.4 15 2 11.9 2 8.1 2 5 4.4 2.6 7.5 2.6c1.7 0 3.4.8 4.5 2.1 1.1-1.3 2.8-2.1 4.5-2.1C19.6 2.6 22 5 22 8.1c0 3.8-3.4 6.9-8.6 11.6ZM3.4 2 22 20.6 20.6 22 2 3.4Z', evenodd: true },
  bolt: 'M13.5 2 5 13.5h5.8L9.8 22 19 9.8h-6z',
  play: 'M7 4.5v15l12-7.5z',
  shift: 'M16 3l5 5-5 5V9H4V7h12zM8 11v4h12v2H8v4l-5-5z',
  // Two sheets, one over the other: the cards of a merged permanent.
  layers: 'M12 3 2 8.5 12 14l10-5.5zM4.3 12 2 13.3l10 5.5 10-5.5-2.3-1.3-7.7 4.2z',
  // The planeswalker symbol: a tall spike between two flames.
  walker: 'M12 1.5 13.7 13 12 22.5 10.3 13zM6.8 5.5c-1.5 3.8-.9 7.9 2 11.2l.6-3.4C8 11 7.2 8.4 6.8 5.5Zm10.4 0c-.4 2.9-1.2 5.5-2.6 7.8l.6 3.4c2.9-3.3 3.5-7.4 2-11.2Z',
  search: { d: 'M10 3a7 7 0 0 1 5.6 11.2l5.1 5.1-1.4 1.4-5.1-5.1A7 7 0 1 1 10 3Zm0 2a5 5 0 1 0 0 10 5 5 0 0 0 0-10Z', evenodd: true },
};

export function PlayIcon({ name, className }: { name: Name; className?: string | undefined }) {
  const path = PATHS[name];
  return <svg className={className} viewBox="0 0 24 24" width="1em" height="1em" aria-hidden="true" focusable="false">{typeof path === 'string'
    ? <path fill="currentColor" d={path} />
    : <path fill="currentColor" fillRule="evenodd" d={path.d} />}</svg>;
}
