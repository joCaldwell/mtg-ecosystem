import { Fragment, type ReactNode } from 'react';
import { PlayManaSymbol, PlayManaText, spokenMana, TableAction, TableActionHeading, TableActionNote, TableActionStepper, type PlayManaColor } from '@multiverse/game-ui';
import { manaWord } from '../../mana/cost.ts';
import { completeDecision, decisionSurface, draftValue, emptyDraft, initialDraft, setDraftValue, toggleDraft, type DecisionCompletion, type DecisionContext, type DecisionRequest, type Label, type LocalControl, type LocalDraft, type Option, type QuantityField } from '../../decisions/controls.ts';
import { COLOR_WORDS } from '../../presentation/live-faces.ts';

type Answer = DecisionCompletion['response'];

/** Amounts the bar holds in C; more open in its tray (PLAYBAR-AUDIT §7). */
const IN_BAR = 3;

/** A decision the table cannot answer by clicking cards, as the bar's
 * options: one stepper per amount (X, counters to remove, a divided or
 * assigned split, mana to spend), a button per choice, or a section per
 * subject. Core's bounds, totals, defaults and gates are its data; the
 * client only holds a step back that would leave them. */
export interface LiveForm {
  readonly options: ReactNode;
  /** More than three amounts, sections, or a long list: the tray from open. */
  readonly trayed: boolean;
  readonly progress: string | null;
  /** The complete answer, or null while the draft is unfinished. */
  readonly answer: Answer | null;
}

/** The bar's control for a decision, or null when there is none. */
export function liveControl(request: DecisionRequest, labels: readonly Label[], context: DecisionContext | null | undefined): LocalControl | null {
  const surface = decisionSurface(request, labels, context);
  return surface.status === 'supported' ? surface.control : null;
}

/** "Add N mana in any combination of colours" (CR 106.1a, 605.3b): core's
 * split of its total among its colours, one bucket each. The source's mana
 * chooser answers it, not the bar. */
export function manaSplit(request: DecisionRequest | null | undefined): { source: string | null; colors: PlayManaColor[]; total: string; max: string[] } | null {
  if (request?.reason.reason !== 'mana_color' || request.shape.shape !== 'distribute') return null;
  const colors = request.shape.buckets.flatMap((b) => {
    const c = request.candidates[b.candidate];
    return c?.candidate === 'color' ? [c.color] : [];
  });
  return colors.length === request.shape.buckets.length
    ? { source: request.reason.source, colors, total: request.shape.total, max: request.shape.buckets.map((b) => b.max) } : null;
}

/** A UI choice, not a rules check: a combination's split opens empty, so a
 * careless Enter never picks its colours. Core's defaults stay its legal
 * fill, the one bots and timeouts submit. */
const splitStartsEmpty = (request: DecisionRequest) => manaSplit(request) !== null;

/** The draft a form opens with: core's default amounts, or X at its least;
 * an amount core gives no default starts at the 0 its stepper shows. */
export function formStart(control: LocalControl, request: DecisionRequest): LocalDraft {
  if (control.kind === 'quantity' && control.shape.shape === 'number') return { ...emptyDraft, quantity: control.shape.min };
  const start = splitStartsEmpty(request) ? emptyDraft : initialDraft(control);
  return control.kind === 'quantities'
    ? { ...start, values: control.fields.map((field) => [field.id, draftValue(start, field.id) || '0'] as const) }
    : start;
}

type Quantities = Extract<LocalControl, { kind: 'quantities' }>;
/** One amount of a split as the bar or the table steps it. */
export interface SplitStep {
  readonly min: string;
  readonly max: string | null;
  /** Core's gates and the group's room allow one more. */
  readonly up: boolean;
  /** The draft holding `next`, capped at the room left; `''` empties it. */
  readonly to: (next: string) => LocalDraft;
}

/** A split's amounts within core's bounds, totals and gates: the client
 * only sums what is left; core judges the answer. */
