import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { PlayLogCounts } from '@multiverse/game-ui';
import { keywordText } from './live-faces.ts';
import type { View } from './live-printings.ts';

/* A live log line and the words its modules share (live-log, live-log-details). */

export type VisibleObject = View['objects'][number];
/** A card on a line: an object, or one core named as it went out of sight, by Oracle identity alone. */
export type Card = VisibleObject | { readonly oracle_id: string; readonly shows?: Shows };
/** Which face of a two-faced card named by Oracle identity alone: its front, the ones with these names, or the one that prints this line. All are named without it. */
export type Shows = 'front' | readonly string[] | { readonly says: string };
export const seen = (card: Card): card is VisibleObject => 'handle' in card;

/** Words, a card as the line's view showed it (a Room's door by its printed
 * half, CR 709.5), a card the view names by
 * Oracle identity alone (a card revealed from another player's hand; `lead`
 * comes before it and goes with it when the card has no printed name), a word
 * in a player's colour, or the rest of a long list, `rest` unnamed ones past it. */
export type LogPart = string | { readonly object: VisibleObject; readonly half?: 'left' | 'right' } | { readonly oracle_id: string; readonly lead?: string; readonly shows?: Shows } | { readonly word: string; readonly player: number }
  | { readonly more: readonly LogPart[]; readonly count: number; readonly rest: number };
export type ScheduleChange = Extract<VisibleTableEvent, { kind: 'schedule_changed' }>['change'];
/** What a line says happened, for its resolution's digest and lists (live-log-details). */
export interface Did {
  readonly what: 'died' | 'graveyard' | 'exiled' | 'returned' | 'library' | 'battlefield' | 'control' | 'command' | 'left' | 'countered' | 'phased' | 'copied' | 'created'
    | 'counters' | 'damage' | 'life' | 'drew' | 'discarded' | 'sacrificed' | 'milled' | 'binned' | 'hand' | 'keyword' | 'piles' | 'revealed' | 'shuffled' | 'voted' | 'accepted' | 'declined' | 'targeted'
    | 'prevented' | 'kept' | 'turned' | 'mana' | 'scheduled' | 'day_night' | 'gained';
  /** The cards it happened to. */
  readonly cards?: readonly Card[];
  /** How many cards, unnamed ones included, the life gained (lost: below 0), or the counters got in all. */
  readonly n?: number;
  /** What a player was given to come; `n` counts its turns, or the times it skips. */
  readonly change?: ScheduleChange;
  /** The kind of counter got (lost: `n` below 0). */
  readonly counter?: string;
  /** When its cards lead the line: the words after them, as one card reads. */
  readonly words?: readonly LogPart[];
  /** Damage: what dealt it (or would have, prevented), and each hit on a player or a card. */
  readonly by?: readonly LogPart[];
  readonly hits?: readonly { readonly n: number; readonly to: number | VisibleObject }[];
  /** Its own words for the digest. */
  readonly phrase?: readonly LogPart[];
  /** Its phrase counts the cards its line names. */
  readonly brief?: boolean;
}
export interface LogEntry {
  /** Unique and stable: the view's cursor and the line's place in it. */
  readonly key: string;
  /** The turn it happened in; 0 is the opening. */
  readonly turn: number;
  readonly player: number;
  readonly parts: readonly LogPart[];
  readonly counts?: Partial<PlayLogCounts>;
  /** The land or spell it put on the table. */
  readonly played?: VisibleObject;
  /** Cards another player drew, unnamed. */
  readonly hidden?: number;
  readonly mulligan?: true;
  readonly kept?: number;
  /** A card list of objects new to the line ("Discarded A ×2"): repeats add up (PlayLogLine). */
  readonly adds?: true;
  /** Object handles pointing at the line lights. */
  readonly lights?: readonly string[];
  /** The objects or seats its counters or damage land on (PlayLogLine). */
  readonly on?: readonly string[];
  /** The copies of its one card the line counts, once lines merged (`alike`). */
  readonly copies?: readonly string[];
  readonly did?: Did;
  /** What its resolution or combat damage came to, and each line it caused. */
  readonly digest?: readonly LogPart[];
  readonly details?: readonly LogEntry[];
}

