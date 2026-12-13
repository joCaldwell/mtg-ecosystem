import type { DecisionContext, Decision, Answer } from '@multiverse/game-server-sdk';
import { parseQuantity } from './quantity.ts';
import { COLOR_NAMES, counterName, decisionTitle } from './titles.ts';
export type { DecisionContext } from '@multiverse/game-server-sdk';

export type DecisionRequest = Decision;
export interface DecisionCompletion {
  readonly binding: DecisionBinding;
  readonly response: Answer;
}

/** Local identity, not authorization or a wire DTO. The app must retain the
 * original session CommandContext with this binding; never attach a fresh one
 * to an old completion. Incarnation is the controller's generation. */
export interface DecisionBinding {
  readonly origin: string;
  readonly match: string;
  readonly seat: Decision['player'];
  readonly incarnation: number;
  readonly revision: string;
  readonly token: Decision['token'];
}
export function bindingKey(binding: DecisionBinding): string {
  return JSON.stringify([
    binding.origin,
    binding.match,
    binding.seat,
    binding.incarnation,
    binding.revision,
    binding.token,
  ]);
}
export interface Option {
  readonly id: string;
  readonly label: string;
  readonly detail: string;
  /** The handle of the table object this option names, for its image. */
  readonly object?: string;
  /** The printed card behind a source-backed option, for its image when the
   * viewer is permitted the card but not an object handle. */
  readonly oracle?: string;
  /** A colour candidate's colour, for its mana symbol. */
  readonly color?: keyof typeof COLOR_NAMES;
  /** A hybrid payment's mana symbol (`G`, `2`, or `P` for 2 life). */
  readonly symbol?: string;
}
export interface ChoiceRow extends Option {
  readonly options: readonly Option[];
}
export interface QuantityField extends Option {
  readonly maximum?: string;
  /** Index into the control's `groups`, when its amounts sum per group. */
  readonly group?: number;
}
/** One source's share of a grouped split: its fields sum to `total`. */
export interface QuantityGroup extends Option {
  readonly total: string;
}
interface Base {
  readonly shape: Decision['shape'];
  readonly title: string;
  readonly description: string;
}
/** Presentation models only. No alternative gameplay request/response types. */
export type LocalControl = Base &
  (
    | { readonly kind: 'choice'; readonly options: readonly Option[] }
    | {
        readonly kind: 'selection';
        readonly options: readonly Option[];
        readonly minimum: number;
        readonly maximum: number;
        readonly ordered: boolean;
      }
    | {
        readonly kind: 'quantity';
        readonly maxDigits: number;
        /** What the number is for: the decision's source, where the viewer is permitted it. */
        readonly subject?: Option;
      }
    | {
        readonly kind: 'counts';
        readonly slots: readonly {
          readonly label: string;
          readonly options: readonly Option[];
          readonly minimum: number;
          readonly maximum: number;
          readonly repeat: boolean;
        }[];
      }
    | { readonly kind: 'mapping'; readonly rows: readonly ChoiceRow[] }
    | {
        readonly kind: 'quantities';
        readonly fields: readonly QuantityField[];
        readonly maxDigits: number;
        readonly total?: string;
        readonly groups?: readonly QuantityGroup[];
        /** A legal starting draft, where one is known. */
        readonly preset?: readonly (readonly [string, string])[];
      }
  );
export type DecisionSurface =
  | { readonly status: 'supported'; readonly control: LocalControl }
  | { readonly status: 'context-missing' | 'unsupported'; readonly title: string; readonly reason: string };
export interface LocalDraft {
  readonly selected: readonly string[];
  readonly quantity: string;
  readonly values?: readonly (readonly [string, string])[];
}
/** A player's handle on the table: their seat, as PlaySeat.id. Presentation
 * keeps a copy (presentation/live-play.ts); a test pins them equal. */
export function seatHandle(player: number): string {
  return `seat:${player}`;
}
export const emptyDraft: LocalDraft = Object.freeze({ selected: Object.freeze([]), quantity: '' });
/** Labels must come only from the same permitted observation and producer
 * presentation mapping. Missing metadata preserves the exact handle. */
export interface ObjectLabel {
  readonly handle: string;
  readonly name: string | null;
  /** The face this viewer may look at when casting or playing from face-down exile (CR 406.3). */
  readonly castName?: string;
  readonly oracle_id?: never;
}
/** A printed card's name from producer metadata, for a decision source the
 * viewer is permitted by `oracle_id` without an object handle. */
