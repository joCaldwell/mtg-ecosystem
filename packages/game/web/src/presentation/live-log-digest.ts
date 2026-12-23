import type { View } from './live-printings.ts';
import { cardPart, changeWords, isType, lower, plural, sameCard, seatWords, seen, type Card, type Did, type LogEntry, type LogPart, type VisibleObject } from './log-lines.ts';

export type Phrase = readonly LogPart[];
/** Phrases as one line. Past three it names two and counts the rest, so nothing goes missing unsaid. */
export const phrases = (all: readonly Phrase[]): LogPart[] => {
  const told = all.length > 3 ? 2 : 3;
  return [...all.slice(0, told).flatMap((p, i) => [...(i ? [', '] : []), ...p]), ...(all.length > 3 ? [` and ${all.length - told} more changes`] : [])];
};

/** The words after `n` cards that lead a line, from one card's. */
export const led = ([first, ...rest]: readonly LogPart[], n: number, each: boolean): LogPart[] =>
  [n > 1 && typeof first === 'string' ? `${first.replace(/^ was /, ' were ')}${each ? ' each' : ''}` : first!, ...rest];

/** What several cards are, in one word. */
function noun(cards: readonly Card[], fallback: string): string {
  return ['creature', 'land', 'artifact', 'enchantment', 'planeswalker'].find((type) => cards.length && cards.every((c) => seen(c) && isType(c, type))) ?? fallback;
}

/** Several cards in a few words: whose they all are when that is every one there ("creatures Seat 2 controls"), else how many. */
export function all(cards: readonly VisibleObject[], view: View): string {
  if (cards.some((o) => o.zone.zone !== 'battlefield')) return plural(cards.length, 'card');
  const kind = noun(cards, 'permanent'), there = view.objects.filter((o) => o.zone.zone === 'battlefield' && !o.phased_out && (kind === 'permanent' || isType(o, kind)));
  const owner = cards[0]!.controller, whole = (some: typeof there) => some.length === cards.length && some.every((o) => cards.some((c) => c.handle === o.handle));
  if (whole(there)) return `all ${kind}s`;
  return whole(there.filter((o) => o.controller === owner)) ? `${kind}s ${owner === view.viewer ? 'you control' : `${seatWords(view, owner)} controls`}` : plural(cards.length, kind);
}

/** Damage by who took it ("4 to Seat 2", "2 damage each to 3 players"), creatures after players; `brief`: all players in one phrase. */
export function hitPhrases(hits: NonNullable<Did['hits']>, view: View, unit: ' damage' | '', brief = !!unit): Phrase[] {
  const total = (some: typeof hits) => some.reduce((n, h) => n + h.n, 0), taken = new Map<number, number>();
  for (const { to, n } of hits) if (typeof to === 'number') taken.set(to, (taken.get(to) ?? 0) + n);
  const cards = hits.flatMap((h) => (typeof h.to === 'number' ? [] : [{ n: h.n, to: h.to }])), struck = [...new Map(cards.map((h) => [h.to.handle, h.to])).values()];
  const each = new Set(taken.values()).size === 1, same = struck.length === cards.length && new Set(cards.map((h) => h.n)).size === 1;
  const players: Phrase[] = taken.size > 2 || (brief && taken.size > 1)
    ? [[each ? `${[...taken.values()][0]}${unit} each to ${taken.size} players` : `${[...taken.values()].reduce((a, b) => a + b, 0)}${unit} to ${taken.size} players`]]
    : [...taken].map(([player, n]) => [`${n}${unit} to ${seatWords(view, player)}`]);
  if (!struck.length || (!unit && players.length)) return players;
  return [...players, struck.length === 1 ? [`${total(cards)}${unit} to `, cardPart(struck[0]!)]
    : [`${same ? cards[0]!.n : total(cards)}${unit}${same ? ' each' : ''} to ${plural(struck.length, noun(struck, 'permanent'))}`]];
}

const LEADS = new Set<Did['what']>(['died', 'graveyard', 'exiled', 'returned', 'library', 'battlefield', 'control', 'command', 'left', 'countered', 'sacrificed']);
const LAST = new Set<Did['what']>(['revealed', 'piles', 'shuffled', 'accepted', 'declined']);