export function splitAmounts(request: DecisionRequest, control: Quantities, draft: LocalDraft) {
  const shape = request.shape;
  const least = new Map(control.fields.map((field, i) => [field.id, (shape.shape === 'distribute' && shape.buckets[i]?.min) || '0']));
  // An emptied amount still keeps room for its least.
  const value = (id: string) => BigInt(draftValue(draft, id) || least.get(id)!);
  const sum = (fields: readonly { id: string }[]) => fields.reduce((n, field) => n + value(field.id), 0n);
  const groups = control.groups ?? [];
  const left = (group: number | undefined) => group !== undefined && groups[group]
    ? BigInt(groups[group].total) - sum(control.fields.filter((field) => field.group === group))
    : control.total !== undefined ? BigInt(control.total) - sum(control.fields) : null;
  const rooms = groups.length ? groups.map((_, g) => left(g) ?? 0n) : [left(undefined)].filter((n): n is bigint => n !== null);
  const steps = control.fields.map((field, i): SplitStep => {
    const room = left(field.group);
    // A gated bucket takes its first point only once core's requirements hold.
    const gated = shape.shape === 'distribute' && value(field.id) === 0n && shape.gates.some((gate) => gate.bucket === i
      && gate.requires.some(([at, least]) => value(String(at)) < BigInt(least)));
    return {
      min: least.get(field.id)!,
      max: field.maximum ?? (field.group !== undefined ? groups[field.group]?.total : control.total) ?? null,
      up: !gated && (room === null || room > 0n || (least.get(field.id) !== '0' && !draftValue(draft, field.id))),
      to: (next) => {
        if (!next) return setDraftValue(draft, field.id, '');
        const cap = room === null ? null : value(field.id) + room;
        return setDraftValue(draft, field.id, String(cap !== null && BigInt(next) > cap ? cap : BigInt(next)));
      },
    };
  });
  return { value, steps, room: rooms.length ? rooms.reduce((n, room) => n + (room > 0n ? room : 0n), 0n) : null };
}