export interface PrintedLabel {
  readonly oracle_id: string;
  readonly name: string;
  readonly handle?: never;
}
export type Label = ObjectLabel | PrintedLabel;
type DecisionSource = NonNullable<DecisionContext['source']>;
/** The source card's permitted name: its object on the table, else its
 * printed card. */
export function sourceName(labels: readonly Label[], source: DecisionSource): string | null {
  const shown = source.object ? labels.find((l) => l.handle === source.object)?.name : null;
  return shown || (labels.find((l) => l.oracle_id === source.oracle_id)?.name ?? null);
}
type CandidateLabel = NonNullable<DecisionContext['candidates']>[number];
type EventRead = NonNullable<CandidateLabel['event_reads']>[number];
type ObjectRole = Extract<EventRead, { kind: 'object' }>['role'];
/** CR 603.2: the event an object read names, as "saw X <verb>". */
const SAW: Partial<Record<ObjectRole, (name: string) => string>> = {
  entered: (n) => `saw ${n} enter`,
  died: (n) => `saw ${n} die`,
  dealt_damage: (n) => `saw ${n} deal damage`,
  damaged: (n) => `saw damage to ${n}`,
  cast_spell: (n) => `saw ${n} cast`,
  attacked: (n) => `saw ${n} attack`,
  sacrificed: (n) => `saw ${n} sacrificed`,
  left_battlefield: (n) => `saw ${n} leave the battlefield`,
  mana_producer: (n) => `saw ${n} tapped for mana`,
};
/** What a pending trigger saw, from the event objects core permits its
 * chooser (CR 603.3b): "saw Forest enter". Player and amount reads are not
 * said; an object the table cannot name is "a card". */
export function triggerSaw(label: CandidateLabel | undefined, nameOf: (handle: string) => string | null): string | null {
  const said = (label?.event_reads ?? []).flatMap((read) => {
    if (read.kind === 'object') {
      const name = nameOf(read.object) ?? 'a card';
      return [SAW[read.role]?.(name) ?? `saw ${name}`];
    }
    if (read.kind === 'stack') { const name = nameOf(read.stack); return name ? [`saw ${name}`] : []; }
    return [];
  });
  return said.length ? [...new Set(said)].join(', ') : null;
}
type Candidate = Decision['candidates'][number];
const flagLabels = {
  keep: 'Keep hand',
  mulligan: 'Take mulligan',
  accept: 'Accept',
  decline: 'Decline',
  command_zone: 'Command zone',
  destination: 'Destination',
} as const satisfies Record<Extract<Candidate, { candidate: 'flag' }>['flag'], string>;
const HYBRID_NAMES = { ...COLOR_NAMES, pay_two_generic: 'Two generic', pay_two_life: 'Two life' } as const satisfies Record<Extract<Candidate, { candidate: 'hybrid_payment' }>['payment'], string>;
/** Label used only when core supplies no context text. Exhaustive so a new
 * wire candidate fails typechecking instead of rendering a guessed label. */
function candidateFallback(c: Candidate): string {
  switch (c.candidate) {
    case 'action':
      return c.action.action.replaceAll('_', ' ');
    case 'player':
      return `Seat ${c.player + 1}`;
    case 'flag':
      return flagLabels[c.flag];
    case 'color':
      return COLOR_NAMES[c.color];
    case 'counter_kind': return counterName(c.counter);
    case 'creature_type':
    case 'card_type':
      return c.kind;
    case 'instruction':
      return `Option ${c.index + 1}`;
    case 'mana_bundle':
      return c.symbols.join(' ');
    // Core renders one label per selected mode bit (CR 700.2).
    case 'modes':
      return c.labels.length ? c.labels.join(' + ') : 'Modes';
    case 'cost_term':
      return `Order ${c.order.map((index) => index + 1).join(' → ')}`;
    case 'stack':
      return 'Stack item';
    case 'replacement':
      if (c.choice.kind === 'move') {
        const destination = c.choice.destination.zone;
        return c.choice.grants_play ? `Move to ${destination} with play permission` : `Move to ${destination}`;
      }
      return 'Replacement';
    case 'object':
    case 'trigger':
    case 'mana_ability':
    case 'additional_cost':
    case 'hybrid_payment':
      return c.candidate.replaceAll('_', ' ');
    default:
      return unreachable(c);
  }
}
function unreachable(value: never): never {
  throw new Error(`Unhandled wire variant ${JSON.stringify(value)}`);
}
/** The table object a candidate names, if any: the object itself, a
 * replacement's source object, or the card or permanent an action uses. */
