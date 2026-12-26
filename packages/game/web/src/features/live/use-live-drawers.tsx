import { useEffect, useId, useMemo, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { effectBoard, effectLine, focusStack, panelNames, PlayEffects, PlayLog, type PlayDungeonPanel, type PlayEffect, type PlayTableModel } from '@multiverse/game-ui';
import type { LiveLogPanel } from '../../presentation/live-log-panel.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { effectsPanel, effectsPanelAfter } from './effects-panel.ts';

export interface LiveDrawersInput {
  readonly scope: RefObject<HTMLDivElement | null>;
  readonly model: LiveTableModel;
  readonly shown: PlayTableModel;
  readonly log: LiveLogPanel;
  readonly dungeons: PlayDungeonPanel | null;
  readonly effectsAuto: boolean;
  readonly toggleLayout: (() => void) | undefined;
  readonly focus: string | null;
  readonly setFocus: (seat: string | null) => void;
  /** A local step was made since the shown board opened. */
  readonly pickedHere: boolean;
  readonly current: boolean;
  readonly paymentRunning: boolean;
  readonly hasChoices: boolean;
  readonly produce: boolean;
  readonly undo: (() => void) | null;
  readonly stepBack: () => boolean;
}

/** Log and Effects side drawers, hover highlights, and table-wide keyboard
 * shortcuts (`V` layout, `0–5` board focus, `S` stack focus, `Shift` alternate face, `?`
 * hotkeys, `Esc`/`Ctrl+Z` local step back). */
export function useLiveDrawers({
  scope, model, shown, log, dungeons, effectsAuto, focus, setFocus, pickedHere, toggleLayout,
  current, paymentRunning, hasChoices, produce, undo, stepBack,
}: LiveDrawersInput) {
  const effects = model.effects ?? [];
  // Opens by itself as effects begin when the setting is on; see effectsPanel.
  const anyEffects = effects.length > 0;
  const choosing = !!dungeons?.choosing;
  // Log and Effects share the side panel: opening one closes the other, and
  // effects beginning never take it from a log the player opened.
  const [logWanted, setLogOpen] = useState(false);
  // The player can still consult the log without changing the panel to
  // restore once their choice is answered.
  const [consulting, setConsulting] = useState(false);
  if (!choosing && consulting) setConsulting(false);
  const logOpen = choosing ? consulting : logWanted;
  // A log line pointed at lights its objects.
  const [logLit, setLogLit] = useState<PlayEffect | null>(null);
  const [panel, setPanel] = useState(() => effectsPanel(effectsAuto, anyEffects));
  const nextPanel = effectsPanelAfter(panel, effectsAuto && !logWanted, anyEffects);
  if (nextPanel !== panel) setPanel(nextPanel);
  const effectsOpen = (choosing || nextPanel.open) && !logOpen;
  const setEffectsOpen = (open: boolean) => {
    if (choosing) { if (open) setConsulting(false); return; }
    setPanel({ open, any: anyEffects });
    if (open) setLogOpen(false);
  };
  const toggleLog = () => {
    setHot(null);
    if (choosing) return setConsulting(!consulting);
    if (!logOpen) setEffectsOpen(false);
    setLogOpen(!logOpen);
  };
  const logId = useId();
  const logNames = useMemo(() => panelNames(log.seats), [JSON.stringify(log.seats)]);
  const effectsId = useId();
  const [hot, setHot] = useState<string | null>(null);
  const [keysOpen, setKeysOpen] = useState(false);
  // The bar's room for the stack's button, which PlayTable fills.
  const [stackRoom, setStackRoom] = useState<HTMLElement | null>(null);
  const stackSlot = (button: ReactNode) => stackRoom && createPortal(button, stackRoom);
  const [alternate, setAlternate] = useState(false);

  // Esc takes back one local step: a staged source, a pick, a pair, an
  // open card, or another seat's board opened since. Open menus, dialogs and viewers close first, and with nothing
  // to take back it does nothing: only Cancel cancels the action.
  useEffect(() => {
    if (!current || paymentRunning || hasChoices) return;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.altKey || document.querySelector('dialog[open], [popover]:popover-open:not([aria-hidden], [data-play-peek]), [data-play-overlay]')) return;
      const typing = (e.target as Element | null)?.closest?.('input, textarea, [contenteditable]');
      // An empty find box has nothing of its own to clear.
      const holds = typing && !(typing instanceof HTMLInputElement && typing.type === 'search' && !typing.value);
      if (e.key === 'Escape') { if (!holds && (produce ? undo && (undo(), true) : focus === null || pickedHere ? stepBack() : (setFocus(null), true))) e.preventDefault(); }
      else if (produce && undo && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' &&
        !typing) { e.preventDefault(); undo(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });

  useEffect(() => {
    if (!toggleLayout) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 'v' || e.isComposing || e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.defaultPrevented) return;
      if ((e.target as Element | null)?.closest?.('input, textarea, select, [contenteditable], [role="textbox"], [role="menu"], [role="dialog"], dialog')) return;
      if (document.querySelector('dialog[open], [popover]:popover-open:not([aria-hidden], [data-play-peek], [data-play-landing]), [data-play-overlay], [data-stage="open"], [data-dragging]:not([data-drag-settling])')) return;
      e.preventDefault();
      toggleLayout();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [toggleLayout]);

  // Digit keys show a board, as in the playtester: 0 yours, then each chip's hint.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!/^[0-5]$/.test(e.key) || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], dialog')) return;
      if (e.key === '0') { setFocus(null); return; }
      const seat = model.opponents?.find((s) => s.hint === e.key && !s.out);
      if (seat) setFocus(seat.id);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [model.opponents, setFocus]);

  // S focuses the open stack, else opens it from its button, focus following.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 's' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], [role="dialog"], [popover], dialog')) return;
      const button = scope.current?.querySelector<HTMLButtonElement>('[data-play-stack-button] > button');
      if (!focusStack(scope.current)) { if (!button) return; button.click(); }
      e.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Shift shows each card's other face; `?` lists the keys, as in the playtester.
  useEffect(() => {
    const shift = (e: KeyboardEvent) => setAlternate(e.shiftKey);
    const help = (e: KeyboardEvent) => {
      if (e.key !== '?' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], dialog')) return;
      e.preventDefault();
      setKeysOpen(true);
    };
    const blur = () => setAlternate(false);
    window.addEventListener('keydown', shift);
    window.addEventListener('keyup', shift);
    window.addEventListener('keydown', help);
    window.addEventListener('blur', blur);
    return () => { window.removeEventListener('keydown', shift); window.removeEventListener('keyup', shift); window.removeEventListener('keydown', help); window.removeEventListener('blur', blur); };
  }, []);

  // The pointed-at row lights the table, its alike effects joined, as core now states them.
  const lit = useMemo(() => hot ? effectLine(effects, hot) : null, [effects, hot]);
  // The playtester's side panel: bare, filled by its feed; the bar's Effects closes it.
  const drawer = logOpen ? { open: true, id: logId, title: 'Log', bare: true, fill: true, onClose: toggleLog,
    content: <PlayLog turns={log.turns} names={logNames} follow={log.follow} empty={log.empty} since={log.since}
      onLight={(line) => setLogLit(line?.lights ? { id: `log:${line.key}`, text: '', source: { name: '' }, ends: 'ongoing', endsLabel: '', duration: '', cards: line.lights.cards ?? [], seats: line.lights.seats ?? [] } : null)} /> }
    : { open: effectsOpen, id: effectsId, title: 'Effects', bare: true, fill: true, onClose: () => { setEffectsOpen(false); setHot(null); },
    content: <PlayEffects linkedCards={model.linkedCards} dungeons={dungeons} effects={effects} active={lit?.id} seats={shown.opponents} onHover={(effect) => setHot(effect?.id ?? null)}
      onShow={(effect: PlayEffect) => { const board = effectBoard(shown, effect); if (board !== undefined) setFocus(board); }} /> };

  return {
    anyEffects: anyEffects || !!dungeons,
    drawer,
    highlight: effectsOpen ? lit : logOpen ? logLit : null,
    logBar: { open: logOpen, id: logId, onToggle: toggleLog },
    effectsBar: { count: effects.length + (dungeons?.players.length ?? 0), open: effectsOpen, id: effectsId, onToggle: () => { setEffectsOpen(!effectsOpen); setHot(null); } },
    openEffects: () => setEffectsOpen(true),
    keysOpen, setKeysOpen, alternate, stackSlot, setStackRoom,
  };
}
