import type { DecisionContext, Decision, Answer } from '@multiverse/game-server-sdk';
import { parseQuantity } from './quantity.ts';
import { costTotal } from '../mana/cost.ts';
import { priceText } from './payment.ts';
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
  /** A cost option's label without its mana, for a row that shows the mana apart. */
  readonly bare?: string;
  /** The handle of the table object this option names, for its image. */
  readonly object?: string;
  /** The printed card behind a source-backed option, for its image when the
   * viewer is permitted the card but not an object handle. */
  readonly oracle?: string;
  /** A colour candidate's colour, or the mana a basic land type taps for (CR 305.6), for its mana symbol. */
  readonly color?: Extract<Candidate, { candidate: 'color' }>['color'];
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
    /** The name picked is `LocalDraft.selected`'s one entry. */
    | { readonly kind: 'name' }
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
  /** What a card turned face down is, to its controller alone. */
  readonly hidden?: string;
  readonly oracle_id?: never;
}
/** A printed card's name from producer metadata, for a decision source the
 * viewer is permitted by `oracle_id` without an object handle. */
export interface PrintedLabel {
  readonly oracle_id: string;
  readonly name: string;
  readonly handle?: never;
  readonly hidden?: never;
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
/** What a choice of X pays: the mana cost with X in it that a spell is cast
 * for, printed or `declared` in its place (CR 118.9), else its additional cost
 * with one (CR 601.2b); or an activated ability's own cost, the
 * host's ability text up to its colon (CR 602.1a) less an ability word; null
 * when that text shows none, as with a keyword. */
export function xCost(source: DecisionSource | null | undefined, printed: string | null | undefined, declared?: readonly { readonly label: string; readonly instead?: boolean }[] | null): string | null {
  const instead = declared?.find((option) => option.instead), manaCost = instead ? /(?:\{[^{}]+\})+/.exec(instead.label)?.[0] : printed;
  if (source?.kind === 'activated' || source?.kind === 'mana_ability') return /^(?:[A-Z][^{}:"(—]* — )?([^:"(]+): /.exec(source.text)?.[1] ?? null;
  if (source?.kind !== 'spell') return null;
  if (manaCost?.includes('{X}')) return manaCost;
  const extra = /^As an additional cost to cast this spell, (?:pay )?([^.]*\bX\b[^.]*)\./m.exec(source.text)?.[1];
  return extra ? extra[0]!.toUpperCase() + extra.slice(1) : null;
}

/** What a pending trigger saw, from the event objects core permits its
 * chooser (CR 603.3b): "saw Forest enter". One that has left goes by its last
 * name and size (CR 608.2h); one the table cannot name is "a card"; players are
 * `toldApart`'s, amounts stand apart, and `own`, its source, goes unsaid, as does
 * the spell itself of its own cast trigger. */
export function triggerSaw(label: CandidateLabel | undefined, nameOf: (handle: string) => string | null, own?: string | null): string | null {
  const reads = (label?.event_reads ?? []).filter((read) => read.kind !== 'object' || read.object !== own);
  const named = (read: Extract<(typeof reads)[number], { kind: 'object' }>) => {
    const { name, power, toughness } = read.was ?? { name: nameOf(read.object) };
    return name && power != null && toughness != null ? `${name} (${power}/${toughness})` : name;
  };
  const said = reads.flatMap((read) => {
    if (read.kind === 'object') {
      const name = named(read);
      // CR 400.7: a creature and the card it became died once; a named one says so, the creature first.
      const became = read.role === 'zone_change_successor';
      if ((!name || became) && reads.some((other) => other.kind === 'object' && other.saw === read.saw && became !== (other.role === 'zone_change_successor') && named(other))) return [];
      return [read.saw ? read.saw.replace('{}', name ?? 'a card') : `saw ${name ?? 'a card'}`];
    }
    if (read.kind === 'stack') { const name = nameOf(read.stack); return name && !(own && name === nameOf(own)) ? [`saw ${name}`] : []; }
    return [];
  });
  return said.length ? [...new Set(said)].join(', ') : null;
}
/** The players that tell a pending trigger from a twin of it, as core labels
 * them: "Defending player: Seat 2". */
function toldApart(label: CandidateLabel | undefined, all: readonly CandidateLabel[], nameOf: (handle: string) => string | null): string {
  const players = (of: CandidateLabel) => (of.event_reads ?? []).flatMap((read) => (read.kind === 'player' ? [read] : []));
  if (!label?.source) return '';
  const twins = all.filter((other) => other !== label && other.text === label.text && other.source?.text === label.source?.text);
  return players(label).filter((read) => twins.some((twin) => !players(twin).some((p) => p.role === read.role && p.player === read.player)))
    .map((read) => `${read.label}: ${nameOf(seatHandle(read.player)) ?? `Seat ${read.player + 1}`}`).join(', ');
}
type Candidate = Decision['candidates'][number];
const LAND_MANA: Partial<Record<string, 'W' | 'U' | 'B' | 'R' | 'G'>> = { Plains: 'W', Island: 'U', Swamp: 'B', Mountain: 'R', Forest: 'G' };
function unreachable(value: never): never {
  throw new Error(`Unhandled wire variant ${JSON.stringify(value)}`);
}
/** The table object a candidate names, if any: the object itself, a
 * replacement's source object, or the card or permanent an action uses. */
export function candidateObject(c: Candidate | undefined): string | null {
  if (!c) return null;
  if (c.candidate === 'object') return c.object;
  if (c.candidate === 'replacement' && c.choice.kind === 'effect') return c.choice.source ?? null;
  if (c.candidate === 'action' && 'object' in c.action) return c.action.object;
  if (c.candidate === 'action' && 'card' in c.action) return c.action.card;
  return null;
}
/** Format only the permitted label and typed symbols for this index. */
export function candidateOption(
  request: Decision,
  labels: readonly Label[],
  context: DecisionContext | null | undefined,
  index: number,
): Option {
  const c = request.candidates[index];
  const label = context?.candidates?.[index];
  const nameOf = (handle: string) => labels.find((l) => l.handle === handle)?.name ?? null;
  const source = label?.source;
  const object = label?.hit ? label.hit.damage_source.current : c?.candidate === 'stack' ? c.stack : candidateObject(c) ?? source?.object;
  const seat = c?.candidate === 'player' ? nameOf(seatHandle(c.player)) : null;
  // CR 702.174a: one row for each opponent a gift can be promised to.
  const promised = c?.candidate === 'cast_option' && c.player != null ? nameOf(seatHandle(c.player)) ?? `Seat ${c.player + 1}` : null;
  const gift = promised && (/^Gift (.+)$/.exec(label?.text ?? '')?.[1] ?? label?.text);
  // CR 708.7: turning up names the card, and its way only where the card has two.
  const turnsUp = (i: number) => { const c = request.candidates[i]; return c?.candidate === 'action' && c.action.action === 'turn_face_up' ? c.action.object : null; };
  const up = turnsUp(index), upName = up && labels.find((l) => l.handle === up)?.hidden;
  const turned = upName && `Turn up ${upName}${request.candidates.some((_, i) => i !== index && turnsUp(i) === up) ? label?.text.match(/ for \w+$/)?.[0] ?? '' : ''}`;
  const name = promised ? `Promise ${promised}${gift ? ` ${gift}` : ''}` : turned || seat || label?.text || '';
  const price = label && priceText(label), mana = price ? ` ${price}` : '';
  const terms = label?.terms?.length ? ` · ${label.terms.join(', ')}` : '';
  // CR 601.2b: what picking this object takes off the price.
  const less = label?.less != null && !label.x ? ` · {${label.less}} less` : '';
  const open = `${label?.price_open ? ' · price may change' : ''}${label?.adds_nothing ? ' · adds no mana now' : ''}`;
  const oracle = label?.departed_oracle_id ?? label?.departed_creator_oracle_id ?? (label?.hit ? null : source?.oracle_id);
  // A borrowed ability names the card it is printed on (CR 607.2a); a cast permission, the card that gives it.
  const lenderOf = (i: number) => {
    const c = request.candidates[i], { permission_oracle_id: permission, source } = context?.candidates?.[i] ?? {};
    const grant = c?.candidate === 'action' && c.action.action === 'activate_ability' && c.action.ability.ability === 'granted' ? c.action.ability.grant : null;
    const giver = c?.candidate === 'cast_option' ? c.source : grant?.grant === 'borrowed' ? grant.member : null;
    return giver ? nameOf(giver) : permission && permission !== source?.oracle_id ? labels.find((l) => l.oracle_id === permission)?.name : null;
  };
  const lender = lenderOf(index);
  // Core numbers options it words the same; one whose lender or player tells it apart needs no number.
  // So does its price: "Pay · 1 {G}" would read as {1}{G}.
  const costs = (l: typeof label) => l && [priceText(l), l.terms, l.less];
  const twin = () => context?.candidates?.some((other, i) => i !== index && other.text === label?.text && lenderOf(i) === lender && String(costs(other)) === String(costs(label)));
  const ordinal = label?.ordinal && !promised && twin() ? ` · ${label.ordinal}` : '';
  const bearer = label?.trigger_source ? nameOf(label.trigger_source.object) : null;
  // Its own source is named already, unless what it saw tells it from another trigger of that source.
  const twins = context?.candidates?.some((other, i) => i !== index && other.source?.object === source?.object && other.source?.text === source?.text);
  const told = triggerSaw(label, nameOf, twins ? null : source?.object);
  const amounts = (label?.event_reads ?? []).flatMap((read) => (read.kind === 'amount' ? [`Amount: ${read.amount}`] : []));
  const saw = bearer && bearer !== name ? [`on ${bearer}`, told].filter(Boolean).join(' ') : told && told[0]!.toUpperCase() + told.slice(1);
  const line = [saw, label?.hit?.label ?? source?.text].filter(Boolean).join(': ');
  const detail = [promised ? label?.text : null, toldApart(label, context?.candidates ?? [], nameOf), ...amounts, line].filter(Boolean).join(' · ');
  const named = name + ordinal + (lender ? ` (${lender})` : '');
  const color = c?.candidate === 'color' ? c.color : c?.candidate === 'land_type' ? LAND_MANA[c.kind] : undefined;
  return {
    id: String(index), label: named + mana + terms + less + open, detail, ...(c?.candidate === 'cast_option' ? { bare: named + terms } : {}),
    ...(object ? { object } : {}), ...(oracle ? { oracle } : {}),
    ...(color ? { color } : {}),
  };
}
export function decisionSurface(
  request: Decision,
  labels: readonly Label[],
  context?: DecisionContext | null,
): DecisionSurface {
  const { shape } = request;
  const base = {
    shape,
    title: context?.prompt ?? '',
    description: context?.detail ?? '',
  };
  const supported = (control: LocalControl): DecisionSurface => ({ status: 'supported', control });
  const option = (index: number): Option => candidateOption(request, labels, context, index);
  switch (shape.shape) {
    case 'declare':
      return decisionSurface({ ...request, shape: declareSlots(shape) }, labels, context);
    case 'pick': {
      const slot = shape.slots[0];
      if (shape.slots.some((s) => s.repeat || ((shape.slots.length > 1 || s.subject != null) && s.max > 1))) {
        return supported({
          ...base,
          kind: 'counts',
          slots: shape.slots.map((s, i) => ({
            label: s.subject == null ? context?.slots?.[i]?.name ?? '' : option(s.subject).label,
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
          const subject = slot.subject == null ? { label: context?.slots?.[i]?.name ?? '', detail: '' } : option(slot.subject);
          return {
            ...subject,
            id: String(i),
            options: [
              ...(slot.min === 0 ? [{ id: 'unused', label: context?.slots?.[i]?.empty ?? '', detail: '' }] : []),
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
        ? { id: 'source', label: name || context?.name || '', detail: name ? source.text : '', ...(source.object ? { object: source.object } : {}), oracle: source.oracle_id }
        : null;
      return supported({ ...base, kind: 'quantity', maxDigits: 65536, ...(subject ? { subject } : {}) });
    }
    case 'name':
      return supported({ ...base, kind: 'name' });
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
            ...(context?.production
              ? [{ id: 'finish-undo', label: context.production.finish, detail: '' }]
              : [
                { id: 'finish-undo', label: 'Finish', detail: 'Undo the mana if the payment fails' },
                { id: 'finish', label: 'Finish, keep mana', detail: 'Keep the mana if the payment fails' },
              ]),
          ],
        });
      return supported({
        ...base,
        kind: 'quantities',
        maxDigits: 65536,
        // CR 106.6: core lists only what this payment may use.
        fields: shape.pool.map(({ key, color, amount, rule }, i, all) => {
          // Same-colour mana with different rules is numbered in the pool's order.
          const alike = all.flatMap((m, at) => m.rule && m.color === color ? [at] : []);
          return { id: key, label: rule ? `${color} (restricted${alike.length > 1 ? ` ${alike.indexOf(i) + 1}` : ''})` : color,
            detail: `Available ${amount}${rule ? `; ${rule.short_label}` : ''}`, maximum: amount };
        }),
        total: String(costTotal(shape.cost)),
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
      : draft.selected.filter((id) => control.kind === 'name' || control.options.some((option) => option.id === id));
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
  if (control.kind === 'name') return draft.selected.length === 1 ? null : 'Name a card.';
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
    control.kind === 'name' ||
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
    case 'declare':
      return null;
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
    case 'name':
      return draft.selected.length === 1 ? { answer: 'name', name: draft.selected[0]! } : null;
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
        // In the pool's order, zero amounts left out.
        return { answer: 'pay', pay: { step: 'spend', units: shape.pool.flatMap(({ key }, group) => {
          const amount = draftValue(draft, key);
          return amount && amount !== '0' ? [{ group, amount }] : [];
        }) } };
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
/** Sum the signed decimal weights in every slot. A missing entry invalidates the pick. */
export function pickedWeight(weights: readonly string[], picks: readonly (readonly number[])[]): bigint | null {
  let sum = 0n;
  for (const slot of picks) for (const id of slot) {
    const weight = weights[id];
    if (weight === undefined) return null;
    sum += BigInt(weight);
  }
  return sum;
}

/** Whether the picks in a rule's slots all share a key, or no two of them do. */
export function keysHold(rule: Extract<PickShape['rules'][number], { rule: 'keys' }>, picks: readonly (readonly number[])[]): boolean {
  const keys = rule.slots.flatMap((slot) => picks[slot] ?? []).map((id) => rule.keys[id] ?? []);
  if (!rule.same) return new Set(keys.flat()).size === keys.flat().length;
  return keys.length < 2 || keys[0]!.some((key) => keys.every((own) => own.includes(key)));
}

export type PickShape = Extract<Decision['shape'], { shape: 'pick' }>;

/** A declaration's creatures as slots, for tables and forms that draft picks.
 * Its requirements and limits stay behind: core checks the finished draft. */
export function declareSlots(shape: Extract<Decision['shape'], { shape: 'declare' }>): PickShape {
  return { shape: 'pick', rules: [], slots: shape.rows.map((row) => ({ role: { role: 'choice' }, subject: row.subject, allowed: row.allowed, min: 0, max: row.most, repeat: false })) };
}

/** Whether picks fit the supplied slots and joint rules: shape only, never
 * legality, which core decides. */
export function pickError(shape: PickShape, picks: readonly (readonly number[])[]): string | null {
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
    } else if (rule.rule === 'weight_at_least') {
      const sum = pickedWeight(rule.weights, picks);
      if (sum === null || sum < BigInt(rule.min)) return 'Selection is outside the supplied total.';
    } else if (rule.rule === 'picked_at_most') {
      const indices = picks.flat();
      if (rule.candidates.some((c) => indices.filter((i) => i === c).length > rule.count))
        return `Choose each marked candidate at most ${rule.count} times.`;
    } else if (rule.rule === 'filled') {
      // A slot listed n times counts n times once it holds a pick.
      const n = rule.slots.filter((i) => (picks[i]?.length ?? 0) > 0).length;
      if (n < rule.min || n > rule.max) return 'Selection is outside the supplied count.';
    } else if (rule.rule === 'keys') {
      if (!keysHold(rule, picks)) return rule.same ? 'Choose candidates that match each other.' : 'Choose candidates that differ from each other.';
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
  if (shape.shape === 'pay' && answer.answer === 'pay' && answer.pay.step === 'spend') {
    const { units } = answer.pay;
    const spent = (color: string) => units.reduce((n, { group, amount }) => shape.pool[group]?.color === color ? n + BigInt(amount) : n, 0n);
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
