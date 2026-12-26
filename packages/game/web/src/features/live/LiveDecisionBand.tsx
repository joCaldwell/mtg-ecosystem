import { Fragment, useEffect, useRef, type CSSProperties, type Dispatch, type ReactNode, type RefObject, type SetStateAction } from 'react';
import { PlayManaText, PlayReplacedCost, spokenMana, TableAction, TableActionFind, TableActionHeading, TableActionNote, TableActions, TableDecisionBar, TableMenu, TableSetAsideMark, useSpaceAction, useStageTakesSpace, useTableMenu } from '@multiverse/game-ui';
import type { LateSpace } from '../../decisions/late-space.ts';
import { finishAnswer } from '../../decisions/payment.ts';
import { yieldLabel } from '../../decisions/priority-stops.ts';
import { saysName } from '../../decisions/table-choice.ts';
import { abilitySays } from '../../presentation/live-stack.ts';
import { useDecisionRow, type DecisionRowInput, type RowAction, type RowGroup } from './live-decision-rows.tsx';
import { Held } from './LimitPause.tsx';
import { PaymentStrip } from './PaymentStrip.tsx';
import type { Company } from './company.ts';
import { AwayBar, useAway, useNudgeButton, useWaiting, WaitingBar, WaitingFor } from './WaitingBar.tsx';
import type { TableNudge } from './use-table-signals.ts';
import type { LiveAutopilot } from './use-live-autopilot.ts';
import { answerLabel, type LiveBarState } from './use-live-bar.tsx';
import styles from './LivePlayTable.module.css';

/** Keep the counted button and commits still while the chooser inspects individual copies. */
function GroupedChoice({ group, busy }: { group: RowGroup; busy: boolean }) {
  const { trigger, menu } = useTableMenu();
  return <>
    <TableAction {...trigger} disabled={busy} aria-pressed={group.members.some(member => member.pressed)}>
      {group.media}<PlayManaText text={group.label} />
    </TableAction>
    <TableMenu {...menu} label={group.label} placement="above" items={group.members.map(member => ({
      kind: 'action', id: member.id, label: <PlayManaText text={member.label} />, media: member.media,
      detail: member.pressed ? 'Chosen' : null, disabled: busy || !!member.disabled, onSelect: member.onSelect,
    }))} />
  </>;
}

/** The standing answers a question that comes again offers, for this card and this game. */
function Always({ of, busy, onTake }: { of: NonNullable<LiveAutopilot['always']>; busy: boolean; onTake: LiveAutopilot['takeAnswer'] }) {
  const { trigger, menu } = useTableMenu();
  return <>
    <TableAction {...trigger} disabled={busy}>Always<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4" /></svg></TableAction>
    <TableMenu {...menu} label={`When ${of.name} asks`} placement="above" align="end" items={[
      { kind: 'heading', id: 'when', label: `When ${of.name} asks, this game` },
      ...[true, false].map((accept) => ({ kind: 'action' as const, id: String(accept), label: answerLabel({ ...of, accept }), onSelect: () => onTake({ ...of, accept }) })),
    ]} />
  </>;
}

export interface LiveDecisionBandInput extends DecisionRowInput {
  readonly scope: RefObject<HTMLDivElement | null>;
  readonly status?: ReactNode;
  /** The bar of a game held at a limit, in place of any decision. */
  readonly limit?: ReactNode;
  readonly inFlight: boolean;
  readonly company?: Company | undefined;
  readonly nudge?: TableNudge | undefined;
  /** Where the game's events stand. */
  readonly cursor: string;
  readonly pressed: RefObject<string>;
  readonly bar: LiveBarState;
  readonly beatHurried: boolean;
  readonly spaceHeld: string | null;
  readonly setSpaceHeld: Dispatch<SetStateAction<string | null>>;
  readonly unseen: RefObject<boolean>;
  readonly hold: () => void;
  readonly late: LateSpace;
  /** A stage is open over the table: no list opens over it by itself. */
  readonly stageOpen: boolean;
  /** Goes back from what an attack or block costs to choosing it. */
  readonly redeclare: () => void;
}

/** Builds the decision band above the hand (`PaymentStrip`, `TableDecisionBar`,
 * status notes) and wires the table's Space shortcut. */