/** What a resolution came to: where cards went first, then the rest in rules order. */
export function outcome(caused: readonly LogEntry[], by: number, view: View): LogPart[] {
  const groups = new Map<string, LogEntry[]>();
  for (const e of caused) {
    const key = !e.did || e.did.what === 'keyword' || e.did.what === 'mana' || e.did.what === 'piles' || e.did.what === 'gained' ? e.key : e.did.what === 'life' ? `life ${e.did.phrase?.join('') ?? e.did.n! > 0}` : e.did.what === 'counters' ? `counters ${e.did.counter} ${e.did.n! > 0} ${!e.did.cards}` : e.did.what === 'scheduled' ? `scheduled ${changeWords(e.did.change!, 1)}` : e.did.what === 'kept' || e.did.what === 'turned' ? `${e.did.what} ${e.did.words?.join('')}` : e.did.what;
    groups.set(key, [...groups.get(key) ?? [], e]);
  }
  const rank = ([first]: LogEntry[]) => (!first!.did ? 1 : LEADS.has(first!.did.what) ? 0 : LAST.has(first!.did.what) ? 2 : 1);
  const ordered = [...groups.values()].map((g, i) => [g, i] as const).sort(([a, i], [b, j]) => rank(a) - rank(b) || i - j).map(([g]) => g);
  // Life another player gained or lost beside a card's end, or lost to damage already said, can wait for the details.
  // So can cards exiled only to come back, where more than that happened.
  const back = new Set(groups.size > 2 ? caused.flatMap((e) => (e.did?.what === 'battlefield' ? e.did.cards!.flatMap((c) => (seen(c) ? [c.handle] : [])) : [])) : []);
  const leads = ordered.some((g) => !rank(g)), hits = caused.flatMap((e) => e.did?.hits ?? []), hurt = new Set(hits.map((h) => h.to));
  // So can the counters on a card that explored or connived, which the action put there, and damage that did no more than kill its targets.
  const acted = new Set(caused.flatMap((e) => (e.did?.what === 'keyword' ? e.did.cards!.flatMap((c) => (seen(c) ? [c.handle] : [])) : [])));
  const dead = caused.flatMap((e) => (e.did?.what === 'died' ? e.did.cards! : [])), struck = [...hurt].flatMap((to) => (typeof to === 'number' ? [] : [to]));
  const fatal = struck.length === hurt.size && struck.length <= dead.length && struck.every((o) => dead.some((d) => sameCard(d, o)));
  const aside = (e: LogEntry) => e.did?.what === 'life' && ((leads && e.player !== by) || (e.did.n! < 0 && hurt.has(e.player)));
  // What an answer led its player to do says it, a yes or a no ("create 2 Servos"); only answers alone read in full.
  const answer = (e: LogEntry) => e.did?.what === 'accepted' || e.did?.what === 'declined', only = caused.every(answer);
  // It led to what that player did before their next answer and the digest says; a card that moved tells nothing of who moved it.
  const told = (e: LogEntry) => {
    const after = caused.slice(caused.indexOf(e) + 1).filter((next) => next.player === e.player), next = after.findIndex(answer);
    return after.slice(0, next < 0 ? undefined : next).some((act) => act.did && !LEADS.has(act.did.what) && !aside(act));
  };
  const out: Phrase[] = [];
  // After another player's act the line's own player is named too: "you lost 1 life, Seat 1 gained 1 life".
  let other = false;
  for (const group of ordered) {
    const did = group[0]!.did;
    if (did?.what === 'accepted' && !only) continue;
    if (did?.what === 'damage' && fatal) continue;
    const kept = did?.what === 'life' ? group.filter((e) => !aside(e))
      : did?.what === 'counters' ? group.filter((e) => !e.did!.cards?.every((c) => seen(c) && acted.has(c.handle)))
      : did?.what === 'declined' ? group.filter((e) => !told(e))
      : did?.what === 'exiled' ? group.filter((e) => !e.did!.cards!.every((c) => seen(c) && back.has(c.handle))) : group;
    if (!kept.length) continue;
    const said: Phrase[] = did?.what === 'damage' ? hitPhrases(hits, view, ' damage') : [phrase(kept, other ? null : by, view, !out.length)];
    const [head, next] = said[0] ?? [];
    const actor = typeof head === 'string' ? /^(you|players|Seat \d+|\d+ players)(?: |$)/.exec(head)?.[1] : head && 'word' in head ? head.word : undefined;
    // A rule for you "and Seat 2" too is no act of yours alone.
    if (actor) other = actor !== seatWords(view, by) || next === ' and ' || next === ', ';
    out.push(...said);
  }
  return phrases(out);
}

