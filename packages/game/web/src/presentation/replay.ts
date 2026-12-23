import { observeLog, type LiveLog, type LogStep } from './live-log.ts';

/** The recap can navigate the recording but never receives private views. */
export interface ReplayLink {
  readonly rounds: readonly number[];
  readonly partial: boolean;
  watch(round?: number): void;
}

export function roundOf({ observation: { view } }: LogStep) {
  return view.setup ? 0 : view.turn.round;
}

/** One mounted seat, in memory only. Keep the newest stretch of a long game.
 * Count objects as well as steps so large boards get a smaller window. */
export class Recording {
  readonly steps: LogStep[] = [];
  private weight = 0;
  private trimmed = false;
  private choices = new Set<string>();
  private checkpoints = new Map<string, LiveLog>();

  append(trail: readonly LogStep[]) {
    const last = this.steps.at(-1);
    if (last && last === trail.at(-1)) return;
    for (const step of trail) {
      if (last && BigInt(step.cursor) <= BigInt(last.cursor)) continue;
      this.steps.push(step);
      this.weight += cost(step);
    }
    while (this.steps.length > 1 && this.weight > 100_000) {
      const removed = this.steps.shift()!;
      this.trimmed = true;
      this.weight -= cost(removed);
      this.checkpoints.delete(removed.cursor);
      const token = removed.observation.decision?.token;
      if (token !== undefined && token !== this.steps[0]!.observation.decision?.token) this.choices.delete(token);
    }
  }

  mark(token: string) { this.choices.add(token); }

  /** Reuse occasional live log snapshots. Seeking never runs the log forward
   * from the final board or writes a viewed round back to game history. */
  remember(log: LiveLog) {
    if (log.cursor && log.cursor === this.steps.at(-1)?.cursor && !this.steps.slice(-64).some(s => this.checkpoints.has(s.cursor))) {
      this.checkpoints.set(log.cursor, log);
    }
  }

  at(index: number) {
    let start = index;
    while (start >= 0 && !this.checkpoints.has(this.steps[start]!.cursor)) start--;
    const checkpoint = start < 0 ? null : this.checkpoints.get(this.steps[start]!.cursor)!;
    const log = observeLog(checkpoint, checkpoint?.scope ?? 'replay', this.steps.slice(start + 1, index + 1));
    return { step: this.steps[index]!, log };
  }

  timeline() {
    const decisions: number[] = [], rounds = new Map<number, number>();
    let partial = this.trimmed || !this.steps[0]?.observation.view.setup;
    this.steps.forEach((step, index) => {
      const round = roundOf(step);
      if (!rounds.has(round)) rounds.set(round, index);
      if (index && !step.events) partial = true;
      const choice = step.observation.decision;
      if (choice && this.choices.has(choice.token) && this.steps[index + 1]?.observation.decision?.token !== choice.token) decisions.push(index);
    });
    return { decisions, rounds, partial };
  }
}

function cost({ observation, events }: LogStep) {
  return 40 + observation.view.objects.length + (observation.decision?.candidates.length ?? 0) + (events?.length ?? 0);
}