export function useLiveDecisionBand(input: LiveDecisionBandInput) {
  const {
    scope, model, view, request, asked, explanation, current, catching, identity, requestKey,
    status, limit, inFlight, answeredFor, pressed, cardAt, state, respond,
    autopilot, payment, stage, bar, company, nudge, cursor, beatHurried, spaceHeld, setSpaceHeld, unseen, hold, late, redeclare, stageOpen,
  } = input;

  const waiting = useWaiting(view, company, cursor, input.over !== null);
  const away = useAway(view, company, input.over === null && !limit && request?.player !== view.viewer);
  const { row: own, refusal, stepNote } = useDecisionRow(input);
  // One bar at a time: who the table waits for stands in for the words of a row that asks nothing.
  const row = own?.setup && waiting.length || (own?.setup || own?.passive) && away.length ? null : own;
  const passiveNudge = useNudgeButton(row?.passive && !row.commits.length ? waiting : [], nudge);

  const spaceId = row?.space === undefined ? row?.primary : row.space;
  const rowPrimary = spaceId && !row!.spaceIdle ? [...row!.commits, ...row!.options].find((action): action is RowAction => action.id === spaceId && !('members' in action) && !action.disabled) : undefined;
  const press = (action: RowAction, main: boolean) => () => { pressed.current = main ? requestKey : ''; action.onSelect(); };
  // Space passes past a row only where that resolves the stack: with it empty, a
  // pass leaves the step while the row stands for something else, such as a
  // card's choices (Josh, 2026-12-24). Space with Ctrl held counts too, so
  // holding Ctrl steps through stops.
  const holds = !view.stack.length && !!row && row.options.length + row.commits.length > 0;
  const spacePass = !holds && bar.primary.kind === 'pass' && !bar.primary.disabled ? bar.primary.onPass : null;
  // Browsing, Space presses the bar's Close and nothing else: never a payment or a pass.
  const space = limit ? null : payment.choices.length || autopilot.warn ? null : stage.browsed ? rowPrimary ? press(rowPrimary, true) : null
    : state.focus !== null ? spacePass : payment.paySpace ?? (row && !row.busy && rowPrimary ? press(rowPrimary, rowPrimary.id === row.primary) : row?.spaceIdle ? null : spacePass);
  const held = catching || beatHurried, onSpace = held ? hold : space;
  // A Space that comes late for what the table did by itself does nothing more, whatever the bar offers by then.
  // Whether the press held is a Space: a click on Pass is never late.
  const heldKey = useRef(false);
  const stageTakes = useStageTakesSpace(scope);
  const tooLate = () => late.takes(payment.payKey, performance.now());
  useSpaceAction(scope, !limit && (onSpace || late.awaitsPay(payment.payKey, performance.now())) ? () => { if (tooLate()) return; heldKey.current = held; onSpace?.(); } : null, { ctrl: true });
  const accept = row?.yes && !row.busy && !held && !limit && !stage.browsed && !payment.choices.length && state.focus === null
    ? row.options.find((action): action is RowAction => action.id === row.yes && !('members' in action) && !action.disabled) : undefined;
  const onYes = useRef<(() => void) | null>(null);
  onYes.current = accept ? press(accept, false) : null;
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!onYes.current || e.key.toLowerCase() !== 'a' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as Element | null)?.closest?.('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], [popover], dialog') || document.querySelector('dialog[open]')) return;
      e.preventDefault();
      onYes.current();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);
  // A held Space runs once its decision is current, as one press there; a
  // decision the game moves past drops it. Pressed before its bar showed,
  // it never declines (No blocks) or aims in a decision the player has not seen.
  useEffect(() => {
    if (spaceHeld === null || (held && spaceHeld === requestKey)) return;
    setSpaceHeld(null);
    const byKey = heldKey.current;
    heldKey.current = false;
    if (spaceHeld === requestKey && current && !(unseen.current && rowPrimary && (rowPrimary.id !== row?.primary || rowPrimary.id === 'target')) && !(byKey && tooLate())) space?.();
  });

  // A yield the bar does not show, as another decision is open: its Cancel stays in reach.
  // One the valve paused says so there, instead.
  const yieldWords = bar.yieldPrimary && (bar.paused ?? yieldLabel(bar.yieldPrimary.held));
  const yieldNote = bar.yieldPrimary && !bar.holding && <TableActionNote key="yield">{yieldWords}
    <TableAction tone="plain" aria-label={`Cancel: ${yieldWords}`} onClick={bar.yieldPrimary.onCancel}>Cancel</TableAction></TableActionNote>;
  const refusalNote = refusal && !row && <TableActionNote key="refused" alert><b role="status">{refusal}</b></TableActionNote>;
  // It comes with core's answer: above the bar, where it moves none of its buttons.
  const autoNote = payment.unplanned && !stage.browsed && <TableActionNote key="auto"><span role="status">Auto can't plan this. Tap your mana yourself</span></TableActionNote>;
  const staysNote = payment.stays && <TableActionNote key="stays"><span role="status"><PlayManaText text={payment.stays} /></span></TableActionNote>;
  // COR-278: the payment is good, but a card that reads the mana may get less from it than from another.
  const lessNote = payment.leftOut && !stage.browsed && <TableActionNote key="less"><span role="status">{payment.leftOut}</span></TableActionNote>;
  const notes = yieldNote || status || refusalNote || autoNote || staysNote || lessNote ? <>{yieldNote}{status}{refusalNote}{autoNote}{staysNote}{lessNote}</> : null;
  // R: the row's secondaries, Cancel when core allows it, the primary last.
  const cancels = request && asked?.cancel && explanation?.cancel ? [{ id: 'cancel', label: explanation.cancel, disabled: !payment.ready, onSelect: payment.cancel }] : [];
  const commits = row ? [...row.commits.filter((action) => action.id !== row.primary), ...(row.cancelLast ? [] : cancels),
    ...row.commits.filter((action) => action.id === row.primary), ...(row.cancelLast ? cancels : [])] : [];
  // This decision's answer is on its way: the primary spins in place.
  const answering = inFlight && answeredFor.current === requestKey && pressed.current === requestKey;
  const rowButton = (action: RowAction, main: boolean) => {
    const disabled = action.id === 'cancel' ? action.disabled : row!.busy || action.disabled;
    const busy = main && answering;
    return <TableAction key={action.id} tone={main ? 'go' : 'quiet'} keys={action.keys ?? (action.id === spaceId ? ['Space'] : action.id === row!.yes ? ['A'] : undefined)} keysIdle={row!.spaceIdle || action.id === spaceId && stageTakes || current && !row!.busy && action.disabled} badge={action.badge} disabled={disabled} busy={busy} card={action.card} lights={action.lights}
      className={[action.owner !== undefined && styles.owned, action.short && styles.short].filter(Boolean).join(' ') || undefined}
      style={action.owner !== undefined ? { '--game-seat': `var(--game-seat-${action.owner})` } as CSSProperties : undefined}
      title={action.title && spokenMana(action.title)} aria-pressed={action.pressed} aria-current={action.current || undefined} onClick={press(action, main)}>{action.media}<span data-card-reference={action.card && !disabled ? '' : undefined}>{action.room ? <Held text={action.label} room={action.room} /> : <PlayManaText text={action.label} />}</span>{action.was && <PlayReplacedCost cost={action.was} />}</TableAction>;
  };
  const rowOptions = row && (row.content || row.options.length) ? <>
    {row.content}
    {row.options.map((option) => <Fragment key={'members' in option ? identity + option.id : option.id}>{option.heading && <TableActionHeading>{option.heading}</TableActionHeading>}
      {'members' in option ? <GroupedChoice group={option} busy={row.busy} /> : rowButton(option, false)}</Fragment>)}
  </> : null;
  const barAlert = row ? stepNote ?? refusal ?? row.alert : null;
  // A payment names what it is for: the card it turns up, or the ability's card, what it does and to what.
  const paidFor = asked?.shape.shape === 'pay' ? asked.shape.anchor : null, paidEntry = payment.payStack && !payment.payResolving ? autopilot.topEntry : undefined;
  const turnsUp = paidFor?.anchor === 'object' && /^Turn (?:up|face up)\b/.test(explanation?.name ?? '') ? cardAt(paidFor.object)?.hiddenFace?.name : undefined;
  const payName = payment.production ? explanation?.prompt : turnsUp ? `Turn up ${turnsUp}`
    : paidEntry?.ability?.text && autopilot.topSource ? abilitySays(autopilot.topSource, paidEntry.ability.text, autopilot.topCard?.onStack?.targets?.map(({ label }) => label) ?? []) : explanation?.name;
  const always = !stage.browsed && row?.yes ? autopilot.always : null;
  const strip = limit ? limit : !stage.browsed && !row?.cancelLast && payment.produce && payment.shape && explanation && !payment.equivalent ? <PaymentStrip name={payName ?? explanation.name} prompt={explanation.prompt} cancelLabel={explanation.cancel}
    shape={payment.shape} payment={payment} then={explanation.then} label={payment.payLabel} clearable={!!payment.edited?.picks?.length || !!payment.produce.tapped.length} pool={model.player.pool}
    entry={paidEntry} view={view} cardAt={cardAt} makers={payment.payment?.makers}
    pay={payment.payable ? payment.pay : null} auto={payment.auto}
    undo={payment.undo} cancel={payment.cancel} busy={!payment.ready} alert={payment.attention} retry={payment.retryAdvice}
    insufficient={payment.insufficient} waterbend={payment.waterbend} alternative={payment.alternative ?? null} redeclare={payment.production?.exit ? { label: payment.production.finish, onSelect: redeclare } : null} proceed={payment.proceed ? {
      label: payment.finishing || !payment.continuing ? payment.alternative ?? 'Continue' : 'Continue', disabled: !payment.finishing && !payment.continuing,
      onSelect: payment.plan.length && !payment.finishing ? payment.pay : () => respond(finishAnswer(true)),
    } : null} /> : row ? <TableDecisionBar label={row.name} busy={row.busy}
      // A row of other commits under the same request, as the opening hand's
      // after the setup row its draft was not ready for, measures again.
      layoutKey={`${requestKey}:${state.focus ?? ''}:${row.layout ?? ''}:${stageOpen ? 'stage' : ''}:${commits.map((action) => action.id).join()}:${always ? 'always' : ''}:${passiveNudge ? 'nudge' : ''}`}
      name={!row.progress && !barAlert && row.prompt && saysName(row.prompt, row.name) ? null : row.name && <PlayManaText text={row.name} />} progress={row.aside ? <TableSetAsideMark count={row.aside} /> : row.progress} prompt={row.passive && waiting.length ? <>Waiting for <WaitingFor people={waiting} /></> : row.prompt ? <PlayManaText text={row.prompt} /> : null} promptTitle={row.about ?? row.prompt}
      alert={barAlert} options={rowOptions} note={row.note && <span className={row.steadyNote ? styles.steadyNote : undefined}><PlayManaText text={row.note} /></span>} trayed={row.trayed || !!row.find} shut={stageOpen} trayLabel={row.trayLabel}
      find={row.find && <TableActionFind key={requestKey} start={row.find.start} label={`Find: ${row.prompt}`} value={row.find.text} count={row.find.count} onChange={row.find.onChange} />}
      commits={commits.length ? commits.map((action) => rowButton(action, action.id === row.primary)) : passiveNudge}
      extra={always && <Always of={always} busy={row.busy} onTake={autopilot.takeAnswer} />}
      stack /> : away.length ? <AwayBar people={away} company={company} /> : waiting.length ? <WaitingBar people={waiting} nudge={nudge} /> : null;
  const prompt = strip || notes ? <>{strip}{notes && <TableActions className={strip ? `${styles.row} ${styles.over}` : styles.row} label="Table status">{notes}</TableActions>}</> : null;
  // In play the band is always there, at one height, so nothing in it moves the cards.
  const band = model.handReveal === 'full' ? prompt : <div className={styles.band}>{prompt}</div>;
  // Pass shows "Space" only while Space presses it, not a row's button or nothing at all.
  const passIdle = bar.primary.kind === 'pass' && !bar.primary.disabled && (!spacePass || space !== spacePass);
  return { band, passIdle, deciding: !!strip && !((away.length || waiting.length) && !row) || (bar.primary.kind === 'status' && !!bar.primary.move) };
}
