import { Fragment, type ReactNode } from 'react';
import { PlayManaSymbol, PlayManaText, TableAction, TableActionHeading, TableActionNote, TableActionStepper } from '@multiverse/game-ui';
import { completeDecision, decisionSurface, draftValue, emptyDraft, initialDraft, setDraftValue, toggleDraft, type DecisionCompletion, type DecisionContext, type DecisionRequest, type Label, type LocalControl, type LocalDraft, type Option, type QuantityField } from '../../decisions/controls.ts';
import { COLOR_NAMES, counterName } from '../../decisions/titles.ts';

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

/** The draft a form opens with: core's default amounts, or X at its least;
 * an amount core gives no default starts at the 0 its stepper shows. */
export function formStart(control: LocalControl): LocalDraft {
  if (control.kind === 'quantity' && control.shape.shape === 'number') return { ...emptyDraft, quantity: control.shape.min };
  const start = initialDraft(control);
  return control.kind === 'quantities'
    ? { ...start, values: control.fields.map((field) => [field.id, draftValue(start, field.id) || '0'] as const) }
    : start;
}

export function liveForm({ request, labels, context, control, draft, onDraft, onSend, media, owner, cost, disabled }: {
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
  /** The source's printed mana cost, beside X. */
  readonly cost?: string | null | undefined;
  readonly disabled: boolean;
}): LiveForm {
  const shape = request.shape, reason = request.reason;
  const gatesMet = shape.shape !== 'distribute' || shape.gates.every((gate) => BigInt(draftValue(draft, String(gate.bucket)) || '0') === 0n
    || gate.requires.every(([bucket, least]) => BigInt(draftValue(draft, String(bucket)) || '0') >= BigInt(least)));
  const answer = gatesMet ? completeDecision(request, labels, draft, context) : null;
  const done = (options: ReactNode, trayed: boolean, progress: string | null = null): LiveForm => ({ options, trayed, progress, answer });
  const mark = (option: Option) => option.symbol || option.color ? <PlayManaSymbol symbol={option.symbol ?? option.color!} /> : media(option);
  switch (control.kind) {
    case 'quantity': {
      const min = shape.shape === 'number' ? shape.min : '0', max = shape.shape === 'number' ? shape.max ?? null : null;
      const name = reason.reason === 'announce_x' ? 'X' : reason.reason === 'counter_removal_cost' ? `${counterName(reason.counter)} counters` : null;
      return done(<>
        <TableActionStepper label={control.title} value={draft.quantity || min} min={min} max={max} disabled={disabled}
          onChange={(quantity) => onDraft({ ...draft, quantity })}>{name ?? undefined}</TableActionStepper>
        {cost && <TableActionNote>Costs <PlayManaText text={cost} /></TableActionNote>}
      </>, false);
    }
    case 'quantities': {
      const value = (id: string) => BigInt(draftValue(draft, id) || '0');
      const sum = (fields: readonly { id: string }[]) => fields.reduce((n, field) => n + value(field.id), 0n);
      const groups = control.groups ?? [];
      const left = (group: number | undefined) => group !== undefined && groups[group]
        ? BigInt(groups[group].total) - sum(control.fields.filter((field) => field.group === group))
        : control.total !== undefined ? BigInt(control.total) - sum(control.fields) : null;
      // Same-named amounts on different seats read with their seat.
      const name = (field: QuantityField) => {
        const seat = owner?.(field);
        return seat && control.fields.some((other) => other.label === field.label && (owner?.(other) ?? seat) !== seat) ? `${field.label} · ${seat}` : field.label;
      };
      const stepper = (field: QuantityField, i: number) => {
        const room = left(field.group);
        const bucket = shape.shape === 'distribute' ? shape.buckets[i] : undefined;
        // A gated bucket takes its first point only once core's requirements hold.
        const gated = shape.shape === 'distribute' && value(field.id) === 0n && shape.gates.some((gate) => gate.bucket === i
          && gate.requires.some(([at, least]) => value(String(at)) < BigInt(least)));
        const most = field.maximum ?? (field.group !== undefined ? groups[field.group]?.total : control.total) ?? null;
        const spend = shape.shape === 'pay';
        const restricted = spend && field.id.startsWith('restricted:');
        const color = spend ? (restricted ? field.label.split(' ')[0]! : field.label) : null;
        return <TableActionStepper key={field.id} label={color ? `${COLOR_NAMES[color as keyof typeof COLOR_NAMES] ?? color}${restricted ? ' (restricted)' : ''}` : name(field)}
          media={color ? <PlayManaSymbol symbol={color} /> : mark(field)} value={String(value(field.id))} min={bucket?.min ?? '0'} max={most}
          up={!gated && (room === null || room > 0n)} disabled={disabled}
          onChange={(next) => {
            const cap = room === null ? null : value(field.id) + room;
            onDraft(setDraftValue(draft, field.id, String(cap !== null && BigInt(next) > cap ? cap : BigInt(next))));
          }}>{color ? restricted ? 'restricted' : undefined : name(field)}</TableActionStepper>;
      };
      const rooms = groups.length ? groups.map((_, g) => left(g) ?? 0n) : [left(undefined)].filter((n): n is bigint => n !== null);
      const remaining = rooms.reduce((n, room) => n + (room > 0n ? room : 0n), 0n);
      const options = groups.length > 1
        ? groups.map((group, g) => <Fragment key={group.id}>
          <TableActionHeading>{group.label} · {group.total}</TableActionHeading>
          {control.fields.flatMap((field, i) => field.group === g ? [stepper(field, i)] : [])}
        </Fragment>)
        : control.fields.map(stepper);
      return done(<>{options}</>, control.fields.length > IN_BAR || groups.length > 1, rooms.length ? `${remaining} left` : null);
    }
    case 'counts':
      return done(<>{control.slots.map((slot, s) => {
        const total = slot.options.reduce((n, option) => n + BigInt(draftValue(draft, `${s}/${option.id}`) || '0'), 0n);
        return <Fragment key={s}>
          <TableActionHeading>{slot.label}</TableActionHeading>
          {slot.options.map((option) => {
            const id = `${s}/${option.id}`;
            return <TableActionStepper key={id} label={option.label} media={mark(option)} value={draftValue(draft, id) || '0'} min="0"
              max={String(slot.repeat ? slot.maximum : 1)} up={total < BigInt(slot.maximum)} disabled={disabled}
              onChange={(next) => onDraft(setDraftValue(draft, id, next))}>{option.label}</TableActionStepper>;
          })}
        </Fragment>;
      })}</>, true);
    case 'mapping':
      return done(<>{control.rows.map((row) => <Fragment key={row.id}>
        <TableActionHeading>{row.label}</TableActionHeading>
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
