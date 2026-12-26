import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import {
  TableBar, TableBarBack, TableBarButton, TableBarChip, TableBarDayNight, TableBarLabel, TableBarPrimary, TableBarPrimaryMore, TableBarRule, TableBarStack, TableBarStatus,
  TableMenu, TableSettingsMenu, TableSteps, useTableMenu, type PlayRows, type TableMenuItem, type TableStep, type TableStepMenu,
} from '@multiverse/game-ui';
import {
  COMBAT_STEPS, CONDITION_LABELS, STOP_STEPS, toggleStop, presetName, stepName, stopConditionOf, stopState, yieldLabel,
  type PriorityStops, type PriorityYield, type StopState, type StopStep, type TurnStep,
} from '../../decisions/priority-stops.ts';
import type { View } from '../../presentation/live-printings.ts';
import { ReportForm, type LiveReport } from './ReportForm.tsx';
import { StopsDialog, type StopsRules } from './StopsDialog.tsx';
import styles from './LiveBar.module.css';
import type { BeatSpeed } from '../../presentation/live-beats.ts';

/** The board a stopped game kept for its playtest, as "your turn 11" and "first main phase". */
export interface KeptMoment { readonly turn: string; readonly phase: string }

/** The way out of the game. `end` asks to end the game for good. A
 * game begun from a playtest also has the way back there: `rulesOff` asks
 * first, as it ends the game; `keepBoard` asks too, and takes this board
 * along, unless `notNow` has a reason against it; `kept` reads what a game
 * stopped at a limit kept, null for nothing; `playtest` goes once the
 * game is over. `report` is there for a game that can be reported, over or not. */
export interface LiveBack {
  readonly rematch?: { note: string; busy: boolean; join(): void } | undefined;
  readonly recap?: (result: number | 'draw' | undefined, replay?: import('../../presentation/replay.ts').ReplayLink) => void;
  readonly record?: (rounds: import('../../presentation/round-types.ts').GameRound[]) => void;
  readonly saveReplay?: (pack: (startIndex?: number) => import('../../presentation/replay.ts').PackedReplay | null, options?: { final?: boolean }) => Promise<boolean>;
  /** Loads this player's own stored replay checkpoint in the background after a reload. */
  readonly loadReplay?: (signal: AbortSignal) => Promise<ReturnType<typeof import('../../presentation/replay.ts').unpackReplay>>;
  /** The match this is a game of: the score by seat before it, and the way on
   * to the next game, there until the match is known to be over. */
  readonly match?: { readonly title: string; readonly number: number; readonly length: number; readonly wins: readonly number[]; readonly sideboard?: () => void } | undefined;
  readonly label: string;
  readonly href?: string | undefined;
  readonly go: () => void;
  readonly leave?: { readonly words: string; readonly go: () => Promise<string | null> } | undefined;
  /** Set by the table: saves the replay and rounds as far as this tab saw them, also once the seat is gone. */
  readonly keep?: { current: (() => Promise<unknown> | undefined) | undefined; restoring?: Promise<void> | undefined } | undefined;
  readonly end?: (() => void) | undefined;
  readonly rulesOff?: (() => void) | undefined;
  readonly keepBoard?: { readonly notNow: () => Promise<string | null>; readonly kept?: () => Promise<KeptMoment | null>; readonly ask: () => void } | undefined;
  readonly playtest?: (() => void) | undefined;
  /** Subtle practice mode label and return callback to the original game's replay. */
  readonly practice?: boolean | undefined;
  readonly replayBack?: (() => void) | undefined;
  /** Start an isolated practice game from a recorded seat-0 decision in replay. */
  readonly playFromHere?: ((cursor: string, decisionToken: string) => void) | undefined;
  readonly playFromHereBusy?: boolean | undefined;
  /** Initial branched decision token: never auto-passed by saved stops on mount. */
  readonly holdDecisionToken?: string | undefined;
  readonly rename?: () => void;
  readonly report?: LiveReport | undefined;
}

/** One row of Pass ▾: a yield, Always pass for the top trigger or Full
 * control this turn, each with its letter, or an ability not to stop for. */
export interface PassOffer {
  readonly id: string;
  readonly group: 'act' | 'yield' | 'rule' | 'mute' | 'full';
  readonly label: string;
  readonly key?: string;
  readonly media?: ReactNode;
  readonly onSelect: () => void;
}

/** Pass (Space) and its options, a yield with Cancel, or what the table awaits. */
export type LivePrimary =
  | { readonly kind: 'pass'; /** The decision it answers: a new one starts closed. */ readonly id: string;
    readonly onPass: () => void; readonly disabled: boolean; readonly offers: readonly PassOffer[] }
  | { readonly kind: 'yield'; readonly held: PriorityYield; readonly onCancel: () => void }
  | { readonly kind: 'status'; readonly text: ReactNode; readonly title?: string | undefined;
    /** Another seat acts: the bar takes its colour. */
    readonly seat?: number | undefined; readonly busy?: boolean | undefined;
    /** The viewer's own decision, answered in the row above the hand. */
    readonly move?: string | undefined };

