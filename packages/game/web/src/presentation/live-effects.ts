import { counterName } from './counter-name.ts';
import type { PlayEffect, PlayEffectEnds, PlayEffectMark } from '@multiverse/game-ui';
import type { View } from './live-play.ts';

/** Ongoing effects as core states them (CR 611, 613, 614, 615). */
export type VisibleEffect = NonNullable<View['effects']>[number];
/** CR 603.7: a delayed trigger waiting for its event; every other arm is a
 * resolved effect with an origin and a duration. */
type Delayed = Extract<VisibleEffect, { effect: 'delayed_trigger' }>;
type Resolved = Exclude<VisibleEffect, Delayed>;
/** What names an effect's source: its current handle and printed card. */
type SourceRef = { readonly source: { readonly current: string | null }; readonly oracle_id?: string | null };
type Target = { readonly announced: string; readonly current: string | null };
type Duration = Resolved['duration'];
type Arm<K extends Resolved['effect']> = Extract<Resolved, { effect: K }>;
type Cond = Extract<Duration, { duration: 'as_long_as' }>['cond'];
type Pred = NonNullable<Arm<'play_permission'>['filter']>;
type Atom = Pred[number];
type Ref = Extract<Atom, { atom: 'is' }>['object'];
type PlayerExpr = Extract<Atom, { atom: 'controlled_by' }>['player'];
type ZoneExpr = Arm<'move_replacement'>['to'];
type Destination = Arm<'move_replacement'>['instead'];
type Requirement = Arm<'combat_prohibition'>['restriction'];
type Change = Arm<'continuous'>['changes'][number];
type CardKind = Extract<Atom, { atom: 'type' }>['kind'];
type Keyword = Extract<Atom, { atom: 'keyword' }>['keyword'];
type Color = Extract<Atom, { atom: 'color' }>['color'];
type HistoryZone = NonNullable<Arm<'spell_rule'>['from']>;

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
  /** A visible object's zone (`battlefield`, `exile`, …), or null when unseen. */
  zone(handle: string): string | null;
  /** Whether a visible object's identity is hidden from the viewer (face down, CR 708; or no published card). */
  hidden?(handle: string): boolean;
  /** A battlefield permanent's current keywords, or null elsewhere or unseen. */
  keywords?(handle: string): readonly string[] | null;
  qualities?(handle: string): readonly Pred[] | null;
  /** A printed card's name by `oracle_id`, or null when it is unknown. */
  oracle(oracleId: string): string | null;
  /** An effect's source as the table shows it. */
  source(origin: SourceRef): PlayEffect['source'];
  /** A handle's card on the table, for lighting. */
  card?(handle: string): string;
}

/** What a player has, or can't do, for a while. */
type PlayerRule = Arm<'player_keywords' | 'maximum_hand_size' | 'player_restriction'>;
const isPlayerRule = (effect: VisibleEffect): effect is PlayerRule =>
  effect.effect === 'player_keywords' || effect.effect === 'maximum_hand_size' || effect.effect === 'player_restriction';

/** The ongoing effects, as display rows. Every phrase comes from the
 * structured effect; a shape that cannot be said exactly reads as a short
 * generic phrase naming its source, never a guess. What one source gives the
 * same players for the same time is one row. */
export function liveEffects(effects: readonly VisibleEffect[], names: EffectNames): PlayEffect[] {
  return byPlayerRule(effects, names).map(([effect, ...more]) => liveEffect(effect, names, effects, more));
}

/** The effects in order, those one row says together as one group. */
function byPlayerRule(effects: readonly VisibleEffect[], names: EffectNames): (readonly [VisibleEffect, ...VisibleEffect[]])[] {
  const rows = new Map<string, [VisibleEffect, ...VisibleEffect[]]>();
  for (const effect of effects) {
    const key = isPlayerRule(effect) && playerPredicate(effect, names) !== null
      ? JSON.stringify([effect.origin, effect.duration, effect.players]) : effect.handle;
    const row = rows.get(key);
    if (row) row.push(effect); else rows.set(key, [effect]);
  }
  return [...rows.values()];
}

/** What these effects newly give or forbid players, for the log: whom
 * (`every`: all of them), what and for how long. Only what reads exactly. */
export function playerRules(effects: readonly VisibleEffect[], names: EffectNames): { players: readonly number[]; every: boolean; does: string; lasts: string }[] {
  return byPlayerRule(effects.filter(isPlayerRule), names).flatMap((group) => {
    const rules = group.filter(isPlayerRule), [first] = rules, does = playerPredicates(rules, names);
    return first && does !== null ? [{ players: first.players, every: everyPlayer(first.players, names), does, lasts: effectDuration(first, names, '').inline }] : [];
  });
}

export function liveEffect(effect: VisibleEffect, names: EffectNames, all: readonly VisibleEffect[] = [], more: readonly VisibleEffect[] = []): PlayEffect {
  if (effect.effect === 'delayed_trigger') return delayedTrigger(effect, names);
  const source = names.source(effect.origin);
  const ends = effectDuration(effect, names, source.name);
  const said = effectBody(effect, names, source.name, more);
  const card = (handle: string) => names.card?.(handle) ?? handle;
  // An effect on its own source alone reads "→ itself", not its name twice.
  const pending = effect.duration.duration === 'as_long_as' && effect.duration.pending;
  const unmet = effect.effect === 'continuous' && !pending ? unmetKeywords(effect, names, all) : null;
  const own = effect.origin.source.current, itself = !!own && said.cards?.length === 1 && said.cards[0] === own && said.affects === names.object(own);
  return {
    id: effect.handle,
    text: said.text,
    source,
    by: byOther(effect.origin.controller, names),
    affects: itself ? 'itself' : said.affects ?? null,
    ends: ends.ends,
    endsLabel: ends.label,
    duration: ends.inline,
    ...(pending ? { pending: true } : {}),
    ...(unmet ? { unmet: unmet.text, unmetOn: Object.fromEntries(unmet.on.map(([handle, text]) => [card(handle), text])) } : {}),
    cards: (said.cards ?? []).map(card),
    seats: (said.players ?? []).map((player) => `seat:${player}`),
    ...(said.table ? { table: true } : {}),
    mark: oneMark([effect, ...more].map(effectMark)),
  };
}

