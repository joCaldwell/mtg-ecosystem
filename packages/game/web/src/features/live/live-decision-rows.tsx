import { useMemo, useState, type Dispatch, type ReactNode, type RefObject, type SetStateAction } from 'react';
import { PlayArrowText, PlayManaSymbol, PlayManaText, PlayReplacedCost, spokenMana, TableChoiceRow, type PlayCard, type PlayTableModel } from '@multiverse/game-ui';
import { seenFaceDown } from '@multiverse/game-ui/badges';
import { xCost, type DecisionBinding, type DecisionCompletion, type DecisionContext, type DecisionRequest, type Label, type Option } from '../../decisions/controls.ts';
import { costText } from '../../mana/cost.ts';
import { anyManaText, poolText, priceText, type PayShape, type Pilot } from '../../decisions/payment.ts';
import { admitsTablePick, anotherTarget, askedPrompt, countTablePick, emptyTableDraft, hasLeft, keepsTargets, keepsWords, namedSlots, noneLabel, noneShort, choiceNote, listNote, noneOf, offeredPass, openingTableDraft, ownTablePicks, pickProgress, reopensTargets, promptTableOptions, shortCasts, stepProgress, tableDraftComplete, tableMost, tableSlotOrder, takenSlot, tiedTo, type TableDraft, type TableOption, type TablePick } from '../../decisions/table-choice.ts';
import { routeChoice } from '../../presentation/live-dungeons.ts';
import { commanderNote } from '../../presentation/live-effects.ts';
import { chargedNote, draftedCost, draftedPairs, pairTablePick, subjectSlots, type PairEnd, type TablePairing } from '../../decisions/table-pairing.ts';
import { ownCreatureTypes } from '../../presentation/creature-types.ts';
import { voteProgress } from '../../presentation/live-log-panel.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import type { PrintedSource, View } from '../../presentation/live-printings.ts';
import type { CommandSnapshot } from '../../session/command.ts';
import type { LiveDecisionDraft } from '../../session/live-decision.ts';
import type { useDraftCheck } from '../decisions/useDraftCheck.ts';
import { commandMessage } from '../opening/CommandStatus.tsx';
import { answersSoFar, waitingTitle } from './choosing.ts';
import { liveForm } from './live-form.tsx';
import { livePicture, liveThumb } from './live-media.tsx';
import { listNames, PAIR_WORDS, pairChoose, sourceName, type BrowseState, type DraftState, type DraftStep } from './live-table-model.ts';
import type { StackDecision } from './StackDecision.tsx';
import type { LiveAutopilot } from './use-live-autopilot.ts';
import type { LiveFormState } from './use-live-form.tsx';
import type { LivePayment } from './use-live-payment.ts';
import { nth } from './use-live-bar.tsx';
import type { LiveStage } from './use-live-stage.tsx';
import styles from './LivePlayTable.module.css';

type DraftCheck = ReturnType<typeof useDraftCheck>;

/** Choices the row lists get a find field from this many. */
const FIND_FROM = 10;
/** Zones off the table, whose cards' choices name them. */
const OFF_TABLE: ReadonlySet<string> = new Set(['library', 'graveyard', 'exile', 'command']);

/** The library panel's commit: core's empty answer label while nothing is
 * picked ("Find nothing"), else its commit ("Find"), which core always sends
 * for every library pick. */
function libraryLabel(submit: string | null | undefined, empty: string | null | undefined, none: boolean): { label: string } {
  return { label: none && empty ? empty : submit ?? 'Confirm' };
}

/** The bar's way between the Gallery and the table. */
function galleryToggle(noun: string, open: boolean, onSelect: () => void): RowAction {
  return { id: 'view', label: open ? 'View table' : `Return to ${noun}`, onSelect };
}

/** One button of the decision bar. */
export interface RowAction {
  readonly id: string;
  readonly label: string;
  /** What else the label can say, whose room it keeps so nothing beside it moves. */
  readonly room?: readonly string[];
  readonly disabled?: boolean;
  /** Why the action is unavailable, or what it does. */
  readonly title?: string | undefined;
  /** A toggle, such as a candidate drafted into the answer. */
  readonly pressed?: boolean;
  /** The keys that press it, when not the bar's own. */
  readonly keys?: readonly string[];
  /** A small picture before the label, such as the card the action names. */
  readonly media?: ReactNode;
  /** Its place in an order, once placed. */
  readonly badge?: number;
  /** The slot the next click fills, such as the second of two targets. */
  readonly current?: boolean;
  /** The seat colour of the card's owner, for a card in another seat's pile. */
  readonly owner?: number;
  /** The card it names that the table no longer shows, for its preview. */
  readonly card?: PlayCard;
  /** The permanent it names, lit while the button is pointed at or focused. */
  readonly lights?: string;
  /** Said before it, over the options from it on. */
  readonly heading?: string;
  /** A cast short on mana: quieter, still clickable, as its card is. */
  readonly short?: boolean;
  /** The mana cost this cast option replaces, struck out beside its own. */
  readonly was?: string | undefined;
  readonly onSelect: () => void;
}
export interface RowGroup {
  readonly id: string;
  readonly heading?: string;
  readonly label: string;
  readonly media: ReactNode;
  readonly members: readonly RowAction[];
}
export type RowOption = RowAction | RowGroup;

/** What the decision bar asks now (TableDecisionBar): L the source's
 * `name`, the `progress` slot and core's `prompt` (`about` in full on
 * hover); C the `options`; R the `commits`, `primary` last on Space.
 * `alert` is red: only a refused answer, a failed check or a cost core
 * proves unpayable every way. Every button stays from open to close;
 * `busy` while an answer is on its way. */
export interface Row {
  readonly name: string;
  /** Asks the viewer nothing: opening hands others still choose, or what players before them answered. */
  readonly setup?: boolean;
  readonly passive?: boolean;
  readonly progress?: ReactNode;
  readonly prompt?: string | null;
  readonly about?: string | null | undefined;
  /** What the choice does, under the prompt. */
  readonly note?: string | null;
  /** The note changes as the armed slot does: it wraps at one width, so the bar keeps its own. */
  readonly steadyNote?: boolean;
  readonly alert?: string | null;
  readonly options: readonly RowOption[];
  readonly commits: readonly RowAction[];
  readonly primary?: string | null;
  /** The commit Space presses now, when not the primary; null for none. */
  readonly space?: string | null;
  /** Space waits: an amount still opens at none, which a reflex must not answer. */
  readonly spaceIdle?: boolean;
  /** The option A presses: the "do it" of a "you may". It is not on Space, as it may cost something. */
  readonly yes?: string | null;
  readonly busy: boolean;
  /** A form's steppers or sections in C, before any options. */
  readonly content?: ReactNode;
  /** The options open in the tray from the start. */
  readonly trayed?: boolean;
  /** The tray's toggle, such as the slot's name: "Modes". */
  readonly trayLabel?: string;
  /** A find field before the options, filtering a long list of them; `start` puts the cursor in it. */
  readonly find?: { readonly text: string; readonly count: number; readonly start?: boolean; readonly onChange: (text: string) => void };
  /** The viewer's mulligans, as the pile mark in the progress slot (TableSetAsideMark). */
  readonly aside?: number;
  /** Its primary goes back rather than on: Cancel stands after it, where a payment has it. */
  readonly cancelLast?: boolean;
  /** Changes when options arrive mid-decision, so the bar measures again. */
  readonly layout?: string;
}

