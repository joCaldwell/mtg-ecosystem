import { useEffect, useMemo, useRef, useState, type CSSProperties, type ComponentProps } from 'react';
import { stepName } from '../../decisions/priority-stops.ts';
import { roundOf, type Recording } from '../../presentation/replay.ts';
import { lineText } from '../../presentation/live-log-panel.ts';
import { LivePlayTable } from './LivePlayTable.tsx';
import { disabledCommand } from '../../session/command.ts';
import styles from './ReplayTable.module.css';

const speeds = [1, 2, 4, 0.5];
const roundName = (round: number) => round ? `Round ${round}` : 'Opening';

// Playback stays mounted as the controls move from under the opening hand
// to above the hand in play. No live session or command callbacks reach it.
export function ReplayTable({ recording, index, seek, exit, ...table }: {
  recording: Recording; index: number; seek(index: number): void; exit(): void;
} & Pick<ComponentProps<typeof LivePlayTable>,
  'model' | 'view' | 'forecast' | 'printed' | 'log' | 'stops' | 'onStopsChange' |
  'manaWarning' | 'onManaWarningChange' | 'mats' | 'onMatsChange' | 'rows' | 'onRowsChange' |
  'cardMarks' | 'onCardMarksChange' | 'textCards' | 'onTextCardsChange' | 'effectMarks' | 'onEffectMarksChange' |
  'effectsAuto' | 'onEffectsAutoChange' | 'moveSound' | 'onMoveSoundChange' | 'gallery' | 'onGalleryChange'>) {
  const { steps } = recording, last = steps.length - 1;
  const { rounds, decisions } = useMemo(() => recording.timeline(), [recording]);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(0);
  const [only, setOnly] = useState(false);
  const root = useRef<HTMLElement>(null);
  const step = steps[index]!, { view, decision_context } = step.observation;
  const round = roundOf(step), choice = decisions.includes(index);
  const previous = only ? decisions.findLast(i => i < index) : index > 0 ? index - 1 : undefined;
  const next = only ? decisions.find(i => i > index) : index < last ? index + 1 : undefined;
  const go = (at: number | undefined) => { setPlaying(false); if (at !== undefined) seek(at); };
  const single = only && choice && decisions.length === 1;
  const play = () => {
    if (single) return;
    if (!playing && next === undefined) seek(only ? decisions[0]! : 0);
    setPlaying(!playing);
  };
  useEffect(() => {
    if (!playing) return;
    if (next === undefined) { setPlaying(false); return; }
    const timer = setTimeout(() => seek(next), (choice ? 2000 : 1200) / speeds[speed]!);
    return () => clearTimeout(timer);
  }, [playing, next, speed, choice, seek]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      const target = event.target;
      if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey ||
        document.querySelector('dialog[open], [popover]:popover-open:not([data-play-peek]), [data-play-overlay]') ||
        !(target instanceof Element) || target.closest('input:not([type=range]), textarea, select, [contenteditable], dialog, [role="menu"], [popover], [data-play-overlay]') ||
        (!root.current?.contains(target) && target.closest('input, button, a, [role="button"]'))) return;
      if (event.key === 'ArrowLeft') go(previous);
      else if (event.key === 'ArrowRight') go(next);
      else if (event.key === ' ' && !target.closest('button')) { if (!event.repeat) play(); }
      else if (event.key === 'd' && decisions.length) { if (!event.repeat) { setPlaying(false); setOnly(!only); } }
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  const group = table.log.turns.at(-1);
  const run = (group?.turns?.at(-1) ?? group)?.runs().at(-1);
  const action = run?.lines.at(-1);
  const latest = action?.details?.at(-1) ?? action;
  const phase = view.setup ? 'Opening hand' : stepName(view.turn.step);
  const seat = (n: number) => n === view.viewer ? 'You' : `Seat ${n + 1}`;
  const resumed = index > 0 && !step.events;
  const event = latest?.key.startsWith(step.cursor + '.') ? latest : null;
  const turn = view.setup ? 'Opening hand' : view.turn_owner === view.viewer ? 'Your turn' : `${seat(view.turn_owner)}’s turn`;
  const actor = choice ? 'Your decision' : event ? run?.name || seat(view.turn_owner) : turn;
  const caption = resumed ? 'Recording resumed'
    : choice && decision_context ? decision_context.prompt
    : event ? lineText(event.parts)
    : view.priority != null ? `${seat(view.priority)} ${view.priority === view.viewer ? 'have' : 'has'} priority` : '';
  const description = [roundName(round), phase, actor, caption].filter(Boolean).join(', ');
  const pct = (i: number) => `${100 * i / last}%`;
  const unit = only ? 'decision' : 'action';
  const toggle = playing ? 'Pause' : next === undefined ? 'Restart replay' : 'Play';
  const labels = [...rounds];
  const first = Math.max(0, Math.min(labels.length - 8, labels.findIndex(([n]) => n === round) - 3));
  const controls = <section className={styles.controls} aria-label="Replay controls" data-play-keep="" ref={root}>
    <div className={styles.description}>
      <b>{actor}</b>
      <span title={caption}>{caption}</span>
      {actor !== phase && <small>{phase}</small>}
      <button onClick={exit}>Back to recap</button>
    </div>
    <div className={styles.rail}>
      <button aria-label={`Previous ${unit}`} title="Previous (←)" disabled={previous === undefined} onClick={() => go(previous)}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 3h2v14H3zm13 0L6 10l10 7z" /></svg>
      </button>
      <button className={styles.play} disabled={single} aria-label={toggle} title={toggle + ' (Space)'} onClick={play}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d={playing ? 'M4 3h4v14H4zm8 0h4v14h-4z' : 'M5 2v16l13-8z'} /></svg>
      </button>
      <button aria-label={`Next ${unit}`} title="Next (→)" disabled={next === undefined} onClick={() => go(next)}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M15 3h2v14h-2zM4 3l10 7-10 7z" /></svg>
      </button>
      <div className={styles.timeline}>
        <div className={styles.track} style={{ '--progress': pct(index) } as CSSProperties}>
          {labels.slice(1).map(([n, i]) => <span key={n} style={{ left: pct(i) }} />)}
          {decisions.map(i => <i key={i} style={{ left: pct(i) }} />)}
        </div>
        <input type="range" min={0} max={last} value={index} aria-label="Replay timeline"
          aria-valuetext={description} onChange={e => go(e.currentTarget.valueAsNumber)} />
        <div className={styles.rounds}>{labels.slice(first, first + 8).map(([n, at]) =>
          <button key={n} aria-current={n === round ? 'step' : undefined} onClick={() => go(at)}>{roundName(n)}</button>)}</div>
      </div>
      <button className={styles.speed} aria-label={`Playback speed ${speeds[speed]}×`} onClick={() => setSpeed((speed + 1) % speeds.length)}>{speeds[speed]}×</button>
      {!!decisions.length && <button aria-pressed={only} aria-label="Decisions" title="Step through your decisions (D)" onClick={() => { setPlaying(false); setOnly(!only); }}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 2l8 8-8 8-8-8z" /></svg><span>Decisions</span>
      </button>}
    </div>
  </section>;
  return <LivePlayTable {...table} draft={null} request={null} enabled={false} onIntent={() => {}} checkDraft={async () => null}
    command={disabledCommand()} back={{ label: 'Back to recap', go: exit }} over="Replay" replay={controls} />;
}
