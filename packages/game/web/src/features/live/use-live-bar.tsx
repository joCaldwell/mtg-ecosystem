import { byName } from '../../presentation/seat-names.ts';
import { useRef, useState } from 'react';
import type { Company } from './company.ts';
import type { PlayCard, PlayFace, TableMenuItem } from '@multiverse/game-ui';
import type { DecisionBinding, DecisionRequest } from '../../decisions/controls.ts';
import type { PilotNamed, PilotPass } from '../../decisions/payment.ts';
import { DECLARE_LABELS, type AnswerRule, passes, pausedLabel, sameKey, stepName, toggleStop, yieldLabel, type PriorityStops, type PriorityYield, type RuleWhose, type StopStep, type TriggerKey, type TurnStep } from '../../decisions/priority-stops.ts';
import { offeredPass, seatHandle } from '../../decisions/table-choice.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { decisionImage, type PrintedSource, type View } from '../../presentation/live-printings.ts';
import type { LiveDecisionDraft } from '../../session/live-decision.ts';
import type { TrailStep } from '../../session/read-state.ts';
import { othersChoice, waitingTitle } from './choosing.ts';
import type { LivePassed, LivePrimary, PassOffer } from './LiveBar.tsx';
import { livePicture, liveThumb } from './live-media.tsx';
import { sourceName, type LiveBeats, type Move, type TableRules } from './live-table-model.ts';
import type { LiveAutopilot } from './use-live-autopilot.ts';

const ORDINAL = new Intl.PluralRules('en', { type: 'ordinal' });
const ENDINGS: Partial<Record<Intl.LDMLPluralRule, string>> = { one: 'st', two: 'nd', few: 'rd' };
/** What a standing answer does: "Always gain life", "Never draw". */
export function answerLabel({ yes, no, accept }: Pick<AnswerRule, 'yes' | 'no' | 'accept'>): string {
  const words = byName(accept ? yes : no), never = /^Don't (.+)/.exec(words);
  return never ? `Never ${never[1]}` : `Always ${words[0]!.toLowerCase()}${words.slice(1)}`;
}

/** 2 as "2nd". */
export const nth = (n: number) => `${n}${ENDINGS[ORDINAL.select(n)] ?? 'th'}`;
const NO_TRAIL: readonly TrailStep[] = [];
/** A stop's chip in fewer words, where its step's name is too long for the bar. */
const SHORT_STOPS: Partial<Record<TurnStep, string>> = {
  beginning_combat: 'Combat stop', declare_attackers: 'Attackers stop', declare_blockers: 'Blockers stop',
  first_strike_damage: 'First strike stop', combat_damage: 'Damage stop', end_combat: 'End of combat', end: 'End stop',
};

interface RuleDraft {
  readonly whose: RuleWhose;
  readonly stopIfTargeted: boolean;
  readonly keep: 'game' | 'every';
}
const WHOSE = [{ value: 'anyone', label: "Anyone's" }, { value: 'opponents', label: "Opponents'" }, { value: 'mine', label: 'Mine' }] as const;
const KEEP = [{ value: 'game', label: 'This game' }, { value: 'every', label: 'Every game' }] as const;
const WHOSE_WORDS: Record<RuleWhose, string> = { anyone: "anyone's", opponents: "opponents'", mine: 'mine' };

/** One line of what the host passed this turn: by its cause, counted. */
interface PassEntry {
  readonly id: string;
  readonly name: string;
  readonly sub: string;
  /** The object's picture as it was passed: it has usually left since. */
  readonly image: string | null;
  readonly times: number;
  /** The rule that did it, and the words of the button that drops it. */
  readonly rule?: { readonly of: Parameters<LiveAutopilot['removeRule']>[0]; readonly drop: string };
  /** A step without a stop: Stop here adds it. */
  readonly stop?: { readonly side: 'own' | 'others'; readonly step: StopStep };
}

/** Names a log line needs from the table: a rule's, an object's, the
 * picture and the turn's owner. */