/** The mark its effects share; a mix is a neutral change mark. */
const oneMark = ([first, ...rest]: readonly PlayEffectMark[]): PlayEffectMark =>
  first && rest.every((mark) => mark.icon === first.icon && mark.tone === first.tone) ? first : { icon: 'shift', tone: 'neutral' };

/** Keywords the effect grants that core does not list on its target now, as
 * "no hexproof now". Its cause is named only when another effect on that
 * target says it can't have the keyword. `on` is each target's own line. */
function unmetKeywords(effect: Arm<'continuous'>, names: EffectNames, all: readonly VisibleEffect[]): { text: string; on: [string, string][] } | null {
  const given = effect.changes.flatMap((change) => change.change === 'add_keywords' ? change.keywords : []);
  const qualities = effect.changes.flatMap((change) => change.change === 'quality_protection' ? change.qualities : []);
  const shown = effect.targets.flatMap((target) => target.current ? [target.current] : []);
  const says = new Map<string, string[]>();
  for (const handle of given.length ? shown : []) {
    const has = names.keywords?.(handle);
    const missing = has ? given.filter((word) => !has.includes(word)) : [];
    if (!missing.length) continue;
    const causes = all.flatMap((other) => other.effect === 'continuous' && other.targets.some((target) => target.current === handle)
      && other.changes.some((change) => change.change === 'forbid_keywords' && missing.every((word) => change.keywords.includes(word)))
      ? [names.source(other.origin).name] : []);
    const text = `no ${alternatives(granted(missing))} now${causes.length ? ` (${list([...new Set(causes)])})` : ''}`;
    says.set(text, [...says.get(text) ?? [], handle]);
  }
  for (const handle of qualities.length ? shown : []) {
    const held = names.qualities?.(handle);
    if (!held) continue;
    const missing = qualities.filter((q) => !held.some((current) => JSON.stringify(current) === JSON.stringify(q)));
    if (!missing.length) continue;
    const text = `no ${protectionText(missing)} now`;
    says.set(text, [...says.get(text) ?? [], handle]);
  }
  const lines = [...says].map(([text, on]) => on.length === shown.length ? capital(text)
    : `${on.length === 1 ? names.object(on[0]!) : `${on.length} permanents`}: ${text}`);
  if (!lines.length) return null;
  const own = (handle: string) => [...says].flatMap(([text, on]) => on.includes(handle) ? [text] : []).join('; ');
  return { text: lines.join('; '), on: shown.flatMap((handle): [string, string][] => own(handle) ? [[handle, capital(own(handle))]] : []) };
}

/** Another seat's effect names its controller: its oracle "you" is theirs. */
export const byOther = (controller: number, names: EffectNames) => controller === names.viewer ? null : names.player(controller);

/** CR 603.7, 603.7d-e: a delayed trigger waits for its event; it applies
 * nothing until then. Its text is the creating line, else its event as core
 * states it; never a guessed firing time. It lights the objects it will act
 * on (CR 603.7c): permanents only when all are on the battlefield, since a
 * token is no card (CR 110.1, 111.1). */
function delayedTrigger(effect: Delayed, names: EffectNames): PlayEffect {
  const source = names.source({ source: { current: effect.source }, oracle_id: effect.oracle_id ?? null });
  const label = 'When it triggers';
  const cards = effect.targets.flatMap((target) => target.current ? [target.current] : []);
  const noun = cards.every((card) => names.zone(card) === 'battlefield') ? 'permanents' : 'cards';
  return {
    id: effect.handle,
    text: effect.text ?? delayedEvent(effect, names),
    source,
    by: byOther(effect.controller, names),
    cards,
    affects: cards.length === 1 ? names.object(cards[0]!) : cards.length ? `${cards.length} ${noun}` : null,
    ends: 'until',
    endsLabel: label,
    duration: lower(label),
    pending: true,
    mark: effectMark(effect),
  };
}

/** CR 603.7c: a step watch reads as cards print it ("at the beginning of
 * the next end step"); any other event, or a step of a player the pattern
 * doesn't pin, only by its kind. */
function delayedEvent(effect: Delayed, names: EffectNames): string {
  const { pattern, next_turn_only: nextTurn, this_turn: thisTurn } = effect.event;
  if (pattern.event === 'step_begins') {
    const anyone = pattern.active.player === 'each_player', mine = controllerOf(pattern.active, effect);
    const whose = anyone ? (thisTurn ? 'this turn’s' : nextTurn ? 'the next turn’s' : 'the next')
      : mine === null || thisTurn || nextTurn ? null : `${possessive(mine, names)} next`;
    // CR 507.1, 511.1: "at the beginning of the next combat", "at end of combat".
    if (whose && pattern.step === 'end_of_combat') return `At ${whose} end of combat`;
    if (whose) return `At the beginning of ${whose} ${pattern.step === 'beginning_of_combat' ? 'combat' : stepName(pattern.step)}`;
  }
  return `Delayed trigger: ${pattern.event.replaceAll('_', ' ')}`;
}

/** The glyph and tone an effect's mark takes, from its shape alone: whether
 * it raises, lowers, locks, bans, shields, moves or permits. A shape with no
 * clear direction is a neutral change mark. */
