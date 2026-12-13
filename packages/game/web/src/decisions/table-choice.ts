import type { Answer, Decision } from '@multiverse/game-server-sdk';
import { candidateObject, candidateOption, pickError, seatHandle, type DecisionContext, type Label, type Option } from './controls.ts';
import { targetSpecName } from './titles.ts';

export { seatHandle };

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
  /** A source-backed candidate's permitted source card: its name, object
   * handle and printed card, for the prompt button's text and thumbnail. */
  readonly sourceName: string | null;
  readonly object: string | null;
  readonly oracle: string | null;
  /** A colour candidate's colour, for its mana symbol. */
  readonly color?: Option['color'];
}

/** A pick the table answers by clicking: every slot is a plain choice or
 * target list without a subject, or one choice of at most one candidate
 * about a subject, such as what an entering land's controller reveals or
 * pays (CR 614.12). Subject pairings such as attackers and their defenders,
 * and other shapes, use the compact form. Legality is core's: the table
 * offers exactly the supplied candidates and follows only the supplied slot
 * counts, repeat policy and joint rules. */
export interface TablePick {
  readonly options: readonly TableOption[];
  /** The card a one-slot choice is about, never itself a pick: its name
   * and the handle it lights on the table. */
  readonly subject: { readonly label: string; readonly handle: string | null } | null;
  /** One click completes the answer: one slot, exactly one pick. */
  readonly single: boolean;
  /** An `order` decision: clicks append to the order, confirmed as a whole. */
  readonly ordered: boolean;
  /** The candidate Space takes when nothing is drafted: passing priority. */
  readonly pass: number | null;
}

type Candidate = Decision['candidates'][number];
type PickShape = Extract<Decision['shape'], { shape: 'pick' }>;

/** The pick the table drafts: a pick as given, or an `order` (trigger
 * placement, cost order) as one slot of its items in click order. Core's
 * min and max bound how many items the order holds. */
function tableShape(request: Decision): PickShape | null {
  const { shape } = request;
  if (shape.shape === 'pick') return shape;
  if (shape.shape === 'order')
    return { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: shape.items, min: shape.min, max: shape.max, repeat: false }], rules: [] };
  return null;
}

/** The answer a complete table draft gives: an order's items in click order,
 * or the picks per slot. */
export function tableAnswer(request: Decision, draft: TableDraft): Answer {
  return request.shape.shape === 'order' ? { answer: 'order', order: [...(draft[0] ?? [])] } : { answer: 'pick', picks: draft.map((slot) => [...slot]) };
}

/** The handle a candidate lights on the table, if it names one there: the
 * object, seat or stack item it is, else the permitted source object core
 * attaches (two triggers from two copies of one card light their own copy). */
export function candidateHandle(c: Candidate | undefined, context?: DecisionContext | null, index?: number): string | null {
  if (!c) return null;
  if (c.candidate === 'player') return seatHandle(c.player);
  if (c.candidate === 'stack') return c.stack;
  const own = candidateObject(c);
  if (own || c.candidate === 'action' || index === undefined) return own;
  return context?.candidates?.[index]?.source?.object ?? null;
}

/** The verb on a lit object. Exhaustive over actions so a new wire action
 * fails typechecking instead of showing a guessed verb. */
function verbFor(c: Candidate, target: boolean, actionLabel?: string): string {
  if (c.candidate !== 'action') return target ? 'Target' : 'Choose';
  switch (c.action.action) {
    case 'pass': return 'Pass';
    case 'play_land': return 'Play';
    case 'play_land_back_face': return 'Play back face';
    case 'cast': return 'Cast';
    case 'cast_back_face': return 'Cast back face';
    case 'cast_granted': return 'Cast';
    case 'cast_face_down': return 'Cast face down';
    case 'turn_face_up': return c.action.route === 'mana_cost' ? 'Turn face up for mana cost' : 'Turn face up';
    case 'exile_from_hand': return actionLabel || 'Exile from hand';
    case 'activate_mana': return 'Activate mana ability';
    case 'activate_ability': return 'Activate';
  }
}

/** Null when the table cannot offer the pick plainly, including when two
 * choices on one card (or two prompt buttons) would read the same even
 * with core's source text: the compact form then shows each in full. An
 * activated ability always carries its source text; a mana ability only on
 * a clash, since core describes a whole source there, not one ability.
 * Identical texts on different permitted source objects stay apart. */
