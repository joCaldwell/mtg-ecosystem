import type { Decision, DecisionContext, Observation, PassStops, PilotStatus } from '@multiverse/game-server-sdk';

export type TurnStep = Observation['view']['turn']['step'];

/** Phase stops, stop rules, trigger rules and yields: the viewer's own
 * preference, kept in this browser and never journaled. The host's
 * autopilot (game-server autopilot.rs) gets them (`hostPassStops`) and alone
 * decides every automatic pass and empty combat declaration. */

/** Steps a stop can be set for. The untap step has no priority (CR 502.4);
 * cleanup gives priority only when something happened there (CR 514.3a),
 * so it always stops. */
export const STOP_STEPS = [
  'upkeep', 'draw', 'precombat_main', 'beginning_combat', 'declare_attackers', 'declare_blockers',
  'first_strike_damage', 'combat_damage', 'end_combat', 'postcombat_main', 'end',
] as const satisfies readonly TurnStep[];
export type StopStep = (typeof STOP_STEPS)[number];
export const COMBAT_STEPS = [
  'beginning_combat', 'declare_attackers', 'declare_blockers', 'first_strike_damage', 'combat_damage', 'end_combat',
] as const satisfies readonly StopStep[];

/** When something goes on the stack: stop for every object, or only for
 * another player's (an object targeting the viewer stops through the
 * safety valve either way). */
export type StackRule = 'always' | 'others';

/** The viewer's stops: the steps where they keep priority with an empty
 * stack on their own turn and on other players' turns, and the stop rules. */
export interface PriorityStops {
  readonly own: readonly StopStep[];
  readonly others: readonly StopStep[];
  readonly stack: StackRule;
  /** Blocks and damage on others' turns stop only when the viewer or their
   * permanents are attacked. */
  readonly attacked: boolean;
  /** Skip ordinary step and stack stops when only pass and mana abilities
   * are offered. Targeting and "When I'm attacked" stops still apply. */
  readonly idle: boolean;
}

export type StopPreset = 'minimal' | 'standard' | 'full';
export const STOP_PRESETS: Readonly<Record<StopPreset, PriorityStops>> = {
  // Declare blockers (If I attacked) keeps a combat stop, so Minimal still asks for attackers.
  minimal: { own: ['precombat_main', 'declare_blockers', 'postcombat_main'], others: [], stack: 'others', attacked: true, idle: true },
  standard: { own: ['precombat_main', 'declare_blockers', 'postcombat_main'], others: ['declare_attackers', 'declare_blockers', 'end'], stack: 'others', attacked: true, idle: true },
  full: { own: STOP_STEPS, others: STOP_STEPS, stack: 'always', attacked: false, idle: false },
};
export const DEFAULT_STOPS = STOP_PRESETS.standard;
export const PRESET_NAMES: Readonly<Record<StopPreset, string>> = { minimal: 'Minimal', standard: 'Standard', full: 'Full control' };

/** The preset these stops equal, or null (Custom). */
export function stopPreset(stops: PriorityStops): StopPreset | null {
  const same = (a: readonly StopStep[], b: readonly StopStep[]) => a.length === b.length && a.every((s) => b.includes(s));
  return (Object.keys(STOP_PRESETS) as StopPreset[]).find((name) => {
    const p = STOP_PRESETS[name];
    return same(p.own, stops.own) && same(p.others, stops.others) && p.stack === stops.stack && p.attacked === stops.attacked && p.idle === stops.idle;
  }) ?? null;
}
export function presetName(stops: PriorityStops): string {
  const preset = stopPreset(stops);
  return preset ? PRESET_NAMES[preset] : 'Custom';
}

/** A trigger rule's key: what identifies one triggered ability across its
 * appearances (CR 603), from the stack entry's public `triggered` origin.
 * Follow-up and emblem triggers carry no index, so they get no key. */
export type TriggerKey =
  | { readonly origin: 'intrinsic'; readonly oracle: string; readonly index: number }
  | { readonly origin: 'granted'; readonly oracle: string; readonly static: number; readonly change: number }
  /** A trigger a resolved effect grants, by its installer's card and the
   * grant step and change of that card's face. */
  | { readonly origin: 'effect'; readonly oracle: string; readonly step: number; readonly change: number }
  | { readonly origin: 'rule'; readonly label: string };
export type RuleWhose = 'anyone' | 'opponents' | 'mine';
/** Always pass this trigger when it is on top of the stack. How long it is
 * kept (this game or every game) is the list that holds it. */