export function effectMark(effect: VisibleEffect): PlayEffectMark {
  const mark = (icon: PlayEffectMark['icon'], tone: PlayEffectMark['tone']): PlayEffectMark => ({ icon, tone });
  switch (effect.effect) {
    case 'regeneration_shield': return mark('shield', 'accent');
    case 'prevent_damage': return mark('shield', 'good');
    case 'activation_prohibition': return mark('lock', 'bad');
    case 'untap_skip': return mark('lock', 'bad');
    case 'move_replacement': return mark('shift', 'accent');
    case 'additional_land_plays': return mark('plus', 'good');
    case 'damage_cant_be_prevented': return mark('bolt', 'bad');
    case 'play_permission': return mark('play', 'accent');
    case 'spell_rule': return mark('plus', 'good');
    case 'copy': return mark('shift', 'neutral');
    case 'delayed_trigger': return mark('more', 'neutral');
    case 'player_keywords': return mark('shield', 'good');
    case 'maximum_hand_size': return mark('shift', 'neutral');
    case 'player_restriction':
      if (typeof effect.action === 'object') return mark('ban', 'bad');
      return effect.action === 'gain_life' ? mark('nolife', 'bad') : effect.action === 'win_game' ? mark('close', 'bad') : mark('shield', 'good');
    case 'combat_prohibition': {
      const rule = effect.restriction;
      if (typeof rule === 'object' && 'attack_player' in rule) return mark('attack', 'bad');
      if (typeof rule === 'object' || rule === 'unlimited_blocks' || rule === 'cant_be_blocked' || rule === 'attack_as_though_no_defender' || rule === 'assign_as_though_unblocked') return mark('attack', 'good');
      if (rule === 'attack_each_combat') return mark('attack', 'bad');
      if (rule === 'assign_combat_damage_with_toughness') return mark('shift', 'neutral');
      return mark('ban', 'bad');
    }
    case 'continuous': {
      const ways = new Set(effect.changes.map(direction));
      const [only] = ways;
      if (ways.size !== 1) return mark('shift', 'neutral');
      return only === 'up' ? mark('up', 'good') : only === 'down' ? mark('down', 'bad') : only === 'control' ? mark('link', 'accent') : mark('shift', 'neutral');
    }
  }
}

/** Which way one layer change moves its object, where that is plain. */
function direction(change: Change): 'up' | 'down' | 'control' | 'other' {
  switch (change.change) {
    case 'power_toughness': {
      // One delta per target (CR 613.4c); a plain direction when they all agree.
      const ways = new Set(change.deltas.map((delta) => {
        const p = Number(delta.power), t = Number(delta.toughness);
        if (!Number.isFinite(p) || !Number.isFinite(t)) return 'other';
        return p >= 0 && t >= 0 && p + t > 0 ? 'up' : p <= 0 && t <= 0 && p + t < 0 ? 'down' : 'other';
      }));
      const [only] = ways;
      return ways.size === 1 && only ? only : 'other';
    }
    case 'quality_protection': return 'up';
    case 'add_keywords': return change.keywords.length ? 'up' : 'other';
    case 'grant_ability': return 'up';
    case 'remove_keywords':
    case 'forbid_keywords':
    case 'remove_all_abilities': return 'down';
    case 'controller': case 'owners': return 'control';
    default: return 'other';
  }
}

interface Said {
  readonly text: string;
  readonly affects?: string | null;
  readonly cards?: readonly string[];
  readonly players?: readonly number[];
  readonly table?: boolean;
}

/** The generic phrase for a shape the renderer does not say exactly. */
export function fallback(kind: string, source: string): string {
  return `${kind} from ${source}`;
}

function effectBody(effect: Resolved, names: EffectNames, source: string, more: readonly VisibleEffect[] = []): Said {
  const one = (target: Target) => target.current ? { cards: [target.current], affects: names.object(target.current) } : { affects: null };
  switch (effect.effect) {
    case 'regeneration_shield':
      return { text: 'Regeneration shield', ...one(effect.target) };
    case 'activation_prohibition':
      return { text: effect.abilities === 'all' ? 'Activated abilities can’t be activated' : 'Non-mana activated abilities can’t be activated',
        ...one(effect.target) };
    case 'copy': {
      const copied = effect.copied_oracle_id ? names.oracle(effect.copied_oracle_id) : null;
      return { text: copied ? `Copy of ${copied}` : fallback('Copy', source), ...one(effect.target) };
    }
    case 'untap_skip':
      return { text: `Doesn’t untap during its controller’s ${effect.next ? 'next ' : ''}untap step`, ...one(effect.target) };
    case 'move_replacement': {
      const text = moveReplacement(effect, source);
      const scope = effect.affects;
      const label = text ?? fallback('Replacement', source);
      if (scope.scope === 'target') return { text: label, ...one(scope.target) };
      const noun = nounPhrase(scope.filter, 'permanents', names, effect.origin.controller);
      if (scope.scope === 'matching') return { text: label, affects: noun, table: true };
      const cards = scope.objects.flatMap(target => target.current ? [target.current] : []);
      return { text: label, affects: noun && `${noun} dealt damage this way`, cards };
    }
    case 'combat_prohibition': {
      const scope = effect.affects;
      // A row that ends this turn or combat already says when: "attack this turn if able" (Bident of Thassa).
      const once = ['turn', 'combat'].includes(effectDuration(effect, names, source).ends);
      if (scope.scope === 'target') return { text: capital(requirement(effect.restriction, false, names, once)), ...one(scope.target) };
      // CR 611.2c: a class is read at each declaration, so it lights no cards.
      const noun = nounPhrase(scope.filter, 'creatures', names, effect.origin.controller);
      if (noun === null) return { text: fallback('Combat restriction', source), affects: null, table: true };
      return { text: `${capital(noun)} ${requirement(effect.restriction, true, names, once)}`, affects: noun, table: true };
    }
    case 'continuous': {
      const cards = effect.targets.flatMap((target) => target.current ? [target.current] : []);
      // Verbs agree with how many objects the effect still applies to.
      const parts = effect.changes.map((change) => changeText(change, names, effect.changes, cards.length > 1, effect.targets));
      const text = parts.length > 0 && parts.every((part): part is string => part !== null)
        ? capital(parts.join(', ')) : fallback('Effect', source);
      return { text, cards, affects: cards.length === 1 ? names.object(cards[0]!) : cards.length ? `${cards.length} permanents` : null };
    }
    case 'prevent_damage': {
      const by = effect.by_object
        ? effect.by_object.current ? names.object(effect.by_object.current) : null
        : effect.by_filter ? nounPhrase(effect.by_filter, 'sources', names, effect.origin.controller) : undefined;
      const after = preventionFollowUp(effect, names);
      if (by === null || after === null) return { text: fallback('Prevention', source) };
      const amount = effect.remaining != null ? `the next ${effect.remaining}` : 'all';
      const text = `Prevent ${amount} ${damageKind(effect.kind)}damage${by ? ` dealt by ${by}` : ''}${after}`;
      const players = effect.to_players ?? (effect.to_player != null ? [effect.to_player] : []);
      if (effect.to_object) return { text, ...one(effect.to_object) };
      // An empty player list protects objects the view does not name.
      if (effect.to_players && effect.to_players.length === 0) return { text: fallback('Prevention', source) };
      if (players.length) return { text, players, affects: playerList(players, names) };
      return { text, affects: 'everyone', table: true };
    }
    case 'additional_land_plays': {
      const who = effect.origin.controller, n = effect.count;
      return { text: `${names.player(who)} may play ${n === '1' ? 'an additional land' : `${n} additional lands`}`, players: [who] };
    }
    case 'player_keywords':
    case 'maximum_hand_size':
    case 'player_restriction': {
      const { players } = effect;
      const does = playerPredicates([effect, ...more.filter(isPlayerRule)], names);
      if (does === null) return { text: fallback('Rule', source), players, affects: playerList(players, names) };
      if (everyPlayer(players, names)) return { text: `Players ${does}`, players, affects: 'everyone', table: true };
      if (effect.effect === 'player_restriction' && !more.length) return { text: capital(does), players, affects: playerList(players, names) };
      return { text: `${list(players.map((player) => names.player(player)))} ${does}`, players };
    }
    case 'damage_cant_be_prevented':
      return { text: capital(`${damageKind(effect.kind)}damage can’t be prevented`), affects: 'everyone', table: true };
    // The gift is a whole trigger, not a keyword name: it shows on the
    // spell's trigger. A spent "next" rule is no longer published.
    case 'spell_rule': {
      const who = effect.caster;
      const casts = who === names.viewer ? 'you cast' : `${names.player(who)} casts`;
      const zone = castZone(effect.from, who, names);
      const said = { players: [who], affects: names.player(who) };
      // Only a "next" rule makes a spell uncounterable (CR 101.2).
      if (!effect.next) return { text: `Spells ${casts}${zone} gain an ability from ${source}`, ...said };
      const noun = nounPhrase(effect.spells ?? [], 'spell', names, effect.origin.controller);
      if (noun === null) return { text: fallback('Rule', source), ...said };
      const gift = effect.gives;
      const gives = gift.gift === 'cant_be_countered' ? "can't be countered"
        : gift.gift === 'tap_payment' ? `has ${gift.keyword}` : `gains an ability from ${source}`;
      return { text: `The next ${noun} ${casts}${zone} ${gives}`, ...said };
    }
    case 'play_permission': {
      const text = playPermission(effect, names);
      return { text: text ?? fallback('Permission', source), cards: effect.targets.flatMap((t) => t.current ? [t.current] : []),
        players: [effect.origin.controller] };
    }
  }
}