type ActedFn = (words: (n: number, each: string) => Phrase, uneven: string) => Phrase;
type CardCountFn = (kind: string, count: number, each: string) => LogPart;

function zoneMovePhrase(group: readonly LogEntry[], did: Did, cards: readonly Card[], n: number): Phrase | null {
  const some = (kind: string): LogPart => (cards.length === 1 && n === 1 ? cardPart(cards[0]!) : plural(n, kind));
  switch (did.what) {
    case 'exiled': return ['exiled ', some(noun(cards, 'card'))];
    case 'returned': return ['returned ', some(noun(cards, 'card')), ' to hand'];
    case 'library': {
      // CR 401.7: a depth they all share is said, in the words of their own lines.
      const deep = group.every((e) => e.did!.words?.[0] === did.words?.[0]) ? /^ was put (.+ from the top)$/.exec(String(did.words?.[0]))?.[1] : undefined;
      return ['put ', some(noun(cards, 'card')), deep ? ` ${deep}` : ' into the library'];
    }
    // One that enters as a copy keeps its own name here (CR 707.5).
    case 'battlefield': return did.words && cards.length === 1 && seen(cards[0]!) ? ['put ', { oracle_id: cards[0].oracle_id!, shows: 'front' }, ' onto the battlefield', ...did.words]
      : ['put ', some(noun(cards, 'permanent')), ' onto the battlefield'];
    case 'countered': return ['countered ', cards.length === 1 ? cardPart(cards[0]!) : group.length === 1 ? 'an ability' : plural(group.length, 'spell')];
    default: return null;
  }
}

function playerActPhrase(
  group: readonly LogEntry[],
  did: Did,
  player: number,
  cards: readonly Card[],
  n: number,
  by: number | null,
  first: boolean,
  acted: ActedFn,
  who: (p: number) => string,
  card: CardCountFn,
): Phrase | null {
  switch (did.what) {
    case 'control': return acted((x, each) => ['gained control of ', card(noun(cards, 'permanent'), x, each)], 'gained control of permanents');
    case 'created': return by === null ? acted((x, each) => [`created ${plural(x, 'token')}${each}`], 'created tokens') : [`${first ? 'created ' : ''}${plural(n, 'token')}`];
    case 'life': return did.phrase ? acted(() => did.phrase!, did.phrase.join('')) : acted((x, each) => [`${did.n! > 0 ? 'gained' : 'lost'} ${x} life${each}`], did.n! > 0 ? 'gained life' : 'lost life');
    case 'drew': return acted((x, each) => [`drew ${x === 1 ? 'a card' : `${x} cards`}${each}`], 'drew cards');
    case 'discarded': return acted((x, each) => ['discarded ', card('card', x, each)], 'discarded cards');
    case 'sacrificed': return acted((x, each) => ['sacrificed ', card(noun(cards, 'permanent'), x, each)], 'sacrificed permanents');
    case 'milled': return acted((x, each) => [`milled ${plural(x, 'card')}${each}`], 'milled cards');
    case 'binned': return acted((x, each) => ['put ', card('card', x, each), ' into the graveyard'], 'put cards into the graveyard');
    case 'hand': return acted((x, each) => ['put ', x === 1 && !cards.length ? `a card${each}` : card('card', x, each), ' into hand'], 'put cards into hand');
    case 'accepted': case 'declined': return did.phrase && group.length === 1 ? [who(player), ...did.phrase]
      : acted(() => [did.what === 'declined' ? 'declined' : 'said yes'], did.what === 'declined' ? 'declined' : 'said yes');
    case 'scheduled': return acted((x, each) => [changeWords(did.change!, x, each)], changeWords(did.change!));
    default: return null;
  }
}