export interface PassRule {
  readonly key: TriggerKey;
  /** The source's name as it was saved, for the list. */
  readonly name: string;
  readonly whose: RuleWhose;
  /** Off, a copy aimed at the viewer still passes (the safety valve skips it). */
  readonly stopIfTargeted: boolean;
}

/** Always answer this trigger's yes-or-no question the same way. The host tells
 * two questions of one trigger apart by core's words (`TriggerQuestion`). */
export interface AnswerRule {
  readonly key: TriggerKey;
  readonly name: string;
  readonly prompt: string;
  readonly yes: string;
  readonly no: string;
  readonly accept: boolean;
}
/** A rule in one of the two lists: how long it holds is the list it is in. */
export type TriggerRule = PassRule | AnswerRule;
export const answers = (rule: TriggerRule): rule is AnswerRule => 'accept' in rule;
export const passes = (rule: TriggerRule): rule is PassRule => !('accept' in rule);
/** What a standing answer does: "Always gain life", "Never draw". */
export function answerLabel({ yes, no, accept }: Pick<AnswerRule, 'yes' | 'no' | 'accept'>): string {
  const words = accept ? yes : no, never = /^Don't (.+)/.exec(words);
  return never ? `Never ${never[1]}` : `Always ${words[0]!.toLowerCase()}${words.slice(1)}`;
}

type Question = NonNullable<PilotStatus['questions']>[number];
/** The question the open decision asks, once another trigger has asked it before. Read from what the host noted
 * earlier, so the bar offers "Always" from its first frame; a trigger the card doesn't print itself is only in the Stops window. */
export function askedBefore(questions: readonly Question[] | undefined, topId: string | null, context: DecisionContext | null | undefined, decision: Decision | null | undefined): Question['question'] | null {
  if (decision?.reason.reason !== 'optional_effect' || decision.candidates.length !== 2 || context?.source?.kind !== 'triggered') return null;
  const { source, prompt } = context, label = (flag: 'accept' | 'decline') => context.candidates?.[decision.candidates.findIndex((c) => c.candidate === 'flag' && c.flag === flag)]?.text;
  return questions?.find(({ question: q, by, again }) => (again || (by ?? null) !== topId) && q.key.origin === 'intrinsic' && q.key.oracle === source.oracle_id && q.key.index === source.ability
    && q.prompt === prompt && q.yes === label('accept') && q.no === label('decline'))?.question ?? null;
}

export function sameKey(a: TriggerKey, b: TriggerKey): boolean {
  if (a.origin === 'intrinsic') return b.origin === 'intrinsic' && a.oracle === b.oracle && a.index === b.index;
  if (a.origin === 'granted') return b.origin === 'granted' && a.oracle === b.oracle && a.static === b.static && a.change === b.change;
  if (a.origin === 'effect') return b.origin === 'effect' && a.oracle === b.oracle && a.step === b.step && a.change === b.change;
  return b.origin === 'rule' && a.label === b.label;
}

export type PriorityYield = (
  /** Pass every offered priority until this turn ends. */
  | { readonly kind: 'turn'; readonly turn: number }
  /** Pass until the viewer's next turn begins. */
  | { readonly kind: 'next'; readonly turn: number }
  /** Pass until the stack is empty. */
  | { readonly kind: 'stack'; readonly covers: readonly (string | null)[] }
  /** Pass while this stack object is on the stack. */
  | { readonly kind: 'object'; readonly id: string; readonly name: string; readonly covers: readonly (string | null)[] }
  /** Pass while a trigger with this key from the last `count` of `covers`
   * is on top: a run of one source's identical triggers. */
  | { readonly kind: 'run'; readonly key: TriggerKey; readonly name: string; readonly covers: readonly (string | null)[]; readonly count: number }
) & {
  /** The decision token it was chosen at: the forced stop shown there does
   * not end it. */
  readonly at?: string | null;
  /** What each object then on the stack was aimed at, by its id: the viewer
   * has seen those, so only another one aimed at them interrupts this. */
  readonly seen?: SeenStack;
};

type StackEntry = Observation['view']['stack'][number];
export type SeenStack = Readonly<Record<string, readonly (string | number)[]>>;
/** The players (by number) and objects (by handle) each stack object targets. */
export function stackAims(stack: readonly StackEntry[]): SeenStack {
  return Object.fromEntries(stack.flatMap((e) => {
    const id = e.handle ?? e.spell;
    return id ? [[id, e.targets.flatMap((t) => (
      t.entity === 'player' ? t.player : (t.entity === 'object' ? t.object : t).current ?? []
    ))]] : [];
  }));
}
/** Whether the object the host's safety valve stopped at was already on the
 * stack, aimed at the same things of the viewer's, when `y` was chosen. */