function effectDuration(effect: Resolved, names: EffectNames, source: string): { ends: PlayEffectEnds; label: string; inline: string } {
  const at = (ends: PlayEffectEnds, label: string) => ({ ends, label, inline: label === 'Ongoing' ? 'ongoing' : lower(label) });
  const d: Duration = effect.duration;
  switch (d.duration) {
    case 'end_of_turn':
      return at('turn', d.turn === names.turn ? 'This turn' : `Until end of turn ${d.turn}`);
    case 'end_of_combat':
      return at('combat', d.turn === names.turn ? 'This combat' : `Until end of combat, turn ${d.turn}`);
    case 'until_turn_of':
      return at('until', `Until ${possessive(d.player, names)} next turn`);
    case 'through_turn_of':
      // CR 611.2a, 514.2: it ends in the cleanup of that player's first turn
      // numbered after `d.turn`, the turn it was made in. During their own
      // turn, one made earlier ends this turn; one made now, next turn.
      return d.player === names.active && d.turn < names.turn
        ? at('turn', 'This turn') : at('until', `Through ${possessive(d.player, names)} next turn`);
    case 'until_step_of':
      // CR 500.4: it ends as that step next begins in a turn of `d.player`.
      return at('until', `Until ${possessive(d.player, names)} next ${stepName(d.step)}`);
    case 'as_long_as': {
      const recipient = recipientOf(effect);
      const said = condition(d.cond, { names, source, controller: effect.origin.controller, recipient });
      return at('while', `While ${said ?? 'a condition holds'}`);
    }
    case 'indefinite':
      if (effect.effect === 'player_keywords' || effect.effect === 'maximum_hand_size' || effect.effect === 'player_restriction') {
        return at('ongoing', 'For the rest of the game');
      }
      // CR 502.3: a `next` untap skip is spent by that step.
      if (effect.effect === 'untap_skip' && effect.next) return at('until', 'Through its controller’s next untap step');
      return at('ongoing', 'Ongoing');
    default: {
      const unknown: never = d;
      return unknown;
    }
  }
}

/** A step or phase as cards print it (CR 500.1). */
function stepName(step: Extract<Duration, { duration: 'until_step_of' }>['step']): string {
  switch (step) {
    case 'upkeep': return 'upkeep';
    case 'draw': return 'draw step';
    case 'end': return 'end step';
    case 'beginning_of_combat': return 'beginning of combat';
    case 'end_of_combat': return 'end of combat';
    case 'precombat_main': return 'precombat main phase';
    case 'postcombat_main': return 'postcombat main phase';
    case 'second_main': return 'second main phase';
  }
}

/** The one announced target an effect applies to, which a duration's
 * `target` reference may name. A continuous effect's objects are its
 * affected set, not necessarily what was announced, so it names none. */
function recipientOf(effect: Resolved): Target | null {
  switch (effect.effect) {
    case 'regeneration_shield': case 'activation_prohibition': case 'untap_skip': case 'copy': return effect.target;
    case 'move_replacement': case 'combat_prohibition': return effect.affects.scope === 'target' ? effect.affects.target : null;
    default: return null;
  }
}

interface CondContext {
  readonly names: EffectNames;
  readonly source: string;
  readonly controller: number;
  readonly recipient: Target | null;
}

