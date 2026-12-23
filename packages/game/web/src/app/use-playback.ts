import { useCallback, useEffect, useRef, useState } from 'react';
import { useSkipBeats } from '../features/live/use-stack-beats.ts';
import type { BeatSpeed } from '../presentation/live-beats.ts';
import { advance, live, next, showsAttack } from '../presentation/live-playback.ts';
import type { TrailStep } from '../session/read-state.ts';

/** The bar's own controls, menus and dialogs keep their clicks. */
const CONTROLS = 'header :is(button, a, input), [role="menu"], [role="dialog"], dialog, [popover], aside';

/** The viewer's open question: none, one the host answers itself, one it has
 * not judged yet, or one the viewer answers. */
export type Question = 'none' | 'host' | 'unjudged' | 'viewer';

/** Shows what the bots did once and in order (`live-playback.ts`). Polling,
 * journal settlement and the host's own answers continue on the current
 * observation. While a step shows, no question is open; Escape, or a click
 * once one waits, goes to now and does nothing else. */
export function usePlayback(trail: readonly TrailStep[], speed: BeatSpeed, halted: boolean, question: Question, warm: (step: TrailStep) => Promise<void>) {
  const seen = trail.at(-1);
  const [state, setState] = useState(() => live(seen));
  const opened = useRef(new Set<string>());
  const pacing = () => ({ now: performance.now(), speed, opened: opened.current, reduced: matchMedia('(prefers-reduced-motion: reduce)').matches });
  let now = state;
  if (halted || speed === 'instant') { if (state.seen !== seen || state.moments.length) now = live(seen); }
  else if (seen !== state.seen) now = advance(state, trail, pacing());
  if (question === 'viewer' && showsAttack(now)) now = live(seen);
  if (now !== state) setState(now);
  const head = now.moments[0], top = seen?.observation.view.stack.at(-1), topId = top?.handle ?? top?.spell;
  if (question === 'viewer' && !head && topId) opened.current.add(topId);

  const latest = useRef(pacing);
  latest.current = pacing;
  const key = head?.key;
  const done = useCallback((late = false) => setState(s => {
    if (s.moments[0]?.key !== key) return s;
    const after = next(s, latest.current());
    // What a stalled beat left queued is dropped with the step it came from.
    return late && after.path.length > 1 ? { ...after, path: after.path.slice(1) } : after;
  }), [key]);
  const skip = useCallback(() => setState(s => live(s.seen)), []);
  useSkipBeats(!!head, skip);
  const waits = !!head && (question === 'viewer' || question === 'unjudged');
  useEffect(() => {
    if (!waits) return;
    const click = (e: MouseEvent) => {
      if ((e.target as Element).closest?.(CONTROLS)) return;
      e.preventDefault();
      e.stopPropagation();
      skip();
    };
    window.addEventListener('click', click, true);
    return () => window.removeEventListener('click', click, true);
  }, [waits, skip]);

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
  return { step: head?.step, stack, onStackIdle: stack ? done as () => void : undefined, until: stack ? until : undefined,
    trail: head ? [...now.path.slice(0, Math.max(0, shown)), head.step] : now.path };
}