function countersPhrase(group: readonly LogEntry[], did: Did, cards: readonly Card[], n: number, acted: ActedFn): Phrase {
  const got = (x: number, each: string) => `${did.n! > 0 ? 'got' : 'lost'} ${plural(x, `${did.counter} counter`)}${each}`;
  if (!did.cards) return acted((x, each) => [got(x, each)], got(Math.abs(n), ''));
  // A card that got some twice (proliferate twice) counts once, with all it got.
  const on = new Map<string, { readonly card: Card; n: number }>();
  for (const { did: d } of group) for (const c of d!.cards!) {
    const key = seen(c) ? c.handle : c.oracle_id, at = on.get(key) ?? { card: c, n: 0 };
    on.set(key, { ...at, n: at.n + Math.abs(d!.n!) / d!.cards!.length });
  }
  const each = [...on.values()], same = each.every((o) => o.n === each[0]!.n);
  if (each.length === 1) return [cardPart(each[0]!.card), ` ${got(each[0]!.n, '')}`];
  return [`${plural(each.length, noun(cards, 'permanent'))} ${same ? got(each[0]!.n, ' each') : got(Math.abs(n), '')}`];
}

/** One kind of outcome as a phrase: one card by name, several as a count; acts of player `by` go unnamed. */
function phrase(group: readonly LogEntry[], by: number | null, view: View, first: boolean): Phrase {
  const { did, player, parts } = group[0]!, who = (p: number) => (p === by ? '' : `${seatWords(view, p)} `);
  const own = (): Phrase => (typeof parts[0] === 'string' ? [`${who(player)}${lower(parts[0])}`, ...parts.slice(1)] : parts);
  if (!did) return own();
  const cards = group.flatMap((e) => e.did!.cards ?? []), n = group.reduce((sum, e) => sum + (e.did!.n ?? e.did!.cards?.length ?? 0), 0);
  /** An act by its players: "Seat 2 drew 2 cards", "3 players drew 7 cards each". */
  const acted: ActedFn = (words, uneven) => {
    const each = new Map<number, number>();
    for (const e of group) each.set(e.player, (each.get(e.player) ?? 0) + Math.abs(e.did!.n ?? e.did!.cards?.length ?? 1));
    if (each.size === 1) return [who(player), ...words([...each.values()][0]!, '')];
    return [`${each.size} players `, ...(new Set(each.values()).size === 1 ? words([...each.values()][0]!, ' each') : [uneven])];
  };
  const card: CardCountFn = (kind, count, each) => (count === 1 && cards.length === 1 && !each ? cardPart(cards[0]!) : `${plural(count, kind)}${each}`);
  const moved = zoneMovePhrase(group, did, cards, n);
  if (moved) return moved;
  const act = playerActPhrase(group, did, player, cards, n, by, first, acted, who, card);
  if (act) return act;
  switch (did.what) {
    case 'copied': return cards.length === 1 ? own() : [plural(cards.length, noun(cards, 'permanent')), ' became copies'];
    case 'counters': return countersPhrase(group, did, cards, n, acted);
    case 'day_night': case 'gained': return did.phrase!;
    case 'prevented': return [`${n} damage prevented`];
    // The count for each outcome, the most votes first.
    case 'voted': {
      const cast = new Map<string, number>();
      for (const e of group) { const option = String(e.did!.phrase![0]); cast.set(option, (cast.get(option) ?? 0) + 1); }
      return group.length === 1 ? own() : [[...cast].sort(([, a], [, b]) => b - a).map(([option, n], i) => `${i ? n : plural(n, 'vote')} for ${option}`).join(', ')];
    }
    case 'keyword': case 'mana': return typeof did.phrase![0] === 'string' ? [who(player), ...did.phrase!] : did.phrase!;
    // Several players' shuffles lead with their own names.
    case 'shuffled': return did.phrase ?? own();
    case 'revealed': case 'piles': return did.phrase ? [who(player), ...did.phrase] : own();
    default: return did.words ? [cards.length === 1 ? cardPart(cards[0]!) : plural(cards.length, did.what === 'died' ? 'creature' : noun(cards, 'permanent')), ...led(did.words, cards.length, false).slice(0, 1)] : own();
  }
}