/** CR 611.2b: the condition a "for as long as" effect lasts while, read
 * with the effect's source and controller. Only shapes said exactly. */
export function condition(cond: Cond, cx: CondContext): string | null {
  switch (cond.cond) {
    case 'exists': {
      const set = cond.set;
      if (set.set === 'matching' && set.zone.zone === 'battlefield' && set.filter.length === 1) {
        const atom = set.filter[0]!;
        if (atom.atom === 'is') {
          const object = refName(atom.object, cx);
          return object ? `${object} is on the battlefield` : null;
        }
      }
      return null;
    }
    case 'satisfies': {
      const object = refName(cond.object, cx);
      if (!object || cond.filter.length === 0) return null;
      const states: string[] = [];
      for (const atom of cond.filter) {
        if (atom.atom === 'tapped' || atom.atom === 'untapped' || atom.atom === 'attacking' || atom.atom === 'blocking') states.push(atom.atom);
        else if (atom.atom === 'controlled_by' && cond.filter.length === 1) {
          const who = controllerOf(atom.player, cx);
          return who === null ? null : `${controls(who, cx.names)} ${object}`;
        } else return null;
      }
      return `${object} is ${states.join(' and ')}`;
    }
    case 'all': {
      const parts = cond.conditions.map((c) => condition(c, cx));
      return parts.length > 0 && parts.every((p): p is string => p !== null) ? parts.join(' and ') : null;
    }
    default:
      return null;
  }
}

/** An object a condition names: the effect's source, or its one recipient. */
function refName(ref: Ref, cx: CondContext): string | null {
  if (ref.ref === 'source') return cx.source;
  if (ref.ref === 'target' && ref.slot === 0 && cx.recipient?.current) return cx.names.object(cx.recipient.current);
  return null;
}

/** The effect's controller, when the expression is exactly that player. */
function controllerOf(player: PlayerExpr, cx: { readonly controller: number }): number | null {
  if (player.player === 'is' && player.who.ref === 'controller' && YOU.has(player.who.role)) return cx.controller;
  return null;
}
/** Roles that read as the controller of the effect's own ability or spell. */
const YOU = new Set<string>(['spell_controller', 'ability_controller', 'static_controller']);

/** CR 614.1a: "If [it] would [move], [instead]". */
function moveReplacement(effect: Arm<'move_replacement'>, source: string): string | null {
  const when = moveEvent(effect.from ?? { zone: 'anywhere' }, effect.to);
  const instead = destination(effect.instead, source);
  return when && instead ? `If it would ${when}, ${instead} instead` : null;
}

function moveEvent(from: ZoneExpr, to: ZoneExpr): string | null {
  const graveyard = to.zone === 'graveyards' || (to.zone === 'graveyard' && to.of.player === 'owner_of');
  if (from.zone === 'battlefield' && graveyard) return 'die';
  if (from.zone === 'battlefield' && to.zone === 'anywhere') return 'leave the battlefield';
  if (from.zone === 'anywhere' && graveyard) return 'be put into a graveyard';
  return null;
}

function destination(to: Destination, source: string): string | null {
  switch (to.to) {
    case 'exile': case 'exile_linked_to_source': return 'exile it';
    case 'exile_until_source_leaves': return `exile it until ${source} leaves the battlefield`;
    case 'owner_hand': return 'return it to its owner’s hand';
    case 'owner_library_top': return 'put it on top of its owner’s library';
    case 'owner_library_bottom': case 'owner_library_bottom_random': return 'put it on the bottom of its owner’s library';
    case 'owner_library_shuffled': return 'shuffle it into its owner’s library';
    case 'owner_graveyard': return 'put it into its owner’s graveyard';
    default: return null;
  }
}

/** CR 506.4, 508.1, 509.1: a combat rule, for one creature or (plural) a class;
 * `once` when its row ends this turn or combat, so the duration says when. */
export function requirement(rule: Requirement, plural: boolean, names: EffectNames, once = false): string {
  if (typeof rule === 'object') {
    if ('designated' in rule) return plural ? 'are goaded' : 'is goaded';
    if ('attack_player' in rule) return `${plural ? 'attack' : 'attacks'} ${names.player(rule.attack_player.player)} if able`;
    if (!('additional_blocks' in rule)) return rule satisfies never;
    const n = rule.additional_blocks;
    return n === 1 ? 'can block an additional creature each combat' : `can block ${n} additional creatures each combat`;
  }
  switch (rule) {
    case 'cant_attack': return 'can’t attack';
    case 'cant_block': return 'can’t block';
    case 'cant_attack_or_block': return 'can’t attack or block';
    case 'cant_be_blocked': return 'can’t be blocked';
    case 'attack_each_combat': return `${plural ? 'attack' : 'attacks'}${once ? '' : ' each combat'} if able`;
    case 'assign_as_though_unblocked': return plural
      ? 'may assign combat damage as though they weren’t blocked'
      : 'may assign combat damage as though it weren’t blocked';
    case 'assign_combat_damage_with_toughness': return plural
      ? 'assign combat damage equal to their toughness rather than their power'
      : 'assigns combat damage equal to its toughness rather than its power';
    case 'unlimited_blocks': return 'can block any number of creatures';
    case 'attack_as_though_no_defender': return plural
      ? 'can attack as though they didn’t have defender' : 'can attack as though it didn’t have defender';
  }
  return rule satisfies never;
}

