import { useCallback, useEffect, useState } from 'react';
import type { TrailStep } from '../session/read-state.ts';
import { useSkipBeats } from '../features/live/use-stack-beats.ts';
import { firstSpellMs, maxCatchUp, type BeatSpeed } from '../presentation/live-beats.ts';

interface Frame { step: TrailStep; kind: 'stack' | 'attack' | 'damage'; weight: number }
interface Sequence {
  frames: readonly Frame[];
  path: readonly TrailStep[];
  started: number;
  since: number;
  tail: number;
}
interface Playback {
  seen: TrailStep | undefined;
  sequence?: Sequence;
  skipped?: boolean;
}

/** Keep a boundary just before combat so the stack can finish the preceding
 * spells against their own board. A later poll can already have evicted
 * those steps from the session's two-page trail when we reach them. */
function advance(state: Playback, trail: readonly TrailStep[]): Playback {
  const seen = trail.at(-1);
  const from = state.seen ? trail.indexOf(state.seen) : -1;
  if (!seen || from < 0 || !seen.events) return { seen };
  const { decision, view } = seen.observation;
  if (decision && (decision.reason.reason !== 'priority' || view.stack.length)) {
    return { seen };
  }
  const running = state.sequence?.frames.length ? state.sequence : undefined;
  const frames = [...(running?.frames ?? [])];
  let tail = running?.tail ?? 0;
  for (let i = from + 1; i < trail.length; i++) {
    const step = trail[i]!, prev = trail[i - 1]!, before = prev.observation.view, { view } = step.observation;
    const events = step.events ?? [];
    const opponent = view.turn_owner !== view.viewer;
    const attack = opponent && view.combat.length && events.some(e => e.kind === 'attackers_declared');
    const damage = opponent && before.combat.length && before.turn.step !== view.turn.step
      && (view.turn.step === 'first_strike_damage' || view.turn.step === 'combat_damage');
    if (attack || damage) {
      // The first boundary also drains a spell already playing from an earlier poll.
      if (tail || !frames.length) frames.push({ step: prev, kind: 'stack', weight: tail || firstSpellMs });
      frames.push(damage ? { step, kind: 'damage', weight: 210 } : { step, kind: 'attack', weight: 650 });
      tail = 0;
    } else if (!tail && view.combat.length && events.some(e => e.kind === 'blockers_declared')) {
      const last = frames.at(-1);
      if (last?.kind === 'attack' && last.step.observation.view.turn.number === view.turn.number) {
        frames[frames.length - 1] = { ...last, step };
      }
    }
    tail += events.filter(e => e.kind === 'departed').length * firstSpellMs;
  }
  if (!frames.length) return { seen };
  // Keep the live priority window usable when it already shows this attack.
  const last = frames.at(-1)!;
  if (decision && !tail && last.step.observation.view.turn.number === view.turn.number
    && last.step.observation.view.turn.step === view.turn.step) frames[frames.length - 1] = { ...last, step: seen };
  const time = performance.now();
  const path = running ? [...running.path, ...trail.slice(from + 1)] : trail.slice(from);
  return { seen, sequence: { frames, path, tail, started: running?.started ?? time, since: running?.since ?? time } };
}

/** Pace only the displayed trail. Polling, journal settlement and automatic
 * passes continue on the current observation, never on a frame's old choice. */
export function useCombatPlayback(trail: readonly TrailStep[], speed: BeatSpeed, stopped: boolean) {
  const seen = trail.at(-1);
  const [state, setState] = useState<Playback>({ seen });
  const snap = stopped || speed === 'instant';
  let now = state;
  if (seen !== state.seen || (snap && state.sequence)) {
    now = snap ? { seen } : advance(state, trail);
    setState(now);
  }
  const { sequence } = now;
  const frame = sequence?.frames[0];
  const step = frame?.step === seen && seen?.observation.decision ? undefined : frame?.step;
  useSkipBeats(!!step, () => setState(s => ({ seen: s.seen, skipped: true })));
  // Leave a paint for the live controls. New pages can tighten a segment's
  // share of the remaining time but never renew the cap.
  const deadline = (sequence?.started ?? 0) + maxCatchUp(speed) - 32;
  const since = sequence?.since ?? 0;
  const weight = sequence?.frames.reduce((sum, f) => sum + f.weight, sequence.tail) ?? 0;
  const end = frame ? since + (deadline - since) * frame.weight / weight : deadline;
  const next = useCallback((timedOut = false) => setState(s => {
    if (!frame || s.sequence?.frames[0] !== frame) return s;
    const since = performance.now();
    const frames = since >= deadline ? [] : s.sequence.frames.slice(1);
    // Drop the stuck prefix too. The stack snaps across a gap even when
    // the next frame is already the viewer's live priority window.
    const path = s.sequence.path;
    return { ...s, sequence: { ...s.sequence, since, frames,
      path: timedOut ? path.slice(path.indexOf(frame.step) + 1) : path } };
  }), [frame, deadline]);
  useEffect(() => {
    if (!frame) return;
    // A missing table or failed animation must never strand a live decision.
    if (frame.kind === 'stack') {
      const timer = setTimeout(() => next(true), Math.min(deadline, end + 50) - performance.now());
      return () => clearTimeout(timer);
    }
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const ms = frame.weight * (reduced ? .75 : speed === 'slow' ? 1.75 : 1);
    const timer = setTimeout(next, Math.min(since + ms, end) - performance.now());
    return () => clearTimeout(timer);
  }, [frame, speed, since, end, deadline, next]);
  const path = sequence?.path ?? trail;
  const onStackIdle = frame?.kind === 'stack' ? next : undefined;
  const until = onStackIdle ? end : sequence && seen?.observation.decision ? deadline : undefined;
  return { step, trail: step ? path.slice(0, path.indexOf(step) + 1) : now.skipped ? trail.slice(-1) : path,
    frames: sequence?.frames, until, onStackIdle };
}
