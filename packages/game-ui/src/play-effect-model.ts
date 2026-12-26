import type { PlayCard, PlayIconName, PlayPile, PlayTableModel, PlayZone } from './play-model.ts';

/** When an ongoing effect ends, for grouping: this turn, this combat, at a
 * player's next turn, once a condition stops holding, or not on its own. */
export type PlayEffectEnds = 'turn' | 'combat' | 'until' | 'while' | 'ongoing';

/** The display order of effect groups. */
export const PLAY_EFFECT_ENDS: readonly PlayEffectEnds[] = ['turn', 'combat', 'until', 'while', 'ongoing'];

/** One ongoing effect, as plain display data the host renders from its
 * rules source. */
export interface PlayEffect {
  readonly id: string;
  /** What it does, tersely: `+3/+3`, `Can't attack or block`. */
  readonly text: string;
  /** Its controller's name when another player's: their "you" in `text`. */
  readonly by?: string | null;
  /** Its source; `id` is the source's card on the table, when it is there. */
  readonly source: { readonly name: string; readonly image?: string | null; readonly id?: string | null; readonly copies?: readonly string[] };
  /** What it applies to, after the source's name: `Baneslayer Angel`, `everyone`. */
  readonly affects?: string | null;
  readonly ends: PlayEffectEnds;
  /** Its group heading: `This turn`, `Until Seat 2's next turn`. */
  readonly endsLabel: string;
  /** The same, inline: `this turn`. */
  readonly duration: string;
  /** Applies nothing yet. */
  readonly pending?: boolean;
  /** Whether a static ability's condition holds now, as the host reports it. */
  readonly holds?: boolean | null;
  /** What it gives that a card does not have now: `no hexproof now`. */
  readonly unmet?: string;
  /** That line for each card it misses, by card id. */
  readonly unmetOn?: Readonly<Record<string, string>>;
  /** The cards and seats it applies to. */
  readonly cards?: readonly string[];
  readonly seats?: readonly string[];
  /** It applies to the whole table rather than to cards or players. */
  readonly table?: boolean;
  /** How the effect shows as a mark: a glyph and whether it helps or hinders. */
  readonly mark?: PlayEffectMark;
}

export interface PlayEffectMark {
  readonly icon: PlayIconName;
  readonly tone: 'good' | 'bad' | 'accent' | 'neutral';
}

/** One mark per glyph and tone, in first-seen order, holding its effects. */
export function markGroups(effects: readonly PlayEffect[]): { readonly key: string; readonly mark: PlayEffectMark; readonly effects: readonly PlayEffect[] }[] {
  const groups = new Map<string, { key: string; mark: PlayEffectMark; effects: PlayEffect[] }>();
  for (const effect of effects) {
    const mark = effect.mark ?? { icon: 'more', tone: 'neutral' };
    const key = `${mark.icon}:${mark.tone}`;
    const group = groups.get(key) ?? { key, mark, effects: [] };
    group.effects.push(effect);
    groups.set(key, group);
  }
  return [...groups.values()];
}

/** Effects by when they end, in display order: groups follow
 * `PLAY_EFFECT_ENDS`, then each heading's first appearance. */
export function groupEffects(effects: readonly PlayEffect[]): { readonly label: string; readonly effects: readonly PlayEffect[] }[] {
  const groups = new Map<string, { ends: PlayEffectEnds; label: string; effects: PlayEffect[] }>();
  for (const effect of effects) {
    const key = `${effect.ends}\u0000${effect.endsLabel}`;
    const group = groups.get(key) ?? { ends: effect.ends, label: effect.endsLabel, effects: [] };
    group.effects.push(effect);
    groups.set(key, group);
  }
  return [...groups.values()].sort((a, b) => PLAY_EFFECT_ENDS.indexOf(a.ends) - PLAY_EFFECT_ENDS.indexOf(b.ends))
    .map(({ label, effects }) => ({ label, effects }));
}

/** All the sources to light for a panel line, including its other copies. */
export const effectSources = ({ source }: Pick<PlayEffect, 'source'>) => source.copies ?? (source.id ? [source.id] : []);

/** The board that shows an effect: the first battlefield holding a card it
 * applies to (or its source), else the first seat whose piles or command
 * zone hold one (the table lights the pile), else the first player it
 * applies to. Null is the viewer's own board; undefined, no board. */
export function effectBoard(model: PlayTableModel, effect: PlayEffect): string | null | undefined {
  const ids = [...(effect.cards ?? []), ...effectSources(effect)];
  const board = (seat: string) => seat === ownSeat(model) ? null : seat;
  const boards = boardSeats(model);
  for (const id of ids) {
    const seat = boards.get(id);
    if (seat !== undefined) return board(seat);
  }
  for (const seat of [{ id: ownSeat(model), piles: model.piles, zones: model.player.zones }, ...(model.opponents ?? []).filter((s) => s.battlefield && !s.out)]) {
    const held = closedIds(seat);
    if (ids.some((id) => held.includes(id))) return board(seat.id);
  }
  const seats = model.opponents ?? [];
  for (const id of effect.seats ?? []) {
    if (id === ownSeat(model)) return null;
    const seat = seats.find((s) => s.id === id);
    if (seat?.battlefield && !seat.out) return seat.id;
  }
  return undefined;
}