export function sawAim(y: PriorityYield, top: string, valve: { readonly player: boolean; readonly objects: readonly string[] }, viewer: number): boolean {
  const aims = y.seen && Object.hasOwn(y.seen, top) ? y.seen[top]! : null;
  return !!aims && (!valve.player || aims.includes(viewer)) && valve.objects.every((id) => aims.includes(id));
}

/** The condition on a stop, as the grid's sub-label says it. */
export type StopCondition = 'attacked' | 'attacks' | 'me';
export function stopConditionOf(side: 'own' | 'others', step: StopStep, stops: Pick<PriorityStops, 'attacked'>): StopCondition | null {
  const blockOn = step === 'declare_blockers' || step === 'first_strike_damage' || step === 'combat_damage';
  if (side === 'own') return blockOn ? 'attacked' : null;
  if (blockOn && stops.attacked) return 'me';
  return step === 'beginning_combat' || !(COMBAT_STEPS as readonly StopStep[]).includes(step) ? null : 'attacks';
}
export const CONDITION_LABELS: Readonly<Record<StopCondition, string>> = { attacked: 'If I attacked', attacks: 'If anyone attacks', me: "If I'm attacked" };

/** What the client does about an automatic pass for decision `token`:
 * send it once, wait while a command is in flight, or hand the decision
 * back to the player. Keyed on the decision token alone, so a new controller
 * incarnation or a paused resource never sends a second pass for the same
 * decision; after any definitive outcome other than being consumed, that
 * token is the player's. */
export type AutoPassStep = 'send' | 'wait' | 'player';
export function autoPassStep(token: string, sent: ReadonlySet<string>, command: { readonly ready: boolean; readonly settled: string | null }): AutoPassStep {
  if (sent.has(token)) return command.settled !== null && command.settled !== 'consumed' ? 'player' : 'wait';
  return command.ready ? 'send' : 'wait';
}

/** Why the host declared no attackers or blockers (autopilot.rs `DeclareWhy`). */
export type DeclareWhy = 'none' | 'stops' | 'yield';
export const DECLARE_LABELS: Readonly<Record<DeclareWhy, string>> = { none: 'Nothing can attack', stops: 'No combat stops', yield: 'Passing this turn' };

/** Adds a yield, replacing one of the same kind and object. The caller
 * passes the decision it was chosen at. */
export function addYield(yields: readonly PriorityYield[], y: PriorityYield): readonly PriorityYield[] {
  return [...yields.filter((other) => other.kind !== y.kind || (y.kind === 'object' && other.kind === 'object' && other.id !== y.id)), y];
}

/** The yields in force and the turn under Full control. */
export interface HeldPasses { readonly yields: readonly PriorityYield[]; readonly fullTurn: number | null }

/** A yield as the host's autopilot holds it: names and what was seen left out. */
export function hostYield({ at, seen: _, ...y }: PriorityYield): NonNullable<PassStops['yields']>[number] {
  const until = y.kind === 'object' ? { kind: y.kind, id: y.id, covers: [...y.covers] }
    : y.kind === 'run' ? { kind: y.kind, key: y.key, covers: [...y.covers], count: y.count }
    : y.kind === 'stack' ? { kind: y.kind, covers: [...y.covers] } : y;
  return at ? { until, at } : { until };
}

/** What the host's autopilot gets: the stops with the yields, rules and
 * mutes (protocol.rs `PassStops`); `full` (Full control) passes nothing. */
export function hostPassStops(stops: PriorityStops, yields: readonly PriorityYield[], rules: readonly TriggerRule[], full: boolean,
  mutes: readonly AbilityMute[] = []): PassStops {
  return {
    ...stops, own: [...stops.own], others: [...stops.others], full, yields: yields.map(hostYield),
    rules: rules.filter(passes).map((r) => ({ key: r.key, whose: r.whose, stop_if_targeted: r.stopIfTargeted })),
    ...(rules.some(answers) ? { answers: rules.filter(answers).map(({ key, prompt, yes, no, accept }) => ({ question: { key, prompt, yes, no }, accept })) } : {}),
    ...(mutes.length ? { mutes: mutes.map((m) => m.key) } : {}),
  };
}

/** One activated ability across the game, by card, as the host keys it
 * (protocol.rs `AbilityKey`). */
export type AbilityKey = NonNullable<PassStops['mutes']>[number];
/** "Don't stop for this ability", for the rest of this game: the host
 * counts its activation as nothing to play. */
