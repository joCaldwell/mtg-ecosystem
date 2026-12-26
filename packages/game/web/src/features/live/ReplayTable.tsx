import { useEffect, useMemo, useRef, useState, type CSSProperties, type ComponentProps, type ReactNode, type RefObject } from 'react';
import { useTableVoid } from '@multiverse/game-ui';
import { stepName } from '../../decisions/priority-stops.ts';
import { askedPrompt } from '../../decisions/table-choice.ts';
import { byName, seatName } from '../../presentation/seat-names.ts';
import { roundOf, type Recording } from '../../presentation/replay.ts';
import { arrivalMs } from '../../presentation/live-beats.ts';
import { replayCasts } from '../../presentation/live-casts.ts';
import { lineText } from '../../presentation/live-log-panel.ts';
import { LivePlayTable } from './LivePlayTable.tsx';
import { disabledCommand } from '../../session/command.ts';
import styles from './ReplayTable.module.css';

const speeds = [1, 2, 4, 0.5];
const roundName = (round: number) => round ? `Round ${round}` : 'Opening';
const shortRoundName = (round: number) => round ? `R${round}` : 'Open';

function ReplayBar({ barRef, children }: { barRef: RefObject<HTMLElement | null>; children: ReactNode }) {
  const voided = useTableVoid(barRef, { steady: true });
  return <section className={styles.controls} aria-label="Replay controls" data-play-keep="" data-void={voided || undefined} ref={barRef}>
    {children}
  </section>;
}

