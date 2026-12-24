import type { PlayEffect, PlayEffectEnds, PlayEffectMark } from '@multiverse/game-ui';
import type { View } from './live-printings.ts';

/** Ongoing effects as core states them (CR 611, 613, 614, 615). */
export type VisibleEffect = NonNullable<View['effects']>[number];
/** What names an effect's source: its current handle, and what core names it as. */
type SourceRef = { readonly source?: { readonly current: string | null } | null } & Partial<Pick<VisibleEffect['origin'], 'oracle_id' | 'source_oracle_id' | 'source_name'>>;

/** What the renderer may name: the table's players and the objects this
 * viewer is permitted to see. */
export interface EffectNames {
  readonly viewer: number;
  /** The current turn number. */
  readonly turn: number;
  /** The active player, or null before the first turn. */
  readonly active: number | null;
  /** Every player in the view. */
  readonly players: readonly number[];
  /** `You` or `Seat N`. */
  player(player: number): string;
  /** A visible object's name, or null when it is gone or unseen. */
  object(handle: string): string | null;
  /** What core's words call a two-faced token, whichever side is up; null for anything else. */
  twoFaced?(handle: string): string | null;
  /** A visible object's zone (`battlefield`, `exile`, …), or null when unseen. */
  zone(handle: string): string | null;
  /** Whether a visible object's identity is hidden from the viewer (face down, CR 708; or no published card). */
  hidden?(handle: string): boolean;
  qualities?(handle: string): readonly string[] | null;
  /** A printed card's name by `oracle_id`, or null when it is unknown. */
  oracle(oracleId: string): string | null;
  /** An effect's source as the table shows it. */
  source(origin: SourceRef): PlayEffect['source'];
  /** A handle's card on the table, for lighting. */
  card?(handle: string): string;
}

/** The ongoing effects, as display rows. What one source gives the same
 * players for the same time is one row. */
export function liveEffects(effects: readonly VisibleEffect[], names: EffectNames): PlayEffect[] {
  return byPlayerRule(effects).map(([effect, ...more]) => liveEffect(effect, names, more));
}

/** The effects in order, those one row says together as one group. */
function byPlayerRule(effects: readonly VisibleEffect[]): (readonly [VisibleEffect, ...VisibleEffect[]])[] {
  const rows = new Map<string, [VisibleEffect, ...VisibleEffect[]]>();
  for (const effect of effects) {
    const key = effect.player_rule
      ? JSON.stringify([effect.origin, effect.duration, effect.players ?? []]) : effect.handle;
    const row = rows.get(key);
    if (row) row.push(effect); else rows.set(key, [effect]);
  }
  return [...rows.values()];
}

/** What these effects newly give or forbid players, for the log: whom
 * (`every`: all of them), what and for how long. Only what reads exactly. */
export function playerRules(effects: readonly VisibleEffect[], names: EffectNames): { players: readonly number[]; every: boolean; does: string; lasts: string }[] {
  return byPlayerRule(effects.filter((e) => e.player_rule != null)).flatMap((group) => {
    const [first] = group;
    const rule = first?.player_rule;
    if (!first || !rule) return [];
    const players = first.players ?? [];
    const does = list([...new Set(group.map((e) => e.player_rule!.does))]);
    return [{ players, every: rule.every ?? false, does, lasts: effectDuration(first, names).inline }];
  });
}

/** Keywords core gives together with the ability each stands for (compose/keywords/recipes.rs). */
const CARRIES = /\b(?:afflict|afterlife|annihilator|battle cry|bushido|cumulative upkeep|decayed|dethrone|echo|evolve|exalted|extort|fabricate|firebending|flanking|frenzy|graft|increment|ingest|melee|mentor|mobilize|modular|myriad|persist|poisonous|provoke|prowess|rampage|soulshift|training|undying|ward)\b/gi;
/** Core's words for an effect, without the "gains an ability" that only repeats a keyword just named. */
export function effectWords({ text }: Pick<VisibleEffect, 'text'>): string {
  let said = 0;
  return text.split(', ').filter((part) => {
    if (/^gains? an ability$/i.test(part)) return said-- <= 0;
    said = Math.max(said, 0) + (part.match(CARRIES)?.length ?? 0);
    return true;
  }).join(', ');
}
/** CR 903.9: what the commander question can't say from its own words: what waits on the card (a
 * delayed trigger core names it in, CR 603.7) and whether that brings it back, else a move core
 * asks about before it happens. Core names no source for the move itself. */
export function commanderNote({ object, destination }: { readonly object: string | null; readonly destination: { readonly zone: string } },
  effects: readonly VisibleEffect[], source: (effect: string) => string | undefined): string | null {
  const waits = object ? effects.find((e) => e.kind === 'delayed_trigger' && e.cards?.includes(object)) : undefined;
  if (waits) {
    const at = /^At the beginning of (the next [a-z ]+), return (?:that card|that creature|it) to the battlefield\b/.exec(waits.text)?.[1];
    return [source(waits.handle), at ? `returns at ${at}` : waits.text].filter(Boolean).join(' · ');
  }
  return destination.zone === 'hand' || destination.zone === 'library' ? `On its way to your ${destination.zone}` : null;
}

/** A regeneration shield (CR 701.19a), which core lists as an effect of its own. */
export const isRegeneration = (effect: VisibleEffect) => effect.kind === 'other' && effect.text === 'Regeneration shield';

