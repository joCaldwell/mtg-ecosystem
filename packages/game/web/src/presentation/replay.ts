import { facesOf } from './live-faces.ts';
import { textOnlyImages, type Printings } from './live-printings.ts';
import type { Answer, Observation } from '@multiverse/game-server-sdk';
import { observeLog, type LiveLog, type LogStep } from './live-log.ts';

/** The recap can navigate the recording but never receives private views. */
export interface ReplayLink {
  readonly rounds: readonly number[];
  readonly partial: boolean;
  watch(round?: number): void;
}

const paymentReasons = new Set(['mana', 'spend_mana', 'mana_ability', 'mana_color', 'order_costs']);

/** Use only labels and faces visible at the decision. Ambiguous choices keep the marker alone. */
function summarizeDecision(observation: Observation, answer: Answer, prints: Printings): string | undefined {
  const { decision, decision_context: context, view } = observation;
  if (!decision) return undefined;
  if (answer.answer === 'number') return decision.reason.reason === 'announce_x' ? `X = ${answer.value}` : String(answer.value);
  if (answer.answer !== 'pick') return undefined;
  const name = (handle: string, back = false) => {
    const obj = view.objects.find(o => o.handle === handle);
    if (!obj || obj.face_down) return undefined;
    const faces = facesOf(obj, prints, textOnlyImages);
    return back ? faces.otherFace?.name : faces.face.name;
  };
  const label = (index: number) => {
    const candidate = decision.candidates[index];
    if (!candidate) return undefined;
    const text = context?.candidates?.[index]?.text?.trim();
    switch (candidate.candidate) {
      case 'player': return candidate.player === view.viewer ? 'You' : `Seat ${candidate.player + 1}`;
      case 'object': return name(candidate.object);
      case 'stack': {
        const entry = view.stack.find(s => s.handle === candidate.stack);
        return entry?.spell ? name(entry.spell) : text;
      }
      case 'action': {
        const a = candidate.action;
        if (a.action === 'pass') return text || 'Pass';
        if (a.action === 'cast_face_down') return 'Cast face down';
        const handle = 'card' in a ? a.card : 'permanent' in a ? a.permanent : a.object;
        const back = a.action === 'play_land_back_face' || a.action === 'cast_back_face' || (a.action === 'cast_granted' && a.face === 'back');
        const card = name(handle, back);
        if (!card) return undefined;
        if (a.action === 'play_land' || a.action === 'play_land_back_face') return `Play ${card}`;
        if (a.action === 'cast' || a.action === 'cast_back_face' || a.action === 'cast_fused' || a.action === 'cast_granted') return `Cast ${card}`;
        if (a.action === 'activate_ability' || a.action === 'activate_mana') return `Activate ${card}`;
        if (a.action === 'exile_from_hand') return `Exile ${card}`;
        return text;
      }
      default: return text;
    }
  };
  if (decision.shape.shape === 'declare') {
    const attack = decision.shape.act === 'attack';
    const chosen = decision.shape.rows.filter((_, i) => answer.picks[i]?.length);
    if (!chosen.length) return context?.empty || (attack ? 'No attacks' : 'No blocks');
    if (chosen.length === 1) {
      const who = label(chosen[0]!.subject);
      if (who) return `${attack ? 'Attack' : 'Block'} with ${who}`;
    }
    return `${chosen.length} ${attack ? 'attacker' : 'blocker'}${chosen.length === 1 ? '' : 's'}`;
  }
  if (decision.shape.shape !== 'pick' || decision.shape.slots.some(s => s.subject != null)) return undefined;
  const picked = answer.picks.flat();
  if (!picked.length) return context?.empty || undefined;
  if (picked.length === 1) return label(picked[0]!);
  if (picked.length === 2) {
    const labels = picked.map(label);
    if (labels.every(Boolean)) return labels.join(', ');
  }
  return `${picked.length} chosen`;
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
  private choices = new Map<string, string | undefined>();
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

  /** Remember only the visible summary of a consumed choice, never raw answers. */
  mark(observation: Observation, answer: Answer, prints: Printings) {
    const decision = observation.decision;
    if (!decision || decision.shape.shape === 'pay' || paymentReasons.has(decision.reason.reason)
      || answer.answer === 'pay' || answer.answer === 'back' || answer.answer === 'cancel') return;
    this.choices.set(decision.token, summarizeDecision(observation, answer, prints));
  }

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
    const decisions: number[] = [], rounds = new Map<number, number>(), summaries = new Map<number, string>();
    let partial = this.trimmed || !this.steps[0]?.observation.view.setup;
    this.steps.forEach((step, index) => {
      const round = roundOf(step);
      if (!rounds.has(round)) rounds.set(round, index);
      if (index && !step.events) partial = true;
      const choice = step.observation.decision;
      if (choice && this.choices.has(choice.token) && this.steps[index + 1]?.observation.decision?.token !== choice.token) {
        decisions.push(index);
        const summary = this.choices.get(choice.token);
        if (summary) summaries.set(index, summary);
      }
    });
    return { decisions, rounds, partial, summaries };
  }
}

function cost({ observation, events }: LogStep) {
  return 40 + observation.view.objects.length + (observation.decision?.candidates.length ?? 0) + (events?.length ?? 0);
}
