import { useEffect, useId, useMemo, useState, type RefObject } from 'react';
import { effectBoard, effectLine, panelNames, PlayEffects, PlayLog, type PlayEffect, type PlayTableModel } from '@multiverse/game-ui';
import type { LiveLogPanel } from '../../presentation/live-log-panel.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import { effectsPanel, effectsPanelAfter } from './effects-panel.ts';

export interface LiveDrawersInput {
  readonly scope: RefObject<HTMLDivElement | null>;
  readonly model: LiveTableModel;
  readonly shown: PlayTableModel;
  readonly log: LiveLogPanel;
  readonly effectsAuto: boolean;
  readonly setFocus: (seat: string | null) => void;
  readonly current: boolean;
  readonly paymentRunning: boolean;
  readonly hasChoices: boolean;
  readonly produce: boolean;
  readonly undo: (() => void) | null;
  readonly stepBack: () => boolean;
}

/** Log and Effects side drawers, hover highlights, and table-wide keyboard
 * shortcuts (`0–5` board focus, `S` stack focus, `Shift` alternate face, `?`
 * hotkeys, `Esc`/`Ctrl+Z` local step back). */
export function useLiveDrawers({
  scope, model, shown, log, effectsAuto, setFocus,
  current, paymentRunning, hasChoices, produce, undo, stepBack,
}: LiveDrawersInput) {
  const effects = model.effects ?? [];
  // Opens by itself as effects begin when the setting is on; see effectsPanel.
  const anyEffects = effects.length > 0;
  // Log and Effects share the side panel: opening one closes the other, and
  // effects beginning never take it from a log the player opened.
  const [logOpen, setLogOpen] = useState(false);
  // A log line pointed at lights its objects.
  const [logLit, setLogLit] = useState<PlayEffect | null>(null);
  const [panel, setPanel] = useState(() => effectsPanel(effectsAuto, anyEffects));
  const nextPanel = effectsPanelAfter(panel, effectsAuto && !logOpen, anyEffects);
  if (nextPanel !== panel) setPanel(nextPanel);
  const effectsOpen = nextPanel.open && !logOpen;
  const setEffectsOpen = (open: boolean) => { setPanel({ open, any: anyEffects }); if (open) setLogOpen(false); };
  const logId = useId();
  const logNames = useMemo(() => panelNames(log.seats), [JSON.stringify(log.seats)]);
  const effectsId = useId();
  const [hot, setHot] = useState<string | null>(null);
  const [keysOpen, setKeysOpen] = useState(false);
  const [alternate, setAlternate] = useState(false);

  // Esc takes back one local step: a staged source, a pick, a pair, an
  // open card. Open menus, dialogs and viewers close first, and with nothing
  // to take back it does nothing: only Cancel cancels the action.
  useEffect(() => {
    if (!current || paymentRunning || hasChoices) return;
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.altKey || document.querySelector('dialog[open], [popover]:popover-open:not([data-play-peek]), [data-play-overlay]')) return;
      const typing = (e.target as Element | null)?.closest?.('input, textarea, [contenteditable]');
      if (e.key === 'Escape') { if (!typing && (produce ? undo && (undo(), true) : stepBack())) e.preventDefault(); }
      else if (produce && undo && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' &&
        !typing) { e.preventDefault(); undo(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });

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
  }, [model.opponents]);

  // S focuses the stack: its first object, or the first trigger being ordered.
  // Otherwise it opens the stack from its peek, focus following.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 's' || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || e.repeat) return;
      if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"], [role="dialog"], [popover], dialog')) return;
      const item = scope.current?.querySelector<HTMLElement>('[data-play-stack] [data-order-id], [data-play-stack] [data-play-card]');
      const peek = scope.current?.querySelector<HTMLButtonElement>('[data-play-peek] button:enabled');
      if (!item && !peek) return;
      e.preventDefault();
      if (item) item.focus();
      else peek!.click();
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
  const drawer = logOpen ? { open: true, id: logId, title: 'Log', bare: true, fill: true, onClose: () => setLogOpen(false),
    content: <PlayLog turns={log.turns} names={logNames} follow={log.follow} empty={log.empty} totals={log.totals}
      onLight={(line) => setLogLit(line?.lights ? { id: `log:${line.key}`, text: '', source: { name: '' }, ends: 'ongoing', endsLabel: '', duration: '', cards: line.lights.cards ?? [], seats: line.lights.seats ?? [] } : null)} /> }
    : { open: effectsOpen, id: effectsId, title: 'Effects', bare: true, fill: true, onClose: () => { setEffectsOpen(false); setHot(null); },
    content: <PlayEffects effects={effects} active={lit?.id} seats={shown.opponents} onHover={(effect) => setHot(effect?.id ?? null)}
      onShow={(effect: PlayEffect) => { const board = effectBoard(shown, effect); if (board !== undefined) setFocus(board); }} /> };

  return {
    anyEffects,
    drawer,
    highlight: effectsOpen ? lit : logOpen ? logLit : null,
    logBar: { open: logOpen, id: logId, onToggle: () => { if (!logOpen) { setEffectsOpen(false); setHot(null); } setLogOpen(!logOpen); } },
    effectsBar: { count: effects.length, open: effectsOpen, id: effectsId, onToggle: () => { setEffectsOpen(!effectsOpen); setHot(null); } },
    openEffects: () => setEffectsOpen(true),
    keysOpen, setKeysOpen, alternate,
  };
}
