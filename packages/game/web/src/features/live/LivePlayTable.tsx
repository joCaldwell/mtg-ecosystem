import { useMemo, useState, type ReactNode } from 'react';
import { PlayPrompt, PlayTable, type PlayAdapter, type PlayCard, type PlayPromptAction, type PlaySettings, type PlayTableModel } from '@multiverse/game-ui';
import { bindingKey, type DecisionRequest, type ObjectLabel, type Option } from '../../decisions/controls.ts';
import { admitsTablePick, chooseTablePick, draftedTablePicks, emptyTableDraft, promptTableOptions, removeTablePick, seatHandle, tableDraftError, tablePick, type TableDraft, type TableOption } from '../../decisions/table-choice.ts';
import type { DecisionIntent } from '../../session/command.ts';
import { liveDecisionBinding, originalDecisionIntent, type LiveDecisionDraft } from '../../session/live-decision.ts';
import type { View } from '../../presentation/live-play.ts';
import { LiveDecision } from './LiveDecision.tsx';
import styles from './LivePlayTable.module.css';

const SETTINGS: PlaySettings = { textCards: false, activation: 'click' };
/** Live cards are chosen through core's candidates, never selected. */
const NONE: ReadonlySet<string> = new Set();

/** The live game on the shared table. Core supplies every choice: the table
 * lights exactly the candidates it offers, a click on one chooses it, and
 * the prompt bar holds the choices that name nothing on the table, passing
 * (Space) and confirming. Shapes the table cannot answer by clicking use the
 * compact form in the prompt bar. Nothing here decides legality. */
export function LivePlayTable({ model, view, draft, request, enabled, onIntent, status }: {
  readonly model: PlayTableModel;
  readonly view: View;
  /** The decision captured with its command context; see LiveDecisionDraft. */
  readonly draft: LiveDecisionDraft | null;
  /** The decision in the latest observation. */
  readonly request: DecisionRequest | null;
  readonly enabled: boolean;
  readonly onIntent: (intent: DecisionIntent) => void;
  /** Command progress, such as a choice being saved or sent. */
  readonly status?: ReactNode;
}) {
  const own = seatHandle(view.viewer);
  const cards = useMemo(() => tableCards(model), [model]);
  const reachable = useMemo(() => clickable(model), [model]);
  const labels = useMemo<ObjectLabel[]>(() => [...cards.values()].map((card) => ({ handle: card.id, name: card.face.name })), [cards]);
  const binding = draft && liveDecisionBinding(draft);
  const current = !!(enabled && draft && binding && request && request.token === draft.request.token && request.player === draft.request.player);
  const asked = draft?.request ?? null;
  const explanation = draft?.explanation ?? null;
  const pick = useMemo(() => asked ? tablePick(asked, labels, explanation) : null, [asked, labels, explanation]);
  const identity = binding && asked ? JSON.stringify([bindingKey(binding), asked.candidates, asked.shape]) : '';
  const fresh = () => ({ identity, picks: asked ? emptyTableDraft(asked) : [], focus: null });
  const [local, setLocal] = useState<{ identity: string; picks: TableDraft; focus: string | null }>(fresh);
  // A new decision or binding drops the draft while rendering, so a stale
  // pick can never be confirmed for one frame.
  const state = local.identity === identity ? local : fresh();
  if (state !== local) setLocal(state);

  function send(picks: TableDraft) {
    if (!current || !draft || !binding || !asked || tableDraftError(asked, picks)) return;
    const intent = originalDecisionIntent(draft, { binding: { ...binding }, response: { answer: 'pick', picks: picks.map((slot) => [...slot]) } });
    if (intent) onIntent(intent);
  }
  /** A click offering these options: one completes a single pick; otherwise
   * the draft takes the next pick core allows, or gives one back. */
  function take(options: readonly TableOption[]) {
    if (!asked || !pick) return;
    if (pick.single) { if (options.length === 1) send([[options[0]!.index]]); return; }
    const next = chooseTablePick(asked, state.picks, options);
    if (next) setLocal({ ...state, picks: next, focus: null });
  }
  const offered = (handle: string) => pick?.options.filter((option) => option.handle === handle) ?? [];
  const adapter = useMemo((): PlayAdapter => ({
    canAct: (seat) => seat === own,
    // Live cards move only by core's answers: no drag, menu or manual edit.
    activate: () => true,
    menu: () => [],
    canDrag: () => false,
    move: () => {},
    candidate: (id) => {
      if (!current || !pick) return null;
      const here = offered(id);
      if (!here.length) return null;
      const picked = here.some((option) => state.picks[option.slot]?.includes(option.index));
      // No slot can take it and it holds no pick: unlit until a pick is removed.
      if (!pick.single && !picked && !here.some((option) => admitsTablePick(asked!, state.picks, option))) return null;
      const verbs = [...new Set(here.map((option) => option.verb))];
      return { label: verbs.length === 1 ? verbs[0]! : `${here.length} choices`, picked };
    },
    choose: (id) => {
      if (!current || !pick || !asked) return;
      const here = offered(id);
      if (pick.single) {
        if (here.length === 1) take(here);
        else if (here.length > 1) setLocal({ ...state, focus: id });
        return;
      }
      take(here);
    },
  }), [own, current, pick, asked, state, draft, binding]);

  const media = (option: Option) => {
    const image = option.object ? cards.get(option.object)?.face.image : null;
    return image ? <img className={styles.thumb} src={image} alt="" referrerPolicy="no-referrer" decoding="async" /> : null;
  };
  const prompt = (() => {
    if (!request || !asked) return <PlayPrompt title={waitingTitle(view)} detail={turnLine(view)} status={status} actions={[]} />;
    if (!draft || !binding) return <PlayPrompt title="Checking your choice" detail="Checking the saved choice and table identity before showing controls." status={status} actions={[]} />;
    const title = reasonTitle(asked);
    const instruction = explanation?.instruction?.text ?? explanation?.source?.text ?? null;
    if (!pick) return <PlayPrompt title={title} detail={instruction ?? turnLine(view)} status={status} actions={[]}>
      <LiveDecision draft={draft} request={request} labels={labels} enabled={enabled} media={media} onIntent={onIntent} />
    </PlayPrompt>;
    const focused = state.focus ? offered(state.focus) : null;
    const picked = (option: TableOption) => state.picks[option.slot]?.includes(option.index) ?? false;
    const button = (option: TableOption): PlayPromptAction => ({
      id: String(option.index), label: option.label, disabled: !current,
      ...(pick.single ? {} : { pressed: picked(option) }), onSelect: () => take([option]),
    });
    const onTable = pick.options.some((option) => option.handle !== null && reachable.has(option.handle));
    // Each drafted pick has its own remove chip, so a click on a card can
    // add it again where core allows repeats.
    const chips = pick.single ? [] : draftedTablePicks(pick, state.picks).map(({ slot, position, option }): PlayPromptAction => ({
      id: `remove:${slot}:${position}`, label: `Remove: ${option.label}`, disabled: !current, title: 'Remove this choice',
      onSelect: () => setLocal({ ...state, picks: removeTablePick(state.picks, slot, position) }),
    }));
    const error = pick.single ? null : tableDraftError(asked, state.picks);
    const actions: PlayPromptAction[] = focused?.length
      ? [...focused.map(button), { id: 'back', label: 'Back', onSelect: () => setLocal({ ...state, focus: null }) }]
      : [
        ...promptTableOptions(pick, (handle) => reachable.has(handle)).map(button),
        ...chips,
        ...(pick.single ? [] : [
          { id: 'clear', label: 'Clear', disabled: !current || state.picks.every((slot) => !slot.length), onSelect: () => setLocal({ ...state, picks: emptyTableDraft(asked) }) },
          { id: 'confirm', label: 'Confirm', disabled: !current || error !== null, ...(error ? { title: error } : {}), onSelect: () => send(state.picks) },
        ]),
      ];
    const chosen = state.picks.reduce((n, slot) => n + slot.length, 0);
    const line = !pick.single && chosen > 0 ? `${chosen} chosen${error ? ` · ${error}` : ''}` : null;
    const detail = focused?.length ? `Choose what to do with ${cards.get(state.focus!)?.face.name ?? 'this card'}.`
      : [instruction, onTable ? (pick.single ? 'Click a highlighted card or player.' : 'Click highlighted cards or players to choose them.') : null].filter(Boolean).join(' ');
    const primary = focused?.length ? null : pick.single ? (pick.pass !== null ? String(pick.pass) : null) : error === null ? 'confirm' : null;
    return <PlayPrompt title={title} detail={detail || turnLine(view)} actions={actions} primary={primary} busy={!current}
      status={line || status ? <>{line && <span>{line}</span>}{status}</> : null} />;
  })();
  return <PlayTable model={model} adapter={adapter} settings={SETTINGS} label="Live table" prompt={prompt}
    selected={NONE} onSelectionChange={() => {}} />;
}