export function liveEffect(effect: VisibleEffect, names: EffectNames, more: readonly VisibleEffect[] = []): PlayEffect {
  const source = names.source(effect.origin);
  const ends = effectDuration(effect, names);
  const card = (handle: string) => names.card?.(handle) ?? handle;
  const delayed = effect.kind === 'delayed_trigger';
  const pending = delayed || ('pending' in effect.duration && effect.duration.pending);
  const players = effect.players ?? [];
  const grouped = more.length > 0 && effect.player_rule != null;
  const text = grouped ? groupedPlayerText([effect, ...more], names) : effectWords(effect);
  // An effect on its own source alone reads "→ itself", not its name twice; the host
  // words a copy of a Room "Unidentified card" where the table can name it.
  const own = effect.origin.source?.current ?? null, only = effect.cards?.length === 1 ? effect.cards[0]! : null;
  // A turned token reads by the side that is up, as its card does (CR 111.10i).
  const affected = only && effect.affects && effect.affects === names.twoFaced?.(only) ? names.object(only) : effect.affects ?? null;
  const itself = !delayed && !!own && only === own && (affected === names.object(own) || affected === 'Unidentified card');
  const affects = grouped
    ? (effect.player_rule!.every ? 'everyone' : null)
    : itself ? 'itself' : affected;
  const unmet = effect.unmet ? {
    unmet: effect.unmet,
    unmetOn: Object.fromEntries((effect.unmet_on ?? []).map(({ object, text: line }) => [card(object), line])),
  } : {};
  return {
    id: effect.handle,
    text,
    source,
    by: byOther(effect.origin.controller, names),
    affects,
    ends: ends.ends,
    endsLabel: ends.label,
    duration: ends.inline,
    ...(pending ? { pending: true } : {}),
    ...unmet,
    cards: (effect.cards ?? []).map(card),
    ...(delayed ? {} : { seats: players.map((player) => `seat:${player}`) }),
    ...(effect.table ? { table: true } : {}),
    mark: oneMark([effect, ...more].map((e) => e.mark)),
  };
}

function groupedPlayerText(rules: readonly VisibleEffect[], names: EffectNames): string {
  const first = rules[0]!;
  const does = list([...new Set(rules.map((e) => e.player_rule!.does))]);
  if (first.player_rule!.every) return `Players ${does}`;
  const who = (first.players ?? []).map((player, at) => (at > 0 && player === names.viewer ? 'you' : names.player(player)));
  return `${list(who)} ${does}`;
}

/** The mark its effects share; a mix is a neutral change mark. */
const oneMark = ([first, ...rest]: readonly PlayEffectMark[]): PlayEffectMark =>
  first && rest.every((mark) => mark.icon === first.icon && mark.tone === first.tone) ? first : { icon: 'shift', tone: 'neutral' };

/** Another seat's effect names its controller: its oracle "you" is theirs. */
export const byOther = (controller: number, names: EffectNames) => controller === names.viewer ? null : names.player(controller);

/** CR 702.16a: non-color protection qualities as rules text. */
export function protectionText(qualities: readonly string[]): string {
  if (!qualities.length || qualities.some((part) => !part)) return 'protection from a quality';
  return `protection ${list(qualities.map((part) => `from ${part}`))}`;
}

export function effectDuration(effect: VisibleEffect, names: EffectNames): { ends: PlayEffectEnds; label: string; inline: string } {
  const at = (ends: PlayEffectEnds, label: string) => ({ ends, label, inline: label === 'Ongoing' ? 'ongoing' : lower(label) });
  const d = effect.duration;
  if (effect.kind === 'delayed_trigger' && d.duration === 'indefinite') return at('until', 'When it triggers');
  switch (d.duration) {
    case 'end_of_turn':
      return at('turn', d.turn === names.turn ? 'This turn' : `Until end of turn ${d.turn}`);
    case 'end_of_combat':
      return at('combat', d.turn === names.turn ? 'This combat' : `Until end of combat, turn ${d.turn}`);
    case 'until_turn_of':
      return at('until', `Until ${possessive(d.player, names)} next turn`);
    case 'through_turn_of':
      return d.player === names.active && d.turn < names.turn
        ? at('turn', 'This turn') : at('until', `Through ${possessive(d.player, names)} next turn`);
    case 'until_step_of':
      return at('until', `Until ${possessive(d.player, names)} next ${d.step}`);
    case 'during_next_turn_of':
      return d.pending ? at('until', `During ${possessive(d.player, names)} next turn`) : at('turn', 'This turn');
    case 'as_long_as':
      return at('while', `While ${d.condition ?? 'a condition holds'}`);
    case 'indefinite':
      if (effect.kind === 'player_rule') return at('ongoing', 'For the rest of the game');
      if (effect.kind === 'untap_skip_next') return at('until', 'Through its controller’s next untap step');
      return at('ongoing', 'Ongoing');
    default: {
      const unknown: never = d;
      return unknown;
    }
  }
}

function possessive(player: number, names: EffectNames): string {
  return player === names.viewer ? 'your' : `${names.player(player)}’s`;
}

function list(items: readonly string[]): string {
  return items.length <= 2 ? items.join(' and ') : `${items.slice(0, -1).join(', ')} and ${items.at(-1)}`;
}

function lower(text: string): string {
  return text ? text[0]!.toLowerCase() + text.slice(1) : text;
}