export function candidateObject(c: Candidate | undefined): string | null {
  if (!c) return null;
  if (c.candidate === 'object') return c.object;
  if (c.candidate === 'replacement' && c.choice.kind === 'source') return c.choice.object;
  if (c.candidate === 'action' && 'object' in c.action) return c.action.object;
  if (c.candidate === 'action' && 'card' in c.action) return c.action.card;
  return null;
}
/** One candidate's display: names come from the same permitted observation.
 * Core's candidate text never carries a handle (SDK-1), so it is shown as
 * given. A candidate with a permitted source (a trigger, replacement,
 * additional cost or mana ability) shows that source card's name and image
 * beside its text; `object` is the handle of the table object it names. */
export function candidateOption(
  request: Decision,
  labels: readonly Label[],
  context: DecisionContext | null | undefined,
  index: number,
): Option {
  const c = request.candidates[index];
  const label = context?.candidates?.[index];
  const nameOf = (handle: string) => labels.find((l) => l.handle === handle)?.name ?? null;
  const id = String(index);
  if (c?.candidate === 'stack')
    return { id, label: nameOf(c.stack) || label?.text || candidateFallback(c), detail: label?.source?.text ?? '', object: c.stack };
  if (c?.candidate === 'object')
    return { id, label: nameOf(c.object) || label?.text || 'Unidentified object', detail: c.object, object: c.object };
  // Core words colours as letters and players by number; the table names
  // a colour and a seat as its chip does.
  if (c?.candidate === 'color') return { id, label: COLOR_NAMES[c.color], detail: '', color: c.color };
  // CR 107.4e–f: one half of a hybrid or Phyrexian symbol, drawn as its symbol.
  if (c?.candidate === 'hybrid_payment') return { id, label: label?.text || HYBRID_NAMES[c.payment], detail: '',
    symbol: c.payment === 'pay_two_life' ? 'P' : c.payment === 'pay_two_generic' ? '2' : c.payment };
  if (c?.candidate === 'player') return { id, label: nameOf(seatHandle(c.player)) || label?.text || candidateFallback(c), detail: '' };
  const identity = candidateObject(c);
  const source = label?.source;
  if (c && c.candidate !== 'action' && source) {
    const object = source.object ?? identity;
    // A granted trigger names the object it is on, beside its source.
    const named = sourceName(labels, source);
    const bearer = label.trigger_source ? nameOf(label.trigger_source.object) : null;
    const from = [named, bearer && bearer !== named ? `on ${bearer}` : null, triggerSaw(label, nameOf)].filter(Boolean).join(' ');
    return { id, label: label.text || candidateFallback(c), detail: from,
      ...(object ? { object } : {}), oracle: source.oracle_id };
  }
  const object = identity ? labels.find((l): l is ObjectLabel => l.handle === identity) : undefined;
  // Only a cast or play button names a hidden face. A target or event still
  // names the object as the table shows it.
  const name = c?.candidate === 'action' && PLAYS_HIDDEN.has(c.action.action) && object?.castName
    ? object.castName : object?.name;
  const isBackFaceAction =
    c?.candidate === 'action' &&
    (c.action.action === 'cast_back_face' || c.action.action === 'play_land_back_face');
  return {
    id,
    label: [label?.text || (c ? candidateFallback(c) : 'Option'), isBackFaceAction && label?.text ? null : name && `(${name})`]
      .filter(Boolean)
      .join(' '),
    detail: source?.text ?? identity ?? '',
    ...(identity ? { object: identity } : {}),
  };
}
/** Actions that put a card the viewer may look at into play, so name it. */
const PLAYS_HIDDEN = new Set(['cast', 'cast_granted', 'play_land', 'play_land_back_face']);
/** Spend field ids for restricted pool buckets, by index; colour ids are single letters. */
const RESTRICTED = 'restricted:';
/** CR 106.6: what a restricted unit may pay for, in short. */
const PURCHASE = { spell: 'spells', activation: 'abilities', resolution: 'costs while resolving', cost_contains_x: 'costs that contain {X}' } as const;
export function decisionSurface(
  request: Decision,
  labels: readonly Label[],
  context?: DecisionContext | null,
): DecisionSurface {
  const { shape } = request;
  const base = {
    shape,
    title: decisionTitle(request),
    description: context?.instruction?.text ?? context?.source?.text ?? '',
  };
  const supported = (control: LocalControl): DecisionSurface => ({ status: 'supported', control });
  const option = (index: number): Option => candidateOption(request, labels, context, index);
  switch (shape.shape) {
    case 'pick': {
      const slot = shape.slots[0];
      if (shape.slots.some((s) => s.repeat || ((shape.slots.length > 1 || s.subject != null) && s.max > 1))) {
        return supported({
          ...base,
          kind: 'counts',
          slots: shape.slots.map((s, i) => ({
            label: s.subject == null ? `Choice ${i + 1}` : option(s.subject).label,
            minimum: s.min,
            maximum: s.max,
            repeat: s.repeat,
            options: s.allowed.map(option),
          })),
        });
      }
      if (shape.slots.length === 1 && slot && slot.subject == null) {
        const options = slot.allowed.map(option);
        return slot.min === 1 && slot.max === 1
          ? supported({ ...base, kind: 'choice', options })
          : supported({ ...base, kind: 'selection', minimum: slot.min, maximum: slot.max, ordered: false, options });
      }
      return supported({
        ...base,
        kind: 'mapping',
        rows: shape.slots.map((slot, i) => {
          const subject = slot.subject == null ? { label: `Choice ${i + 1}`, detail: '' } : option(slot.subject);
          return {
            ...subject,
            id: String(i),
            options: [
              ...(slot.min === 0 ? [{ id: 'unused', label: 'None', detail: '' }] : []),
              ...slot.allowed.map(option),
            ],
          };
        }),
      });
    }
    case 'order':
      return supported({
        ...base,
        kind: 'selection',
        ordered: true,
        options: shape.items.map(option),
        minimum: shape.min,
        maximum: shape.max,
      });
    case 'number': {
      const source = context?.source;
      const name = source ? sourceName(labels, source) : null;
      const subject: Option | null = source
        ? { id: 'source', label: name || source.text, detail: name ? source.text : '', ...(source.object ? { object: source.object } : {}), oracle: source.oracle_id }
        : null;
      return supported({ ...base, kind: 'quantity', maxDigits: 65536, ...(subject ? { subject } : {}) });
    }
    case 'distribute':
      return supported({
        ...base,
        kind: 'quantities',
        maxDigits: 65536,
        total: shape.total,
        preset: shape.default_amounts.map((amount, i) => [String(i), amount]),
        fields: shape.buckets.map((b, i) => ({ ...option(b.candidate), id: String(i), maximum: b.max })),
      });
    case 'combat_distribute': {
      let bucket = 0;
      return supported({
        ...base,
        kind: 'quantities',
        maxDigits: 65536,
        groups: shape.groups.map((g, i) => ({ ...option(g.source), id: `group:${i}`, total: g.total })),
        fields: shape.groups.flatMap((g, group) => g.recipients.map((r) => ({ ...option(r), id: String(bucket++), group }))),
        preset: shape.default_amounts.map((amount, i) => [String(i), amount]),
      });
    }
    case 'pay':
      if (shape.step.step === 'produce')
        return supported({
          ...base,
          kind: 'choice',
          options: [
            ...shape.step.sources.map((source) => option(source.candidate)),
            { id: 'finish-undo', label: 'Finish', detail: 'Undo the mana if the payment fails' },
            { id: 'finish', label: 'Finish, keep mana', detail: 'Keep the mana if the payment fails' },
          ],
        });
      return supported({
        ...base,
        kind: 'quantities',
        maxDigits: 65536,
        fields: [
          ...Object.entries(shape.pool.unrestricted).map(([color, maximum]) => ({
            id: color,
            label: color,
            detail: `Available ${maximum}`,
            maximum,
          })),
          // CR 106.6: each restricted bucket core says this payment may use.
          ...(shape.pool.restricted ?? []).map((unit, i, all) => ({
            id: `${RESTRICTED}${i}`,
            // Same-colour buckets are numbered in the pool's canonical order.
            label: `${unit.color} (restricted${all.filter((u) => u.color === unit.color).length > 1 ? ` ${all.slice(0, i + 1).filter((u) => u.color === unit.color).length}` : ''})`,
            detail: `Available ${unit.amount}; for ${[...new Set(unit.restriction.permit.map((p) => PURCHASE[p.purchase]))].join(' or ')}`,
            maximum: unit.amount,
          })),
        ],
        total: String(BigInt(shape.cost.generic) + BigInt(shape.cost.colored.length)),
      });
  }
}
/** New candidate incarnations never inherit selection by label. */
export function reconcileDraft(draft: LocalDraft, control: LocalControl): LocalDraft {
  if (control.kind === 'counts') return emptyDraft;
  if (control.kind === 'mapping' || control.kind === 'quantities') {
    const fields = control.kind === 'mapping' ? control.rows : control.fields;
    return {
      ...emptyDraft,
      values: (draft.values ?? []).filter(([id, value]) =>
        fields.some(
          (field) =>
            field.id === id &&
            (control.kind !== 'mapping' ||
              control.rows.find((row) => row.id === id)?.options.some((option) => option.id === value)),
        ),
      ),
    };
  }
  const selected =
    control.kind === 'quantity'
      ? []
      : draft.selected.filter((id) => control.options.some((option) => option.id === id));
  return { selected: [...new Set(selected)], quantity: draft.quantity };
}
function fieldError(control: LocalControl, draft: LocalDraft): string | null {
  if (control.kind === 'counts') {
    const fields = new Set<string>();
    for (const [i, slot] of control.slots.entries()) {
      let total = 0n;
      for (const option of slot.options) {
        const id = `${i}/${option.id}`;
        fields.add(id);
        const count = parseQuantity(draftValue(draft, id) || '0', 10);
        if (count === null || count > BigInt(slot.repeat ? slot.maximum : 1))
          return 'Enter a valid count for each candidate.';
        total += count;
      }
      if (total < BigInt(slot.minimum) || total > BigInt(slot.maximum))
        return `Choose ${slot.minimum}–${slot.maximum} item(s) for ${slot.label}.`;
      // A single serialized index takes at least one byte in the hosted command.
      if (total > 65536n) return 'Selection exceeds the command size limit.';
    }
    const entries = draft.values ?? [];
    if (new Set(entries.map(([id]) => id)).size !== entries.length || entries.some(([id]) => !fields.has(id)))
      return 'Selection is no longer in the supplied candidates.';
    return null;
  }
  if (control.kind === 'quantity')
    return parseQuantity(draft.quantity, control.maxDigits) === null
      ? `Enter a canonical nonnegative integer, at most ${control.maxDigits} digits.`
      : null;
  if (control.kind === 'mapping' || control.kind === 'quantities') {
    const fields = control.kind === 'mapping' ? control.rows : control.fields;
    const values = draft.values ?? [];
    if (new Set(fields.map((field) => field.id)).size !== fields.length) return 'Candidate identity is ambiguous.';
    if (
      new Set(values.map(([id]) => id)).size !== values.length ||
      values.some(([id]) => !fields.some((field) => field.id === id))
    )
      return 'Selection is no longer in the supplied candidates.';
    if (control.kind === 'mapping') {
      for (const row of control.rows) {
        if (new Set(row.options.map((option) => option.id)).size !== row.options.length)
          return 'Candidate identity is ambiguous.';
        if (!row.options.some((option) => option.id === draftValue(draft, row.id)))
          return 'Choose an option for each item, including any explicit decision to leave it unused.';
      }
    } else {
      let total = 0n;
      for (const field of control.fields) {
        const value = parseQuantity(draftValue(draft, field.id), control.maxDigits);
        if (value === null)
          return `Enter a canonical nonnegative integer for each item, at most ${control.maxDigits} digits.`;
        if (field.maximum !== undefined && value > BigInt(field.maximum))
          return 'An amount exceeds the supplied available quantity.';
        total += value;
      }
      if (control.total !== undefined && total !== BigInt(control.total))
        return `Assign exactly the supplied total of ${control.total}.`;
      for (const [i, group] of (control.groups ?? []).entries()) {
        const sum = control.fields.filter((field) => field.group === i)
          .reduce((n, field) => n + BigInt(draftValue(draft, field.id)), 0n);
        if (sum !== BigInt(group.total)) return `Assign exactly ${group.total} damage from ${group.label}.`;
      }
    }
    return null;
  }
  if (new Set(control.options.map((option) => option.id)).size !== control.options.length)
    return 'Candidate identity is ambiguous.';
  if (
    new Set(draft.selected).size !== draft.selected.length ||
    draft.selected.some((id) => !control.options.some((option) => option.id === id))
  )
    return 'Selection is no longer in the supplied candidates.';
  const minimum = control.kind === 'choice' ? 1 : control.minimum;
  const maximum = control.kind === 'choice' ? 1 : control.maximum;
  if (!Number.isSafeInteger(minimum) || !Number.isSafeInteger(maximum) || minimum < 0 || maximum < minimum)
    return 'Supplied count is unavailable.';
  return draft.selected.length < minimum || draft.selected.length > maximum
    ? `Choose ${minimum === maximum ? minimum : `${minimum}–${maximum}`} item(s).`
    : null;
}
export function toggleDraft(control: LocalControl, draft: LocalDraft, id: string): LocalDraft {
  if (
    control.kind === 'counts' ||
    control.kind === 'quantity' ||
    control.kind === 'mapping' ||
    control.kind === 'quantities' ||
    !control.options.some((option) => option.id === id)
  )
    return draft;
  if (control.kind === 'choice') return { ...draft, selected: [id] };
  if (draft.selected.includes(id)) return { ...draft, selected: draft.selected.filter((value) => value !== id) };
  return draft.selected.length < control.maximum ? { ...draft, selected: [...draft.selected, id] } : draft;
}
/** A control's starting draft: its preset, else empty. */
export function initialDraft(control: LocalControl): LocalDraft {
  return control.kind === 'quantities' && control.preset ? { ...emptyDraft, values: control.preset } : emptyDraft;
}
export function draftValue(draft: LocalDraft, id: string): string {
  return draft.values?.find(([key]) => key === id)?.[1] ?? '';
}
export function setDraftValue(draft: LocalDraft, id: string, value: string): LocalDraft {
  return { ...draft, values: [...(draft.values ?? []).filter(([key]) => key !== id), [id, value]] };
}
export function reorderDraft(draft: LocalDraft, id: string, offset: -1 | 1): LocalDraft {
  const from = draft.selected.indexOf(id),
    to = from + offset;
  if (from < 0 || to < 0 || to >= draft.selected.length) return draft;
  const selected = [...draft.selected];
  selected.splice(from, 1);
  selected.splice(to, 0, id);
  return { ...draft, selected };
}

