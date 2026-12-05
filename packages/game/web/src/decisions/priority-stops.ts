import type { Observation } from '@multiverse/game-server-sdk';

type PermittedView = Observation['view'];
export type TurnStep = PermittedView['turn']['step'];

/** Phase stops and yields: the client answering an offered priority decision
 * with the offered pass, judged against that decision's view (step, stack,
 * turn). They are the viewer's own preference, kept in this browser only:
 * never journaled or sent to the host, which sees an ordinary pass. Nothing
 * here answers any other decision; combat declarations, trigger ordering and
 * the cleanup discard always wait for the player. */

/** Steps a stop can be set for. The untap step has no priority (CR 502.4);
 * cleanup gives priority only when something happened there (CR 514.3a),
 * so it always stops. */
export const STOP_STEPS = [
  'upkeep', 'draw', 'precombat_main', 'beginning_combat', 'declare_attackers', 'declare_blockers',
  'first_strike_damage', 'combat_damage', 'end_combat', 'postcombat_main', 'end',
] as const satisfies readonly TurnStep[];
export type StopStep = (typeof STOP_STEPS)[number];

/** The steps where the viewer keeps priority with an empty stack, on their
 * own turn and on other players' turns. */
export interface PriorityStops {
  readonly own: readonly StopStep[];
  readonly others: readonly StopStep[];
}
/** Every stop on: the client never passes for the player until they turn one off. */
export const ALL_STOPS: PriorityStops = { own: STOP_STEPS, others: STOP_STEPS };

export type PriorityYield =
  /** Pass every offered priority until this turn ends. */
  | { readonly kind: 'turn'; readonly turn: number }
  /** Pass until the stack is empty. */
  | { readonly kind: 'stack' }
  /** Pass while this stack object is on the stack. */
  | { readonly kind: 'object'; readonly id: string; readonly name: string };

/** What a priority decision's view says for stops and yields. */
export interface PriorityMoment {
  readonly step: TurnStep;
  readonly turn: number;
  readonly own: boolean;
  /** Stable ids of the stack objects, as the table shows them; null where
   * the entry names neither a handle nor a spell. */
  readonly stack: readonly (string | null)[];
}

export function priorityMoment(view: Pick<PermittedView, 'turn' | 'turn_owner' | 'viewer' | 'stack'>): PriorityMoment {
  return { step: view.turn.step, turn: view.turn.number, own: view.turn_owner === view.viewer,
    stack: view.stack.map((entry) => entry.handle ?? entry.spell ?? null) };
}

/** Whether a yield still holds at this moment. */
export function yieldHolds(y: PriorityYield, moment: PriorityMoment): boolean {
  if (y.kind === 'turn') return moment.turn === y.turn;
  if (y.kind === 'stack') return moment.stack.length > 0;
  return moment.stack.includes(y.id);
}

/** The yields still in force in a view the client sees: the same array when
 * none ended. Run on every observation, so a yield whose condition ended in
 * any view is gone and never revives. */
export function expireYields(yields: readonly PriorityYield[], moment: PriorityMoment): readonly PriorityYield[] {
  const held = yields.filter((y) => yieldHolds(y, moment));
  return held.length === yields.length ? yields : held;
}

/** For a priority decision that offers a pass: whether the client passes,
 * and the yields still in force (the same array when none ended). Steps that
 * always stop (cleanup, CR 514.3a) stop even under a yield. Otherwise a held
 * yield passes, and a step without a stop passes only with an empty stack,
 * so the player always sees something put on the stack. */
export function autoPass(moment: PriorityMoment, stops: PriorityStops, yields: readonly PriorityYield[]): { pass: boolean; why: string | null; yields: readonly PriorityYield[] } {
  const kept = expireYields(yields, moment);
  if (!(STOP_STEPS as readonly TurnStep[]).includes(moment.step)) return { pass: false, why: null, yields: kept };
  if (kept.length) return { pass: true, why: yieldLabel(kept[0]!), yields: kept };
  const list = moment.own ? stops.own : stops.others;
  if (moment.stack.length === 0 && !list.includes(moment.step as StopStep)) return { pass: true, why: `No stop at ${stepName(moment.step)}`, yields: kept };
  return { pass: false, why: null, yields: kept };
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

/** Adds a yield, replacing one of the same kind and object. */
export function addYield(yields: readonly PriorityYield[], y: PriorityYield): readonly PriorityYield[] {
  return [...yields.filter((other) => other.kind !== y.kind || (y.kind === 'object' && other.kind === 'object' && other.id !== y.id)), y];
}

export function toggleStop(stops: PriorityStops, side: keyof PriorityStops, step: StopStep): PriorityStops {
  const list = stops[side];
  const next = list.includes(step) ? list.filter((s) => s !== step) : STOP_STEPS.filter((s) => s === step || list.includes(s));
  return { ...stops, [side]: next };
}

export function yieldLabel(y: PriorityYield): string {
  if (y.kind === 'turn') return 'Yielding until end of turn';
  if (y.kind === 'stack') return 'Yielding until the stack is empty';
  return `Yielding until ${y.name} leaves the stack`;
}

const STEP_NAMES: Record<TurnStep, string> = {
  untap: 'Untap', upkeep: 'Upkeep', draw: 'Draw', precombat_main: 'Main 1', beginning_combat: 'Beginning of combat',
  declare_attackers: 'Declare attackers', declare_blockers: 'Declare blockers', first_strike_damage: 'First-strike damage',
  combat_damage: 'Combat damage', end_combat: 'End of combat', postcombat_main: 'Main 2', end: 'End step', cleanup: 'Cleanup',
};
const STEP_SHORT: Record<StopStep, string> = {
  upkeep: 'Upk', draw: 'Draw', precombat_main: 'M1', beginning_combat: 'BC', declare_attackers: 'Atk', declare_blockers: 'Blk',
  first_strike_damage: 'FS', combat_damage: 'Dmg', end_combat: 'EC', postcombat_main: 'M2', end: 'End',
};
export function stepName(step: TurnStep): string { return STEP_NAMES[step]; }
export function stepShort(step: StopStep): string { return STEP_SHORT[step]; }

/** Reads saved stops strictly: each side a list of distinct known stop
 * steps. Anything else, even one bad entry, is every stop, so a damaged
 * save never makes the client pass for the player. */
export function parseStops(value: unknown): PriorityStops {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return ALL_STOPS;
  const record = value as Record<string, unknown>;
  if (Object.keys(record).some((key) => key !== 'own' && key !== 'others')) return ALL_STOPS;
  const side = (list: unknown): StopStep[] | null => Array.isArray(list)
    && list.every((step) => (STOP_STEPS as readonly unknown[]).includes(step))
    && new Set(list).size === list.length ? STOP_STEPS.filter((step) => list.includes(step)) : null;
  const own = side(record.own), others = side(record.others);
  return own && others ? { own, others } : ALL_STOPS;
}