export function tablePick(request: Decision, labels: readonly Label[], context: DecisionContext | null | undefined): TablePick | null {
  const shape = tableShape(request);
  const ordered = request.shape.shape === 'order';
  if (!shape || shape.slots.length === 0) return null;
  // Only a card is a subject here; a colour subject (a convoke tap) stays a pairing.
  const only = shape.slots.length === 1 ? shape.slots[0]! : null;
  const about = only?.role.role === 'choice' && only.max === 1 && only.subject != null && request.candidates[only.subject]?.candidate === 'object' ? only.subject : null;
  if (about == null && shape.slots.some((slot) => slot.subject != null)) return null;
  const targets = shape.slots.filter((slot) => slot.role.role === 'target').length;
  const drafted = shape.slots.flatMap((slot, i) => slot.allowed.map((index) => {
    const c = request.candidates[index];
    const option = candidateOption(request, labels, context, index);
    // Several target slots: each names its spec (CR 601.2c), "Creature you control".
    const verb = ordered ? 'Order' : slot.role.role === 'target' && targets > 1 ? targetName(request, slot.role.spec) : c ? verbFor(c, slot.role.role === 'target', context?.candidates?.[index]?.text) : 'Choose';
    const backed = option.oracle !== undefined;
    // An ability names what it does: core's line for it, such as "{T}: Draw a card."
    // Not a mana source: core offers one candidate per object and describes
    // only its first ability, or its whole text when granted (decision_context.rs).
    const ability = c?.candidate === 'action' && c.action.action === 'activate_ability';
    return { index, slot: i, verb, label: option.label, ability,
      handle: candidateHandle(c, context, index), source: context?.candidates?.[index]?.source?.text ?? null,
      sourceName: backed && option.detail ? option.detail : null, object: option.object ?? null, oracle: option.oracle ?? null,
      ...(option.color ? { color: option.color } : {}) };
  }));
  // The same candidate in two slots is one choice; only different candidates collide.
  const clash = (list: readonly { index: number; handle: string | null; label: string }[]) => {
    const seen = new Map<string, number>();
    return new Set(list.filter((o) => {
      const key = JSON.stringify([o.handle, o.label]);
      const first = seen.get(key);
      if (first === undefined) { seen.set(key, o.index); return false; }
      return first !== o.index;
    }).map((o) => JSON.stringify([o.handle, o.label])));
  };
  const first = clash(drafted);
  const options: TableOption[] = drafted.map(({ source, ability, ...o }) =>
    (ability || first.has(JSON.stringify([o.handle, o.label]))) && source ? { ...o, label: `${o.label}: ${source}` } : o);
  if (clash(options).size) return null;
  const pass = options.find((option) => request.candidates[option.index]?.candidate === 'action'
    && (request.candidates[option.index] as Extract<Candidate, { candidate: 'action' }>).action.action === 'pass');
  const subject = about == null ? null
    : { label: candidateOption(request, labels, context, about).label, handle: candidateHandle(request.candidates[about], context, about) };
  return { options, subject, single: !ordered && only !== null && only.min === 1 && only.max === 1, ordered, pass: pass?.index ?? null };
}

/** The pass a priority decision offers, read from the decision itself: a
 * single one-of-one choice slot holding a `pass` action. Independent of
 * whether the table can show the rest of the decision. */
export function offeredPass(request: Decision): number | null {
  const { shape } = request;
  if (request.reason.reason !== 'priority' || shape.shape !== 'pick' || shape.slots.length !== 1) return null;
  const slot = shape.slots[0]!;
  if (slot.subject != null || slot.role.role !== 'choice' || slot.min !== 1 || slot.max !== 1) return null;
  return slot.allowed.find((index) => {
    const c = request.candidates[index];
    return c?.candidate === 'action' && c.action.action === 'pass';
  }) ?? null;
}

/** The pick with each option's handle mapped to the card the table shows
 * for it: a spell's object handle to its stack entry's card. */
export function onTableHandles(pick: TablePick, aliases: ReadonlyMap<string, string>): TablePick {
  const at = (handle: string | null) => handle && aliases.has(handle) ? aliases.get(handle)! : handle;
  return { ...pick, options: pick.options.map((o) => ({ ...o, handle: at(o.handle) })), subject: pick.subject && { ...pick.subject, handle: at(pick.subject.handle) } };
}

/** An option's text in the row above the hand and in a card's hover list:
 * a source-backed candidate names its source card. */
export function optionText(option: Pick<TableOption, 'label' | 'sourceName'>): string {
  return option.sourceName ? `${option.label} — ${option.sourceName}` : option.label;
}

/** One action a card offers, as its hover list shows it. */
export interface CardOffer {
  readonly label: string;
  /** Activating a mana ability: listed last, quieter. */
  readonly mana: boolean;
}

