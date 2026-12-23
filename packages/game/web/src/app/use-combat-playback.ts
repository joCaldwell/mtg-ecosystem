import { useCallback, useEffect, useState } from 'react';
import type { TrailStep } from '../session/read-state.ts';
import { useSkipBeats } from '../features/live/use-stack-beats.ts';
import { firstSpellMs, maxCatchUp, type BeatSpeed } from '../presentation/live-beats.ts';

interface Frame { step: TrailStep; kind: 'stack' | 'art' | 'attack' | 'damage'; weight: number; incoming?: boolean }
interface Sequence {
  frames: readonly Frame[];
  path: readonly TrailStep[];
  started: number;
  since: number;
  tail: number;
  extra: number;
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
      const count = (damage ? before : view).combat.filter(c => c.defender === view.viewer).length;
      if (attack && count) frames.push({ step: prev, kind: 'art', weight: 0 });
      const weight = damage ? 210 : count ? Math.min(1600, 1000 + 150 * (count - 1)) : 650;
      frames.push({ step, kind: damage ? 'damage' : 'attack', weight, incoming: count > 0 });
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
    && last.step.observation.view.turn.step === view.turn.step) {
    if (frames.at(-2)?.kind === 'art') frames.splice(-2, 1);
    frames[frames.length - 1] = { ...last, step: seen };
  }
  const time = performance.now();
  const path = running ? [...running.path, ...trail.slice(from + 1)] : trail;
  return { seen, sequence: { frames, path, tail, extra: running?.extra ?? 0, started: running?.started ?? time, since: running?.since ?? time } };
}

/** Pace only the displayed trail. Polling, journal settlement and automatic
 * passes continue on the current observation, never on a frame's old choice. */
export function useCombatPlayback(trail: readonly TrailStep[], speed: BeatSpeed, stopped: boolean, warm: (step: TrailStep) => Promise<void>) {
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
  // Incoming attacks and their art wait run outside the shared budget.
  // Reserve incoming damage inside it. The outer limit also bounds extra combats.
  const scale = speed === 'slow' ? 1.75 : 1;
  const since = sequence?.since ?? 0;
  const limit = (sequence?.started ?? 0) + 10_000 * scale - 32;
  const deadline = Math.min(limit, (sequence?.started ?? 0) + maxCatchUp(speed) + (sequence?.extra ?? 0) - 32);
  let weight = sequence?.tail ?? 0, reserved = 0;
  for (const f of sequence?.frames ?? []) {
    if (!f.incoming) weight += f.weight;
    else if (f.kind === 'damage') reserved += f.weight * scale;
  }
  const end = frame && weight ? since + Math.max(0, deadline - since - reserved) * frame.weight / weight : deadline;
  const next = useCallback((timedOut = false) => setState(s => {
    if (!frame || s.sequence?.frames[0] !== frame) return s;
    const since = performance.now();
    const extra = s.sequence.extra + (frame.kind === 'art' || (frame.kind === 'attack' && frame.incoming)
      ? since - s.sequence.since : 0);
    const frames = since >= limit ? [] : s.sequence.frames.slice(1);
    // Drop a stuck prefix so a live decision can never wait for a failed beat.
    const path = s.sequence.path;
    return { ...s, sequence: { ...s.sequence, since, frames, extra,
      path: timedOut ? path.slice(path.indexOf(frame.step) + 1) : path } };
  }), [frame, limit]);
  useEffect(() => {
    // Start all visible downloads together. Only the first uncached view
    // needs to wait, and failed images still get the normal text fallback.
    for (const f of sequence?.frames ?? []) if (f.kind === 'attack' && f.incoming) void warm(f.step);
  }, [sequence, warm]);
  // Start the protected hold after React commits the cards. Later polls
  // can change the shared budget without resetting this timer.
  useEffect(() => {
    if (!frame?.incoming) return;
    const timer = setTimeout(next, Math.min(frame.weight * scale, limit - performance.now()));
    return () => clearTimeout(timer);
  }, [frame, scale, limit, next]);
  const upcoming = frame?.kind === 'art' ? sequence?.frames[1] : undefined;
  useEffect(() => {
    if (!frame || frame.incoming) return;
    if (upcoming) {
      let active = true;
      void warm(upcoming.step).then(() => { if (active) next(); });
      const timer = setTimeout(next, Math.min(limit, since + 500) - performance.now());
      return () => { active = false; clearTimeout(timer); };
    }
    if (frame.kind === 'stack') {
      const timer = setTimeout(() => next(true), Math.min(deadline, end + 50) - performance.now());
      return () => clearTimeout(timer);
    }
    const until = Math.min(end, since + frame.weight * scale);
    const timer = setTimeout(next, until - performance.now());
    return () => clearTimeout(timer);
  }, [frame, upcoming, warm, scale, since, end, deadline, limit, next]);
  const path = sequence?.path ?? trail;
  const onStackIdle = frame?.kind === 'stack' ? next : undefined;
  const until = onStackIdle ? end : sequence && seen?.observation.decision ? deadline : undefined;
  return { step, trail: step ? path.slice(0, path.indexOf(step) + 1) : now.skipped ? trail.slice(-1) : path,
    until, onStackIdle };
}