interface PassNames {
  readonly name: (key: TriggerKey, source?: string) => string;
  readonly object: (id: string, named: PilotNamed | null | undefined) => string | undefined;
  readonly image: (pass: PilotPass) => string | null | undefined;
  readonly owner: string;
}

function passEntry(pass: PilotPass, index: number, names: PassNames): PassEntry {
  const why = pass.why;
  const base = { id: `${index}`, image: pass.object ? names.image(pass) ?? null : null, times: pass.times };
  const source = pass.object ? names.object(pass.object, pass.named) : undefined;
  if (why.kind === 'rule') return { ...base, name: names.name(why.key, source), sub: `Always pass, ${WHOSE_WORDS[why.whose]}`, rule: { of: why, drop: 'Remove' } };
  if (why.kind === 'answer') return { ...base, name: names.name(why.question.key, source), sub: answerLabel({ ...why.question, accept: why.accept }), rule: { of: why.question, drop: 'Ask me again' } };
  if (why.kind === 'declare') return { ...base, image: null, name: why.attack ? 'No attacks' : 'No blocks',
    sub: why.why === 'none' ? (why.attack ? 'Nothing can attack' : 'Nothing can block') : DECLARE_LABELS[why.why],
    ...(why.why === 'stops' ? { stop: { side: 'own', step: 'declare_attackers' } as const } : {}) };
  const name = pass.object ? source ?? 'Stack object' : `${names.owner}, ${stepName(pass.step)}`;
  if (why.kind === 'yield') {
    const until = why.until;
    const held: PriorityYield = until.kind === 'object' ? { ...until, name: names.object(until.id, pass.until) ?? 'this object' }
      : until.kind === 'run' ? { ...until, name: names.name(until.key, source) } : until;
    return { ...base, name, sub: yieldLabel(held).replace(/^Passing until/, 'Until') };
  }
  if (why.kind === 'own') return { ...base, name, sub: 'Yours' };
  if (why.kind === 'announce') return { ...base, name, sub: why.only ? 'Only payable cost' : 'Any colors will do' };
  if (why.kind === 'unpaid') return { ...base, name, sub: 'Not paid: not enough mana' };
  const sub = why.kind === 'step' ? 'No stop' : why.kind === 'idle' ? 'Nothing to play' : 'No attack on you';
  return { ...base, name, sub, ...(why.kind === 'step' ? { stop: { side: pass.own ? 'own' : 'others', step: pass.step as StopStep } } : {}) };
}

export interface LiveBarInput {
  readonly model: LiveTableModel;
  readonly view: View;
  readonly request: DecisionRequest | null;
  readonly asked: DecisionRequest | null;
  readonly draft: LiveDecisionDraft | null;
  readonly binding: DecisionBinding | null;
  readonly current: boolean;
  readonly catching: boolean;
  readonly over: string | null;
  readonly requestKey: string;
  readonly stops: PriorityStops;
  readonly onStopsChange: (stops: PriorityStops) => void;
  readonly rules: TableRules;
  readonly onRulesChange?: ((rules: TableRules) => void) | undefined;
  readonly printed: ReadonlyMap<string, PrintedSource>;
  readonly passedSource?: ((named: PilotNamed) => PlayFace | null) | undefined;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly seatName: (player: number) => string;
  readonly company?: Company | undefined;
  readonly beats?: LiveBeats | undefined;
  readonly beat: { readonly hurried: boolean; readonly skip: () => void; readonly pending: ReadonlySet<string> };
  readonly move: Move | null;
  readonly declaring: boolean;
  readonly paymentRunning: boolean;
  readonly autopilot: LiveAutopilot;
  /** The abilities this stop could be for, each not to stop for again. */
  readonly mutable: readonly PassOffer[];
  /** What priority offers on no card of the table. */
  readonly unplaced: readonly PassOffer[];
  readonly onHold: () => void;
}

