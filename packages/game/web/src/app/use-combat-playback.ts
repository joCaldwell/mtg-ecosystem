import { useEffect, useState } from 'react';
import type { TrailStep } from '../session/read-state.ts';
import { useSkipBeats } from '../features/live/use-stack-beats.ts';
import { maxCatchUp, type BeatSpeed } from '../presentation/live-beats.ts';

interface Frame { step: TrailStep; damage: boolean }
interface Playback {
  seen: TrailStep | undefined;
  frames: readonly Frame[];
  started?: number;
  skipped?: boolean;
}

/** One look at an opponent's attack (including blocks if already known),
 * then the actual damage view. Never reconstruct a board or apply a forecast. */
function advance(state: Playback, trail: readonly TrailStep[]): Playback {
  const seen = trail.at(-1);
  const from = state.seen ? trail.indexOf(state.seen) : -1;
  if (!seen || from < 0 || !seen.events) return { seen, frames: [] };
  const { decision, view } = seen.observation;
  // A target, block or response to the stack needs the live board now.
  if (decision && (decision.reason.reason !== 'priority' || view.stack.length)) {
    return { seen, frames: [] };
  }
  const frames = [...state.frames];
  for (let i = from + 1; i < trail.length; i++) {
    const step = trail[i]!, before = trail[i - 1]!.observation.view, { view } = step.observation;
    if (view.turn_owner === view.viewer) continue;
    if (view.combat.length && step.events?.some(e => e.kind === 'attackers_declared')) {
      frames.push({ step, damage: false });
    } else if (view.combat.length && step.events?.some(e => e.kind === 'blockers_declared')) {
      const attack = frames.at(-1);
      if (attack && !attack.damage && attack.step.observation.view.turn.number === view.turn.number) {
        frames[frames.length - 1] = { step, damage: false };
      }
    } else if (before.combat.length && before.turn.step !== view.turn.step
      && (view.turn.step === 'first_strike_damage' || view.turn.step === 'combat_damage')) {
      frames.push({ step, damage: true });
    }
  }
  if (!frames.length) return { seen, frames };
  // When the live priority window itself shows the attack, use it immediately.
  // Keep its timer in case the host passes it on the very next read.
  const first = frames[0]!;
  if (decision && frames.length === 1 && first.step.observation.view.turn.number === view.turn.number
    && first.step.observation.view.turn.step === view.turn.step) frames[0] = { step: seen, damage: first.damage };
  // Keep at most three attack/damage pairs. More news cannot renew the budget.
  const kept = frames.slice(-6);
  return { seen, frames: kept, started: state.frames.length ? state.started! : performance.now() };
}

/** Pace only the displayed trail. Polling, journal settlement and automatic
 * passes continue on the current observation, never on a frame's old choice. */
export function useCombatPlayback(trail: readonly TrailStep[], speed: BeatSpeed, stopped: boolean) {
  const seen = trail.at(-1);
  const [state, setState] = useState<Playback>({ seen, frames: [] });
  const snap = stopped || speed === 'instant';
  let now = state;
  if (seen !== state.seen || (snap && state.frames.length)) {
    now = snap ? { seen, frames: [] } : advance(state, trail);
    setState(now);
  }
  const frame = now.frames[0];
  const step = frame?.step === seen && seen?.observation.decision ? undefined : frame?.step;
  useSkipBeats(!!step, () => setState(s => ({ seen: s.seen, frames: [], skipped: true })));
  useEffect(() => {
    if (!frame) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const ms = (frame.damage ? 210 : 650) * (reduced ? .75 : speed === 'slow' ? 1.75 : 1);
    const deadline = now.started! + maxCatchUp(speed);
    const left = deadline - performance.now();
    const weight = now.frames.reduce((n, f) => n + (f.damage ? 1 : 3), 0);
    const timer = setTimeout(() => setState(s => {
      if (s.frames[0] !== frame) return s;
      if (s.frames.length === 1 || performance.now() >= deadline) return { ...s, frames: [] };
      return { ...s, frames: s.frames.slice(1) };
    }), Math.min(ms, left * (frame.damage ? 1 : 3) / weight));
    return () => clearTimeout(timer);
  }, [frame, speed]);
  const index = step ? trail.indexOf(step) : -1;
  const through = step && index < 0 ? [step] : trail.slice(0, index + 1);
  // A waiting decision gets one budget across combat and any subsequent spells.
  const until = now.started !== undefined && seen?.observation.decision ? now.started + maxCatchUp(speed) : undefined;
  return { step, trail: step ? through : now.skipped ? trail.slice(-1) : trail, frames: now.frames, until };
}