/** CR 613.1: one layer change, or null when it cannot be said exactly. */
export function changeText(change: Change, names: EffectNames, all: readonly Change[] = [change], plural = false, targets: readonly Target[] = []): string | null {
  const verb = (one: string, many: string) => plural ? many : one;
  switch (change.change) {
    case 'power_toughness': {
      // One delta per target, in order (CR 613.4c): the shared delta, or each
      // shown permanent with its own ("double its power", CR 701.10b).
      const pairs = change.deltas.map((delta) => `${signed(delta.power)}/${signed(delta.toughness)}`);
      const [first] = pairs;
      if (first !== undefined && pairs.every((pair) => pair === first)) return first;
      const shown = targets.flatMap((target, i) => target.current && pairs[i] ? [`${names.object(target.current)} ${pairs[i]}`] : []);
      return shown.length ? shown.join(', ') : null;
    }
    case 'set_power_toughness': {
      const p = change.power, t = change.toughness;
      return p != null && t != null ? `base power and toughness ${p}/${t}` : p != null ? `base power ${p}` : t != null ? `base toughness ${t}` : null;
    }
    case 'switch_power_toughness': return 'power and toughness switched';
    case 'quality_protection':
      return `${verb('gains', 'gain')} ${protectionText(change.qualities)}`;
    case 'add_keywords':
      return change.keywords.length ? `${verb('gains', 'gain')} ${list(granted(change.keywords))}` : null;
    case 'remove_keywords':
      return change.keywords.length ? `${verb('loses', 'lose')} ${list(change.keywords.map(keyword))}` : null;
    case 'forbid_keywords':
      return change.keywords.length ? `can’t have ${alternatives(change.keywords.map(keyword))}` : null;
    case 'grant_ability':
      return `${verb('gains', 'gain')} an ability`;
    case 'remove_all_abilities':
      // Abilities this same effect grants stay (CR 613.1f).
      return `${verb('loses', 'lose')} all ${change.except_own_grants && all.some((c) => c.change === 'add_keywords' || c.change === 'quality_protection' || c.change === 'grant_ability') ? 'other ' : ''}abilities`;
    case 'colors':
      if (change.op === 'add') {
        return change.colors.length && !change.colors.includes('C') ? `${verb('is', 'are')} also ${list(change.colors.map(color))}` : null;
      }
      return change.colors.length === 0 || (change.colors.length === 1 && change.colors[0] === 'C') ? `${verb('becomes', 'become')} colorless`
        : change.colors.includes('C') ? null : `${verb('becomes', 'become')} ${list(change.colors.map(color))}`;
    case 'add_types':
      return change.kinds.length ? plural ? `are also ${list(change.kinds.map((kind) => PLURAL[kind]))}` : `is also ${list(change.kinds.map((kind) => article(kind)))}` : null;
    case 'subtypes': {
      if (!change.subtypes.length) return change.op === 'set' && change.family === 'creature'
        ? `${verb('loses', 'lose')} all creature types` : null;
      const family = change.family === 'creature' ? 'creature' : 'land';
      // Subtypes are not pluralized (Elf, Elves): several objects read "each".
      return change.op === 'add' ? `${verb('is', 'each is')} also ${article(change.subtypes.join(' '))}`
        : `${family} type${change.subtypes.length > 1 ? 's are' : ' is'} ${change.subtypes.join(' ')}`;
    }
    case 'all_creature_types': return `${verb('has', 'have')} all creature types`;
    case 'controller': return change.player === names.viewer ? 'under your control' : `controlled by ${names.player(change.player)}`;
    case 'owners': return verb("under its owner's control", "under their owners' control");
  }
}

/** CR 601.2, 305.1: who may play which cards, and from where. */
function playPermission(effect: Arm<'play_permission'>, names: EffectNames): string | null {
  const who = effect.origin.controller;
  const verb = effect.action === 'play' ? 'play' : 'cast';
  const zone = effect.zone ?? 'exile';
  const origin = zone === 'exile' ? 'exile' : zone === 'own_library_top'
    ? `the top of ${own(who, names)} library` : `${own(who, names)} graveyard`;
  const filter = effect.filter?.length ? effect.filter : null;
  // Only cards still where the permission finds them count: one already
  // played or moved away is gone (CR 400.7), and with none left the
  // permission reads as generic text.
  const live = effect.targets.flatMap((target) => target.current !== null ? [target.current] : []);
  const n = live.length;
  const subject = `${names.player(who)} may ${verb}`;
  if (effect.targets.length > 0 && !filter) {
    if (n === 0) return null;
    // Cards the viewer can see are named; a face-down one stays a count (CR 406.3).
    // Repeated names ("Mountain and Mountain") read better as a count.
    const seen = n <= 3 ? live.map((handle) => names.hidden?.(handle) ? null : names.object(handle)) : [];
    if (seen.length && seen.every((name) => name) && new Set(seen).size === seen.length) return `${subject} ${list(seen as string[])} from ${origin}`;
    // CR 400.7: an exact set keeps the original incarnations.
    return zone === 'exile' ? `${subject} ${n === 1 ? 'an exiled card' : `${n} exiled cards`}`
      : `${subject} ${n === 1 ? 'a card' : `${n} cards`} from ${origin}`;
  }
  if (effect.targets.length === 0 && filter) {
    const noun = nounPhrase(filter, effect.action === 'cast' ? 'spells' : 'cards', names, who);
    if (!noun) return null;
    return `${subject} ${noun} from ${origin}`;
  }
  return null;
}

const PLURAL: Record<CardKind, string> = {
  land: 'lands', creature: 'creatures', instant: 'instants', sorcery: 'sorceries',
  enchantment: 'enchantments', artifact: 'artifacts', planeswalker: 'planeswalkers', kindred: 'kindreds',
};

/** CR 105.2a-b: recognize only the complete five single-color or ten pair alternatives. */
function cardinality(groups: readonly Pred[]): string | null {
  const colors = ['W', 'U', 'B', 'R', 'G'];
  const expected = new Set(groups.length === 5 ? colors : colors.flatMap((a, i) => colors.slice(i + 1).map((b) => a + b)));
  for (const group of groups) {
    const yes = group.flatMap((a) => a.atom === 'color' ? [a.color] : []);
    const no = group.flatMap((a) => a.atom === 'not_color' ? [a.color] : []);
    if (groups.length === 5) {
      if (group.length !== 5 || yes.length !== 1 || !colors.every((c) => c === yes[0] || no.some((n) => n === c))) return null;
    } else if (group.length !== 2 || yes.length !== 2) return null;
    if (!expected.delete(yes.join(''))) return null;
  }
  return expected.size ? null : groups.length === 5 ? 'monocolored' : 'multicolored';
}