function payLine(shape: PayShape): string {
  const { cost, any_mana, life, pool } = shape;
  return `${[costText(any_mana?.owed ?? cost), anyManaText(shape), life && life !== '0' && `${life} life`].filter(Boolean).join(' · ')}; pool ${poolText(pool)}`;
}

export interface DecisionRowInput {
  readonly own: string;
  readonly model: LiveTableModel;
  readonly ordered: PlayTableModel;
  readonly view: View;
  readonly request: DecisionRequest | null;
  readonly asked: DecisionRequest | null;
  readonly draft: LiveDecisionDraft | null;
  readonly binding: DecisionBinding | null;
  readonly explanation: DecisionContext | null;
  readonly labels: readonly Label[];
  readonly current: boolean;
  readonly catching: boolean;
  readonly identity: string;
  readonly requestKey: string;
  readonly command: CommandSnapshot;
  readonly over: string | null;
  readonly answeredFor: RefObject<string>;
  readonly cardAt: (id: string) => PlayCard | undefined;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly opponentCards: ReadonlyMap<string, string>;
  readonly seatName: (player: number) => string;
  readonly printed: ReadonlyMap<string, PrintedSource>;
  readonly departed?: ((handle: string, oracle?: string | null, name?: string) => PlayCard | undefined) | undefined;
  readonly reachable: ReadonlySet<string>;
  readonly pick: TablePick | null;
  readonly pairing: TablePairing | null;
  readonly declaring: TablePairing | null;
  readonly declaration: DraftCheck;
  readonly state: DraftState;
  readonly draftStep: (next: Partial<DraftStep>) => void;
  readonly stepBack: () => boolean;
  readonly take: (options: readonly TableOption[], worded?: boolean) => void;
  readonly takes: (options: readonly TableOption[]) => boolean;
  readonly offered: (handle: string) => readonly TableOption[];
  readonly openingAction: boolean;
  readonly browse: BrowseState | null;
  readonly setBrowse: Dispatch<SetStateAction<BrowseState | null>>;
  readonly send: (picks: TableDraft) => boolean;
  readonly respond: (response: DecisionCompletion['response']) => boolean;
  readonly pilot?: Pilot | undefined;
  readonly autopilot: LiveAutopilot;
  readonly payment: LivePayment;
  readonly stage: LiveStage;
  readonly stackDecision: StackDecision;
  readonly form: LiveFormState;
}