/** What the client passed for the viewer: the ↷ chip and its list. */
export interface LivePassed {
  /** Every pass the host made for the viewer this turn. */
  readonly total: number;
  readonly entries: readonly {
    readonly id: string; readonly name: string; readonly sub: string; readonly media?: ReactNode;
    readonly action?: { readonly label: string; readonly run: () => void } | undefined;
  }[];
}

const TURN: readonly TurnStep[] = ['untap', 'upkeep', 'draw', 'precombat_main', ...COMBAT_STEPS, 'postcombat_main', 'end', 'cleanup'];
/** The phases of this turn still to come. An added phase can bring back one
 * that was over, such as a second beginning phase (CR 500.8). */
export type PhasesToCome = ReadonlySet<Phase>;
type Phase = View['turn']['schedule']['to_come'][number]['phase'];
const phaseOf = (s: StopStep): Phase => s === 'upkeep' || s === 'draw' ? 'beginning' : s === 'precombat_main' || s === 'postcombat_main' ? s
  : s === 'end' ? 'ending' : 'combat';
const LABELS: Record<StopStep, string> = {
  upkeep: 'Upkeep', draw: 'Draw', precombat_main: 'Main', beginning_combat: 'Begin', declare_attackers: 'Attack',
  declare_blockers: 'Block', first_strike_damage: 'First strike', combat_damage: 'Damage', end_combat: 'End',
  postcombat_main: 'Main 2', end: 'End',
};

const NOOP_COMBAT_MENU: Omit<TableStepMenu, 'label'> = {
  ref: undefined,
  'aria-haspopup': 'menu',
  'aria-expanded': false,
  onClick: () => {},
  onKeyDown: () => {},
};

/** White for a stop on your turn, orange for one on others' turns. */
const stopDots = (state: StopState) => state === 'none' ? null : <span className={styles.dots} aria-hidden="true">
  {state !== 'others' && <span className={styles.dot} />}{state !== 'own' && <span className={styles.dot} data-side="others" />}
</span>;
/** The conditions on a step's stops, your turn's first. */
const stopConditions = (stops: PriorityStops, step: StopStep) => (['own', 'others'] as const).map((side) => {
  const condition = stops[side].includes(step) ? stopConditionOf(side, step, stops) : null;
  return condition && CONDITION_LABELS[condition];
});
/** Where these steps stop, such as "stops on your turn and others' turns (if anyone attacks)". */
function stopsOn(state: StopState, conditions: readonly (string | null)[] = []): string {
  const side = (name: string, condition: string | null | undefined) => condition ? `${name} (${condition[0]!.toLowerCase()}${condition.slice(1)})` : name;
  return state === 'none' ? 'no stop' : `stops on ${[
    ...(state !== 'others' ? [side('your turn', conditions[0])] : []), ...(state !== 'own' ? [side("others' turns", conditions[1])] : []),
  ].join(' and ')}`;
}

function buildTurnSteps(stops: PriorityStops, options: {
  at: number; combat: boolean; combatLabel: string; trigger?: (key: StopStep | 'combat') => Omit<TableStepMenu, 'label'>;
  firstStrike: boolean; toCome: PhasesToCome; without?: readonly string[] | undefined; disabled?: boolean; readOnly?: boolean;
}): TableStep[] {
  const gone = (part: string) => options.without?.includes(part), skipped = (part: string) => gone(part) ? ' (skipped this turn)' : '';
  const now = options.at < 0 ? null : TURN[options.at]!;
  const phase = now === null || now === 'untap' ? 'beginning' : now === 'cleanup' ? 'ending' : phaseOf(now);
  const passed = (s: StopStep) => now !== null && (phaseOf(s) === phase ? TURN.indexOf(s) < options.at : !options.toCome.has(phaseOf(s)));
  const item = (s: StopStep): TableStep => {
    const state = options.readOnly ? 'none' : stopState(stops, s);
    const words = options.readOnly ? `${stepName(s)}${skipped(s)}` : `${stepName(s)}${skipped(s)}: ${stopsOn(state, stopConditions(stops, s))}.`;
    return { id: s, label: LABELS[s], name: words, title: words, current: TURN.indexOf(s) === options.at, passed: passed(s), skipped: gone(s),
      menu: options.readOnly ? undefined : options.trigger && { label: words, ...options.trigger(s) }, disabled: options.disabled || options.readOnly, marker: stopDots(state) };
  };
  const combatState = options.readOnly ? 'none' : stopState(stops, ...COMBAT_STEPS);
  const combatWords = options.readOnly ? `${options.combatLabel}${skipped('combat')}` : `${options.combatLabel}${skipped('combat')}: ${stopsOn(combatState)}. Press to set each step.`;
  const combatMenu = options.readOnly ? undefined : { label: combatWords, ...(options.trigger?.('combat') ?? NOOP_COMBAT_MENU) };
  return [
    ...STOP_STEPS.filter((s) => TURN.indexOf(s) < TURN.indexOf('beginning_combat')).map(item),
    // Combat keeps the room of its widest label and of all its steps, so
    // opening it moves no step. First strike always shows, struck through
    // once this combat passes it without one (CR 510.4).
    { id: 'combat', label: options.combatLabel, ...(options.readOnly ? { name: combatWords, title: combatWords } : {}), room: 'Combat 2', disabled: options.disabled || options.readOnly, menu: combatMenu, partsRoom: COMBAT_STEPS.map(item),
      ...options.combat
        ? { partsLabel: options.combatLabel, parts: COMBAT_STEPS.map((s) => s === 'first_strike_damage' && !options.firstStrike && options.at > TURN.indexOf(s)
          ? { ...item(s), skipped: true } : item(s)) }
        : { passed: passed('end_combat'), skipped: gone('combat'), marker: stopDots(combatState) } },
    ...STOP_STEPS.filter((s) => TURN.indexOf(s) > TURN.indexOf('end_combat')).map(item),
  ];
}