export function liveForm({ request, labels, context, control, draft, onDraft, onSend, media, owner, cost, highest, disabled, inPlace }: {
  readonly request: DecisionRequest;
  readonly labels: readonly Label[];
  readonly context: DecisionContext | null | undefined;
  readonly control: LocalControl;
  readonly draft: LocalDraft;
  readonly onDraft: (draft: LocalDraft) => void;
  /** Sends a one-click choice. */
  readonly onSend: (answer: Answer) => void;
  readonly media: (option: Option) => ReactNode;
  /** The seat holding an option's object, telling same-named amounts apart. */
  readonly owner?: (option: Option) => string | null;
  /** What X pays, beside it (`xCost`). */
  readonly cost?: string | null | undefined;
  /** The highest X the player can pay for, as core counts it. */
  readonly highest?: string | null | undefined;
  readonly disabled: boolean;
  /** A split's amounts the table steps on their cards; the bar leaves them out. */
  readonly inPlace?: ReadonlySet<string> | undefined;
}): LiveForm {
  const shape = request.shape, reason = request.reason;
  const gatesMet = shape.shape !== 'distribute' || shape.gates.every((gate) => BigInt(draftValue(draft, String(gate.bucket)) || '0') === 0n
    || gate.requires.every(([bucket, least]) => BigInt(draftValue(draft, String(bucket)) || '0') >= BigInt(least)));
  const answer = gatesMet ? completeDecision(request, labels, draft, context) : null;
  const done = (options: ReactNode, trayed: boolean, progress: string | null = null): LiveForm => ({ options, trayed, progress, answer });
  const mark = (option: Option) => option.color ? <PlayManaSymbol symbol={option.color} /> : media(option);
  switch (control.kind) {
    // Its own stage names the card (use-live-stage.tsx).
    case 'name':
      return done(null, false);
    case 'quantity': {
      const min = shape.shape === 'number' ? shape.min : '0', max = shape.shape === 'number' ? shape.max ?? null : null;
      const name = reason.reason === 'announce_x' ? 'X' : null;
      return done(<>
        <TableActionStepper label={control.title} value={draft.quantity} min={min} max={max} disabled={disabled} blankable sends
          onChange={(quantity) => onDraft({ ...draft, quantity })}>{name ?? undefined}</TableActionStepper>
        {cost && <TableActionNote>Costs <PlayManaText text={cost} /></TableActionNote>}
        {highest && <TableActionNote>You can pay for up to {highest}</TableActionNote>}
      </>, false, max === null ? null : `up to ${max}`);
    }
    case 'quantities': {
      const { value, room: rooms, steps } = splitAmounts(request, control, draft);
      const groups = control.groups ?? [];
      // Same-named amounts on different seats read with their seat.
      const name = (field: QuantityField) => {
        const seat = owner?.(field);
        return seat && control.fields.some((other) => other.label === field.label && (owner?.(other) ?? seat) !== seat) ? `${field.label} · ${seat}` : field.label;
      };
      const stepper = (field: QuantityField, i: number) => {
        const { min, max: most, up } = steps[i]!;
        const mana = shape.shape === 'pay' ? shape.pool[i] : undefined, color = mana?.color, word = mana && manaWord(mana);
        return <TableActionStepper key={field.id} label={color ? `${COLOR_WORDS[color] ?? color}${word ? ` (${spokenMana(word)})` : ''}` : name(field)}
          media={color ? <PlayManaSymbol symbol={color} /> : mark(field)} value={min === '0' ? String(value(field.id)) : draftValue(draft, field.id)} min={min} max={most}
          up={up} disabled={disabled} blankable={min !== '0'} sends={shape.shape !== 'pay'}
          onChange={(next) => onDraft(steps[i]!.to(next))}>{color ? word && <PlayManaText text={word} /> : <PlayManaText text={name(field)} />}</TableActionStepper>;
      };
      const shown = control.fields.flatMap((field, i) => inPlace?.has(field.id) ? [] : [[field, i] as const]);
      const heads = new Set(shown.map(([field]) => field.group));
      const options = groups.length > 1
        ? groups.flatMap((group, g) => heads.has(g) ? [<Fragment key={group.id}>
          <TableActionHeading><PlayManaText text={group.label} /> · {group.total}</TableActionHeading>
          {shown.flatMap(([field, i]) => field.group === g ? [stepper(field, i)] : [])}
        </Fragment>] : [])
        : shown.map(([field, i]) => stepper(field, i));
      return done(shown.length ? <>{options}</> : null, shown.length > IN_BAR || heads.size > 1, rooms === null ? null : `${rooms} left`);
    }
    case 'counts':
      return done(<>{control.slots.map((slot, s) => {
        const total = slot.options.reduce((n, option) => n + BigInt(draftValue(draft, `${s}/${option.id}`) || '0'), 0n);
        return <Fragment key={s}>
          <TableActionHeading><PlayManaText text={slot.label} /></TableActionHeading>
          {slot.options.map((option) => {
            const id = `${s}/${option.id}`;
            return <TableActionStepper key={id} label={option.label} media={mark(option)} value={draftValue(draft, id) || '0'} min="0"
              max={String(slot.repeat ? slot.maximum : 1)} up={total < BigInt(slot.maximum)} disabled={disabled} sends
              onChange={(next) => onDraft(setDraftValue(draft, id, next))}><PlayManaText text={option.label} /></TableActionStepper>;
          })}
        </Fragment>;
      })}</>, true);
    case 'mapping':
      return done(<>{control.rows.map((row) => <Fragment key={row.id}>
        <TableActionHeading><PlayManaText text={row.label} /></TableActionHeading>
        {row.options.map((option) => {
          const on = draftValue(draft, row.id) === option.id;
          return <TableAction key={option.id} aria-pressed={on} disabled={disabled}
            onClick={() => onDraft(on ? { ...draft, values: (draft.values ?? []).filter(([id]) => id !== row.id) } : setDraftValue(draft, row.id, option.id))}>
            {mark(option)}<PlayManaText text={option.label} /></TableAction>;
        })}
      </Fragment>)}</>, true);
    case 'choice':
    case 'selection': {
      const single = control.kind === 'choice';
      const ordered = control.kind === 'selection' && control.ordered;
      return done(<>{control.options.map((option) => {
        const at = draft.selected.indexOf(option.id);
        return <TableAction key={option.id} disabled={disabled} {...(single ? {} : { 'aria-pressed': at >= 0 })} {...(ordered ? { badge: at < 0 ? null : at + 1 } : {})}
          onClick={() => {
            const next = toggleDraft(control, draft, option.id);
            const sent = single ? completeDecision(request, labels, next, context) : null;
            if (sent) onSend(sent); else onDraft(next);
          }}>{mark(option)}<PlayManaText text={option.label} /></TableAction>;
      })}</>, false, single ? null : `${draft.selected.length} chosen`);
    }
  }
}