/** The objects a seat holds off its battlefield: its piles' and command zone's. */
export function closedIds(seat: { readonly piles?: readonly PlayPile[] | undefined; readonly zones?: readonly PlayZone[] | undefined }): (string | undefined)[] {
  return [...(seat.piles ?? []).flatMap((pile) => [pile.top?.id, ...pile.ids ?? []]), ...(seat.zones ?? []).flatMap((zone) => zone.cards.map((card) => card.id))];
}

/** The player's own chip id in the band. */
function ownSeat(model: PlayTableModel): string {
  return model.player.id ?? 'player';
}

/** Each battlefield card's board, by card id: the player's own chip id or a seat's. */
export function boardSeats(model: PlayTableModel): Map<string, string> {
  const boards = new Map<string, string>();
  const add = (seat: string) => (card: PlayCard) => { boards.set(card.id, seat); card.attachments?.forEach(add(seat)); };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add(ownSeat(model)));
  for (const seat of model.opponents ?? []) {
    for (const row of seat.battlefield ?? []) for (const lane of row) lane.cards.forEach(add(seat.id));
  }
  return boards;
}

/** A card attached to the player `seat`, and the name of whose it is. */
export interface PlayAttached { readonly card: PlayCard; readonly seat: string; readonly by: string }

/** Every card on the battlefield attached to a player, in table order. */
export function playerAttachments(model: PlayTableModel): PlayAttached[] {
  const names = new Map([[ownSeat(model), model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]);
  const found: PlayAttached[] = [];
  const add = (area: string) => (card: PlayCard) => {
    if (card.enchanting) found.push({ card, seat: card.enchanting.seat, by: names.get(card.seat ?? area) ?? '' });
    card.attachments?.forEach(add(area));
  };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add(ownSeat(model)));
  for (const seat of model.opponents ?? []) for (const row of seat.battlefield ?? []) for (const lane of row) lane.cards.forEach(add(seat.id));
  return found;
}

/** What a seat's mark says of the cards attached to it: "Curse", "3 Curses",
 * "2 Auras" once one is not a Curse, "2 attached" once one is neither. */
export function attachedWords(cards: readonly PlayAttached[]): string {
  const kinds = cards.map(({ card }) => card.enchanting?.kind);
  const word = kinds.every((kind) => kind === 'curse') ? 'Curse' : kinds.every(Boolean) ? 'Aura' : null;
  return !word ? `${cards.length} attached` : cards.length === 1 ? word : `${cards.length} ${word}s`;
}

/** A source's effects that read alike (the same words, both pending or
 * not, and the same `more`), such as one trigger resolved three times: one
 * line with its count. */
export function alike(group: readonly PlayEffect[], more: (effect: PlayEffect) => string = () => ''): { key: string; effect: PlayEffect; count: number; all: PlayEffect[] }[] {
  const lines = new Map<string, { key: string; effect: PlayEffect; count: number; all: PlayEffect[] }>();
  for (const effect of group) {
    const key = alikeKey(effect, more), line = lines.get(key);
    if (line) { line.count += 1; line.all.push(effect); } else lines.set(key, { key, effect, count: 1, all: [effect] });
  }
  return [...lines.values()];
}
const alikeKey = (effect: PlayEffect, more: (effect: PlayEffect) => string) => `${effect.text}\u0000${effect.pending ? 1 : 0}\u0000${more(effect)}`;

/** The rest of what a side panel line shows: alike there means the same whole line. */
export const panelLine = (effect: PlayEffect) => [effect.by, effect.source.name, effect.affects, effect.unmet, effect.holds ?? ''].join('\u0000');

/** The side panel line holding effect `id`, as it is now, its alike effects
 * joined: what the table lights while that line is pointed at. Null once
 * the effect has gone. */
export function effectLine(effects: readonly PlayEffect[], id: string): PlayEffect | null {
  const one = effects.find((effect) => effect.id === id);
  if (!one) return null;
  const key = alikeKey(one, panelLine);
  return joined(effects.filter((effect) => effect.ends === one.ends && effect.endsLabel === one.endsLabel && alikeKey(effect, panelLine) === key));
}

/** A line's effects as one, applying to all their cards and players. */
export function joined(all: readonly PlayEffect[]): PlayEffect {
  const [first] = all;
  if (all.length === 1) return first!;
  return { ...first!, source: { ...first!.source, copies: [...new Set(all.flatMap(effectSources))] },
    cards: [...new Set(all.flatMap((effect) => effect.cards ?? []))], seats: [...new Set(all.flatMap((effect) => effect.seats ?? []))],
    table: all.some((effect) => effect.table) };
}

/** The words before "on now" under a card preview: its ability word, else
 * its "as long as" clause without punctuation, else the ability's own text. */
export function staticLabel(text: string): string {
  const word = /^([^—.,:({"\n]+?) — /.exec(text)?.[1];
  if (word) return word;
  const clause = /\bas long as [^,.;(\n]+/i.exec(text)?.[0].trim();
  return clause ? clause[0]!.toUpperCase() + clause.slice(1) : text;
}
