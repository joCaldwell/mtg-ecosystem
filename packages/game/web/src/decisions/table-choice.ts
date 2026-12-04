import type { Decision } from '@multiverse/game-server-sdk';
import { candidateObject, candidateOption, pickError, type DecisionContext, type ObjectLabel } from './controls.ts';

/** A player's handle on the table: their seat, as PlaySeat.id. Presentation
 * keeps a copy (presentation/live-play.ts); a test pins them equal. */
export function seatHandle(player: number): string {
  return `seat:${player}`;
}

/** One candidate the table offers: on the table object or seat `handle`, or
 * as a prompt button when it names nothing on the table. */
export interface TableOption {
  readonly index: number;
  readonly slot: number;
  /** What choosing it does, short: "Cast", "Target". */
  readonly verb: string;
  /** The full option text, as the decision context words it. */
  readonly label: string;
  readonly handle: string | null;
}

/** A pick the table answers by clicking: every slot is a plain choice or
 * target list (no subject, no repeats). Other shapes, and picks pairing a
 * subject with choices such as attackers and their defenders, use the
 * compact form. Legality is core's: the table offers exactly the supplied
 * candidates and checks only the supplied slot counts and joint rules. */
export interface TablePick {
  readonly options: readonly TableOption[];
  /** One click completes the answer: one slot, exactly one pick. */
  readonly single: boolean;
  /** The candidate Space takes when nothing is drafted: passing priority. */
  readonly pass: number | null;
}

type Candidate = Decision['candidates'][number];

/** The handle a candidate lights on the table, if it names one there. */
export function candidateHandle(c: Candidate | undefined): string | null {
  if (!c) return null;
  if (c.candidate === 'player') return seatHandle(c.player);
  if (c.candidate === 'stack') return c.stack;
  return candidateObject(c);
}

/** The verb on a lit object. Exhaustive over actions so a new wire action
 * fails typechecking instead of showing a guessed verb. */
function verbFor(c: Candidate, target: boolean): string {
  if (c.candidate !== 'action') return target ? 'Target' : 'Choose';
  switch (c.action.action) {
    case 'pass': return 'Pass';
    case 'play_land': return 'Play';
    case 'play_land_back_face': return 'Play back face';
    case 'cast': return 'Cast';
    case 'cast_back_face': return 'Cast back face';
    case 'cast_granted': return 'Cast';
    case 'cast_face_down': return 'Cast face down';
    case 'turn_face_up': return 'Turn face up';
    case 'activate_mana': return 'Activate mana ability';
    case 'activate_ability': return 'Activate';
  }
}

export function tablePick(request: Decision, labels: readonly ObjectLabel[], context: DecisionContext | null | undefined): TablePick | null {
  const { shape } = request;
  if (shape.shape !== 'pick' || shape.slots.length === 0 || shape.slots.some((slot) => slot.subject != null || slot.repeat)) return null;
  const options = shape.slots.flatMap((slot, i) => slot.allowed.map((index): TableOption => {
    const c = request.candidates[index];
    const option = candidateOption(request, labels, context, index);
    return { index, slot: i, verb: c ? verbFor(c, slot.role.role === 'target') : 'Choose', label: option.label, handle: candidateHandle(c) };
  }));
  const only = shape.slots.length === 1 ? shape.slots[0]! : null;
  const pass = options.find((option) => request.candidates[option.index]?.candidate === 'action'
    && (request.candidates[option.index] as Extract<Candidate, { candidate: 'action' }>).action.action === 'pass');
  return { options, single: only !== null && only.min === 1 && only.max === 1, pass: pass?.index ?? null };
}

/** Picks drafted on the table, one list per slot. */
export type TableDraft = readonly (readonly number[])[];

export function emptyTableDraft(request: Decision): TableDraft {
  return request.shape.shape === 'pick' ? request.shape.slots.map(() => []) : [];
}

/** Toggles a candidate: drops it where drafted, else adds it to the first
 * slot that allows it and has room. Unchanged when no slot can take it. */
export function toggleTablePick(request: Decision, draft: TableDraft, option: Pick<TableOption, 'index' | 'slot'>): TableDraft {
  const { shape } = request;
  if (shape.shape !== 'pick') return draft;
  // One list per slot, whatever was passed in.
  const lists = shape.slots.map((_, i) => draft[i] ?? []);
  const at = lists[option.slot];
  if (at?.includes(option.index)) return lists.map((picks, i) => i === option.slot ? picks.filter((index) => index !== option.index) : picks);
  const slot = shape.slots[option.slot];
  if (!slot || !slot.allowed.includes(option.index) || (at?.length ?? 0) >= slot.max) return draft;
  return lists.map((picks, i) => i === option.slot ? [...picks, option.index] : picks);
}

/** Where a click on `handle` adds or removes a pick: the slot already holding
 * one of its candidates, else the first with room. */
export function optionForHandle(request: Decision, pick: TablePick, draft: TableDraft, handle: string): TableOption | null {
  const offered = pick.options.filter((option) => option.handle === handle);
  const held = offered.find((option) => draft[option.slot]?.includes(option.index));
  if (held) return held;
  const shape = request.shape;
  if (shape.shape !== 'pick') return null;
  return offered.find((option) => (draft[option.slot]?.length ?? 0) < shape.slots[option.slot]!.max) ?? null;
}

export function tableDraftError(request: Decision, draft: TableDraft): string | null {
  return request.shape.shape === 'pick' ? pickError(request.shape, draft) : 'This choice uses the form.';
}
