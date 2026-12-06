import { useEffect, useState, type ReactNode } from 'react';
import {
  TableBar, TableBarBack, TableBarButton, TableBarLabel, TableBarPrimary, TableBarPrimaryMore, TableBarRule, TableBarStatus,
  TableMenu, TableSteps, useTableMenu, type TableMenuItem, type TableStep,
} from '@multiverse/game-ui';
import { STOP_STEPS, stepName, toggleStop, yieldLabel, type PriorityStops, type PriorityYield, type StopStep, type TurnStep } from '../../decisions/priority-stops.ts';
import { StopsDialog } from './StopsDialog.tsx';
import styles from './LiveBar.module.css';

/** The way out of the game: a link where the host has one, and the same
 * place as a command for the ⋯ menu. */
export interface LiveBack {
  readonly label: string;
  readonly href?: string | undefined;
  readonly go: () => void;
}

/** What the bar's middle offers now: Pass (Space) with the yields it can
 * take, a yield in force with its Cancel, or what the table waits on. */
export type LivePrimary =
  | { readonly kind: 'pass'; /** The decision it answers: a new one starts closed. */ readonly id: string; readonly onPass: () => void; readonly disabled: boolean;
    readonly offers: readonly PriorityYield[]; readonly onYield: (y: PriorityYield) => void }
  | { readonly kind: 'yield'; readonly held: PriorityYield; readonly onCancel: () => void }
  | { readonly kind: 'status'; readonly text: ReactNode; readonly title?: string | undefined;
    /** Another seat acts: the bar takes its colour. */
    readonly seat?: number | undefined; readonly busy?: boolean | undefined };

const COMBAT: readonly StopStep[] = ['beginning_combat', 'declare_attackers', 'declare_blockers', 'first_strike_damage', 'combat_damage', 'end_combat'];
const TURN: readonly TurnStep[] = ['untap', 'upkeep', 'draw', 'precombat_main', ...COMBAT, 'postcombat_main', 'end', 'cleanup'];
const LABELS: Record<StopStep, string> = {
  upkeep: 'Upkeep', draw: 'Draw', precombat_main: 'Main', beginning_combat: 'Begin', declare_attackers: 'Attack',
  declare_blockers: 'Block', first_strike_damage: 'First strike', combat_damage: 'Damage', end_combat: 'End',
  postcombat_main: 'Main 2', end: 'End',
};

/** Step names in a stops summary, where combat's parts stand alone. */
const SUMMARY: Partial<Record<StopStep, string>> = { beginning_combat: 'Begin combat', first_strike_damage: 'First-strike damage', combat_damage: 'Combat damage', end_combat: 'End of combat' };

/** The live table's one top bar, built like the playtester's: the way back;
 * the turn with its steps, where a dot marks a stop for this side of the
 * turn and a click toggles it; the primary command; then Log, Effects,
 * Settings and ⋯. Combat opens into its steps while it lasts. */