/** Handles a click on the visible table reaches: cards that take a choice
 * and every seat. Pile tops only show; their choices are prompt buttons. */
function clickable(model: PlayTableModel): Set<string> {
  const all = new Set<string>();
  const add = (card: PlayCard) => { all.add(card.id); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => { all.add(seat.id); seat.cards.forEach(add); });
  if (model.player.id) all.add(model.player.id);
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  return all;
}

/** Every card on the table by handle, for names and images. */
function tableCards(model: PlayTableModel): Map<string, PlayCard> {
  const all = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { all.set(card.id, card); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => seat.cards.forEach(add));
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  model.piles.forEach((pile) => { if (pile.top) add(pile.top); });
  return all;
}

const REASONS: Partial<Record<DecisionRequest['reason']['reason'], string>> = {
  priority: 'Your priority', targets: 'Choose targets', mana: 'Pay mana', attackers: 'Declare attackers',
  blockers: 'Declare blockers', opening_hand: 'Opening hand', bottom_opening: 'Put cards on the bottom',
};
function reasonTitle(request: DecisionRequest): string {
  const reason = request.reason.reason;
  const text = REASONS[reason] ?? reason.replaceAll('_', ' ');
  return text[0]!.toUpperCase() + text.slice(1);
}
function waitingTitle(view: View): string {
  if (view.setup) return 'Waiting for opening hands';
  if (view.priority === null) return 'Waiting for the game';
  return view.priority === view.viewer ? 'Waiting for the table' : `Seat ${view.priority + 1} has priority`;
}
function turnLine(view: View): string {
  if (view.setup) return 'Opening hands';
  const step = view.turn.step.replaceAll('_', ' ');
  const owner = view.turn_owner === view.viewer ? 'your turn' : `Seat ${view.turn_owner + 1}'s turn`;
  return `Turn ${view.turn.number} · ${step[0]!.toUpperCase()}${step.slice(1)} · ${owner}`;
}