function protectionText(qualities: readonly Pred[]): string {
  const parts = qualities.map((q) => nounPhrase(q, 'quality', null, 0));
  if (!parts.length || parts.some((part) => !part)) return 'protection from a quality';
  return `protection ${list(parts.map((part) => `from ${part}`))}`;
}

/** The protections an object has that the keyword lines of its drawn face
 * (`text`) do not already print (CR 702.16a, 702.16g), or null. Core lists printed and
 * gained qualities as one; a grant in a sentence ("has protection from …")
 * is no keyword line. */
export function gainedProtection(qualities: readonly Pred[], text: string | null | undefined): string | null {
  const printed = (text ?? '').replace(/\([^)]*\)/g, '').split('\n')
    .flatMap((line) => /^(?:[^.:"—]+[,;] )?protection (from [^.:"]+)$/i.exec(line.trim())?.[1]?.toLowerCase().split(/[,;] (?:and )?| and /) ?? []);
  const gained = qualities.filter((q) => {
    const phrase = nounPhrase(q, 'quality', null, 0);
    // One this table cannot word is left to the card that prints protection.
    return phrase ? !printed.includes(`from ${phrase.toLowerCase()}`) : !printed.length;
  });
  return gained.length ? protectionText(gained) : null;
}

/** A plural noun phrase for a simple predicate ("green creatures", "instant
 * or sorcery spells"), or null for any atom it cannot say exactly. `base`
 * is the noun when no card type is named. */
export function nounPhrase(pred: Pred, base: 'sources' | 'creatures' | 'permanents' | 'spells' | 'spell' | 'cards' | 'quality', names: EffectNames | null, controller: number): string | null {
  const before: string[] = [], subtypes: string[] = [], after: string[] = [], kinds: CardKind[] = [];
  let either: readonly CardKind[] | null = null, token = false;
  for (const atom of pred) {
    if (base === 'quality' && !['type', 'subtype', 'not_subtype', 'basic', 'legendary', 'any_of'].includes(atom.atom)) return null;
    switch (atom.atom) {
      case 'type': kinds.push(atom.kind); break;
      case 'any_type': if (either !== null || !atom.kinds.length) return null; either = atom.kinds; break;
      case 'any_of': {
        const count = cardinality(atom.alternatives);
        if (count) { before.push(count); break; }
        if (base === 'quality') return null;
        // "artifacts, creatures, or enchantments" : each alternative one type.
        const alternatives = atom.alternatives.map((alternative) => alternative.length === 1 && alternative[0]!.atom === 'type' ? alternative[0]!.kind : null);
        if (either !== null || !alternatives.length || alternatives.includes(null)) return null;
        either = alternatives as CardKind[];
        break;
      }
      case 'not_type': before.push(`non${atom.kind}`); break;
      case 'subtype': subtypes.push(atom.subtype); break;
      case 'not_subtype': before.push(`non-${atom.subtype}`); break;
      case 'legendary': case 'basic': case 'tapped': case 'untapped': case 'attacking': case 'blocking': case 'modified': before.push(atom.atom); break;
      case 'not_legendary': before.push('nonlegendary'); break;
      case 'not_basic': before.push('nonbasic'); break;
      case 'color': before.push(color(atom.color)); break;
      case 'not_color': if (atom.color === 'C') return null; before.push(`non${color(atom.color)}`); break;
      case 'token': token = true; break;
      case 'not_token': before.push('nontoken'); break;
      case 'keyword': after.push(`with ${keyword(atom.keyword)}`); break;
      case 'not_keyword': after.push(`without ${keyword(atom.keyword)}`); break;
      case 'named': after.push(`named ${atom.name}`); break;
      case 'controlled_by': {
        if (!names) return null;
        // CR 102.2: "your opponents" are every other player in the game.
        const player = atom.player;
        const who = controllerOf(player.player === 'opponents_of' ? player.of : player, { controller });
        if (who === null) return null;
        after.push(player.player === 'opponents_of' ? `${who === names.viewer ? 'your' : `${names.player(who)}’s`} opponents control` : controls(who, names));
        break;
      }
      default: return null;
    }
  }
  // Several type atoms are one conjunction ("artifact creatures"); a
  // disjunction beside them would not read as one noun.
  if (either !== null && kinds.length) return null;
  const head = [...subtypes, ...(either !== null ? [alternatives(either)] : []), ...kinds];
  const last = kinds.at(-1);
  if (base === 'quality' && !last) {
    const irregular: Record<string, string> = { Elf: 'Elves', Dwarf: 'Dwarves', Sheep: 'Sheep', Fish: 'Fish', Plains: 'Plains' };
    const noun = subtypes.pop();
    return [...before, ...subtypes, ...(noun ? [irregular[noun] ?? `${noun}s`] : [])].join(' ') || null;
  }
  const noun = token ? [...head, 'tokens'].join(' ')
    : (base === 'sources' || base === 'creatures' || base === 'permanents' || base === 'quality') && last && either === null ? [...subtypes, ...kinds.slice(0, -1), PLURAL[last]].join(' ')
    : (base === 'sources' || base === 'permanents') && either !== null && !kinds.length && !subtypes.length ? alternatives(either.map((kind) => PLURAL[kind]))
    : [...head, base].join(' ');
  return [...before, noun, ...after].join(' ');
}

const everyPlayer = (players: readonly number[], names: EffectNames) =>
  names.players.length > 0 && names.players.every((player) => players.includes(player));

/** What the rules say of their players, after the players' names. */
function playerPredicates(rules: readonly PlayerRule[], names: EffectNames): string | null {
  const said = rules.map((rule) => playerPredicate(rule, names));
  return said.some((text) => text === null) ? null : list([...new Set(said)] as string[]);
}

function playerPredicate(effect: PlayerRule, names: EffectNames): string | null {
  if (effect.effect === 'player_restriction') return playerAction(effect.action, names, effect.origin.controller);
  const have = effect.players.length === 1 && effect.players[0] !== names.viewer ? 'has' : 'have';
  if (effect.effect === 'player_keywords') return `${have} ${list(effect.keywords.map(keyword))}`;
  const change = effect.change;
  if (change === 'unlimited') return `${have} no maximum hand size`;
  if ('set' in change) return `${have} a maximum hand size of ${change.set.size}`;
  return `${have} ${signed(change.adjust.delta)} to maximum hand size`;
}