/** Cards a line names before "and N more". */
export const MAX_NAMES = 5;

export const seatWords = (view: View, player: number) => (player === view.viewer ? 'you' : `Seat ${player + 1}`);
export const seatOwns = (view: View, player: number) => (player === view.viewer ? 'your' : `Seat ${player + 1}'s`);
export const amount = (value: string | undefined) => { const n = Number(value ?? 0); return Number.isFinite(n) ? n : 0; };
export const lower = (text: string) => `${text[0]?.toLowerCase() ?? ''}${text.slice(1)}`;
export const plural = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;
type Skip = NonNullable<View['turn']['skips']>[number];
const SKIPPED: Record<Skip['what'], string> = { turn: 'turn', extra_turn: 'extra turn', combat: 'combat', untap: 'untap', upkeep: 'upkeep', draw: 'draw' };
/** What a player is to skip (CR 614.10), after "skips" or "must skip": "next
 * 2 turns", or "combat next turn" where only that turn's are skipped. */
export function skipWords({ what, times, during }: Omit<Skip, 'player'>): string {
  const part = SKIPPED[what], within = during === 'this_turn' ? ' this turn' : ' next turn';
  if (times.kind === 'all') return `${part}${within}`;
  const counted = times.count === 1 ? part : `${times.count} ${part}s`;
  return during === 'next_turn' ? `first ${counted}${within}` : `next ${counted}${during === 'this_turn' ? within : ''}`;
}
/** What a resolution gave a player to come (CR 500.7-8, 614.10): `n` turns or skips in all, or without
 * `n` a number that differs by player. Never "will be skipped": that is decided as the turn would begin. */
export function changeWords(change: ScheduleChange, n?: number, each = ''): string {
  if (change.kind === 'extra_phases') return `got an extra ${change.phases.map((phase) => `${phase} phase`).join(' and ')}`;
  if (change.kind === 'extra_turns') return n === 1 ? `got an extra turn${each}` : `got ${n === undefined ? '' : `${n} `}extra turns${each}`;
  const { times } = change, words = skipWords({ ...change, times: times.kind === 'next' ? { ...times, count: n ?? 2 } : times });
  return `must skip ${n === undefined ? words.replace(' 2 ', ' ') : words}${n === 1 || times.kind === 'all' ? '' : each}`;
}
/** Why a player is out of the game, by the reason core gives (CR 104.3): a log
 * line of its own, or after the player's name once `lower`. */
export function lossWords(view: View, { player, life, counters, lost, lost_to_oracle_id: source }: View['players'][number]): readonly [string, { readonly oracle_id: string; readonly lead: string }?] {
  switch (lost) {
    case 'commander_damage': {
      // Each commander's damage counts apart (CR 903.10a), so the most any one dealt is the one to name.
      const dealt = view.commanders.map((c) => ({ oracle_id: c.oracle_id, n: amount(c.history.combat_damage[String(player)]) }));
      const most = dealt.reduce<typeof dealt[number] | undefined>((best, c) => (best && best.n >= c.n ? best : c), undefined);
      return most ? [`Lost to ${most.n} commander damage`, { oracle_id: most.oracle_id, lead: ' from ' }] : ['Lost to commander damage'];
    }
    case 'life': return [`Lost at ${life} life`];
    case 'poison': return [`Lost to ${plural(amount(counters?.poison), 'poison counter')}`];
    case 'failed_draw': return ['Lost by drawing from an empty library'];
    case 'effect': return source ? ['Lost to an effect', { oracle_id: source, lead: ' from ' }] : ['Lost to an effect'];
    case 'conceded': return ['Conceded'];
    default: return ['Left the game'];
  }
}
/** What won the game, where its last views say: an effect's win leaves players who have not lost (CR 104.2b), and one effect
 * may have beaten all the others. Null when they fell one by one, as the log says of each. */