export interface AbilityMute {
  readonly key: AbilityKey;
  /** The keyed card's name as it was saved, for the list. */
  readonly name: string;
  /** The ability's card-menu label as it was saved, for the list only. */
  readonly label: string;
}
export function abilityId(key: AbilityKey): string {
  return key.origin === 'printed' ? `printed:${key.oracle}:${key.index}`
    : key.origin === 'granted' ? `granted:${key.oracle}:${key.static}:${key.change}` : `effect:${key.oracle}:${key.step}:${key.change}`;
}
/** Mutes the ability, or unmutes it if it is muted. */
export function toggleMute(mutes: readonly AbilityMute[], mute: AbilityMute): AbilityMute[] {
  const id = abilityId(mute.key);
  return mutes.some((m) => abilityId(m.key) === id) ? mutes.filter((m) => abilityId(m.key) !== id) : [...mutes, mute];
}
const count = (v: unknown): v is number => Number.isInteger(v) && (v as number) >= 0;
/** Reads saved mutes: a bad entry drops only that mute. */
export function parseMutes(value: unknown): AbilityMute[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const r = record(item), k = record(r?.key);
    if (!r || !k || typeof r.name !== 'string' || typeof r.label !== 'string' || typeof k.oracle !== 'string' || !k.oracle) return [];
    const key: AbilityKey | null = k.origin === 'printed' && count(k.index) ? { origin: 'printed', oracle: k.oracle, index: k.index }
      : k.origin === 'granted' && count(k.static) && count(k.change) ? { origin: 'granted', oracle: k.oracle, static: k.static, change: k.change }
        : k.origin === 'effect' && count(k.step) && count(k.change) ? { origin: 'effect', oracle: k.oracle, step: k.step, change: k.change } : null;
    return key ? [{ key, name: r.name, label: r.label }] : [];
  });
}

export function toggleStop(stops: PriorityStops, side: 'own' | 'others', step: StopStep): PriorityStops {
  const list = stops[side];
  const next = list.includes(step) ? list.filter((s) => s !== step) : STOP_STEPS.filter((s) => s === step || list.includes(s));
  return { ...stops, [side]: next };
}

/** Stops wherever `a` or `b` does: each step of either, under the rule that stops more. */
export function eitherStops(a: PriorityStops, b: PriorityStops): PriorityStops {
  const list = (side: 'own' | 'others') => STOP_STEPS.filter((s) => a[side].includes(s) || b[side].includes(s));
  return { own: list('own'), others: list('others'), stack: a.stack === 'always' ? a.stack : b.stack,
    attacked: a.attacked && b.attacked, idle: a.idle && b.idle };
}

/** Whose turns a step stops on; for several steps, those of any of them. */
export type StopState = 'none' | 'own' | 'others' | 'both';
export function stopState(stops: Pick<PriorityStops, 'own' | 'others'>, ...steps: readonly StopStep[]): StopState {
  const own = steps.some((s) => stops.own.includes(s)), others = steps.some((s) => stops.others.includes(s));
  return own ? others ? 'both' : 'own' : others ? 'others' : 'none';
}
/** A yield the safety valve paused, as its notice names it (autopilot.rs
 * `StopWhy::Valve.paused`). */
export function pausedLabel(until: NonNullable<PassStops['yields']>[number]['until']): string {
  const name = until.kind === 'turn' ? 'End-of-turn' : until.kind === 'next' ? 'Next-turn' : until.kind === 'stack' ? 'Stack'
    : until.kind === 'run' ? 'Trigger' : 'Object';
  return `${name} pass paused`;
}

export function yieldLabel(y: PriorityYield): string {
  if (y.kind === 'turn') return 'Passing until end of turn';
  if (y.kind === 'next') return 'Passing until your next turn';
  if (y.kind === 'stack') return 'Passing until the stack is empty';
  if (y.kind === 'run') return `Passing these ${y.name} triggers`;
  return `Passing until ${y.name} leaves the stack`;
}

const STEP_NAMES: Record<TurnStep, string> = {
  untap: 'Untap', upkeep: 'Upkeep', draw: 'Draw', precombat_main: 'Main 1', beginning_combat: 'Beginning of combat',
  declare_attackers: 'Declare attackers', declare_blockers: 'Declare blockers', first_strike_damage: 'First-strike damage',
  combat_damage: 'Combat damage', end_combat: 'End of combat', postcombat_main: 'Main 2', end: 'End step', cleanup: 'Cleanup',
};
export function stepName(step: TurnStep): string { return STEP_NAMES[step]; }

const isStep = (step: unknown): step is StopStep => (STOP_STEPS as readonly unknown[]).includes(step);
const stepList = (list: unknown): StopStep[] | null => Array.isArray(list) && list.every(isStep) && new Set(list).size === list.length
  ? STOP_STEPS.filter((step) => list.includes(step)) : null;