/** Fixed-layout top bar for the starting/opening shell before the first
 * observation lands: identical midline step geometry and end tools to
 * `LiveBar`, so nothing shifts when cards arrive. Only a fresh launch
 * (`starting`) shows "Turn 1 / Opening hands"; open/resume/waiting shells keep
 * the same reserved lead width without asserting a turn number. */
export function LiveStartingBar({ stops, status, busy = true, starting = false, back }: {
  readonly stops: PriorityStops;
  readonly status: ReactNode;
  readonly busy?: boolean | undefined;
  readonly starting?: boolean | undefined;
  readonly back?: LiveBack | undefined;
}) {
  const steps = buildTurnSteps(stops, {
    at: -1, combat: false, combatLabel: 'Combat', firstStrike: false, toCome: new Set(), disabled: true,
  });
  return <TableBar
    start={back && <LiveBackControl back={back} />}
    lead={<TableBarLabel><span className={styles.turn} title={starting ? 'Opening hands' : undefined} aria-hidden={starting ? undefined : true}>
      {starting ? <><span>Turn <b>1</b></span><small>Opening hands</small></> : null}
    </span></TableBarLabel>}
    center={<TableSteps label="Steps of your turn: dots are your stops" steps={steps} more={{ label: "All stops", ...NOOP_COMBAT_MENU }} />}
    trail={<>
      <TableBarRule />
      <div className={styles.act}>
        <span className={styles.primary}><TableBarStatus busy={busy}>{status}</TableBarStatus></span>
      </div>
    </>}
    end={<>
      <TableBarStack />
      <TableBarButton icon="log" label="Log" disabled />
      <TableBarButton icon="sparkle" label="Effects: 0" title="Effects" disabled />
      <TableBarRule />
      <TableBarButton icon="gear" label="Settings" disabled />
    </>} />;
}