// Playback stays mounted as the controls move from under the opening hand
// to above the hand in play. No live session or command callbacks reach it.
export function ReplayTable({ endNote, recording, index, seek, exit, stackAt, playFromHere, playFromHereBusy = false, ...table }: {
  stackAt: Parameters<typeof replayCasts>[4];
  /** How a game without a result ended, told at its last step. */
  endNote?: string | undefined;
  recording: Recording; index: number; seek(index: number): void; exit(): void;
  playFromHere?: ((cursor: string, decisionToken: string) => void) | undefined;
  playFromHereBusy?: boolean | undefined;
} & Pick<ComponentProps<typeof LivePlayTable>,
  'model' | 'view' | 'forecast' | 'printed' | 'log' | 'stops' | 'onStopsChange' |
  'manaWarning' | 'onManaWarningChange' | 'mats' | 'onMatsChange' | 'rows' | 'onRowsChange' |
  'cardMarks' | 'onCardMarksChange' | 'textCards' | 'onTextCardsChange' | 'effectMarks' | 'onEffectMarksChange' |
  'effectsAuto' | 'onEffectsAutoChange' | 'moveSound' | 'onMoveSoundChange' | 'gallery' | 'onGalleryChange'>) {
  const { steps } = recording, last = steps.length - 1;
  const { rounds, decisions, summaries } = useMemo(() => recording.timeline(), [recording]);
  const [playing, setPlaying] = useState(false);
  const [dismissed, setDismissed] = useState(-1);
  if (index < dismissed) setDismissed(-1);
  const casts = useMemo(() => replayCasts(steps, index, decisions, dismissed, stackAt), [steps, index, decisions, dismissed, stackAt]);
  const [speed, setSpeed] = useState(0);
  const [only, setOnly] = useState(false);
  const [roundsWidth, setRoundsWidth] = useState(0);
  const root = useRef<HTMLElement>(null);
  const [roundsBar, setRoundsBar] = useState<HTMLDivElement | null>(null);
  const step = steps[index]!, { view, decision, decision_context } = step.observation;
  const round = roundOf(step), choice = decisions.includes(index);
  const prevAction = index > 0 ? index - 1 : undefined;
  const nextAction = index < last ? index + 1 : undefined;
  const previous = only ? decisions.findLast(i => i < index) : prevAction;
  const next = only ? decisions.find(i => i > index) : nextAction;
  const go = (at: number | undefined) => { setPlaying(false); if (at !== undefined) seek(at); };
  const single = only && choice && decisions.length === 1;
  const play = () => {
    if (single) return;
    if (!playing && next === undefined) seek(only ? decisions[0]! : 0);
    setPlaying(!playing);
  };
  useEffect(() => {
    const el = roundsBar;
    if (!el) return;
    const measure = () => setRoundsWidth(el.clientWidth);
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [roundsBar]);
  useEffect(() => {
    if (!playing) return;
    if (next === undefined) { setPlaying(false); return; }
    const duration = choice ? 1800 : step.events?.length ? 950 : 450;
    const timer = setTimeout(() => seek(next), duration / speeds[speed]!);
    return () => clearTimeout(timer);
  }, [playing, next, speed, choice, seek, step]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      const target = event.target;
      if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey ||
        document.querySelector('dialog[open], [popover]:popover-open:not([data-play-peek]), [data-play-overlay]') ||
        !(target instanceof Element) || target.closest('input:not([type=range]), textarea, select, [contenteditable], dialog, [role="menu"], [popover], [data-play-overlay]') ||
        (!root.current?.contains(target) && target.closest('input, button, a, [role="button"]'))) return;
      if (event.shiftKey) {
        if (event.key === 'ArrowLeft') go(prevAction);
        else if (event.key === 'ArrowRight') go(nextAction);
        else return;
      } else if (event.key === 'ArrowLeft') go(previous);
      else if (event.key === 'ArrowRight') go(next);
      else if (event.key === ' ' && !target.closest('button')) { if (!event.repeat) play(); }
      else if (event.key.toLowerCase() === 'd' && decisions.length) { if (!event.repeat) { setPlaying(false); setOnly(!only); } }
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  const group = table.log.turns.at(-1);
  const run = (group?.turns?.at(-1) ?? group)?.runs().at(-1);
  const action = run?.lines.at(-1);
  const prefix = step.cursor + '.';
  const parent = action?.key === 'won' || action?.key.startsWith(prefix) ? action : null;
  const detail = parent ? null : action?.details?.findLast(d => d.key.startsWith(prefix)) ?? null;
  const event = parent ?? detail;
  const eventText = parent
    ? (parent.digest ? `${lineText(parent.parts)} — ${parent.digest}` : lineText(parent.parts))
    : detail ? lineText(detail.parts) : '';
  const phase = view.setup ? 'Opening hand' : stepName(view.turn.step);
  const seat = (n: number) => n === view.viewer ? 'You' : seatName(n);
  const resumed = index > 0 && !step.events;
  const turn = view.setup ? 'Opening hand' : view.turn_owner === view.viewer ? 'Your turn' : `${seat(view.turn_owner)}’s turn`;
  const actor = endNote && index === last ? '' : choice ? 'Your decision' : event ? run?.name || seat(view.turn_owner) : turn;
  const answer = summaries.get(index);
  const caption = endNote && index === last ? endNote : resumed ? 'Recording resumed'
    : choice && decision && decision_context ? byName([askedPrompt(decision, decision_context), answer].filter(Boolean).join(' → '))
    : event ? eventText
    : view.priority != null ? `${seat(view.priority)} ${view.priority === view.viewer ? 'have' : 'has'} priority` : '';
  const description = [roundName(round), phase, actor, caption].filter(Boolean).join(', ');
  const pct = (i: number) => `${last > 0 ? 100 * i / last : 0}%`;
  const unit = only ? 'decision' : 'action';
  const toggle = playing ? 'Pause' : next === undefined ? 'Restart replay' : 'Play';
  const labels = useMemo(() => [...rounds], [rounds]);
  // Only the painted diamonds thin out. Moving a pass to the next choice
  // can only increase the distance from the preceding mark.
  const marks = useMemo(() => {
    const visible: number[] = [];
    for (const at of decisions) {
      const previous = visible.at(-1);
      if (previous === undefined || (at - previous) * roundsWidth >= 8 * last) visible.push(at);
      else if (summaries.get(previous) === 'Pass' && summaries.get(at) !== 'Pass') visible[visible.length - 1] = at;
    }
    return visible;
  }, [decisions, summaries, roundsWidth, last]);
  const compact = roundsWidth > 0 && roundsWidth < 360;
  const visibleRounds = useMemo(() => {
    const width = roundsWidth || 560;
    const gap = 8;
    const items = labels.map(([n, at], order) => {
      const text = compact ? shortRoundName(n) : roundName(n);
      const pos = last > 0 ? at / last : 0;
      const w = Math.max(46, text.length * 7.5 + 12);
      const left = Math.max(0, Math.min(width - w, pos * width - w / 2));
      return { n, at, order, text, center: left + w / 2, left, right: left + w };
    });
    const chosen: typeof items = [];
    const fits = (item: typeof items[number]) => chosen.every(c => item.right + gap <= c.left || item.left >= c.right + gap);
    const tryAdd = (item: typeof items[number] | undefined) => {
      if (!item || chosen.some(c => c.n === item.n)) return;
      if (fits(item)) chosen.push(item);
    };
    tryAdd(items.find(i => i.n === round));
    tryAdd(items[0]);
    tryAdd(items.at(-1));
    for (const item of items) tryAdd(item);
    return chosen.sort((a, b) => a.order - b.order);
  }, [labels, last, round, roundsWidth, compact]);
  const controls = <ReplayBar barRef={root}>
    <div className={styles.description} aria-live={playing ? 'off' : 'polite'}>
      {actor && <b>{actor}</b>}
      <span title={caption}>{caption}</span>
      {actor !== phase && <small>{phase}</small>}
      {playFromHereBusy ? (
        <div role="status" className={styles.starting}>Starting practice…</div>
      ) : choice && playFromHere && decision && decision.player === view.viewer && (
        <button type="button" className={styles.practice} onClick={() => { setPlaying(false); playFromHere(step.cursor, decision.token); }}>
          Play from here
        </button>
      )}
      <button type="button" className={styles.exit} aria-label="Back to recap" title="Back to recap" onClick={exit}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 8H3M7 4L3 8l4 4" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></svg>
        <span>Back to recap</span>
      </button>
    </div>
    <div className={styles.rail}>
      <div className={styles.transport}>
        <button aria-label={`Previous ${unit}`} title={only ? 'Previous decision (←, Shift+← for one action)' : 'Previous (←)'} disabled={previous === undefined} onClick={() => go(previous)}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 3h2v14H3zm13 0L6 10l10 7z" /></svg>
        </button>
        <button className={styles.play} disabled={single} aria-label={toggle} title={toggle + ' (Space)'} onClick={play}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d={playing ? 'M4 3h4v14H4zm8 0h4v14h-4z' : 'M5 2v16l13-8z'} /></svg>
        </button>
        <button aria-label={`Next ${unit}`} title={only ? 'Next decision (→, Shift+→ for one action)' : 'Next (→)'} disabled={next === undefined} onClick={() => go(next)}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M15 3h2v14h-2zM4 3l10 7-10 7z" /></svg>
        </button>
      </div>
      <div className={styles.scrubber}>
        <div className={styles.track} style={{ '--progress': pct(index) } as CSSProperties}>
          {labels.slice(1).map(([n, i]) => <span key={n} style={{ left: pct(i) }} />)}
          {marks.map(i => <i key={i} data-played={i <= index || undefined} style={{ left: pct(i) }} />)}
        </div>
        <input type="range" min={0} max={last} value={index} aria-label="Replay timeline"
          aria-valuetext={description} onChange={e => go(e.currentTarget.valueAsNumber)} />
      </div>
      <div className={styles.end}>
        <button className={styles.speed} aria-label={`Playback speed ${speeds[speed]}×`} onClick={() => setSpeed((speed + 1) % speeds.length)}>{speeds[speed]}×</button>
        {!!decisions.length && <button aria-pressed={only} aria-label="Decisions" title="Step through your decisions (D)" onClick={() => { setPlaying(false); setOnly(!only); }}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 2l8 8-8 8-8-8z" /></svg><span>Decisions</span>
        </button>}
      </div>
      <div className={styles.rounds} ref={setRoundsBar}>{visibleRounds.map(({ n, at, text, center }) =>
        <button key={n} aria-label={roundName(n)} title={roundName(n)} aria-current={n === round ? 'step' : undefined}
          style={{ left: roundsWidth ? center : pct(at) }} onClick={() => go(at)}>{text}</button>)}</div>
    </div>
  </ReplayBar>;
  return <LivePlayTable {...table} casts={casts} stackFlight={playing ? arrivalMs('normal') / speeds[speed]! : 0} onCastsSeen={() => setDismissed(index)}
    draft={null} request={null} enabled={false} onIntent={() => {}} checkDraft={async () => null}
    command={disabledCommand()} back={{ label: 'Back to recap', go: exit }} over="Replay" replay={controls} />;
}