export function wonBy(view: View, winner: number): 'an effect' | { readonly oracle_id: string } | null {
  const others = view.players.filter(({ player }) => player !== winner);
  if (others.some(({ lost, status }) => !lost && status === 'live')) return 'an effect';
  const source = others.length > 1 && others[0]!.lost === 'effect' ? others[0]!.lost_to_oracle_id : null;
  return source && others.every((p) => p.lost === 'effect' && p.lost_to_oracle_id === source) ? { oracle_id: source } : null;
}
export const isType = (object: VisibleObject, type: string) => typed(object)?.kind === type || (typed(object)?.additional_types ?? []).some((t) => t === type);

/** Only collapse repeated names when the same printing can represent them. */
export const cardKey = (o: VisibleObject) => o.face_down || o.merged?.length ? `handle:${o.handle}` : o.token
  ? JSON.stringify([o.copied_oracle_id, o.token.creator_oracle_id, o.token.name, o.token.keywords]) : o.copied_oracle_id ?? o.oracle_id;
export const sameCard = (a: Card, b: Card): boolean => !seen(a) || !seen(b) ? !seen(a) && !seen(b) && a.oracle_id === b.oracle_id : !a.face_down && !b.face_down && cardKey(a) === cardKey(b)
  && (!a.token || (a.characteristics?.power === b.characteristics?.power && a.characteristics?.toughness === b.characteristics?.toughness
    && a.characteristics?.colors?.join() === b.characteristics?.colors?.join()));
export const cardPart = (card: Card): LogPart => (seen(card) ? { object: card } : card);
/** Whether a two-faced card's back is up on the battlefield. */
export const backUp = (o: VisibleObject) => !o.token && !o.copied_oracle_id && !o.face_down && o.faces?.active_face === 'back';
/** What a card is shown to be, or was where the line shows its front alone. */
const typed = (o: VisibleObject & { readonly was?: VisibleObject }) => (o.was ?? o).characteristics;
/** CR 712.8a: off the battlefield and the stack a two-faced card is only its front, whatever side it showed. */
export const frontOf = (o: VisibleObject): VisibleObject => (backUp(o) ? { ...o, names: [o.faces!.front_name], faces: { ...o.faces!, active_face: 'front' }, characteristics: null, was: o } as VisibleObject : o);
/** Cards by name, a card's copies once with a count ("Grizzly Bears ×2"), then how many more, `rest` unnamed ones included. */
export const list = (objects: readonly Card[], rest = 0): LogPart[] => {
  const runs: { readonly object: Card; n: number }[] = [];
  for (const object of objects) { const run = runs.find((r) => sameCard(r.object, object)); if (run) run.n++; else runs.push({ object, n: 1 }); }
  const named = (some: typeof runs) => some.flatMap(({ object, n }, i): LogPart[] => {
    const token = seen(object) && !object.face_down && object.token;
    const detail = token && some.some(({ object: o }) => seen(o) && !o.face_down && o.token?.name === token.name && keywordText(o.token.keywords) !== keywordText(token.keywords))
      ? keywordText(token.keywords) : null;
    return [...(i ? [', '] : []), cardPart(object), ...(n > 1 ? [` ×${n}`] : []), ...(detail ? [` (${detail})`] : [])];
  });
  const hidden = runs.slice(MAX_NAMES);
  return [...named(runs.slice(0, MAX_NAMES)), ...(hidden.length ? [{ more: named(hidden), count: hidden.reduce((n, r) => n + r.n, 0), rest }] : rest > 0 ? [` and ${rest} more`] : [])];
};

/** The same list inside a sentence: "A, B and C". */
export const joined = (objects: readonly Card[]): LogPart[] => {
  const parts = list(objects), at = parts.lastIndexOf(', ');
  return at < 0 || parts.some((p) => typeof p === 'object' && 'more' in p) ? parts : parts.with(at, ' and ');
};