/** What a card's options say before it is clicked. `quiet` when, while
 * holding priority, every option on it activates a mana ability: core
 * offers those as their own `activate_mana` action (CR 605.1a, 605.3a),
 * apart from `activate_ability`, so a land that only taps for mana does
 * not glow, while one with any other action does. A click still activates
 * it. `offers` lists each distinct action candidate (a cast, a play, an
 * ability), mana abilities last; a target or other choice lists none. */
export function cardOffers(request: Decision, options: readonly TableOption[]): { quiet: boolean; offers: CardOffer[] } {
  const action = (option: TableOption) => {
    const c = request.candidates[option.index];
    return c?.candidate === 'action' ? c.action.action : null;
  };
  const seen = new Set<number>();
  const offers = options.flatMap((option) => {
    const kind = action(option);
    if (kind === null || seen.has(option.index)) return [];
    seen.add(option.index);
    return [{ label: optionText(option), mana: kind === 'activate_mana' }];
  });
  return { quiet: request.reason.reason === 'priority' && options.length > 0 && options.every((option) => action(option) === 'activate_mana'),
    offers: [...offers.filter((offer) => !offer.mana), ...offers.filter((offer) => offer.mana)] };
}

/** The options that play or cast a card from hand, one per candidate:
 * a hand card dragged to the battlefield takes the only one, or opens the
 * card's menu when core offers several (or none). */
export function playOffers(request: Decision, options: readonly TableOption[]): TableOption[] {
  const plays = new Set(['play_land', 'play_land_back_face', 'cast', 'cast_back_face', 'cast_granted', 'cast_face_down']);
  return [...new Map(options.flatMap((option) => {
    const c = request.candidates[option.index];
    return c?.candidate === 'action' && plays.has(c.action.action) ? [[option.index, option] as const] : [];
  })).values()];
}

/** Picks drafted on the table, one list per slot. */
export type TableDraft = readonly (readonly number[])[];

export function emptyTableDraft(request: Decision): TableDraft {
  return tableShape(request)?.slots.map(() => []) ?? [];
}

/** One list per slot, whatever was passed in. */
function lists(shape: PickShape, draft: TableDraft): (readonly number[])[] {
  return shape.slots.map((_, i) => draft[i] ?? []);
}

/** Whether adding the option keeps within its slot's room and repeat policy
 * and core's joint rules. A minimum (`picked_at_least`, slot, total or filled
 * min) never blocks adding; confirming checks it. */
export function admitsTablePick(request: Decision, draft: TableDraft, option: Pick<TableOption, 'index' | 'slot'>): boolean {
  const shape = tableShape(request);
  if (!shape) return false;
  const slot = shape.slots[option.slot];
  const all = lists(shape, draft);
  const at = all[option.slot] ?? [];
  if (!slot || !slot.allowed.includes(option.index) || at.length >= slot.max) return false;
  if (!slot.repeat && at.includes(option.index)) return false;
  const flat = all.flat();
  return shape.rules.every((rule) => {
    if (rule.rule === 'distinct') return !rule.slots.includes(option.slot) || !rule.slots.some((i) => all[i]?.includes(option.index));
    if (rule.rule === 'picked_at_most') return !rule.candidates.includes(option.index) || flat.filter((i) => i === option.index).length < rule.count;
    if (rule.rule === 'total') return flat.length < rule.max;
    if (rule.rule === 'filled') {
      // A slot listed n times counts n times once it holds a pick.
      const filled = rule.slots.filter((i) => (all[i]?.length ?? 0) > 0).length;
      return at.length > 0 || filled + rule.slots.filter((i) => i === option.slot).length <= rule.max;
    }
    return true;
  });
}

/** The order slots fill in: those still short of their minimum first, then
 * those with room left, each in slot order. The prompt's "next" slot and a
 * click's placement both follow it, so they never disagree. */
export function tableSlotOrder(request: Decision, draft: TableDraft): number[] {
  const shape = tableShape(request);
  if (!shape) return [];
  const all = lists(shape, draft);
  const count = (i: number) => all[i]?.length ?? 0;
  const slots = shape.slots.map((slot, i) => ({ slot, i }));
  return [...slots.filter(({ slot, i }) => count(i) < slot.min), ...slots.filter(({ slot, i }) => count(i) >= slot.min && count(i) < slot.max)].map(({ i }) => i);
}

/** A click on a card, seat or prompt button offering `options`: the option
 * in the earliest slot of `tableSlotOrder` that can take another pick does,
 * so a candidate core lets repeat fills the next open slot. Otherwise a held
 * one gives up its latest pick. Null when neither applies. */