export function LiveBar({ turn, owner, step, own, setup, firstStrike, stops, onStopsChange, primary, back,
  log, effects, effectMarks, onEffectMarksChange, effectsAuto, onEffectsAutoChange, menu, menuNote }: {
  readonly turn: number;
  /** Whose turn it is, as the bar says it, such as "Your turn". */
  readonly owner: string;
  readonly step: TurnStep;
  /** The viewer takes this turn: the track shows its own-turn stops. */
  readonly own: boolean;
  /** Opening hands: no step is current yet. */
  readonly setup: boolean;
  /** This combat has a first-strike damage step. */
  readonly firstStrike: boolean;
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  readonly primary: LivePrimary;
  readonly back?: LiveBack | undefined;
  /** The Log and Effects drawers share the table's side panel. */
  readonly log: { readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  readonly effects: { readonly count: number; readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  readonly effectMarks: boolean;
  readonly onEffectMarksChange?: ((on: boolean) => void) | undefined;
  readonly effectsAuto: boolean;
  readonly onEffectsAutoChange: (on: boolean) => void;
  /** The host's session commands for ⋯, such as Release seat. */
  readonly menu: readonly TableMenuItem[];
  /** A line above them, such as the connection. */
  readonly menuNote?: ReactNode;
}) {
  const side: keyof PriorityStops = own ? 'own' : 'others';
  const at = setup ? -1 : TURN.indexOf(step);
  const combat = !setup && (COMBAT as readonly string[]).includes(step);
  const [editing, setEditing] = useState(false);
  const dot = (on: boolean) => on ? <span className={styles.dot} /> : null;
  const item = (s: StopStep): TableStep => {
    const on = stops[side].includes(s);
    return { id: s, label: LABELS[s], name: stepName(s), current: TURN.indexOf(s) === at, passed: TURN.indexOf(s) < at, marker: dot(on), pressed: on,
      title: `${stepName(s)}: ${on ? 'stop here' : 'pass with an empty stack'} on ${own ? 'your turn' : "others' turns"}. Click to change.` };
  };
  const combatSome = COMBAT.some((s) => stops[side].includes(s));
  const combatAll = COMBAT.every((s) => stops[side].includes(s));
  const steps: TableStep[] = [
    ...STOP_STEPS.filter((s) => !COMBAT.includes(s) && TURN.indexOf(s) < TURN.indexOf('beginning_combat')).map(item),
    combat
      ? { id: 'combat', label: 'Combat', partsLabel: 'Combat', parts: COMBAT.filter((s) => s !== 'first_strike_damage' || firstStrike).map(item) }
      : { id: 'combat', label: 'Combat', passed: at > TURN.indexOf('end_combat'), marker: dot(combatSome), pressed: combatAll || (combatSome && 'mixed'),
        title: `Combat: ${combatAll ? 'stops at each step' : combatSome ? 'stops at some steps' : 'passes with an empty stack'} on ${own ? 'your turn' : "others' turns"}. Click to ${combatAll ? 'clear them' : 'stop at each'}.` },
    ...STOP_STEPS.filter((s) => TURN.indexOf(s) > TURN.indexOf('end_combat')).map(item),
  ];
  function onStep(id: string) {
    if (id !== 'combat') { onStopsChange(toggleStop(stops, side, id as StopStep)); return; }
    onStopsChange({ ...stops, [side]: STOP_STEPS.filter((s) => COMBAT.includes(s) ? !combatAll : stops[side].includes(s)) });
  }
  const summary = (list: readonly StopStep[]) => {
    if (!list.length) return 'None';
    if (list.length === STOP_STEPS.length) return 'Every step';
    const names = list.map((s) => SUMMARY[s] ?? LABELS[s]);
    return names.length > 3 ? `${names.slice(0, 3).join(', ')} +${names.length - 3}` : names.join(', ');
  };
  const settings = useTableMenu();
  const more = useTableMenu();
  return <>
    <TableBar seat={primary.kind === 'status' ? primary.seat : undefined}
      start={back && <LiveBackControl back={back} />}
      center={<>
        <TableBarLabel><span className={styles.turn}><span>Turn <b>{turn}</b></span><small>{owner}</small></span></TableBarLabel>
        <TableSteps label={own ? 'Steps of your turn: dots are your stops' : "Steps of this turn: dots are your stops on others' turns"} steps={steps} onStep={onStep} />
        <TableBarRule />
        <Primary primary={primary} />
      </>}
      end={<>
        <TableBarButton icon="log" label="Log" aria-expanded={log.open} aria-controls={log.open ? log.id : undefined} onClick={log.onToggle} />
        <TableBarButton icon="sparkle" label={`Effects: ${effects.count}`} title="Effects" badge={effects.count || undefined}
          aria-expanded={effects.open} aria-controls={effects.open ? effects.id : undefined} onClick={effects.onToggle} />
        <TableBarRule />
        <TableBarButton icon="gear" label="Settings" {...settings.trigger} />
        <TableBarButton icon="more" label="Game" {...more.trigger} />
      </>} />
    <TableMenu label="Settings" {...settings.menu} variant="settings" items={[
      { kind: 'heading', id: 'table', label: 'Table' },
      ...(onEffectMarksChange ? [{ kind: 'switch', id: 'marks', label: 'Effect marks on cards and life', checked: effectMarks,
        onToggle: () => onEffectMarksChange(!effectMarks) } as const] : []),
      { kind: 'switch', id: 'auto', label: 'Open Effects when there are effects', checked: effectsAuto, onToggle: () => onEffectsAutoChange(!effectsAuto) },
      { kind: 'separator', id: 'rule' },
      { kind: 'heading', id: 'stops', label: 'Stops' },
      { kind: 'action', id: 'own', label: 'Your turn', detail: summary(stops.own), onSelect: () => setEditing(true) },
      { kind: 'action', id: 'others', label: "Others' turns", detail: summary(stops.others), onSelect: () => setEditing(true) },
      { kind: 'action', id: 'edit', label: 'Edit all stops…', onSelect: () => setEditing(true) },
    ]} />
    <TableMenu label="Game" {...more.menu} note={menuNote} items={[
      ...menu,
      ...(back ? [{ kind: 'action', id: 'leave', label: 'Leave game', onSelect: back.go } as const] : []),
    ]} />
    {editing && <StopsDialog stops={stops} current={setup ? null : { side, step }} onToggle={(s, x) => onStopsChange(toggleStop(stops, s, x))}
      onClose={() => setEditing(false)} />}
  </>;
}

/** The way back as the bar's start; also the whole bar before a table shows. */
export function LiveBackControl({ back }: { readonly back: LiveBack }) {
  return back.href !== undefined ? <TableBarBack label={back.label} href={back.href} /> : <TableBarBack label={back.label} onClick={back.go} />;
}

const OFFER: Record<PriorityYield['kind'], (y: PriorityYield) => string> = {
  turn: () => 'Until end of turn',
  stack: () => 'Until the stack is empty',
  object: (y) => y.kind === 'object' ? `Until ${y.name} leaves the stack` : '',
};

function Primary({ primary }: { primary: LivePrimary }) {
  if (primary.kind === 'status') return <TableBarStatus busy={primary.busy} title={primary.title} seat={primary.seat !== undefined}>{primary.text}</TableBarStatus>;
  if (primary.kind === 'yield') return <TableBarStatus tone="good"
    action={<button type="button" onClick={primary.onCancel} aria-label={`Cancel: ${yieldLabel(primary.held)}`}>Cancel</button>}>
    {yieldLabel(primary.held)}
  </TableBarStatus>;
  return <PassPrimary key={primary.id} primary={primary} />;
}

/** Pass and its yields menu. Its own component, so the menu's open state
 * ends whenever Pass gives way to a status or a yield. */
function PassPrimary({ primary }: { primary: Extract<LivePrimary, { kind: 'pass' }> }) {
  const yields = useTableMenu();
  const { open, setOpen } = yields;
  const offered = primary.offers.length > 0 && !primary.disabled;
  useEffect(() => { if (open && !offered) setOpen(false); }, [open, offered, setOpen]);
  return <>
    <TableBarPrimary keys={['Space']} aria-keyshortcuts="Space" disabled={primary.disabled} onClick={primary.onPass}>Pass</TableBarPrimary>
    {primary.offers.length > 0 && <>
      <TableBarPrimaryMore label="Pass until" disabled={primary.disabled} {...yields.trigger} />
      <TableMenu label="Pass until" {...yields.menu} narrow items={primary.offers.map((y) => ({
        kind: 'action', id: y.kind === 'object' ? `object:${y.id}` : y.kind, label: OFFER[y.kind](y), onSelect: () => primary.onYield(y),
      }))} />
    </>}
  </>;
}
