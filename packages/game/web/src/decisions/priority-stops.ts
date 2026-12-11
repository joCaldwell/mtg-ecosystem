import type { Decision, Observation, PassStops } from '@multiverse/game-server-sdk';
import { emptyTableDraft, tableDraftError } from './table-choice.ts';

type PermittedView = Observation['view'];
type StackEntry = PermittedView['stack'][number];
export type TurnStep = PermittedView['turn']['step'];

/** Phase stops, stop rules, trigger rules and yields: the client answering
 * an offered priority decision with the offered pass, judged against that
 * decision's view. They are the viewer's own preference, kept in this
 * browser and never journaled; the host gets them (`hostPassStops`) to pass
 * where these certainly pass, as an ordinary pass. Besides passes, only `declareNothing` answers: an empty combat
 * declaration. Trigger ordering, targets and the cleanup discard always wait
 * for the player. `autoPass` is the one evaluation order. */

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
  /** Skip an empty-stack stop when nothing but a pass and mana abilities is
   * offered. Off by default: it tells opponents the hand has nothing. */
  readonly idle: boolean;
}

export type StopPreset = 'minimal' | 'standard' | 'full';
export const STOP_PRESETS: Readonly<Record<StopPreset, PriorityStops>> = {
  // Declare blockers (If I attacked) keeps a combat stop, so Minimal still asks for attackers.
  minimal: { own: ['precombat_main', 'declare_blockers', 'postcombat_main'], others: [], stack: 'others', attacked: true, idle: false },
  standard: { own: ['precombat_main', 'declare_blockers', 'postcombat_main'], others: ['declare_attackers', 'declare_blockers', 'end'], stack: 'others', attacked: true, idle: false },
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

export function sameKey(a: TriggerKey, b: TriggerKey): boolean {
  if (a.origin === 'intrinsic') return b.origin === 'intrinsic' && a.oracle === b.oracle && a.index === b.index;
  if (a.origin === 'granted') return b.origin === 'granted' && a.oracle === b.oracle && a.static === b.static && a.change === b.change;
  if (a.origin === 'effect') return b.origin === 'effect' && a.oracle === b.oracle && a.step === b.step && a.change === b.change;
  return b.origin === 'rule' && a.label === b.label;
}

/** A stack entry's trigger key: an intrinsic ability by its card and index,
 * a static's grant by its grantor's card, static ability and change, a
 * resolved effect's grant by its installer's card, step and change (each
 * only while that card is visible), a rule trigger by its label. */
export function triggerKey(entry: Pick<StackEntry, 'triggered'>, objects: PermittedView['objects']): TriggerKey | null {
  const t = entry.triggered;
  if (!t) return null;
  const ability = t.ability;
  if (ability.origin === 'intrinsic') return t.oracle_id ? { origin: 'intrinsic', oracle: t.oracle_id, index: ability.index } : null;
  if (ability.origin === 'rule') return { origin: 'rule', label: ability.label };
  if (ability.origin === 'granted') {
    const grant = ability.grant;
    // The grantor's or installer's handle no longer resolves once it has left: no key then.
    if (grant.grant === 'effect') {
      const oracle = objects.find((o) => o.handle === ability.installer)?.oracle_id;
      return oracle ? { origin: 'effect', oracle, step: grant.step, change: grant.change } : null;
    }
    const oracle = objects.find((o) => o.handle === grant.grantor)?.oracle_id;
    return oracle ? { origin: 'granted', oracle, static: grant.static_ability, change: grant.change } : null;
  }
  return null;
}

/** A stack object as the stops see it: its stable id as the table shows it
 * (null where the entry names neither a handle nor a spell), its controller
 * and its trigger key. */
export interface StackItem {
  readonly id: string | null;
  readonly controller: number;
  readonly key: TriggerKey | null;
}

/** The top of the stack as the stops see it. */
export interface StackTop extends StackItem {
  /** What of the viewer's it targets: the viewer themself, then the
   * viewer's objects (permanents, spells, cards) by handle. */
  readonly targetsMe: { readonly player: boolean; readonly objects: readonly string[] };
}

/** What a priority decision's view says for stops and yields. */
export interface PriorityMoment {
  readonly step: TurnStep;
  readonly turn: number;
  readonly own: boolean;
  readonly viewer: number;
  /** The priority decision's token, when there is one. */
  readonly token: string | null;
  /** The stack, bottom first. */
  readonly stack: readonly StackItem[];
  readonly top: StackTop | null;
  /** Creatures are attacking. */
  readonly attacks: boolean;
  /** Something attacks the viewer or a planeswalker they control. */
  readonly attackedMe: boolean;
  /** The decision offers nothing but a pass and mana abilities. */
  readonly idle: boolean;
}

type MomentView = Pick<PermittedView, 'turn' | 'turn_owner' | 'viewer' | 'stack' | 'objects' | 'combat'>;
export function priorityMoment(view: MomentView, decision?: Pick<Decision, 'candidates' | 'token'> | null): PriorityMoment {
  const viewer = view.viewer;
  const entry = view.stack.at(-1);
  const ownerOf = (handle: string | null | undefined): number | null => {
    if (!handle) return null;
    const object = view.objects.find((o) => o.handle === handle);
    if (object) return object.controller ?? object.owner;
    const stacked = view.stack.find((e) => e.handle === handle || e.spell === handle);
    return stacked ? stacked.controller : null;
  };
  const combat = view.combat ?? [];
  return {
    step: view.turn.step, turn: view.turn.number, own: view.turn_owner === viewer, viewer, token: decision?.token ?? null,
    stack: view.stack.map((e) => ({ id: e.handle ?? e.spell ?? null, controller: e.controller, key: triggerKey(e, view.objects) })),
    top: entry ? { id: entry.handle ?? entry.spell ?? null, controller: entry.controller, key: triggerKey(entry, view.objects),
      targetsMe: targetsOf(entry, viewer, ownerOf) } : null,
    attacks: combat.length > 0,
    attackedMe: combat.some((a) => a.defender === viewer || (a.planeswalker != null && ownerOf(a.planeswalker) === viewer)),
    idle: decision ? onlyPassOffered(decision) : false,
  };
}

/** Targets only (CR 115): untargeted harm, such as "each opponent", never
 * counts. Each target is resolved to its current object's controller or
 * owner; one that has left (current null) no longer counts. */
function targetsOf(entry: StackEntry, viewer: number, ownerOf: (handle: string | null | undefined) => number | null) {
  let player = (entry.player_targets ?? []).includes(viewer);
  const objects: string[] = [];
  const object = (handle: string | null | undefined) => {
    if (handle && ownerOf(handle) === viewer && !objects.includes(handle)) objects.push(handle);
  };
  for (const t of entry.targets ?? []) object(t.current);
  for (const t of entry.stack_targets ?? []) object(t.current);
  for (const t of entry.entity_targets ?? []) {
    if (t.entity === 'player') player ||= t.player === viewer;
    else object(t.object.current);
  }
  return { player, objects };
}

/** Whether a priority decision offers nothing but a pass and mana abilities. */
export function onlyPassOffered(decision: Pick<Decision, 'candidates'>): boolean {
  return decision.candidates.every((c) => c.candidate === 'mana_ability'
    || (c.candidate === 'action' && (c.action.action === 'pass' || c.action.action === 'activate_mana')));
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
};
/* `covers` is the stack (ids, bottom first) when a stack or object yield was
 * chosen: it covers those objects. Another player's object put on the stack
 * since, which the stack rule would stop for (no Always pass rule passes
 * it), ends it; the viewer's own new objects and rule-passed ones do not. */

/** Where the objects put on the stack since `covers` was taken begin: the
 * stack still holding, in order, objects from `covers` (some may have left
 * from anywhere), then new ones above them. */
export function newSince(covers: readonly (string | null)[], stack: readonly Pick<StackItem, 'id'>[]): number {
  let from = 0;
  for (let i = 0; i < stack.length; i++) {
    const found = covers.indexOf(stack[i]!.id, from);
    if (found < 0) return i;
    from = found + 1;
  }
  return stack.length;
}

type YieldMoment = Pick<PriorityMoment, 'turn' | 'own' | 'stack' | 'viewer'>;
/** Whether a yield still holds at this moment. */
export function yieldHolds(y: PriorityYield, moment: YieldMoment, rules: readonly PassRule[] = []): boolean {
  if (y.kind === 'turn') return moment.turn === y.turn;
  if (y.kind === 'next') return moment.turn === y.turn || !moment.own;
  const top = moment.stack.at(-1);
  const held = y.kind === 'stack' ? moment.stack.length > 0
    : y.kind === 'run' ? !!top?.id && y.covers.slice(-y.count).includes(top.id) && !!top.key && sameKey(top.key, y.key)
    : moment.stack.some((item) => item.id === y.id);
  return held && !moment.stack.slice(newSince(y.covers, moment.stack))
    .some((item) => item.controller !== moment.viewer && !matchingRule(item, moment.viewer, rules));
}

/** The yields still in force in a view the client sees: the same array when
 * none ended. Run on every observation, so a yield whose condition ended in
 * any view is gone and never revives. */
export function expireYields(yields: readonly PriorityYield[], moment: YieldMoment, rules: readonly PassRule[] = []): readonly PriorityYield[] {
  const held = yields.filter((y) => yieldHolds(y, moment, rules));
  return held.length === yields.length ? yields : held;
}

/** Why the client passed or stopped, for the ↷ log and the bar. */
export type PassWhy =
  | { readonly kind: 'yield'; readonly yield: PriorityYield }
  | { readonly kind: 'rule'; readonly rule: PassRule }
  /** The viewer's own object under the stack rule Others'. */
  | { readonly kind: 'own' }
  /** No stop at this step for this side. */
  | { readonly kind: 'step' }
  /** A stop whose condition (attacks, attacked) is unmet. */
  | { readonly kind: 'condition' }
  | { readonly kind: 'idle' };
export type StopWhy =
  | { readonly kind: 'full' }
  | { readonly kind: 'always' }
  /** Another player's object targets the viewer or theirs; `broke` when a
   * yield or rule would have passed it. */
  | { readonly kind: 'valve'; readonly broke: boolean }
  | { readonly kind: 'stack' }
  | { readonly kind: 'stop' };
export type AutoPass =
  | { readonly pass: true; readonly why: PassWhy; readonly yields: readonly PriorityYield[] }
  | { readonly pass: false; readonly why: StopWhy; readonly yields: readonly PriorityYield[] };

/** The rule that passes the top object, if any: same key, and whose it is
 * matches the rule's scope. */
export function matchingRule(top: Pick<StackItem, 'controller' | 'key'> | null, viewer: number, rules: readonly PassRule[]): PassRule | null {
  if (!top?.key) return null;
  const mine = top.controller === viewer;
  return rules.find((r) => sameKey(r.key, top.key!) && (r.whose === 'anyone' || (r.whose === 'mine') === mine)) ?? null;
}

/** For a priority decision that offers a pass: whether the client passes,
 * why, and the yields still in force (the same array when none ended). The
 * first step that matches decides:
 * 1. (the caller) any other decision is the player's;
 * 2. full control (Ctrl held, or Full control this turn): stop;
 * 3. cleanup or any step without priority stops: stop;
 * 4. the safety valve: another player's top object targets the viewer or
 *    theirs: every yield ends, except one chosen at this decision, and stop
 *    (a matching rule with Stop if targeted off skips this);
 * 5. a yield holds: pass;
 * 6. a non-empty stack: a matching rule passes; then the stack rule;
 * 7. an empty stack: no stop for this side, or its condition unmet: pass;
 * 8. skip-idle on and nothing but mana offered: pass;
 * 9. stop. */
export function autoPass(moment: PriorityMoment, stops: PriorityStops, yields: readonly PriorityYield[],
  rules: readonly PassRule[] = [], full = false): AutoPass {
  const kept = expireYields(yields, moment, rules);
  if (full) return { pass: false, why: { kind: 'full' }, yields: kept };
  if (!(STOP_STEPS as readonly TurnStep[]).includes(moment.step)) return { pass: false, why: { kind: 'always' }, yields: kept };
  const top = moment.top;
  const rule = matchingRule(top, moment.viewer, rules);
  if (top && top.controller !== moment.viewer && (top.targetsMe.player || top.targetsMe.objects.length > 0) && rule?.stopIfTargeted !== false) {
    const here = kept.filter((y) => y.at != null && y.at === moment.token);
    return { pass: false, why: { kind: 'valve', broke: here.length < kept.length || rule !== null }, yields: here.length === kept.length ? kept : here };
  }
  if (kept.length) return { pass: true, why: { kind: 'yield', yield: kept[0]! }, yields: kept };
  if (top) {
    if (rule) return { pass: true, why: { kind: 'rule', rule }, yields: kept };
    if (stops.stack === 'always' || top.controller !== moment.viewer) return { pass: false, why: { kind: 'stack' }, yields: kept };
    return { pass: true, why: { kind: 'own' }, yields: kept };
  }
  const step = moment.step as StopStep;
  if (!(moment.own ? stops.own : stops.others).includes(step)) return { pass: true, why: { kind: 'step' }, yields: kept };
  if (!stopCondition(moment, stops, step)) return { pass: true, why: { kind: 'condition' }, yields: kept };
  if (stops.idle && moment.idle) return { pass: true, why: { kind: 'idle' }, yields: kept };
  return { pass: false, why: { kind: 'stop' }, yields: kept };
}

/** The condition on a stop, as the grid's sub-label says it. */
export type StopCondition = 'attacked' | 'attacks' | 'me';
export function stopConditionOf(side: 'own' | 'others', step: StopStep, stops: Pick<PriorityStops, 'attacked'>): StopCondition | null {
  const blockOn = step === 'declare_blockers' || step === 'first_strike_damage' || step === 'combat_damage';
  if (side === 'own') return blockOn ? 'attacked' : null;
  if (blockOn && stops.attacked) return 'me';
  return step === 'beginning_combat' || !(COMBAT_STEPS as readonly StopStep[]).includes(step) ? null : 'attacks';
}
export const CONDITION_LABELS: Readonly<Record<StopCondition, string>> = { attacked: 'If I attacked', attacks: 'If attacks', me: "If I'm attacked" };

function stopCondition(moment: PriorityMoment, stops: PriorityStops, step: StopStep): boolean {
  const condition = stopConditionOf(moment.own ? 'own' : 'others', step, stops);
  if (condition === 'me') return moment.attackedMe;
  return condition === null || moment.attacks;
}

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

/** Why the client declares no attackers or blockers for the viewer, or
 * null when the declaration is theirs. Only when declaring none is legal (a
 * creature that must attack, CR 508.1d, keeps it the player's):
 * - `none`: no creature can attack or block, so there is nothing to choose;
 * - `stops`: attackers on the viewer's turn with no combat stop kept for it;
 * - `yield`: attackers while an End of turn or My next turn yield holds.
 * Full control (Ctrl, or this turn) always shows a declaration with a choice.
 * Blocks are never skipped while a creature could block. */
export type DeclareWhy = 'none' | 'stops' | 'yield';
export function declareNothing(request: Decision, stops: Pick<PriorityStops, 'own'>, yields: readonly PriorityYield[], full: boolean): DeclareWhy | null {
  const reason = request.reason.reason;
  if ((reason !== 'attackers' && reason !== 'blockers') || request.shape.shape !== 'pick') return null;
  if (tableDraftError(request, emptyTableDraft(request)) !== null) return null;
  if (request.shape.slots.every((slot) => slot.allowed.length === 0)) return 'none';
  if (reason === 'blockers' || full) return null;
  if (yields.some((y) => y.kind === 'turn' || y.kind === 'next')) return 'yield';
  return stops.own.some((step) => (COMBAT_STEPS as readonly StopStep[]).includes(step)) ? null : 'stops';
}
export const DECLARE_LABELS: Readonly<Record<DeclareWhy, string>> = { none: 'Nothing can attack', stops: 'No combat stops', yield: 'Passing this turn' };

/** Adds a yield, replacing one of the same kind and object. The caller
 * passes the decision it was chosen at. */
export function addYield(yields: readonly PriorityYield[], y: PriorityYield): readonly PriorityYield[] {
  return [...yields.filter((other) => other.kind !== y.kind || (y.kind === 'object' && other.kind === 'object' && other.id !== y.id)), y];
}

/** The run of identical triggers at the top of the stack (one controller's
 * triggers with the top's key, from the top down, `count` long) and the
 * stack it covers; null under two. */
export function triggerRun(moment: Pick<PriorityMoment, 'stack'>): { key: TriggerKey; covers: (string | null)[]; count: number } | null {
  const top = moment.stack.at(-1);
  if (!top?.key) return null;
  let from = moment.stack.length - 1;
  while (from > 0 && moment.stack[from - 1]!.controller === top.controller && moment.stack[from - 1]!.key && sameKey(moment.stack[from - 1]!.key!, top.key)) from--;
  const count = moment.stack.length - from;
  return count < 2 ? null : { key: top.key, covers: moment.stack.map((item) => item.id), count };
}

/** What the host's autopilot gets: the stops with the yields and rules,
 * names left out (protocol.rs `PassStops`). */
export function hostPassStops(stops: PriorityStops, yields: readonly PriorityYield[], rules: readonly PassRule[]): PassStops {
  return {
    ...stops, own: [...stops.own], others: [...stops.others],
    yields: yields.map(({ at, ...y }) => {
      const until = y.kind === 'object' ? { kind: y.kind, id: y.id, covers: [...y.covers] }
        : y.kind === 'run' ? { kind: y.kind, key: y.key, covers: [...y.covers], count: y.count }
        : y.kind === 'stack' ? { kind: y.kind, covers: [...y.covers] } : y;
      return at ? { until, at } : { until };
    }),
    rules: rules.map((r) => ({ key: r.key, whose: r.whose, stop_if_targeted: r.stopIfTargeted })),
  };
}

export function toggleStop(stops: PriorityStops, side: 'own' | 'others', step: StopStep): PriorityStops {
  const list = stops[side];
  const next = list.includes(step) ? list.filter((s) => s !== step) : STOP_STEPS.filter((s) => s === step || list.includes(s));
  return { ...stops, [side]: next };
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
export function parseRules(value: unknown): PassRule[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const r = record(item), key = r && parseKey(r.key);
    if (!r || !key || typeof r.name !== 'string' || !isWhose(r.whose) || typeof r.stopIfTargeted !== 'boolean') return [];
    return [{ key, name: r.name, whose: r.whose, stopIfTargeted: r.stopIfTargeted }];
  });
}

/** Adds or replaces the rule for its key. */
export function putRule(rules: readonly PassRule[], rule: PassRule): PassRule[] {
  return [...rules.filter((r) => !sameKey(r.key, rule.key)), rule];
}
export function dropRule(rules: readonly PassRule[], key: TriggerKey): PassRule[] {
  return rules.filter((r) => !sameKey(r.key, key));
}