/** Returns only generated responses for explicitly implemented request branches.
 * No default values, guesses, implicit pass, or side effects. */
function answerFor(control: LocalControl, draft: LocalDraft): Answer | null {
  const { shape } = control;
  switch (shape.shape) {
    case 'pick':
      return {
        answer: 'pick',
        picks:
          control.kind === 'counts'
            ? control.slots.map((slot, i) =>
                slot.options.flatMap((option) => {
                  const count = Number(draftValue(draft, `${i}/${option.id}`) || '0');
                  return Array<number>(count).fill(Number(option.id));
                }),
              )
            : control.kind === 'mapping'
              ? control.rows.map((row) => {
                  const id = draftValue(draft, row.id);
                  return id === 'unused' ? [] : [Number(id)];
                })
              : [draft.selected.map(Number)],
      };
    case 'number':
      return { answer: 'number', value: draft.quantity };
    case 'order':
      return { answer: 'order', order: draft.selected.map(Number) };
    case 'distribute':
      return { answer: 'distribute', amounts: shape.buckets.map((_, i) => draftValue(draft, String(i))) };
    case 'combat_distribute':
      return control.kind === 'quantities'
        ? { answer: 'distribute', amounts: control.fields.map((field) => draftValue(draft, field.id)) }
        : null;
    case 'pay': {
      if (shape.step.step === 'spend') {
        const spent = (draft.values ?? []).filter(([, v]) => v !== '0');
        const unrestricted = Object.fromEntries(spent.filter(([id]) => !id.startsWith(RESTRICTED)));
        // Buckets stay in core's canonical pool order, zero amounts left out.
        const restricted = (shape.pool.restricted ?? []).flatMap((unit, i) => {
          const amount = spent.find(([id]) => id === `${RESTRICTED}${i}`)?.[1];
          return amount ? [{ ...unit, amount }] : [];
        });
        return { answer: 'pay',
          pay: restricted.length ? { step: 'spend_restricted', unrestricted, restricted } : { step: 'spend', unrestricted } };
      }
      const id = draft.selected[0]!;
      return {
        answer: 'pay',
        pay:
          id === 'finish' || id === 'finish-undo'
            ? { step: 'finish', undo_on_failure: id === 'finish-undo' }
            : { step: 'activate', source: Number(id) },
      };
    }
  }
}
/** Whether picks fit the supplied slots and joint rules: shape only, never
 * legality, which core decides. */