/** In a run of one view's lines by one player that say the same of one card
 * each, copies of a card read as one line with a count whatever their order
 * ("Grizzly Bears ×3 died"); one card twice stays two lines. Only a line
 * naming one card and carrying nothing but handles merges, so no tally is
 * lost; damage reads per card ("Grizzly Bears ×2 dealt 2 combat damage each
 * to Seat 2", "Dealt 2 damage each to Grizzly Bears ×2"). */
export function alike(entries: LogEntry[], entry: LogEntry): LogEntry[] {
  const now = soleCard(entry);
  const run = (e: LogEntry | undefined) => e && e.player === entry.player && e.turn === entry.turn && shape(e.parts) === shape(entry.parts) ? soleCard(e) : null;
  let j = entries.length - 1;
  for (let at = run(entries[j]); now && at && at.object.handle !== now.object.handle && !sameCard(at.object, now.object); at = run(entries[--j]));
  const prev = entries[j], was = run(prev);
  if (!prev || !was || !now || now.object.handle === was.object.handle || !sameCard(was.object, now.object)) return [...entries, entry];
  const held = (e: LogEntry, { handle }: VisibleObject) => e.copies ?? (e.on?.includes(handle) ? e.on : [handle]);
  const copies = [...held(prev, was.object), ...held(entry, now.object)];
  if (new Set(copies).size < copies.length) return [...entries, entry];
  const count = (e: LogEntry, at: number) => Number(COUNT.exec(String(e.parts[at + 1]))?.[1] ?? 0);
  const n = (count(prev, was.at) || 1) + (count(entry, now.at) || 1);
  const lights = [...prev.lights ?? [], ...entry.lights ?? []], on = [...new Set([...prev.on ?? [], ...entry.on ?? []])];
  const parts = [...prev.parts.slice(0, was.at + 1), ` ×${n}`, ...entry.parts.slice(now.at + (count(entry, now.at) ? 2 : 1)).map((p, i) => (i || typeof p !== 'string' ? p : p.replace(/^ was /, ' were ')))];
  const merged = entries.slice();
  merged[j] = { ...prev, copies, parts: parts.map((p) => (typeof p === 'string' ? p.replace(/^( \d+ (?:combat )?damage) to $/, '$1 each to ') : p)), ...(lights.length ? { lights } : {}), ...(on.length ? { on } : {}),
    ...(prev.did && entry.did ? { did: both(prev.did, entry.did) } : {}) };
  return merged;
}
/** Two lines that say the same of different cards, as one. */
export const both = (a: Did, b: Did): Did => ({ ...a,
  ...(a.cards && b.cards ? { cards: [...a.cards, ...b.cards] } : {}), ...(a.hits && b.hits ? { hits: [...a.hits, ...b.hits] } : {}),
  ...(a.n !== undefined && b.n !== undefined ? { n: a.n + b.n } : {}) });
const COUNT = /^ ×(\d+)$/;
const MERGEABLE = new Set(['key', 'turn', 'player', 'parts', 'lights', 'adds', 'on', 'copies', 'did']);
/** A line's words with each card as a slot (a Room's door by its half) and any count dropped. */
export const shape = (parts: readonly LogPart[]) => JSON.stringify(parts.flatMap((p): unknown[] => typeof p === 'string' ? (COUNT.test(p) ? [] : [p.replace(/^ were /, ' was ').replace(/ each to $/, ' to ')])
  : 'object' in p ? [p.half ?? 0] : 'oracle_id' in p ? [0] : 'more' in p ? [p.count] : [p]));
/** A line's only card, when it names exactly one and carries no more than handles. */
function soleCard(entry: LogEntry): { readonly at: number; readonly object: VisibleObject } | null {
  // A prevented hit reads alone, as its details do; so does added mana, whose amount is one source's.
  if (!Object.keys(entry).every((k) => MERGEABLE.has(k)) || entry.did?.what === 'prevented' || entry.did?.what === 'mana') return null;
  const cards = entry.parts.flatMap((p, at) => typeof p === 'object' && ('object' in p || 'oracle_id' in p) ? [{ at, p }] : []);
  const only = cards.length === 1 ? cards[0]! : null;
  return only && 'object' in only.p ? { at: only.at, object: only.p.object } : null;
}