const record = (value: unknown): Record<string, unknown> | null =>
  value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null;

/** Reads saved stops strictly. Missing is Standard; anything damaged, even
 * one bad entry, is Full control, so a damaged save never makes the client
 * pass for the player. */
export function parseStops(value: unknown): PriorityStops {
  if (value == null) return DEFAULT_STOPS;
  const r = record(value);
  if (!r || Object.keys(r).some((key) => !['own', 'others', 'stack', 'attacked', 'idle'].includes(key))) return STOP_PRESETS.full;
  const own = stepList(r.own), others = stepList(r.others);
  if (!own || !others || (r.stack !== 'always' && r.stack !== 'others') || typeof r.attacked !== 'boolean' || typeof r.idle !== 'boolean')
    return STOP_PRESETS.full;
  return { own, others, stack: r.stack, attacked: r.attacked, idle: r.idle };
}

/** Reads stops saved before the stop rules (`{own, others}`): the old
 * every-stop default becomes Standard; a stop set the player chose is kept
 * as Custom with the old behaviour (every stack object stops, combat always
 * stops); a damaged one is Full control. */
export function migrateStops(value: unknown): PriorityStops {
  const r = record(value);
  if (!r || Object.keys(r).some((key) => key !== 'own' && key !== 'others')) return STOP_PRESETS.full;
  const own = stepList(r.own), others = stepList(r.others);
  if (!own || !others) return STOP_PRESETS.full;
  if (own.length === STOP_STEPS.length && others.length === STOP_STEPS.length) return DEFAULT_STOPS;
  return { own, others, stack: 'always', attacked: false, idle: false };
}

const isWhose = (v: unknown): v is RuleWhose => v === 'anyone' || v === 'opponents' || v === 'mine';
function parseKey(value: unknown): TriggerKey | null {
  const r = record(value);
  if (!r) return null;
  if (r.origin === 'intrinsic' && typeof r.oracle === 'string' && Number.isInteger(r.index) && (r.index as number) >= 0)
    return { origin: 'intrinsic', oracle: r.oracle, index: r.index as number };
  if (r.origin === 'granted' && typeof r.oracle === 'string' && Number.isInteger(r.static) && (r.static as number) >= 0
    && Number.isInteger(r.change) && (r.change as number) >= 0)
    return { origin: 'granted', oracle: r.oracle, static: r.static as number, change: r.change as number };
  // A saved effect rule without its step and change is of an older shape: dropped.
  if (r.origin === 'effect' && typeof r.oracle === 'string' && r.oracle && Number.isInteger(r.step) && (r.step as number) >= 0
    && Number.isInteger(r.change) && (r.change as number) >= 0)
    return { origin: 'effect', oracle: r.oracle, step: r.step as number, change: r.change as number };
  if (r.origin === 'rule' && typeof r.label === 'string' && r.label) return { origin: 'rule', label: r.label };
  return null;
}
/** Reads saved rules: a bad entry drops only that rule. */
export function parseRules(value: unknown): TriggerRule[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item): TriggerRule[] => {
    const r = record(item), key = r && parseKey(r.key);
    if (r && key && typeof r.name === 'string' && typeof r.accept === 'boolean')
      return typeof r.prompt === 'string' && typeof r.yes === 'string' && typeof r.no === 'string' ? [{ key, name: r.name, prompt: r.prompt, yes: r.yes, no: r.no, accept: r.accept }] : [];
    if (!r || !key || typeof r.name !== 'string' || !isWhose(r.whose) || typeof r.stopIfTargeted !== 'boolean') return [];
    return [{ key, name: r.name, whose: r.whose, stopIfTargeted: r.stopIfTargeted }];
  });
}

type RuleOf = Pick<TriggerRule, 'key'> & Partial<Pick<AnswerRule, 'prompt' | 'yes' | 'no'>>;
/** Whether two rules are for the same thing: a trigger's passes, or one question it asks. */
export const sameRule = (a: RuleOf, b: RuleOf) => sameKey(a.key, b.key) && a.prompt === b.prompt && a.yes === b.yes && a.no === b.no;
/** Adds or replaces the rule for the same thing. */
export function putRule(rules: readonly TriggerRule[], rule: TriggerRule): TriggerRule[] {
  return [...dropRule(rules, rule), rule];
}
export function dropRule(rules: readonly TriggerRule[], rule: RuleOf): TriggerRule[] {
  return rules.filter((r) => !sameRule(r, rule));
}