export function pickError(shape: Extract<Decision['shape'], { shape: 'pick' }>, picks: readonly (readonly number[])[]): string | null {
  if (picks.length !== shape.slots.length) return 'Selection is outside the supplied slot.';
  for (const [i, slot] of shape.slots.entries()) {
    const picked = picks[i]!;
    if (
      picked.length < slot.min ||
      picked.length > slot.max ||
      picked.some((c) => !slot.allowed.includes(c)) ||
      (!slot.repeat && new Set(picked).size !== picked.length)
    )
      return 'Selection is outside the supplied slot.';
  }
  for (const rule of shape.rules) {
    if (rule.rule === 'distinct') {
      const indices = rule.slots.flatMap((i) => picks[i] ?? []);
      if (new Set(indices).size !== indices.length) return 'Choose distinct candidates for these slots.';
    } else if (rule.rule === 'picked_at_least') {
      const indices = picks.flat();
      if (
        rule.candidates.some((c) => {
          const n = indices.filter((i) => i === c).length;
          return n > 0 && n < rule.count;
        })
      )
        return `Choose each marked candidate at least ${rule.count} times or leave it unused.`;
    } else if (rule.rule === 'total') {
      const n = picks.flat().length;
      if (n < rule.min || n > rule.max) return 'Selection is outside the supplied total.';
    } else if (rule.rule === 'picked_at_most') {
      // CR 509.1b: a blocker's count of blocked attackers.
      const indices = picks.flat();
      if (rule.candidates.some((c) => indices.filter((i) => i === c).length > rule.count))
        return `Choose each marked candidate at most ${rule.count} times.`;
    } else if (rule.rule === 'maximize') {
      continue; // The host checks the complete draft.
    } else if (rule.rule === 'filled') {
      // CR 508.1c, 509.1b: a slot listed n times counts n times once it holds a pick.
      const n = rule.slots.filter((i) => (picks[i]?.length ?? 0) > 0).length;
      if (n < rule.min || n > rule.max) return 'Selection is outside the supplied count.';
    } else {
      unreachable(rule);
    }
  }
  return null;
}
export function draftError(control: LocalControl, draft: LocalDraft): string | null {
  const issue = fieldError(control, draft);
  if (issue) return issue;
  const { shape } = control;
  const answer = answerFor(control, draft);
  if (!answer) return 'This table cannot confirm that decision.';
  if (shape.shape === 'pick' && answer.answer === 'pick') {
    const issue = pickError(shape, answer.picks);
    if (issue) return issue;
  }
  if (
    shape.shape === 'number' &&
    answer.answer === 'number' &&
    (BigInt(answer.value) < BigInt(shape.min) || (shape.max != null && BigInt(answer.value) > BigInt(shape.max)))
  )
    return 'Number is outside the supplied range.';
  if (shape.shape === 'distribute' && answer.answer === 'distribute') {
    if (shape.buckets.some((b, i) => BigInt(answer.amounts[i]!) < BigInt(b.min)))
      return 'An allocation is below its minimum.';
  }
  if (shape.shape === 'pay' && answer.answer === 'pay' && (answer.pay.step === 'spend' || answer.pay.step === 'spend_restricted')) {
    const pay = answer.pay;
    const spent = (color: string) => BigInt(pay.unrestricted[color as keyof typeof pay.unrestricted] ?? '0')
      + (pay.step === 'spend_restricted' ? pay.restricted.filter((unit) => unit.color === color).reduce((n, unit) => n + BigInt(unit.amount), 0n) : 0n);
    for (const color of new Set(shape.cost.colored)) {
      if (spent(color) < BigInt(shape.cost.colored.filter((c) => c === color).length))
        return `Spend the required ${color} mana.`;
    }
  }
  return null;
}
export function completeDecision(
  request: Decision,
  labels: readonly Label[],
  draft: LocalDraft,
  context?: DecisionContext | null,
): Answer | null {
  const surface = decisionSurface(request, labels, context);
  if (surface.status !== 'supported' || draftError(surface.control, draft)) return null;
  return answerFor(surface.control, draft);
}