/** Computes the active decision bar row (`Row`), refusal text and step note. */
export function useDecisionRow({
  own, model, ordered, view, request, asked, draft, binding, explanation, labels,
  current, catching, identity, requestKey, command, over, answeredFor,
  cardAt, chipNames, opponentCards, seatName, printed, departed, reachable, pick, pairing, declaring,
  declaration, state, draftStep, stepBack, take, takes, offered, openingAction, browse, setBrowse,
  send, respond, pilot, autopilot, payment, stage, stackDecision, form,
}: DecisionRowInput) {
  const thumb = (object: string | null | undefined, oracle: string | null | undefined) => liveThumb(cardAt, printed, object, oracle);
  const media = (option: Option | TableOption) => option.color
    ? <PlayManaSymbol symbol={option.color} /> : thumb(option.object, option.oracle);
  // Each card in another seat's graveyard or exile by its owner's colour.
  const pileOwner = useMemo(() => new Map((model.opponents ?? []).flatMap((seat) =>
    (seat.piles ?? []).flatMap((pile) => (pile.ids ?? []).map((id) => [id, seat.tone ?? 1] as const)))), [model.opponents]);
  const holder = (option: Option) => option.object ? chipNames.get(opponentCards.get(option.object) ?? model.player.id ?? own) ?? null : null;
  const stepNote = autopilot.step === 'player' ? 'Auto-pass not accepted' : null;
  // A refused answer says so in the bar's prompt slot; a stale one closes it.
  // Only a refusal of an answer to this decision; a later decision starts clean.
  const refusal = command.phase === 'ready' && answeredFor.current === requestKey ? commandMessage(command, true, true) : null;
  // Whether core admits declaring nothing, read while the draft was empty:
  // "No attacks" is enabled from open and disabled only once core says no.
  const [noneOk, setNoneOk] = useState<{ identity: string; ok: boolean } | null>(null);
  if (declaring && state.picks.every((slot) => !slot.length) && !declaration.pending && declaration.result
    && (noneOk?.identity !== identity || noneOk.ok !== declaration.result.admissible)) setNoneOk({ identity, ok: declaration.result.admissible });
  const [found, setFound] = useState({ key: '', text: '' });
  // A search asked one card at a time (CR 701.23): what the earlier answers took, by the spell or ability searching.
  const [taken, setTaken] = useState<{ readonly source: string; readonly key: string; readonly picked: readonly string[]; readonly before: readonly string[] } | null>(null);
  const searching = asked?.reason.reason === 'search_library' ? view.stack.at(-1)?.handle ?? null : null;
  const picked = searching ? state.picks.flat().flatMap((i) => explanation?.candidates?.[i]?.text ?? []) : [];
  const same = taken && taken.source === searching ? taken : null;
  if (searching && requestKey && (!same || same.key !== requestKey || same.picked.join() !== picked.join()))
    setTaken({ source: searching, key: requestKey, picked, before: !same ? [] : same.key === requestKey ? same.before : [...same.before, ...same.picked] });
  else if (taken && asked && !searching) setTaken(null);
  // What the targets were asked as, by the spell or ability asking: its payment goes back to that question.
  const [aimed, setAimed] = useState<{ readonly by: string; readonly prompt: string } | null>(null);
  const aiming = asked?.reason.reason === 'targets' && explanation ? view.stack.at(-1)?.handle : undefined;
  if (aiming && (aimed?.by !== aiming || aimed.prompt !== explanation!.prompt)) setAimed({ by: aiming, prompt: explanation!.prompt });
  const foundNote = searching && (same?.key === requestKey || !requestKey) && same?.before.length ? `Found: ${same.before.join(', ')}` : null;
  // Mana a triggered ability adds names the card that adds it (CR 605.1b), not only "Mana".
  const maker = asked?.reason.reason === 'mana_color' && asked.reason.source ? cardAt(asked.reason.source)?.face.name : undefined;
  // A stand-in question while an ability resolves names its one target (CR 608.2c), as the Aura it attaches.
  const aims = asked?.reason.reason === 'resolve_object_choice' && explanation?.prompt === 'Choose cards' ? view.stack.at(-1)?.targets : undefined;
  const aim = aims?.length === 1 && 'current' in aims[0]! ? cardAt(aims[0].current ?? aims[0].announced)?.face.name : undefined;
  const words = explanation && { name: maker ?? explanation.name, prompt: aim ? `Choose cards · target ${aim}` : asked && !stage.galleryOpen ? askedPrompt(asked, explanation) : explanation.prompt,
    about: explanation.detail ?? explanation.instruction?.text ?? explanation.source?.text ?? null };
  const said = answersSoFar(view, chipNames), answers = said && <PlayArrowText text={said} />;

  /** Keep or mulligan (CR 103.5), as the playtester's opening row. */
  function openingRow(reason: { mulligans_taken: number; bottom_if_mulligan: number }, choice: TablePick): Row | null {
    const flag = (name: string) => choice.options.find((option) => {
      const c = asked?.candidates[option.index];
      return c?.candidate === 'flag' && c.flag === name;
    });
    const keep = flag('keep'), mulligan = flag('mulligan');
    if (!keep || !words) return null;
    // Turn 1 is the starting player's (CR 103.8); the others follow in turn order.
    const order = view.live_turn_order, place = (order.indexOf(view.viewer) - order.indexOf(view.turn_owner) + order.length) % order.length;
    return { ...words, note: place ? `${seatName(view.turn_owner)} starts, you play ${nth(place + 1)}` : 'You start', aside: reason.mulligans_taken, busy: !current, primary: 'keep', options: [], commits: [
      ...(mulligan ? [{ id: 'mulligan', label: mulligan.label, disabled: !current, onSelect: () => take([mulligan]) } as const] : []),
      { id: 'keep', label: keep.label, disabled: !current, onSelect: () => take([keep]) },
    ] };
  }
  /** CR 103.6, one card per answer until the player finishes. */
  function openingActionRow(choice: TablePick): Row | null {
    if (!words || !explanation?.empty) return null;
    // Between people everyone confirms once, so nobody learns who holds such a card.
    if (!choice.options.length) return { ...words, prompt: 'Ready to start?', busy: !current, primary: 'none', options: [],
      commits: [{ id: 'none', label: 'Ready', disabled: !current, onSelect: () => send(emptyTableDraft(asked!)) }] };
    return { ...words, busy: !current, primary: null,
      options: choice.options.map((option): RowAction => ({ id: String(option.index), label: `${option.verb} ${option.label}`,
        media: thumb(option.object, option.oracle), disabled: !current, onSelect: () => take([option]) })),
      commits: [{ id: 'none', label: explanation.empty, disabled: !current, onSelect: () => send(emptyTableDraft(asked!)) }] };
  }
  /** While opening hands are chosen and nothing is the viewer's to answer. */
  function setupRow(): Row | null {
    const setup = view.setup;
    if (!setup) return null;
    const mine = setup.players.find((p) => p.player === view.viewer);
    const choosing = setup.players.filter((p) => p.player !== view.viewer && !p.kept).map((p) => seatName(p.player));
    const kept = mine?.kept ? `You kept ${ordered.hand.cards.length}` : null;
    const wait = choosing.length ? `Waiting for ${listNames(choosing)}` : 'Starting the game';
    return { setup: true, name: 'Opening hands', prompt: [kept, wait].filter(Boolean).join(', '), aside: mine && !mine.kept ? mine.mulligans_taken : 0, options: [], commits: [], busy: false };
  }
  /** Declaring attackers or blockers: click a creature, then what it attacks or blocks. */
  function pairRow(): Row | null {
    if (!pairing || !asked || !explanation || !words) return null;
    const armed = state.armed !== null ? pairing.slots[state.armed] ?? null : null;
    const pairs = draftedPairs(pairing, state.picks);
    const empty = !pairs.length;
    const gesture = PAIR_WORDS[pairing.role];
    const declare = !current || !tableDraftComplete(asked, state.picks) || (!!explanation.empty && empty)
      || (pairing.role !== 'pair' && declaration.blocked);
    const short = current && pairing.role !== 'pair' && declaration.result?.admissible === false
      ? declaration.result.reason ?? null : null;
    const none = !current || (pairing.role !== 'pair' && (empty ? !declaration.pending && declaration.result?.admissible === false
      : noneOk?.identity === identity && !noneOk.ok));
    const set = (next: TableDraft | null, armedSlot: number | null) => { if (next) draftStep({ picks: next, armed: armedSlot }); };
    const unreachable = (end: PairEnd) => end.handle === null || !reachable.has(end.handle);
    const gallery = stage.galleryShown;
    const options: RowAction[] = gallery ? [galleryToggle(gallery.noun, stage.galleryOpen, stage.toggleGallery)] : [];
    if (!stage.galleryOpen) options.push(...pairing.slots.filter((slot) => slot.allowed.length && unreachable(slot.subject)).map((slot): RowAction => ({
      id: `arm:${slot.slot}`, label: slot.subject.label, title: slot.requirement ?? undefined, disabled: !current, pressed: state.armed === slot.slot || (state.picks[slot.slot]?.length ?? 0) > 0,
      onSelect: () => draftStep({ armed: state.armed === slot.slot ? null : slot.slot }),
    })));
    if (armed && !stage.galleryOpen) options.push(...armed.allowed.filter(unreachable).map((end): RowAction => ({
      id: `pair:${armed.slot}:${end.index}`, label: `${gesture.partner}: ${end.label}`, disabled: !current,
      pressed: state.picks[armed.slot]?.includes(end.index) ?? false,
      onSelect: () => { const all = state.pack && end.handle ? pairChoose(pairing, asked, state, end.handle) : null; if (all) draftStep(all); else set(pairTablePick(asked, state.picks, armed.slot, end.index), armed.slot); },
    })));
    const most = tableMost(asked);
    const commits: RowAction[] = [
      ...(most >= (pairing.role === 'pair' ? 3 : 1) ? [{ id: 'clear', label: 'Clear', disabled: !current || empty, onSelect: () => draftStep({ picks: emptyTableDraft(asked), armed: null }) }] : []),
      ...(explanation.empty ? [{ id: 'none', label: explanation.empty, disabled: none, onSelect: () => send(emptyTableDraft(asked)) }] : []),
      ...(most && explanation.submit ? [{ id: 'confirm', label: explanation.submit, disabled: declare && !declaration.retry,
        title: declaration.pending && !empty ? 'Checking declaration…' : undefined,
        onSelect: () => { if (declaration.retry) declaration.retry(); else if (!declare) send(state.picks); } }] : []),
    ];
    const charged = chargedNote(asked, pairing);
    // A creature picked up waits for its partner: the bar says so, and no key sends the rest without it.
    const waits = !!armed && (state.pack?.flatMap((id) => subjectSlots(pairing, id).slice(0, 1)) ?? [armed]).some((slot) => !state.picks[slot.slot]?.length);
    const next = !waits || stage.galleryOpen || pairing.role === 'pair' ? null : pairing.role === 'attack' ? 'Choose whom to attack' : `Choose what ${armed!.subject.label.split(' · ')[0]} blocks`;
    const says = next ? [next, charged].filter(Boolean).join('. ') : short ?? charged;
    return { ...words, ...(says ? { prompt: says, about: says } : {}), progress: <PlayManaText text={[`${pairs.length} ${pairs.length === 1 ? gesture.one : gesture.many}`, draftedCost(asked, pairing, state.picks)].filter(Boolean).join(' · ')} />,
      alert: declaration.retry ? 'Could not check this declaration' : null, options, commits, primary: most ? 'confirm' : 'none', busy: !current,
      // An attack given up, or a cast without its targets, is only ever a click.
      ...(waits ? { space: null } : most && explanation.empty ? { space: !empty ? 'confirm' : !none && !armed && pairing.role === 'block' ? 'none' : null } : {}),
      layout: armed?.allowed.some(unreachable) ? `armed:${armed.slot}` : '' };
  }
  /** Spending from the pool by hand: a stepper per colour, then Spend. */
  function spendForm(commits: RowAction[]): Partial<Row> {
    const built = form.control && form.formDraft && asked ? liveForm({ request: asked, labels, context: explanation, control: form.control, draft: form.formDraft,
      onDraft: form.setFormDraft, onSend: respond, media, disabled: !payment.ready }) : null;
    if (!built) return {};
    const answer = built.answer;
    commits.unshift({ id: 'spend', label: explanation!.submit!, disabled: !payment.ready || !answer, onSelect: () => { if (answer) respond(answer); } });
    return { progress: built.progress, content: built.options, trayed: built.trayed, primary: pilot ? 'pay' : 'spend' };
  }
  /** Spending from the pool; what makes the mana is the payment strip's. */
  function payRow(): Row | null {
    if (!asked || !draft || !request || !words || !explanation || asked.shape.shape !== 'pay') return null;
    const shape = asked.shape;
    const only = shape.step.step === 'spend' ? shape.step.forced : undefined;
    const commits: RowAction[] = only?.step === 'spend'
      ? [{ id: 'spend', label: explanation.submit!, onSelect: () => respond({ answer: 'pay', pay: only }) }]
      : pilot ? [{ id: 'pay', label: 'Auto-pay', disabled: !payment.advised, onSelect: () => { if (payment.advised) payment.runPlan(payment.advised, false, true); } }] : [];
    return { ...words, about: payLine(shape), alert: payment.attention, options: [], commits,
      primary: commits[0]?.id ?? null, busy: !payment.ready, ...(only ? {} : spendForm(commits)) };
  }
  /** A decision answered in the bar's form: amounts, a split or sections. */
  function formRow(): Row | null {
    if (!words || !explanation || !asked) return null;
    if (form.splitAt) return { ...words, options: [], commits: [], busy: !current };
    const built = form.control && form.formDraft && asked ? liveForm({ request: asked, labels, context: explanation, control: form.control, draft: form.formDraft,
      onDraft: form.setFormDraft, onSend: respond, media, owner: holder, disabled: !current, inPlace: form.splitOn?.inPlace,
      cost: asked.reason.reason === 'announce_x' ? xCost(explanation?.source, cardAt(explanation?.source?.object ?? '')?.face.manaCost, view.stack.find((entry) => entry.spell && entry.spell === explanation?.source?.object)?.declared) : null,
      highest: asked.mana_hint?.kind === 'highest_x' ? asked.mana_hint.x : null }) : null;
    if (!built || !form.control) return { ...words, options: [], commits: [], busy: !current };
    const combat = asked?.reason.reason === 'combat_damage';
    const done = !!built.answer && (!combat || (form.damageCheck.result?.admissible === true && !form.damageCheck.pending));
    const empty = built.answer?.answer === 'pick' && !!explanation.empty && built.answer.picks.every(p => !p.length);
    const none = asked.shape.shape === 'number' && asked.shape.min === '0' && asked.shape.max !== '0' && built.answer?.answer === 'number' && built.answer.value === '0';
    const commits: RowAction[] = form.control.kind === 'choice' || !explanation.submit ? [] : [{ id: 'confirm', label: none ? noneOf(explanation.submit) : explanation.submit, ...(asked.shape.shape === 'number' && asked.shape.min === '0' ? { room: [noneOf(explanation.submit)] } : {}), disabled: !current || empty || (!done && !(combat && form.damageCheck.retry)),
      ...(combat && form.damageCheck.pending && built.answer ? { title: 'Checking damage…' } : {}),
      onSelect: () => { if (combat && form.damageCheck.retry) form.damageCheck.retry(); else if (done && built.answer) respond(built.answer); } }];
    if (explanation.empty) commits.unshift({ id: 'none', label: explanation.empty, disabled: !current, onSelect: () => send(emptyTableDraft(asked)) });
    return { ...words, progress: stepProgress(explanation.progress, built.progress), content: built.options, note: choiceNote(asked, explanation), trayed: built.trayed, options: [], commits,
      primary: commits.at(-1)?.id ?? null, spaceIdle: none && !form.touched, busy: !current };
  }

  /** What the bar says while a pile is open: over a payment, also what is paid for and what is still owed. */
  function browsedWords(cards: string, title: string): Pick<Row, 'name' | 'progress' | 'prompt'> {
    if (!payment.produce || !explanation) return { name: 'Browsing', progress: cards, prompt: title };
    const { step, paid, remaining } = payment.symbols, left = step?.cost ?? remaining;
    return { name: step ? step.asks ?? `Pay for ${step.name}` : explanation.name, prompt: `${title}, ${cards}`,
      progress: step?.asks ? undefined : paid || !left ? 'Paid' : <PlayManaText text={`${costText(left)} left to pay`} /> };
  }

  /** The chosen targets cost more than the player can pay: back to choosing them. */
  function dearRow(): Row | null {
    if (!payment.insufficient || !payment.shape || !explanation || !reopensTargets(asked)) return null;
    const top = autopilot.topCard, names = top?.onStack?.targets?.map(({ label }) => label) ?? [];
    return { name: [top?.onStack?.name ?? top?.face.name ?? explanation.name, names.join(', ')].filter(Boolean).join(' · '), prompt: "You can't pay this", options: [],
      content: <span className={styles.price} role="img" aria-label={spokenMana(costText(payment.shape.cost))}><PlayManaText text={costText(payment.shape.cost)} /></span>,
      commits: [{ id: 'targets', label: anotherTarget(aimed?.by === view.stack.at(-1)?.handle ? aimed?.prompt : undefined), disabled: !current, onSelect: () => respond({ answer: 'back' }) }],
      primary: 'targets', cancelLast: true, busy: !current };
  }

  const ownRow: Row | null = (() => {
    // Browsing a pile: the decision's row returns as it was on Close.
    const browsedCount = stage.browsed ? model.pileCards.get(stage.browsed.id)?.length ?? 0 : 0;
    if (browse && stage.browsed) return { ...browsedWords(`${browsedCount} card${browsedCount === 1 ? '' : 's'}`, stage.pileTitle(stage.browsed)),
      options: [galleryToggle(stage.browsed.label.toLowerCase(), browse.open, () => setBrowse({ ...browse, open: !browse.open }))],
      commits: [{ id: 'close', label: 'Close', onSelect: () => setBrowse(null) }], primary: 'close', busy: false, layout: 'browse' };
    // A search with nothing to find is answered for the player, once it has said so.
    if (autopilot.fruitless && autopilot.forcing && words) return { ...words, options: [], commits: [], busy: false };
    // While catching up, a payment's row stays, busy, so its buttons hold still.
    if (!request || !asked || !draft || !binding || autopilot.passing || autopilot.forcing || (catching && !payment.sources)) return setupRow();
    if (!explanation || !words) return null;
    const ballots = explanation.vote != null ? voteProgress(view, explanation.vote, chipNames) : null;
    if (payment.produce) return dearRow();
    if (payment.follow) return { ...words, name: payment.nameOf(payment.follow), options: [], commits: [], busy: !current };
    if (stage.even) return null;
    if (payment.orderAt) return { ...words, options: [], commits: [], busy: !current };
    if (pairing) return pairRow();
    // The open stage asks the question itself; set aside, the bar does.
    const question = (staged: boolean) => staged ? { prompt: null } : { note: choiceNote(asked, explanation) };
    if (stage.onStage && stage.stageAs && stage.shelved && stage.shelfDraft) {
      const { onStage, stageAs, shelved, shelfDraft, carried, lone, stageSource, toggleStage, allMove, arrange, unarrange, libraryDone, setShelf } = stage;
      const viewAction = { id: 'view', label: shelved.hidden ? 'Show cards' : 'View table', onSelect: toggleStage };
      const rows = onStage.mode === 'arrange' ? onStage.rows : [];
      const moves = lone.length === 1 ? rows.map((r) => ({ id: `put:${r.id}`, label: r.put ?? r.short, disabled: !current || !!carried,
        onSelect: () => libraryDone(Object.fromEntries(rows.map((to) => [to.id, to === r ? lone : []]))) })) : null;
      const counted = stageAs.title !== null;
      if (onStage.mode === 'arrange' && onStage.piles) {
        const first = shelved.placement.pile1 ?? [], none = !current || !!carried;
        return { ...words, ...question(!shelved.hidden), progress: stepProgress(explanation.progress, null), busy: none, primary: 'done', options: [viewAction], commits: [
          { id: 'clear', label: 'Clear', disabled: none || !first.length, onSelect: () => setShelf({ ...shelved, placement: onStage.start }) },
          ...(explanation.empty ? [{ id: 'none', label: explanation.empty, disabled: none, onSelect: () => libraryDone(onStage.start) }] : []),
          { id: 'done', label: explanation.submit ?? 'Confirm', disabled: none || !first.length || !tableDraftComplete(asked, shelfDraft), onSelect: () => libraryDone() }] };
      }
      return { ...words, ...counted ? { name: stageAs.title, prompt: stageSource } : question(!shelved.hidden),
        progress: stepProgress(explanation.progress, moves ? null : onStage.mode === 'arrange' ? onStage.progress(shelved.placement) : onStage.progress(shelved.chosen)), busy: !current || !!carried,
        primary: moves ? moves[0]!.id : 'done', options: [viewAction],
        commits: moves ?? [...(allMove ? [{ id: 'undo', label: 'Undo', disabled: !unarrange, onSelect: () => unarrange?.() },
          { id: 'all', label: allMove.label, disabled: !current || !!carried || !allMove.next, onSelect: () => { if (allMove.next) arrange(allMove.next); } }] : []), { id: 'done', ...counted ? { label: 'Confirm' } : libraryLabel(onStage.mode === 'arrange' && onStage.picks?.submit || explanation.submit, explanation.empty, shelfDraft.every((slot) => !slot.length)), disabled: !current || !tableDraftComplete(asked, shelfDraft) || !!carried, onSelect: () => libraryDone() }] };
    }
    if (payment.halvesPick) return { ...words, options: [], commits: [], busy: true };
    if (asked.shape.shape === 'pay') return payRow();
    if (pick && asked.reason.reason === 'opening_hand') return openingRow(asked.reason, pick);
    if (pick && openingAction) return openingActionRow(pick);
    if (stackDecision.shown) return { ...words, ...question(!!stackDecision.stage?.open), options: stackDecision.view ? [stackDecision.view] : [], busy: !current, primary: 'confirm',
      commits: [{ id: 'confirm', label: explanation.submit!, disabled: !current, onSelect: () => send([[...stackDecision.shown!].reverse()]) }] };
    if (stage.naming) {
      const { open, picked, nameIt } = stage.naming;
      return { ...words, options: [galleryToggle('names', open, stage.toggleGallery)], busy: !current, primary: 'confirm',
        // Space types a space in the search: Enter names the card.
        space: null, commits: [{ id: 'confirm', label: explanation.submit!, keys: ['Enter'], disabled: picked === null, onSelect: nameIt }] };
    }
    if (!pick) return formRow();
    if (routeChoice(asked)) {
      const index = state.picks[0]?.[0];
      const place = index == null ? null : explanation.candidates?.[index]?.text;
      return { ...words, options: [], busy: !current, primary: 'confirm',
        commits: [{ id: 'confirm', label: place ? `Enter ${place}` : 'Enter', disabled: !current || !place, onSelect: () => send(state.picks) }] };
    }
    const focusId = state.focus;
    const focused = focusId ? offered(focusId) : null;
    const picked = (option: TableOption) => state.picks[option.slot]?.includes(option.index) ?? false;
    const short = asked.mana_hint?.kind === 'cost_outcomes' ? asked.mana_hint.short : [];
    const quiet = shortCasts(asked);
    // CR 118.9: an alternative cost stands in place of the printed one.
    const printedCost = asked.reason.reason === 'additional_costs' ? cardAt(explanation.source?.object ?? '')?.face.manaCost : null;
    const replaced = ({ index }: TableOption) => {
      const c = asked.candidates[index];
      return printedCost && c?.candidate === 'cast_option' && c.instead ? printedCost : undefined;
    };
    const unpayable = short.length > 0 && pick.options.every((option) => option.index === pick.pass || short.includes(option.index));
    // A chosen X can leave a target nothing to point at: only Cancel cast is left.
    const untargetable = asked.shape.shape === 'pick' && asked.shape.slots.some((slot) => slot.role.role === 'target' && slot.min > 0 && !slot.allowed.length);
    const paysLife = ({ index }: TableOption) => { const c = asked.candidates[index]; return c?.candidate === 'cost_outcome' && (c.life ?? '0') !== '0'; };
    const button = (option: TableOption): RowAction => {
      const at = pick.ordered ? state.picks[0]?.indexOf(option.index) ?? -1 : -1;
      const owner = option.handle ? pileOwner.get(option.handle) : undefined;
      const left = hasLeft(asked, option, view.objects);
      const name = explanation.candidates?.[option.index]?.text;
      const gone = left ? departed?.(option.handle!, option.oracle, name) : undefined;
      return { id: String(option.index), label: option.label, title: option.detail || option.label, disabled: !current || short.includes(option.index) || !takes([option]), media: left ? livePicture(gone?.face.image) : media(option),
        ...(quiet.includes(option.index) || short.includes(option.index) ? { short: true, title: `${option.detail || option.label}: not enough ${paysLife(option) ? 'mana or life' : 'mana'}` } : {}),
        ...(owner !== undefined ? { owner } : {}), ...(gone ? { card: gone } : {}), was: replaced(option),
        ...(option.object && view.objects.some((o) => o.handle === option.object && o.zone.zone === 'battlefield') ? { lights: option.object } : {}),
        ...(pick.single ? {} : { pressed: picked(option) }), ...(pick.ordered && at >= 0 ? { badge: at + 1 } : {}), onSelect: () => take([option], true) };
    };
    const complete = tableDraftComplete(asked, state.picks);
    const most = tableMost(asked);
    const barPass = pick.pass !== null && pick.pass === offeredPass(asked);
    // At priority the bar lists nothing (Josh, 2026-12-24): a card is played where
    // it lies, its pile included, and Pass ▾ holds what lies nowhere.
    // An open stage of cards holds every choice with its own button. On the table a
    // lit card is choice enough, unless it is a replacement (CR 616.1): its card
    // alone doesn't say what happens, so the bar names it too.
    const listed = asked.reason.reason === 'priority' || stackDecision.stage?.open ? []
      : promptTableOptions(pick, (handle, { index }) => reachable.has(handle) && asked.candidates[index]?.candidate !== 'replacement')
      .filter((option) => option.index !== pick.pass && !(stage.galleryOn && option.handle && stage.galleryIds.includes(option.handle)) && !(stackDecision.view && option.hit));
    const slots = pick.single || pick.ordered ? null : namedSlots(asked, explanation);
    const active = slots ? state.armed ?? tableSlotOrder(asked, state.picks)[0] ?? null : null;
    const slotButtons: RowOption[] = (slots ?? []).map(({ slot, name }, i) => ({ id: `slot:${slot}`, label: name, disabled: !current || (asked.shape.shape === 'pick' && takenSlot(asked, asked.shape.slots[slot]!)),
      current: slot === active, ...(state.picks[slot]?.length ? { badge: i + 1 } : {}), onSelect: () => draftStep({ armed: slot }) }));
    const group = (option: TableOption) => explanation.candidates?.[option.index]?.group;
    const groups = new Map<number, TableOption[]>();
    const visible = listed.filter((option) => {
      const set = group(option);
      if (!set) return true;
      const members = groups.get(set.first) ?? [];
      members.push(option);
      groups.set(set.first, members);
      return set.first === option.index;
    });
    const decline = visible.findIndex(({ index }) => {
      const c = asked.candidates[index];
      return c?.candidate === 'flag' && c.flag === 'decline';
    });
    if (pick.single && decline > 0) visible.unshift(...visible.splice(decline, 1));
    // The types the choice is likeliest about lead the list, most common first: the viewer's
    // creatures', or their graveyard's where the line being resolved names a graveyard.
    const kindOf = ({ index }: TableOption) => { const c = asked.candidates[index]; return c?.candidate === 'creature_type' ? c.kind : null; };
    const typed = visible.some((option) => kindOf(option) !== null);
    const buried = typed && /\bgraveyard\b/i.test(explanation.instruction?.text ?? explanation.source?.text ?? '');
    const ownTypes = typed ? ownCreatureTypes(view, buried ? 'graveyard' : 'battlefield') : null, rank = (option: TableOption) => ownTypes?.get(kindOf(option) ?? '') ?? 0;
    if (ownTypes) visible.sort((a, b) => rank(b) - rank(a) || a.label.localeCompare(b.label));
    // A way of paying core proves unpayable is never offered first.
    if (short.length) visible.sort((a, b) => Number(short.includes(a.index)) - Number(short.includes(b.index)));
    const findable = !focused?.length && visible.length >= FIND_FROM;
    const needle = findable && found.key === requestKey ? found.text.trim().toLocaleLowerCase() : '';
    const matching = needle ? visible.filter((option) => option.label.toLocaleLowerCase().includes(needle)) : visible;
    const passOption = pick.pass !== null && !barPass ? pick.options.find((option) => option.index === pick.pass) : undefined;
    const cardsListed = new Set(matching.flatMap((option) => option.handle ? [option.handle] : [])).size > 1;
    const offTable = (handle: string) => OFF_TABLE.has(view.objects.find((o) => o.handle === handle)?.zone.zone ?? '');
    const named = (option: TableOption): TableOption => {
      const said = explanation.candidates?.[option.index]?.text, held = option.handle ? cardAt(option.handle) : undefined, card = held && (seenFaceDown(held) ?? held.face).name;
      const says = (name?: string) => !!name && said!.includes(name);
      if (!said || !card || !(cardsListed || offTable(option.handle!)) || says(card) || says(held?.otherFace?.name) || !option.label.startsWith(said)) return option;
      const label = said.startsWith('Cast ') ? `Cast ${card} ${said.slice(5)}` : said.includes(': ') ? `${said} · ${card}` : `${said} ${card}`;
      return { ...option, label: label + option.label.slice(said.length) };
    };
    const asButtons = (list: readonly TableOption[]): RowOption[] => list.map(named).map<RowOption>((option) => {
      const set = group(option);
      if (set) return { id: `group:${set.first}`, label: `${explanation.candidates![set.first]!.text} ×${set.count}`,
        media: media(option), members: groups.get(set.first)!.map(button) };
      const same = option.handle ? offered(option.handle).filter((other) => other.index === option.index) : [option];
      return same.length > 1 ? { ...button(option), id: option.handle!, pressed: same.some(picked), disabled: !current || short.includes(option.index) || !takes(same), onSelect: () => take(same) } : button(option);
    });
    // A candidate offered to one target slot only sits under that slot's name,
    // so it does not read as another slot's button.
    const slotAt = (option: TableOption) => pick.options.some((o) => o.index === option.index && o.handle === option.handle && o.slot !== option.slot)
      ? -1 : slots?.findIndex(({ slot }) => slot === option.slot) ?? -1;
    // The heading says where those cards are, short enough for the bar; core's
    // slot name where that would not tell two slots apart.
    const placeOf = (option: TableOption) => {
      const zone = view.objects.find((o) => o.handle === option.handle)?.zone;
      return zone?.zone === 'graveyard' ? zone.owner === view.viewer ? 'In your graveyard' : 'In a graveyard' : zone?.zone === 'exile' ? 'In exile' : undefined;
    };
    const places = (slots ?? []).map((_, at) => {
      const all = new Set(listed.filter((option) => slotAt(option) === at).map(placeOf));
      return all.size === 1 ? [...all][0] : undefined;
    });
    const headingAt = (at: number) => places[at] && places.indexOf(places[at]) === places.lastIndexOf(places[at]) ? places[at] : slots![at]!.name;
    const bySlot = (list: readonly TableOption[]) => {
      const sorted = [...list].sort((a, b) => slotAt(a) - slotAt(b));
      return asButtons(sorted).map((row, i) => {
        const at = slotAt(sorted[i]!);
        return at < 0 || (i > 0 && slotAt(sorted[i - 1]!) === at) ? row : { ...row, heading: headingAt(at) };
      });
    };
    // CR 614.12c: anchor words, each with the printed line it turns on.
    const lineOf = (option: TableOption) => asked.candidates[option.index]?.candidate === 'instruction' ? explanation.candidates?.[option.index]?.source?.text : undefined;
    const anchors = pick.options.some(lineOf);
    const printedRows = !focused?.length && (anchors || (asked.reason.reason === 'choose_modes' && !asked.candidates.some((c) => c.candidate === 'player'))
      || (asked.reason.reason === 'additional_costs' && !pick.single));
    const above = printedRows ? listNote(asked, explanation) : null;
    const choices = printedRows ? <>
      {above && <span className={styles.choiceNote}><PlayManaText text={above} /></span>}
      {pick.options.filter((option, i, all) => option.index !== pick.pass && all.findIndex((other) => other.index === option.index) === i).map((option) => {
        const slot = asked.shape.shape === 'pick' ? asked.shape.slots[option.slot] : undefined;
        const said = explanation.candidates?.[option.index];
        const held = state.picks[option.slot]?.filter((index) => index === option.index).length ?? 0;
        const was = replaced(option), short = quiet.includes(option.index);
        const price = said && priceText(said);
        const cost = price || was ? <>{price && <PlayManaText text={price} />}{was && <PlayReplacedCost cost={was} />}</> : null;
        const textOf = (o: TableOption) => lineOf(o) ?? o.bare ?? explanation.candidates?.[o.index]?.text ?? o.label, text = textOf(option);
        // By name alone, without what they cost: "Only with Bestow".
        const ties = tiedTo(asked, option.index).flatMap((at) => pick.options.find((o) => o.index === at) ?? []).map((o) => textOf(o).split(/ — | \{/)[0]);
        return <TableChoiceRow key={option.index} note={ties.length ? `Only with ${ties.join(' or ')}` : undefined} label={short ? `${[text, price].filter(Boolean).join(' ')}${was ? ` instead of ${was}` : ''}: not enough mana` : text} cost={cost} short={short} disabled={!current}
          {...(slot?.repeat && !pick.single ? { count: { value: held, down: held > 0, up: admitsTablePick(asked, state.picks, option),
            onChange: (n: number) => draftStep({ picks: countTablePick(asked, state.picks, option, n) }) } }
            : slot && takenSlot(asked, slot) ? { locked: true }
            : { pressed: held > 0, onToggle: () => take([option], anchors),
              ...(takes([option]) ? {} : { disabled: true }) })}>
          <PlayManaText text={text} />
        </TableChoiceRow>;
      })}
    </> : null;
    // Where the viewer's own types end and the rest begin.
    const parted = (row: RowOption, i: number): RowOption => {
      const mine = !!ownTypes?.size && rank(matching[i]!) > 0;
      return !ownTypes?.size || (i > 0 && mine === rank(matching[i - 1]!) > 0) ? row : { ...row, heading: mine ? buried ? 'In your graveyard' : 'Among your creatures' : 'Other types' };
    };
    const options: RowOption[] = focused?.length ? focused.map(button)
      : choices ? []
      : typed ? asButtons(matching).map(parted)
      : [
        ...slotButtons,
        ...(stage.galleryShown ? [galleryToggle(stage.galleryShown.noun, stage.galleryOpen, stage.toggleGallery)] : []),
        ...bySlot(matching.filter((option) => !hasLeft(asked, option, view.objects))),
        ...asButtons(matching.filter((option) => hasLeft(asked, option, view.objects))).map((option, i) => i ? option : { ...option, heading: 'Left the battlefield' }),
      ];
    const empty = state.picks.every((slot) => !slot.length);
    const opening = openingTableDraft(asked);
    const untouched = state.picks.every((picks, i) => picks.length === (opening[i]?.length ?? 0));
    const back = focused?.length, yours = explanation.fate === 'proliferated'
      ? ownTablePicks(asked, pick, state.picks, (handle) => view.objects.find((o) => o.handle === handle)?.controller === view.viewer) : null;
    // Looked-at cards offered to cast: the confirm says what it does, and is
    // absent once none may be. The one that may be is already chosen, so it is
    // not on Space either: a cast core offers mid-resolution can't be cancelled.
    const plays = stage.pooled.length ? pick.options.flatMap((option) => { const c = asked.candidates[option.index]; return c?.candidate === 'action' ? [c.action.action] : []; }) : null;
    // CR 502.3: whether each of these untaps. A lone one is a yes or no, so both answers are buttons, neither on Space: one pressed to pass must not cost an untap.
    const staying = asked.reason.reason === 'stay_tapped', lone = staying && pick.single && pick.options.length === 1 ? pick.options[0]! : null;
    const kept = state.picks.flat().length;
    const confirmLabel = lone ? explanation.submit ?? null : staying ? `Keep ${kept} tapped` : plays ? !plays.length ? null : plays.some((action) => action.startsWith('play_land')) ? 'Play' : 'Cast'
      : (!pick.single || stage.galleryOn) && most > 0 ? explanation.submit ?? 'Confirm' : null;
    const none = noneLabel(asked, explanation, pick);
    // One way to cast, or one legal target: it is Space's, never taken by itself.
    const ways = asked.reason.reason === 'additional_costs' && pick.single && pick.pass === null ? [
      ...pick.options.filter((option) => !short.includes(option.index) && !quiet.includes(option.index)).map((option) => String(option.index)),
      ...(none && !noneShort(asked) ? ['none'] : [])] : [];
    const target = asked.reason.reason === 'targets' && pick.single && !none && pick.pass === null && new Set(pick.options.map((option) => option.index)).size === 1 ? pick.options[0]! : null;
    const accept = asked.reason.reason === 'optional_effect' ? asked.candidates.findIndex((c) => c.candidate === 'flag' && c.flag === 'accept') : -1;
    const announced: RowAction[] = asked.back ? [{ id: 'undo', label: 'Undo', disabled: !current, onSelect: () => respond({ answer: 'back' }) }] : [];
    const commits: RowAction[] = back ? [{ id: 'back', label: 'Back', onSelect: () => { stepBack(); } }] : [
      ...announced,
      ...(most >= 3 ? [{ id: 'clear', label: 'Clear', disabled: !current || untouched, onSelect: () => draftStep({ picks: opening }) }] : []),
      ...(yours ? [{ id: 'all', label: 'Choose all yours', disabled: !current || state.picks[0]?.length === yours[0]!.length, onSelect: () => draftStep({ picks: yours, focus: null, armed: null }) }] : []),
      ...(none ? [{ id: 'none', label: none, ...(noneShort(asked) ? { short: true, title: `${none}: not enough mana` } : {}), disabled: !current || !tableDraftComplete(asked, opening), onSelect: () => { if (searching) setTaken(null); send(opening); } }] : []),
      ...(passOption ? [{ id: 'pass', label: passOption.label, disabled: !current, onSelect: () => take([passOption]) }] : []),
      ...(target ? [{ id: 'target', label: `Target ${target.label}`, disabled: !current, onSelect: () => take([target], true) }] : []),
      ...(confirmLabel ? [{ id: 'confirm', label: confirmLabel, disabled: !current || (!lone && (!complete || (!!none && empty))), onSelect: () => lone ? take([lone]) : send(state.picks) }] : []),
    ];
    if (barPass && !options.length && !stepNote && !refusal) return null;
    const progress = ballots ? <PlayArrowText text={ballots} /> : (back ? null : stepProgress(explanation.progress, pick.single || !most ? null : pickProgress(asked, state.picks, askedPrompt(asked, explanation))));
    const primary = back ? null : passOption ? 'pass' : target ? 'target' : lone || plays?.length === 1 ? null : confirmLabel ? 'confirm' : !pick.options.length ? 'none' : null;
    return { ...words, progress,
      note: asked.reason.reason === 'commander_return' ? commanderNote(asked.reason, view.effects ?? [], (effect) => model.effects?.find((e) => e.id === effect)?.source.name)
        : foundNote ?? choiceNote(asked, explanation, !!stage.galleryShown || !!choices), ...(untargetable ? { alert: 'No legal target' } : unpayable ? { alert: "Can't pay any cost" } : {}),
      ...(choices ? { content: choices, trayed: true, trayLabel: asked.reason.reason === 'choose_modes' ? explanation.slots?.[0]?.name ?? 'Modes' : anchors ? 'Choices' : 'Costs' } : {}),
      ...(findable && !choices ? { find: { text: needle ? found.text : '', count: matching.length, start: typed, onChange: (text: string) => setFound({ key: requestKey, text }) } } : {}),
      ...(stackDecision.stage?.open ? { prompt: null } : {}), options: stackDecision.view ? [stackDecision.view, ...options] : options, commits, primary,
      ...(accept >= 0 && !quiet.includes(accept) ? { yes: String(accept) } : {}),
      // Keeping the old targets is the safe answer.
      ...(none && empty && keepsTargets(explanation) ? { space: 'none' } : ways.length === 1 && !back ? { space: ways[0]! } : {}), busy: !current };
  })();

  // While a "you may" goes round, what the players before answered reads
  // beside the question, and to those who wait under its source's name.
  // CR 700.2, 707.10: the mode the old target being replaced belongs to, as core words it.
  // With every slot filled and none armed, the one filled last keeps its line.
  const filled = () => Math.max(0, state.picks.findIndex((picks, slot) => String(picks) !== String(state.past.at(-1)?.picks[slot])));
  const mode = asked && explanation?.slots?.[state.armed ?? tableSlotOrder(asked, state.picks)[0] ?? filled()]?.mode;
  const manyModes = (explanation?.slots?.filter((slot) => slot.mode).length ?? 0) > 1;
  const shownRow = ownRow && mode && !stage.browsed
    ? { ...ownRow, note: [keepsWords(explanation), mode].filter(Boolean).join(' · '), steadyNote: manyModes } : ownRow;
  // A "draw up to N" chooser reads the earlier answers beside its maximum.
  // CR 603.3b: equal triggers still wait for their own question after this one.
  const more = request && explanation?.waiting && !stage.browsed ? `${explanation.waiting} more after this` : null;
  const asking = shownRow && more ? { ...shownRow, progress: shownRow.progress ? <>{shownRow.progress} · {more}</> : more } : shownRow;
  const row: Row | null = asking ? answers && (!asking.progress || asked?.shape.shape === 'number') && !stage.browsed
    ? { ...asking, progress: asking.progress ? <>{answers} · {asking.progress}</> : answers } : asking
    : answers && !request && over === null ? { name: sourceName(autopilot.topCard?.face.name) ?? 'Choosing', progress: answers, prompt: waitingTitle(view, chipNames), passive: true, options: [], commits: [], busy: false } : null;

  return { row, refusal, stepNote };
}