function playerAction(action: Arm<'player_restriction'>['action'], names: EffectNames, controller: number): string | null {
  if (typeof action === 'object' && 'cast' in action) {
    // CR 601.3: an empty filter is every spell.
    const noun = nounPhrase(action.cast.spells, 'spells', names, controller);
    return noun === null ? null : `can’t cast ${noun}`;
  }
  if (typeof action === 'object') {
    // CR 602.5, 605.1a: no sources is every activated ability; a mana
    // ability is one unless the rule excepts it.
    const { abilities, sources } = action.activate;
    const except = abilities === 'non_mana' ? ' that aren’t mana abilities' : '';
    if (sources === null) return `can’t activate abilities${except}`;
    const noun = nounPhrase(sources, 'sources', names, controller);
    return noun === null ? null : `can’t activate abilities of ${noun}${except}`;
  }
  switch (action) {
    case 'gain_life': return 'can’t gain life';
    case 'lose_life': return 'can’t lose life';
    case 'lose_game': return 'can’t lose the game';
    case 'win_game': return 'can’t win the game';
  }
}

/** CR 615.5. A partial description would hide part of the shield's effect. */
function preventionFollowUp(effect: Arm<'prevent_damage'>, names: EffectNames): string | null {
  const body = effect.after;
  if (!body) return '';
  const steps = 'seq' in body ? body.seq : [body];
  if (!steps.length) return null;
  const phrases: string[] = [];
  for (const step of steps) {
    if (!('do' in step)) return null;
    const action = step.do;
    if (action.verb === 'gain_life' && action.player.player === 'is' && action.player.who.ref === 'controller'
      && action.amount.amount === 'var' && action.amount.of.ref === 'event_amount') {
      const who = effect.origin.controller;
      phrases.push(`${names.player(who)} ${who === names.viewer ? 'gain' : 'gains'} that much life`);
    } else if (action.verb === 'put_counters' && action.parts.length === 1 && effect.to_object) {
      const { on, amount, counter } = action.parts[0]!;
      if (on.set !== 'one' || on.object.ref !== 'event_object' || on.object.role !== 'damaged'
        || amount.amount !== 'var' || amount.of.ref !== 'event_amount') return null;
      phrases.push(`Put that many ${counterName(counter)} counters on it`);
    } else return null;
  }
  return `. ${phrases.join('. ')}`;
}

function damageKind(kind: Arm<'prevent_damage'>['kind']): string {
  return kind === 'combat' ? 'combat ' : kind === 'noncombat' ? 'noncombat ' : '';
}

function keyword(name: Keyword): string {
  if (name === 'protection_from_everything') return 'protection from everything';
  return name.replaceAll('_', ' ');
}

/** A grant's keywords, its colour protections as one (CR 702.16g-h): "protection
 * from white and from blue", all five "protection from each color". */
function granted(names: readonly Keyword[]): string[] {
  const hue = (name: Keyword) => /^protection_from_(white|blue|black|red|green)$/u.exec(name)?.[1];
  const hues = [...new Set(names.flatMap((name) => hue(name) ?? []))];
  if (hues.length < 2) return names.map(keyword);
  const first = names.findIndex((name) => hue(name));
  const one = hues.length === 5 ? 'protection from each color' : `protection from ${list(hues.map((h, i) => (i ? `from ${h}` : h)))}`;
  return names.flatMap((name, i) => (i === first ? [one] : hue(name) ? [] : [keyword(name)]));
}

const COLORS: Record<Color, string> = { W: 'white', U: 'blue', B: 'black', R: 'red', G: 'green', C: 'colorless' };
function color(c: Color): string { return COLORS[c]; }

function playerList(players: readonly number[], names: EffectNames): string {
  return players.map((player) => names.player(player)).join(', ');
}

/** Where the spells are cast from, after "Spells … cast(s)"; nothing for
 * any zone. */
function castZone(from: HistoryZone | null | undefined, caster: number, names: EffectNames): string {
  switch (from) {
    case undefined: case null: case 'any': return '';
    case 'own_hand': return ` from ${own(caster, names)} hand`;
    case 'hand': return ' from a hand';
    case 'graveyard': return ' from a graveyard';
    case 'own_graveyard': return ` from ${own(caster, names)} graveyard`;
    case 'exile': return ' from exile';
    case 'battlefield': return ' from the battlefield';
    case 'command': return ' from the command zone';
  }
}

/** "you control" / "Seat 2 controls", mid-sentence. */
function controls(player: number, names: EffectNames): string {
  return player === names.viewer ? 'you control' : `${names.player(player)} controls`;
}

/** The subject's own: "your" or "their". */
function own(player: number, names: EffectNames): string {
  return player === names.viewer ? 'your' : 'their';
}

function possessive(player: number, names: EffectNames): string {
  return player === names.viewer ? 'your' : `${names.player(player)}’s`;
}

/** An exact integer with its sign: `+3`, `−2`, `+0`. */
function signed(n: string): string {
  return n.startsWith('-') ? `−${n.slice(1)}` : `+${n}`;
}

function article(noun: string): string {
  return `${/^[aeiou]/i.test(noun) ? 'an' : 'a'} ${noun}`;
}

/** "a or b", "a, b, or c". */
function alternatives(items: readonly string[]): string {
  return items.length <= 2 ? items.join(' or ') : `${items.slice(0, -1).join(', ')}, or ${items.at(-1)}`;
}

function list(items: readonly string[]): string {
  return items.length <= 2 ? items.join(' and ') : `${items.slice(0, -1).join(', ')} and ${items.at(-1)}`;
}

function capital(text: string): string {
  return text ? text[0]!.toUpperCase() + text.slice(1) : text;
}

function lower(text: string): string {
  // Player names keep their capital: "until Seat 2's next turn".
  return text ? text[0]!.toLowerCase() + text.slice(1) : text;
}