export function chooseTablePick(request: Decision, draft: TableDraft, options: readonly Pick<TableOption, 'index' | 'slot'>[]): TableDraft | null {
  const shape = tableShape(request);
  if (!shape) return null;
  const all = lists(shape, draft);
  const order = tableSlotOrder(request, all);
  const add = order.flatMap((slot) => options.filter((option) => option.slot === slot)).find((option) => admitsTablePick(request, all, option));
  if (add) return all.map((picks, i) => i === add.slot ? [...picks, add.index] : picks);
  const held = [...options].reverse().find((option) => all[option.slot]?.includes(option.index));
  if (!held) return null;
  return removeTablePick(all, held.slot, all[held.slot]!.lastIndexOf(held.index));
}

/** Drops the pick at `position` in `slot`: the prompt bar's remove chip. */
export function removeTablePick(draft: TableDraft, slot: number, position: number): TableDraft {
  return draft.map((picks, i) => i === slot ? picks.filter((_, at) => at !== position) : picks);
}

/** Each drafted pick, for its remove chip. */
export function draftedTablePicks(pick: TablePick, draft: TableDraft): { slot: number; position: number; option: TableOption }[] {
  return draft.flatMap((picks, slot) => picks.flatMap((index, position) => {
    const option = pick.options.find((o) => o.slot === slot && o.index === index);
    return option ? [{ slot, position, option }] : [];
  }));
}

/** Choices the prompt bar offers as buttons: every candidate that names
 * nothing a click on the visible table reaches, such as a player choice or a
 * card in a graveyard, so every candidate core offers stays reachable. */
export function promptTableOptions(pick: TablePick, reachable: (handle: string) => boolean): TableOption[] {
  return pick.options.filter((option) => option.handle === null || !reachable(option.handle));
}

export function tableDraftError(request: Decision, draft: TableDraft): string | null {
  const shape = tableShape(request);
  return shape ? pickError(shape, draft) : 'This choice uses the form.';
}

/** A target slot's name: what its spec takes ("Creature you control"),
 * numbered when two specs read alike, else "Target N". */
function targetName(request: Decision, spec: number): string {
  const words = targetSpecName(request, spec);
  if (!words || request.reason.reason !== 'targets') return `Target ${spec + 1}`;
  const alike = request.reason.specs.filter((s) => targetSpecName(request, s.slot) === words);
  return alike.length > 1 ? `${words} ${alike.findIndex((s) => s.slot === spec) + 1}` : words;
}

/** A target pick's per-slot prompt: what to choose next, what each slot
 * holds, how many slots hold a target (`progress`, as "1 of 2") and each
 * target slot's name by slot index. */
export function targetPrompt(request: Decision, pick: TablePick, draft: TableDraft): {
  next: string | null; slots: string[]; progress: string; total: number; names: Record<number, string>;
} | null {
  const shape = tableShape(request);
  if (!shape) return null;
  const slots = shape.slots.flatMap((slot, i) => slot.role.role === 'target' ? [{ slot, i, spec: slot.role.spec }] : []);
  if (!slots.length) return null;
  const many = slots.length > 1;
  const name = (spec: number) => many ? targetName(request, spec) : 'Target';
  const count = (min: number, max: number) => min === max ? `${min}` : min === 0 ? `up to ${max}` : `${min} to ${max}`;
  const held = slots.map(({ slot, i, spec }) => {
    const picks = (draft[i] ?? []).map((index) => pick.options.find((o) => o.slot === i && o.index === index)?.label ?? 'Chosen');
    return { slot, i, spec, picks };
  });
  // The same order a click fills in.
  const nextSlot = tableSlotOrder(request, draft).find((i) => shape.slots[i]?.role.role === 'target');
  const open = held.find((h) => h.i === nextSlot);
  const position = open ? held.indexOf(open) + 1 : 0;
  const named = open && targetSpecName(request, open.spec) !== null;
  const next = open ? `${!many ? 'Choose a target' : named ? `Target ${position} of ${slots.length}, ${name(open.spec).toLowerCase()}` : `Choose ${name(open.spec).toLowerCase()} of ${slots.length}`}: ${count(open.slot.min, open.slot.max)}.` : null;
  return { next, slots: held.map(({ spec, picks }) => `${name(spec)}: ${picks.length ? picks.join(', ') : 'none yet'}`),
    progress: `${held.filter((h) => h.picks.length).length} of ${slots.length}`, total: slots.length,
    names: Object.fromEntries(held.map(({ i, spec }) => [i, name(spec)])) };
}