/** Top bar status (`LivePrimary`, stop/valve notice, ↷ passed chip, combat
 * step flags) and the stack object context menu. */
export function useLiveBar({
  model, view, request, asked, draft, binding, current, catching, over, requestKey,
  stops, onStopsChange, rules, onRulesChange, printed, passedSource, cardAt, chipNames, seatName, company,
  beats, beat, move, declaring, paymentRunning, autopilot, mutable, unplaced, onHold,
}: LiveBarInput) {
  const {
    yields, setYields, ruleList, pilotStatus, verdict, askState, passIndex, forcing, passing, skipping,
    topCard, stackIds, stackKeys, ruleName, passNow, saveRule, removeRule, takeYield, offers, canYield,
  } = autopilot;

  // A stack object's own menu (its ⋯ or right-click): pass until it leaves,
  // and Always pass for a trigger that can be keyed.
  const [stackMenu, setStackMenu] = useState<{ readonly id: string; readonly anchor: HTMLElement; readonly draft: RuleDraft } | null>(null);
  const stackEnter = useRef<'first' | 'last' | null>(null);
  const stackEntry = (id: string) => view.stack.find((e) => (e.handle ?? e.spell) === id);
  const stackKey = (id: string) => stackKeys?.[stackIds.indexOf(id)] ?? null;
  const stackItems = (): TableMenuItem[] => {
    if (!stackMenu) return [];
    const { id, draft: ruleDraft } = stackMenu;
    const key = onRulesChange ? stackKey(id) : null, card = cardAt(id), entry = stackEntry(id);
    const saved = key && ruleList.filter(passes).find((r) => sameKey(r.key, key));
    const set = (next: Partial<RuleDraft>) => setStackMenu({ ...stackMenu, draft: { ...ruleDraft, ...next } });
    const oracle = entry?.triggered?.oracle_id ?? null;
    return [
      ...(canYield ? [{ kind: 'action', id: 'until', label: 'Pass until it leaves the stack', keys: ['O'],
        onSelect: () => takeYield({ kind: 'object', id, name: sourceName(card?.face.name) ?? 'This object', covers: stackIds }) } as const] : []),
      ...(canYield && key ? [{ kind: 'separator', id: 'line' } as const] : []),
      ...(key ? [
        { kind: 'heading', id: 'always', label: 'Always pass this trigger' } as const,
        { kind: 'text', id: 'name', label: ruleName(key, card), media: liveThumb(cardAt, printed, id, oracle) } as const,
        { kind: 'radio', id: 'whose', label: 'Whose', value: ruleDraft.whose, options: WHOSE, onChange: (v: string) => set({ whose: v as RuleWhose }) } as const,
        { kind: 'switch', id: 'targeted', label: 'Stop if it targets me', checked: ruleDraft.stopIfTargeted,
          onToggle: () => set({ stopIfTargeted: !ruleDraft.stopIfTargeted }) } as const,
        { kind: 'radio', id: 'keep', label: 'Keep for', value: ruleDraft.keep, options: KEEP, onChange: (v: string) => set({ keep: v as RuleDraft['keep'] }) } as const,
        { kind: 'button', id: 'save', label: saved ? 'Save' : 'Always pass',
          onSelect: () => saveRule({ key, name: ruleName(key, card), whose: ruleDraft.whose, stopIfTargeted: ruleDraft.stopIfTargeted }, ruleDraft.keep) } as const,
      ] : []),
    ];
  };
  const openStackMenu = (id: string, anchor: HTMLElement) => {
    const key = stackKey(id);
    const saved = key ? rules.game.filter(passes).find((r) => sameKey(r.key, key)) : undefined;
    const every = key ? rules.every.filter(passes).find((r) => sameKey(r.key, key)) : undefined;
    const rule = saved ?? every;
    stackEnter.current = anchor.matches(':focus-visible') ? 'first' : null;
    setStackMenu({ id, anchor, draft: rule ? { whose: rule.whose, stopIfTargeted: rule.stopIfTargeted, keep: saved ? 'game' : 'every' }
      : { whose: 'anyone', stopIfTargeted: true, keep: 'game' } });
  };
  // The menu closes once its object has left the stack.
  if (stackMenu && !stackEntry(stackMenu.id)) setStackMenu(null);
  const stackMenuAdapter = {
    has: (id: string) => !!stackEntry(id) && (canYield || (!!onRulesChange && stackKey(id) !== null)),
    open: openStackMenu,
  };

  // The bar's middle: Pass while a priority decision is open, a yield in
  // force, or what the table waits on.
  const held = yields.at(-1);
  const yieldPrimary = held ? { kind: 'yield', held, onCancel: () => setYields(yields.filter((other) => other !== held)) } as const : null;
  const waiting = !request || forcing || (!asked && !catching);
  // Another seat holds priority or owes a public decision: the bar names it and takes its colour.
  const choosing = othersChoice(view, chipNames);
  // A finished match waits on nobody.
  const acting = !waiting || view.setup || over !== null ? null
    : view.priority !== null ? (view.priority === view.viewer ? null : view.priority)
    : choosing ? choosing.chooser : null;
  const seatOf = (player: number) => model.opponents?.find((seat) => seat.id === seatHandle(player));
  const actingSeat = acting === null ? undefined : seatOf(acting);
  const person = company?.people.find(({ seat }) => seat === acting);
  const missing = person?.gone ? 'left' : person && !person.online && !person.played_by ? 'is away' : null;
  // A held yield stays in the bar while it answers priority for the player,
  // its pass in flight included.
  const priorityAsked = !!asked && offeredPass(asked) !== null;
  const holding = !!yieldPrimary && (waiting || !draft || !binding || (priorityAsked && (passing || askState === 'sent' || !current)));
  const primary: LivePrimary = over !== null ? { kind: 'status', text: <b>{over}</b> }
    : holding ? yieldPrimary! : waiting ? (actingSeat && missing ? { kind: 'status', seat: actingSeat.tone ?? 1, text: <><b>{actingSeat.name}</b> {missing}</> }
      : actingSeat ? { kind: 'status', busy: true, seat: actingSeat.tone ?? 1,
        title: declaring ? undefined : choosing ? `${actingSeat.name} is ${choosing.doing}` : `${actingSeat.name} has priority`,
        // The seat's chip names its commander.
        text: <><b>{actingSeat.name}</b> is {declaring ? 'declaring attackers' : choosing?.doing ?? 'deciding'}</> }
      : { kind: 'status', busy: true, text: waitingTitle(view, chipNames) })
    : paymentRunning ? { kind: 'status', busy: true, text: 'Auto-paying' }
    : skipping ? { kind: 'status', busy: true, text: request.reason.reason === 'attackers' ? 'No attacks' : 'No blocks' }
    : passing || move?.to === 'pass' || askState === 'sent' ? { kind: 'status', busy: true, text: asked && !priorityAsked && askState === 'sent' ? 'Answering' : 'Passing' }
    : catching ? offeredPass(request) !== null ? { kind: 'pass', id: requestKey, disabled: false, onPass: onHold, offers: [] }
      : { kind: 'status', busy: true, text: 'Your move', move: requestKey }
    : passIndex !== null ? { kind: 'pass', id: requestKey, disabled: !current,
      // While what led here plays, a click shows it to its end first.
      onPass: beat.hurried ? beat.skip : () => passNow(), offers: [...unplaced, ...offers, ...mutable] }
    : { kind: 'status', busy: !current, text: 'Your move', move: requestKey };

  // A target warning or a named step stop waits for the bots’ turns to finish showing.
  const why = beats?.liveDuringCombat || passing || askState === 'sent' ? null : verdict?.verdict === 'stop' ? verdict.why : null;
  // The host's passes run ahead of the bots' turns still to show: the bar tells the newest once those have.
  const told = useRef<readonly PilotPass[]>([]);
  if (!beats?.liveDuringCombat) told.current = pilotStatus?.passed ?? [];
  const turnPasses = told.current.filter((p) => p.turn === view.turn.number);
  // A passed object has usually left the stack: what the host kept with its pass names it then.
  const keptFace = (named: PilotNamed | null | undefined) => (named && passedSource?.(named)) ?? null;
  const passedName = (object: string, named: PilotNamed | null | undefined) =>
    sourceName(cardAt(object)?.face.name) ?? keptFace(named)?.name;
  const passedImage = (pass: PilotPass) => decisionImage(pass.object ? cardAt(pass.object) : undefined, keptFace(pass.named));
  // A stop the stack emptied back into: the object the host passed last in
  // this step, once its departure is the latest thing that happened and has
  // played, as fresh priority follows its resolution (CR 117.3b).
  const lastPassed = !view.stack.length ? turnPasses.filter((p) => p.object && p.step === view.turn.step).at(-1) : undefined;
  const latest = (beats?.recent ?? NO_TRAIL).filter((step) => step.events?.length).at(-1)?.events;
  const stopAfter = lastPassed && !beat.pending.has(lastPassed.object!)
    && latest?.some((e) => e.kind === 'departed' && e.handle === lastPassed.object) && {
    name: passedName(lastPassed.object!, lastPassed.named) ?? 'Stack object',
    image: passedImage(lastPassed) };
  const valve = why?.kind === 'valve' ? why : null;
  const paused = valve?.paused.at(-1);
  const targets = valve && [
    ...valve.player ? ['you'] : [],
    ...valve.objects.map((id) => `your ${cardAt(id)?.face.name ?? 'permanent'}`),
  ];
  const warning = targets?.length ? { text: `Targets ${targets.join(', ')}` } : null;
  // Keep the kind outside the name: a spell and its trigger can share a source.
  const stack = primary.kind === 'pass' && topCard ? {
    name: topCard.onStack?.name ?? topCard.face.name,
    kind: [topCard.onStack?.kind, topCard.onStack?.copy && 'copy'].filter(Boolean).join(' '),
  } : null;
  const stopWords = `${stepName(view.turn.step)} stop`;
  const shortStop = SHORT_STOPS[view.turn.step];
  const stopLines = [stopWords, ...shortStop ? [shortStop] : []];
  const notice = why?.kind === 'stop' ? {
    ...stopAfter ? { text: `${stopWords} · after ${stopAfter.name}`, shorter: stopLines, media: livePicture(stopAfter.image) }
      : { text: stopWords, shorter: stopLines.slice(1) },
    oneLine: stopLines,
  } : null;
  // The bar counts a pass once its object's beat has played; a rule's
  // merged entry keeps its earlier passes meanwhile.
  const shownPasses = turnPasses.flatMap((p) => !p.object || !beat.pending.has(p.object) ? [p] : p.times > 1 ? [{ ...p, times: p.times - 1 }] : []);
  const turnLog = shownPasses.map((p, i) => passEntry(p, i, {
    name: (key, source) => ruleList.find((r) => sameKey(r.key, key))?.name ?? ruleName(key, undefined, source),
    object: passedName, image: passedImage,
    owner: seatName(view.turn_owner) }));
  const last = turnLog.at(-1);
  const latestPass = shownPasses.at(-1);
  const feedback = last && latestPass && !(notice && stopAfter) && !warning && latestPass.why.kind !== 'declare'
    ? latestPass.why.kind === 'unpaid' ? `${latestPass.object ? last.name : 'Cost'} not paid: not enough mana` : latestPass.why.kind === 'answer' ? `${last.name}: ${answerLabel({ ...latestPass.why.question, accept: latestPass.why.accept }).toLowerCase()}` : latestPass.object ? `Let ${last.name} resolve` : `Passed through ${stepName(latestPass.step)}`
    : null;
  const passed: LivePassed | null = yields.length || last ? {
    total: turnLog.reduce((n, e) => n + e.times, 0),
    entries: [...turnLog].reverse().map((e) => ({ id: e.id, name: e.times > 1 ? `${e.name} ×${e.times}` : e.name, sub: e.sub,
      media: livePicture(e.image), action: e.rule ? { label: e.rule.drop, run: () => removeRule(e.rule!.of) }
        : e.stop && !stops[e.stop.side].includes(e.stop.step) ? { label: 'Stop here', run: () => onStopsChange(toggleStop(stops, e.stop!.side, e.stop!.step)) }
        : undefined })),
  } : null;

  const owner = view.turn_owner === view.viewer ? null : seatOf(view.turn_owner);
  // The phases begun this turn end with the one that is on. A turn can have several combats (CR 500.8).
  const { begun, to_come: later } = view.turn.schedule;
  const combats = begun.filter((p) => p.phase === 'combat').length, inCombat = begun.at(-1)?.phase === 'combat';
  // From the 2nd combat on, the bar says which one is on in place of the turn; its title says both.
  const turnWord = view.turn.extra ? 'extra turn' : 'turn', nthCombat = inCombat && combats > 1 ? `${nth(combats)} combat` : null;
  const [whose, own] = view.turn_owner === view.viewer ? ['', 'Your '] : [owner?.name ?? seatName(view.turn_owner), "'s "];
  const ownerLabel = view.setup ? { name: '', turn: 'Opening hands', title: 'Opening hands' }
    : { name: whose, turn: own + (nthCombat ?? turnWord), title: whose + own + turnWord + (nthCombat ? `, ${nthCombat}` : '')
      // The bar has no Untap step to strike through.
      + (view.turn.without?.includes('untap') ? ', untap skipped' : '') };
  // Core lists the coming turns only when they don't just go around the table.
  const coming = (view.turn.coming ?? []).map((t) => ({ ...t, name: t.player === view.viewer ? 'You' : seatName(t.player) }));
  // The seat after this one needs no word: only an extra turn, or a seat passed over, does.
  const live = view.live_turn_order, following = live.find((player) => player > view.turn_owner) ?? live[0];
  const next = coming[0] && (coming[0].extra || coming[0].player !== following) ? {
    name: coming[0].name, title: `Coming turns: ${coming.map((t) => (t.extra ? `${t.name} (extra)` : t.name)).join(', ')}`,
  } : null;
  const toCome = new Set(later.map((p) => p.phase));
  // The Combat step names the combat that is on, else the next to come, else the last.
  const combatNumber = !inCombat && toCome.has('combat') ? combats + 1 : combats;
  // A combat has first-strike damage only once core reaches it (CR 510.4), so this keys by combat.
  const combatKey = `${view.turn.number}:${combats}`;
  const [firstStrike, setFirstStrike] = useState<string | null>(null);
  // The table can pass over that step, so every step up to the one on it counts.
  const steps = beats?.recent ?? NO_TRAIL, at = beats?.trail.at(-1)?.cursor;
  if (firstStrike !== combatKey && (view.turn.step === 'first_strike_damage' || steps.slice(0, steps.findIndex((s) => s.cursor === at) + 1).some(({ observation: { view: { turn } } }) =>
    turn.step === 'first_strike_damage' && `${turn.number}:${turn.schedule.begun.filter((p) => p.phase === 'combat').length}` === combatKey))) setFirstStrike(combatKey);

  return {
    primary, holding, yieldPrimary, paused: paused ? pausedLabel(paused) : null, acting, notice, warning, stack, passed, feedback, ownerLabel, next,
    combatNumber, toCome, firstStrike: firstStrike === combatKey,
    stackMenuAdapter,
    stackMenuOpen: stackMenu !== null,
    stackMenuAnchor: stackMenu?.anchor ?? null,
    stackEnter,
    closeStackMenu: () => setStackMenu(null),
    stackItems,
  };
}

export type LiveBarState = ReturnType<typeof useLiveBar>;
