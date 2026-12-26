import { useCallback, useEffect, useRef, useState } from 'react';
import { useSkipBeats } from '../features/live/use-stack-beats.ts';
import { arrivalMs, type BeatSpeed } from '../presentation/live-beats.ts';
import { advance, live, next, skip } from '../presentation/live-playback.ts';
import type { TrailStep } from '../session/read-state.ts';

/** The bar's own controls, the list of others' actions, menus and dialogs keep their clicks. */
const CONTROLS = 'header :is(button, a, input), [role="menu"], [role="dialog"], dialog, [popover], aside, [data-cast-list]';

/** The table's bare felt: no card, control or notice. */
const bareFelt = ({ target }: Event) => !!((target as Element).matches?.('[data-play-layout]') || (target as Element).closest?.('[data-play-field]'))
  && !(target as Element).closest('button, a, input, [data-play-slot], [data-play-id]')
  // A press that closes a menu or a zone viewer does only that.
  && !document.querySelector('dialog[open], [popover]:popover-open:not([aria-hidden], [data-play-peek], [data-play-landing]), [data-play-overlay]');

/** The viewer's open question: none, one the host answers itself, one it has
 * not judged yet, one the viewer answers, or the pause at a limit. */
export type Question = 'none' | 'host' | 'unjudged' | 'viewer' | 'limit';

/** Shows what the bots did once and in order (`live-playback.ts`). Polling,
 * journal settlement and the host's own answers continue on the current
 * observation. While a step shows, no question is open; Escape, a click on
 * bare felt, or any click once a question waits, skips to that question or the
 * next attack on the viewer, over what the bots have yet to do too. */
export function usePlayback(trail: readonly TrailStep[], speed: BeatSpeed, halted: boolean, question: Question, warm: (step: TrailStep) => Promise<void>) {
  const seen = trail.at(-1);
  const [state, setState] = useState(() => live(seen));
  const opened = useRef(new Set<string>());
  const pacing = () => ({ now: performance.now(), speed, opened: opened.current });
  let now = state;
  if (halted || speed === 'instant') { if (state.seen !== seen || state.moments.length) now = live(seen); }
  else if (seen !== state.seen) now = advance(state, trail, pacing());
  if (now.skips && (question === 'viewer' || question === 'limit')) now = { ...now, skips: false };
  if (now !== state) setState(now);
  const head = now.moments[0], top = seen?.observation.view.stack.at(-1), topId = top?.handle ?? top?.spell;
  if (question === 'viewer' && !head && topId) opened.current.add(topId);

  // A fast round outruns the trail's window, so what still has to show is held here.
  const held = useRef(trail), after = trail.findIndex(s => s.cursor === held.current.at(-1)?.cursor);
  if (held.current.at(-1) !== seen) held.current = after < 0 ? trail : [...held.current, ...trail.slice(after + 1)];
  const all = held.current;
  useEffect(() => { if (!head) held.current = trail; });

  const latest = useRef(pacing);
  latest.current = pacing;
  const key = head?.key;
  const done = useCallback((late = false) => setState(s => {
    if (s.moments[0]?.key !== key) return s;
    const after = next(s, latest.current());
    // What a stalled beat left queued is dropped with the step it came from.
    return late && after.path.length > 1 ? { ...after, path: after.path.slice(1) } : after;
  }), [key]);
  const onSkip = useCallback(() => setState(s => skip(s, latest.current())), []);
  // Between two steps of the bots' the table shows nothing, and a skip still counts.
  const view = seen?.observation.view, acting = !halted && speed !== 'instant' && (question === 'none' || question === 'host') && view?.turn_owner !== view?.viewer;
  useSkipBeats(!!head || acting, onSkip);
  // A press belongs to what was on screen when it began, also if that ends before the release.
  const waits = useRef(false), plays = useRef(false), pressed = useRef<PointerEvent | null>(null);
  waits.current = !!head && (question === 'viewer' || question === 'unjudged' || question === 'limit');
  plays.current = !!head || acting;
  useEffect(() => {
    const skips = (e: Event) => waits.current && !(e.target as Element).closest?.(CONTROLS);
    const press = (e: PointerEvent) => { pressed.current = skips(e) || (e.button === 0 && plays.current && bareFelt(e)) ? e : null; };
    const click = (e: MouseEvent) => {
      const at = pressed.current, took = at || skips(e);
      pressed.current = null;
      // A drag from the felt, such as a scroll or a box, is no click on it.
      if (!took || (at && !waits.current && Math.hypot(e.clientX - at.clientX, e.clientY - at.clientY) > 6)) return;
      e.preventDefault();
      e.stopPropagation();
      onSkip();
    };
    window.addEventListener('pointerdown', press, true);
    window.addEventListener('click', click, true);
    return () => { window.removeEventListener('pointerdown', press, true); window.removeEventListener('click', click, true); };
  }, [onSkip]);

  // All pictures load together; only an attack's own are waited for, and
  // failed ones still get the normal text fallback.
  useEffect(() => { for (const m of now.moments) if (m.kind === 'attack' && m.kept) void warm(m.step); }, [now.moments, warm]);
  const pictures = head?.kind === 'art' ? now.moments[1]?.step : undefined;
  // A kept moment is timed from the paint that shows it, and later steps never reset it.
  const wait = head?.kept ? head.kind === 'art' ? 500 : head.ms : undefined;
  useEffect(() => {
    if (wait === undefined) return;
    let active = true;
    if (pictures) void warm(pictures).then(() => { if (active) done(); });
    const timer = setTimeout(done, wait);
    return () => { active = false; clearTimeout(timer); };
  }, [key, wait]);
  const stack = head?.kind === 'stack', until = head && !head.kept ? now.until : undefined;
  useEffect(() => {
    if (until === undefined) return;
    // The stack says when its beats are over; this only frees a stalled one.
    const timer = setTimeout(() => done(stack), until + (stack ? 50 : 0) - performance.now());
    return () => clearTimeout(timer);
  }, [done, stack, until]);

  const shown = head ? now.path.findIndex(s => s.cursor === head.step.cursor) : -1;
  return { step: head?.step, stack, brief: !head && !!now.brief, onStackIdle: stack ? done as () => void : undefined, until: stack ? until : undefined,
    // What arrives in a moment has at most half of it to travel; after a skip nothing does.
    arrival: now.skips ? 0 : head ? Math.min(arrivalMs(speed), (until === undefined ? head.ms : until - now.since) / 2) : arrivalMs(speed),
    // Every step since the table last caught up, and those of them it has shown.
    all, past: head ? all.slice(0, all.findIndex(s => s.cursor === head.step.cursor) + 1) : all,
    trail: head ? [...now.path.slice(0, Math.max(0, shown)), head.step] : now.path };
}