/** Fit the name and its suffix as one line. Two boxes leave a partial letter's gap after the ellipsis. */
function TurnOwner({ name, turn }: { name: string; turn: string }) {
  const line = useRef<HTMLElement>(null);
  const [text, setText] = useState(name + turn);
  useLayoutEffect(() => {
    const box = line.current!;
    const context = document.createElement('canvas').getContext('2d')!;
    const fit = () => {
      const style = getComputedStyle(box);
      context.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      const width = box.clientWidth;
      const letters = Array.from(name);
      let label = name + turn;
      while (letters.length && context.measureText(label).width > width) {
        letters.pop();
        label = letters.join('') + '…' + turn;
      }
      setText(label);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(box);
    return () => observer.disconnect();
  }, [name, turn]);
  return <small ref={line} className={styles.owner} aria-label={name + turn}>{text}</small>;
}

/** The live table's one top bar, built like the playtester's: the way back;
 * the turn with its steps, whose dots mark the stops on your turn and on
 * others', and Combat ▾ with combat's steps; the
 * primary command with its stack context; then the stack, Log, Effects, Settings.
 * Combat opens into its steps while it lasts. */
export function LiveBar({ turn, round = null, dayNight, owner, next, step, own, setup, firstStrike, combatNumber, toCome, without, stops, onStopsChange, rules, primary, passIdle, passed, notice, warning, stack, full, onCancelFull,
  back, score, layout, stackSlot, log, effects, manaWarning, onManaWarningChange, effectMarks, onEffectMarksChange, rows = 'auto', onRowsChange, cardMarks = true, onCardMarksChange, textCards = false, onTextCardsChange, onKeys, effectsAuto, onEffectsAutoChange, moveSound, onMoveSoundChange, speed, onSpeedChange, menu, menuAt, readOnly = false }: {
  readonly turn: number;
  /** The turn's round around the table; it replaces the turn number when set. */
  readonly round?: number | null;
  /** Nothing while it is neither (CR 732.1). */
  readonly dayNight?: 'day' | 'night' | null | undefined;
  /** Whose turn it is, as the bar says it, such as "Seat 3" and "'s extra turn"
   * or "'s 2nd combat": a long name shortens, the words after it never do.
   * `title` says it all, such as "Seat 3's extra turn, 2nd combat". */
  readonly owner: { readonly name: string; readonly turn: string; readonly title: string };
  /** Who takes the next turn, when it is an extra one or passes a seat over;
   * `title` lists every coming turn. */
  readonly next?: { readonly name: string; readonly title: string } | null | undefined;
  readonly step: TurnStep;
  /** The viewer takes this turn. */
  readonly own: boolean;
  /** Opening hands: no step is current yet. */
  readonly setup: boolean;
  /** This combat has a first-strike damage step; without one, the step
   * shows struck through once passed. */
  readonly firstStrike: boolean;
  /** Which of the turn's combats the Combat step names; added ones follow the first (CR 500.8). */
  readonly combatNumber: number;
  readonly toCome: PhasesToCome;
  /** The parts this turn goes without, as core lists them: struck through. */
  readonly without?: readonly string[] | undefined;
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  /** The trigger rules, listed and edited in the stops dialog. */
  readonly rules: StopsRules;
  readonly primary: LivePrimary;
  /** Space doesn't press Pass now. */
  readonly passIdle?: boolean | undefined;
  readonly passed?: LivePassed | null | undefined;
  readonly stack: { readonly name: string; readonly kind: string } | null;
  readonly warning: { readonly text: string } | null;
  /** The named step stop, with shorter versions for a narrow lead. */
  readonly notice?: { readonly text: string; readonly shorter?: readonly string[] | undefined; readonly oneLine?: readonly string[] | undefined;
    readonly media?: ReactNode } | null | undefined;
  /** Full control: every priority stops. */
  readonly full?: boolean | undefined;
  /** Ends Full control this turn: the chip is then its button. */
  readonly onCancelFull?: (() => void) | null | undefined;
  readonly back?: LiveBack | undefined;
  /** Which game of a match this is, and the games won, yours first. */
  readonly score?: { number: number; wins: readonly number[]; title: string } | undefined;
  readonly layout?: { active: boolean; toggle: () => void; limit: number; mats: number; onMatsChange: (count: number) => void } | undefined;
  /** Receives the stack button's room, for PlayTable to fill. */
  readonly stackSlot: (element: HTMLElement | null) => void;
  /** The Log and Effects drawers share the table's side panel. */
  readonly log: { readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  readonly effects: { readonly count: number; readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  readonly manaWarning: boolean;
  readonly onManaWarningChange: ((on: boolean) => void) | undefined;
  readonly effectMarks: boolean;
  readonly onEffectMarksChange?: ((on: boolean) => void) | undefined;
  /** Battlefield rows: auto, or always 2 or 3. */
  readonly rows?: PlayRows | undefined;
  readonly onRowsChange?: ((rows: PlayRows) => void) | undefined;
  /** Set to open Settings at a point, as a right-click on the table does. */
  readonly menuAt?: RefObject<((x: number, y: number) => void) | null> | undefined;
  /** Card marks, such as marked damage, on table cards. */
  readonly cardMarks?: boolean | undefined;
  readonly onCardMarksChange?: ((on: boolean) => void) | undefined;
  /** Cards as text instead of images. */
  readonly textCards?: boolean | undefined;
  readonly onTextCardsChange?: ((on: boolean) => void) | undefined;
  /** Opens the keyboard shortcuts, as `?` does. */
  readonly onKeys?: (() => void) | undefined;
  readonly effectsAuto: boolean;
  readonly onEffectsAutoChange: (on: boolean) => void;
  readonly moveSound?: boolean | undefined;
  readonly onMoveSoundChange?: ((on: boolean) => void) | undefined;
  /** How the stack's resolutions play: Instant, Normal or Slow. */
  readonly speed?: BeatSpeed | undefined;
  readonly onSpeedChange?: ((speed: BeatSpeed) => void) | undefined;
  /** The host's session details and actions. */
  readonly menu: readonly TableMenuItem[];
  /** Replay mode: phase track is read-only without stop dots, and live-only gameplay settings are omitted. */
  readonly readOnly?: boolean | undefined;
}) {
  const side = own ? 'own' as const : 'others' as const;
  const at = setup ? -1 : TURN.indexOf(step);
  const combat = !setup && (COMBAT_STEPS as readonly string[]).includes(step);
  const [editing, setEditing] = useState(false);
  const combatLabel = combatNumber > 1 ? `Combat ${combatNumber}` : 'Combat';
  const settings = useTableMenu();
  // The settings menu opening again takes the thanks away.
  const report = back?.report, thanked = report?.form?.state === 'sent' && settings.open;
  useEffect(() => { if (thanked) report!.close(); }, [thanked]); // eslint-disable-line react-hooks/exhaustive-deps
  const keepBoard = back?.keepBoard, asksKeep = !!keepBoard && settings.open, notNow = useRef(keepBoard?.notNow);
  notNow.current = keepBoard?.notNow;
  // The engine says each time the menu opens; undefined until it has.
  const [refused, setRefused] = useState<string | null>();
  useEffect(() => {
    if (!asksKeep) return;
    let open = true;
    void notNow.current?.().then((reason) => { if (open) setRefused(reason); });
    return () => { open = false; setRefused(undefined); };
  }, [asksKeep]);
  const passedMenu = useTableMenu();
  const preset = presetName(stops);
  const notesRef = useRef<HTMLSpanElement>(null);
  // The notice's wording that fits (an index into its words, longest
  // first), and the notes' width each longer one was cut at: it is tried
  // again only once the notes are wider than that.
  // A change in the number of digits can change the space left for the stop.
  const wordings = notice ? [notice.text, ...notice.shorter ?? []] : [];
  // The last wording again, without the image.
  const unpictured = !!notice?.oneLine && !!notice.media;
  if (unpictured) wordings.push(wordings.at(-1)!);
  const wordingKey = [passed?.total.toString().length, ...wordings].join('\u0000');
  const [wording, setWording] = useState({ key: wordingKey, at: 0 });
  const cutAt = useRef<number[]>([]);
  if (wording.key !== wordingKey) { setWording({ key: wordingKey, at: 0 }); cutAt.current = []; }
  const said = wordings[Math.min(wording.at, wordings.length - 1)] ?? '';
  const bare = unpictured && wording.at >= wordings.length - 1;
  const oneLine = !!notice?.oneLine?.includes(said);
  useLayoutEffect(() => {
    const notes = notesRef.current;
    if (!notes) return;
    const fit = () => {
      const words = notes.querySelector<HTMLElement>('[data-notice-words]');
      if (words && wording.key === wordingKey) {
        const cut = words.scrollHeight > words.clientHeight + 1 || words.scrollWidth > words.clientWidth + 1;
        if (cut && wording.at < wordings.length - 1) {
          cutAt.current[wording.at] = notes.clientWidth;
          return setWording({ key: wordingKey, at: wording.at + 1 });
        }
        if (!cut && wording.at > 0 && notes.clientWidth > (cutAt.current[wording.at - 1] ?? Infinity) + 1)
          return setWording({ key: wordingKey, at: wording.at - 1 });
      }
    };
    fit();
    const watch = new ResizeObserver(fit);
    watch.observe(notes);
    return () => watch.disconnect();
  }, [wordingKey, wording]);
  const object = stack && (stack.kind ? `${stack.name} ${stack.kind}` : stack.name);
  const description = [warning?.text, object].filter(Boolean).join('. ');
  const chip = passed && <>
    <TableBarChip {...passedMenu.trigger} aria-label={`Passed for you: ${passed.total}`} title="Passed for you this turn" className={styles.passedChip}>
      <span aria-hidden="true">↷</span>{passed.total} passed
    </TableBarChip>
    <TableMenu label="Passed for you" {...passedMenu.menu} items={passed.entries.length ? [
      { kind: 'heading', id: 'passed', label: 'Passed for you this turn' },
      ...passed.entries.map((e): TableMenuItem => e.action
        ? { kind: 'action', id: e.id, label: e.name, sub: e.sub, media: e.media, detail: e.action.label, detailTone: 'link', onSelect: e.action.run }
        : { kind: 'text', id: e.id, label: e.name, sub: e.sub, media: e.media }),
    ] : [{ kind: 'text', id: 'none', label: 'Nothing this turn' }]} />
  </>;
  return <>
    <TableBar seat={primary.kind === 'status' ? primary.seat : undefined}
      start={<>{back && <LiveBackControl back={back} />}
        {layout && <TableBarButton icon="panorama" label={layout.active ? 'Switch to focused view (V)' : 'Switch to panoramic view (V)'}
          aria-keyshortcuts="V" onClick={layout.toggle} />}
        {score && <TableBarLabel><span title={score.title}>Game <b>{score.number}</b>, <b>{score.wins.join("–")}</b></span></TableBarLabel>}</>}
      lead={<>
        {back?.practice && <TableBarChip title="Practice line from a recorded decision; original game unchanged">Practice</TableBarChip>}
        {full && (onCancelFull
          ? <TableBarChip tone="warn" className={styles.full} aria-label="Full control this turn: cancel" title="Cancel Full control this turn"
            onClick={onCancelFull}>Full control</TableBarChip>
          : <TableBarChip tone="warn" className={styles.full}>Full control</TableBarChip>)}
        {next && <TableBarChip className={styles.next} title={next.title}><span className={styles.clip}>Next: {next.name}</span></TableBarChip>}
        <span ref={notesRef} className={styles.notes}>
          {notice && <TableBarChip media={bare ? undefined : notice.media} title={notice.text} className={styles.notice}>
            <span className={`${styles.clip} ${oneLine ? styles.oneLine : ''}`} data-notice-words="">{said}</span>
          </TableBarChip>}
          {chip}
        </span>
        <TableBarDayNight value={dayNight} />
        <TableBarLabel><span className={styles.turn} role="group" title={owner.title}>
          <span>{round !== null ? <>Round <b>{round}</b></> : <>Turn <b>{turn}</b></>}</span>
          <TurnOwner name={owner.name} turn={owner.turn} />
        </span></TableBarLabel>
      </>}
      center={readOnly
        ? <div className={styles.readOnlyTrack}><TableSteps label={`Steps of ${own ? 'your' : 'this'} turn`}
          steps={buildTurnSteps(stops, { at, combat, combatLabel, firstStrike, toCome, without, readOnly: true })} /></div>
        : <StopTrack own={own} stops={stops} onChange={onStopsChange}
          options={{ at, combat, combatLabel, firstStrike, toCome, without }} />}
      trail={<>
        <TableBarRule />
        <div className={styles.act}>
          <span className={styles.primary}><Primary primary={primary} keyIdle={passIdle} full={!!full} playtest={back?.playtest} replayBack={back?.replayBack} description={description} /></span>
          {(warning || stack) && <span className={styles.context} title={description}>
            {warning && <span className={styles.warning} role="status">
              <strong>{warning.text}</strong>
            </span>}
            {stack && <span className={styles.stack}><span>{stack.name}</span>{stack.kind && <> {stack.kind}</>}</span>}
          </span>}
        </div>
      </>}
      end={<>
        <TableBarStack slot={stackSlot} />
        <TableBarButton icon="log" label="Log" aria-expanded={log.open} aria-controls={log.open ? log.id : undefined} onClick={log.onToggle} />
        <TableBarButton icon="sparkle" label={`Effects: ${effects.count}`} title="Effects" badge={effects.count || undefined}
          aria-expanded={effects.open} aria-controls={effects.open ? effects.id : undefined} onClick={effects.onToggle} />
        <TableBarRule />
        <TableSettingsMenu control={settings} menuAt={menuAt}
          table={[
            ...(onTextCardsChange ? [{ kind: 'radio', id: 'cards', label: 'Cards', value: textCards ? 'text' : 'images',
              options: [{ value: 'images', label: 'Images' }, { value: 'text', label: 'Text' }],
              onChange: (value: string) => onTextCardsChange(value === 'text') } as const] : []),
            ...(layout ? [{ kind: 'radio', id: 'mats', label: 'Panorama mats', value: String(Math.min(layout.mats, layout.limit)),
              options: [2, 3, 4].filter(n => n <= layout.limit).map(n => ({ value: String(n), label: n })),
              onChange: (value: string) => layout.onMatsChange(Number(value)) } as const] : []),
            ...(onRowsChange ? [{ kind: 'radio', id: 'rows', label: 'Battlefield rows', value: String(rows),
              options: [{ value: 'auto', label: 'Auto' }, { value: '2', label: '2' }, { value: '3', label: '3' }],
              onChange: (value: string) => onRowsChange(value === '2' ? 2 : value === '3' ? 3 : 'auto') } as const] : []),
            ...(onCardMarksChange ? [{ kind: 'switch', id: 'card-marks', label: 'Card marks', checked: cardMarks,
              onToggle: () => onCardMarksChange(!cardMarks) } as const] : []),
            ...(onEffectMarksChange ? [{ kind: 'switch', id: 'marks', label: 'Effect marks on cards and life', checked: effectMarks,
              onToggle: () => onEffectMarksChange(!effectMarks) } as const] : []),
          ]}
          gameplay={readOnly ? [] : [
            { kind: 'switch', id: 'mana-warning', label: 'Warn before losing mana', checked: manaWarning, disabled: !onManaWarningChange, onToggle: () => onManaWarningChange?.(!manaWarning) },
            { kind: 'switch', id: 'auto', label: 'Open Effects when there are effects', checked: effectsAuto, onToggle: () => onEffectsAutoChange(!effectsAuto) },
            ...(onMoveSoundChange ? [{ kind: 'switch', id: 'sound', label: "Sound when it's your move", checked: !!moveSound,
              onToggle: () => onMoveSoundChange(!moveSound) } as const] : []),
            ...(onSpeedChange ? [{ kind: 'radio', id: 'speed', label: 'Resolution speed', value: speed ?? 'normal',
              options: [{ value: 'instant', label: 'Instant' }, { value: 'normal', label: 'Normal' }, { value: 'slow', label: 'Slow' }],
              onChange: (value: string) => onSpeedChange(value === 'instant' || value === 'slow' ? value : 'normal') } as const] : []),
            { kind: 'action', id: 'edit', label: 'Edit all stops…', detail: preset, onSelect: () => setEditing(true) },
          ]}
          shortcuts={[
            ...(onKeys ? [{ kind: 'action', id: 'keys', label: 'Keyboard shortcuts', keys: ['?'], onSelect: onKeys } as const] : []),
            ...(report ? [{ kind: 'action', id: 'report', label: 'Report a problem…', onSelect: report.open } as const] : []),
          ]}
          game={[
            ...(back?.rename ? [{ kind: 'action', id: 'rename', label: 'Rename game…', onSelect: back.rename } as const] : []),
            ...menu,
            ...(back?.end ? [{ kind: 'action', id: 'end', label: 'End without result…', onSelect: back.end } as const] : []),
            ...(back?.rulesOff ? [{ kind: 'disclosure', id: 'rules-off', label: 'Return to playtest', items: [
              ...(keepBoard ? [{ kind: 'action', id: 'keep-board', label: 'Keep this board…', disabled: refused !== null,
                sub: refused ?? 'The game ends. You edit this board by hand.', onSelect: () => keepBoard.ask() } as const] : []),
              { kind: 'action', id: 'original', label: 'Restore original board…', sub: 'Ends the game and restores your playtest.', onSelect: back.rulesOff },
            ] } as const] : []),
          ]}
        />
      </>} />
    {report && <div className={styles.corner}><ReportForm report={report} /></div>}
    {!readOnly && editing && <StopsDialog stops={stops} onChange={onStopsChange} rules={rules} current={setup ? null : { side, step }}
      onClose={() => setEditing(false)} />}
  </>;
}

type StopMenu = StopStep | 'combat' | 'all' | 'compact';
const SIDES = ['own', 'others'] as const;

/** One anchored picker for the full track, its combat tray and the compact step. */
function StopTrack({ own, stops, onChange, options }: {
  own: boolean;
  stops: PriorityStops;
  onChange: (next: PriorityStops) => void;
  options: Parameters<typeof buildTurnSteps>[1];
}) {
  const { trigger, menu } = useTableMenu();
  const [source, setSource] = useState<StopMenu>('all');
  const [expanded, setExpanded] = useState(false);
  // A phase change or resize can remove the trigger while the picker is up.
  const { anchor, open, onClose, list } = menu;
  useLayoutEffect(() => {
    if (!open || !anchor) return;
    if (!anchor.isConnected || anchor.closest('[inert]')) { onClose(); return; }
    const resize = new ResizeObserver(() => { if (!anchor.getClientRects().length) onClose(); });
    resize.observe(anchor);
    return () => resize.disconnect();
  }, [open, anchor, onClose, options.combat]);
  useLayoutEffect(() => {
    if (expanded) list.current?.querySelector('button')?.focus({ preventScroll: true });
  }, [expanded, list]);
  const bind = (key: StopMenu): Omit<TableStepMenu, 'label'> => {
    function select(button: HTMLButtonElement) {
      trigger.ref(button);
      setSource(key);
      setExpanded(false);
    }
    return {
      ...trigger, ref: undefined, 'aria-expanded': open && source === key,
      // After a pointer open, Tab can reach the next step before the menu.
      onFocus(e) { if (open && anchor !== e.currentTarget) onClose(); },
      onClick(e) { select(e.currentTarget); trigger.onClick(e); },
      onKeyDown(e) {
        if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
        select(e.currentTarget);
        trigger.onKeyDown(e);
      },
    };
  };
  const steps = buildTurnSteps(stops, { ...options, trigger: bind });
  const key = expanded || source === 'compact' ? 'all' : source;
  const track = <TableSteps label={`Steps of ${own ? 'your' : 'this'} turn: dots are your stops`} steps={steps}
    more={{ label: 'All stops', ...bind('all') }} chip={{ label: 'All stops', ...bind('compact') }} />;
  if (!open) return <>{track}</>;

  const grid = key === 'all' || key === 'combat';
  const items: TableMenuItem[] = [];
  if (grid) {
    items.push({ kind: 'text', id: 'sides', label: <span className={styles.sides} aria-hidden="true">
      <span>{stopDots('own')} Yours</span><span>{stopDots('others')} Others</span>
    </span> });
    for (const step of key === 'all' ? STOP_STEPS : COMBAT_STEPS) {
      if (key === 'all' && (step === 'beginning_combat' || step === 'postcombat_main')) items.push({ kind: 'separator', id: 'before-' + step });
      items.push({ kind: 'switches', id: step, label: <span>{stepName(step)}</span>, options: SIDES.map(side => {
        const condition = stopConditionOf(side, step, stops);
        return {
          name: `${side === 'own' ? 'Your turn' : "Others' turns"}: ${stepName(step)}`,
          title: condition ? CONDITION_LABELS[condition] : undefined,
          checked: stops[side].includes(step), onToggle: () => onChange(toggleStop(stops, side, step)),
        };
      }) });
    }
    items.push({ kind: 'text', id: 'others-combat', label: 'Others’ combat stops need an attack',
      ...(stops.attacked ? { sub: 'Blocks and damage stop only if you’re attacked' } : {}) });
  } else {
    for (const side of SIDES) {
      const condition = stopConditionOf(side, key, stops);
      items.push({
        kind: 'switch', id: side, stays: true, checked: stops[side].includes(key),
        label: <span className={styles.sideLabel}>{stopDots(side)}{side === 'own' ? 'Your turns' : 'Other players’ turns'}</span>,
        ...(condition ? { sub: CONDITION_LABELS[condition] } : {}),
        onToggle: () => onChange(toggleStop(stops, side, key)),
      });
    }
  }
  if (!COMBAT_STEPS.some(s => stops.own.includes(s)) && (grid || COMBAT_STEPS.some(s => s === key))) {
    items.push({ kind: 'text', id: 'no-attacks', label: 'No attacks on your turn', sub: 'Set a stop to declare attackers' });
  }
  if (key !== 'all') items.push({ kind: 'separator', id: 'rule' },
    { kind: 'action', id: 'all', label: 'All stops', detail: <span aria-hidden="true">›</span>, stays: true, onSelect: () => setExpanded(true) });
  return <>
    {track}
    <TableMenu {...menu} align="center" narrow={!grid} className={styles.stopMenu}
      label={key === 'all' ? 'All stops' : key === 'combat' ? 'Combat stops' : stepName(key)} items={items} />
  </>;
}

/** The way back as the bar's start; also the whole bar before a table shows. */
export function LiveBackControl({ back }: { readonly back: LiveBack }) {
  return back.href !== undefined ? <TableBarBack label={back.label} href={back.href} /> : <TableBarBack label={back.label} onClick={back.go} />;
}

function Primary({ primary, keyIdle, full, playtest, replayBack, description }: { description: string; primary: LivePrimary; keyIdle?: boolean | undefined; full: boolean; playtest: LiveBack['playtest']; replayBack?: LiveBack['replayBack'] }) {
  if (primary.kind === 'status') return <Status key={primary.move ?? 'wait'} primary={primary} playtest={playtest} replayBack={replayBack} />;
  if (primary.kind === 'yield') return <TableBarStatus tone="good"
    action={<button type="button" onClick={primary.onCancel} aria-label={`Cancel: ${yieldLabel(primary.held)}`}>Cancel</button>}>
    {yieldLabel(primary.held)}
  </TableBarStatus>;
  return <PassPrimary key={primary.id} primary={primary} keyIdle={keyIdle} full={full} description={description} />;
}

/** True for a moment after mount: a move that just became the viewer's. */
function useCue(on: boolean) {
  const [cue, setCue] = useState(on);
  useEffect(() => {
    if (!cue) return;
    const timer = setTimeout(() => setCue(false), 1200);
    return () => clearTimeout(timer);
  }, [cue]);
  return cue;
}

function Status({ primary, playtest, replayBack }: { primary: Extract<LivePrimary, { kind: 'status' }>; playtest: LiveBack['playtest']; replayBack?: LiveBack['replayBack'] }) {
  const cue = useCue(primary.move !== undefined);
  const action = playtest ? <button type="button" onClick={playtest}>Back to playtest</button>
    : replayBack ? <button type="button" onClick={replayBack}>Back to replay</button> : undefined;
  return <TableBarStatus busy={primary.busy} title={primary.title} seat={primary.seat !== undefined} cue={cue}
    action={action}>{primary.text}</TableBarStatus>;
}

/** Pass and its menu. Its own component, so the menu's open state ends
 * whenever Pass gives way to a status or a yield, and each decision cues
 * once. Y opens the menu from anywhere on the page but a text field. */
function PassPrimary({ primary, keyIdle, full, description }: { description: string; primary: Extract<LivePrimary, { kind: 'pass' }>; keyIdle?: boolean | undefined; full: boolean }) {
  const offers = useTableMenu();
  const { open, setOpen, menu } = offers;
  const cue = useCue(true);
  const offered = primary.offers.length > 0 && !primary.disabled;
  useEffect(() => { if (open && !offered) setOpen(false); }, [open, offered, setOpen]);
  useEffect(() => {
    if (!offered) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 'y' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], [popover], dialog')) return;
      e.preventDefault();
      // A keyboard open: focus enters the menu, and returns to where it was.
      menu.enter.current = 'first';
      setOpen(true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [offered, menu.enter, setOpen]);
  const group = (name: PassOffer['group']) => primary.offers.filter((o) => o.group === name).map((o): TableMenuItem => ({
    kind: 'action', id: o.id, label: o.label, ...(o.key ? { keys: [o.key] } : {}), media: o.media, onSelect: o.onSelect,
  }));
  const acts = group('act'), yields = group('yield'), rule = [...group('rule'), ...group('mute')], control = group('full');
  const items: TableMenuItem[] = [
    ...(acts.length ? [...acts, { kind: 'separator', id: 'act-line' } as const] : []),
    ...(yields.length ? [{ kind: 'heading', id: 'until', label: 'Pass until' } as const, ...yields] : []),
    ...(rule.length ? [{ kind: 'separator', id: 'rule-line' } as const, ...rule] : []),
    ...(control.length ? [{ kind: 'separator', id: 'full-line' } as const, ...control] : []),
  ];
  return <>
    <TableBarPrimary keys={['Space']} keysIdle={keyIdle} aria-keyshortcuts={keyIdle ? undefined : 'Space'} disabled={primary.disabled} onClick={primary.onPass} cue={cue}
      title="Pass priority" aria-label="Pass" aria-description={description || undefined} tone={full ? 'warn' : undefined}>
      Pass
    </TableBarPrimary>
    {/* Kept, disabled, with nothing to offer, as the command's one end. */}
    {offered ? <TableBarPrimaryMore label="Pass until" aria-keyshortcuts="Y" tone={full ? 'warn' : undefined} {...offers.trigger} />
      : <TableBarPrimaryMore label="Pass until" disabled tone={full ? 'warn' : undefined} />}
    {primary.offers.length > 0 && <TableMenu label="Pass until" {...offers.menu} items={items} />}
  </>;
}
