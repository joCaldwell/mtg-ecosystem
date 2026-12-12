import { useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { draftError, draftValue, reorderDraft, setDraftValue, toggleDraft, type LocalControl, type LocalDraft, type Option } from '../../decisions/controls.ts';
import styles from './decisions.module.css';

/** Controlled presentation only. Native controls supply keyboard conventions;
 * the parent owns local state and completion. No network/storage/SDK runtime. */
export function LocalControls({ blocked, feedback, control, draft, onChange, onComplete, confirmLabel = 'Confirm local draft', readyText = 'Draft shape complete. Core validation is still required.', validationKey, sharedHeading = false, quiet = false, showHandles = true, media }: {
  readonly blocked?: boolean; readonly feedback?: ReactNode;
  readonly control: LocalControl; readonly draft: LocalDraft;
  readonly onChange: (draft: LocalDraft) => void; readonly onComplete: () => void;
  readonly confirmLabel?: string;
  readonly readyText?: string;
  readonly validationKey?: string; readonly sharedHeading?: boolean; readonly quiet?: boolean;
  /** Developer fixtures show exact handles; a player sees names and images, never handles. */
  readonly showHandles?: boolean;
  /** A small image of the card an option names. */
  readonly media?: ((option: Option) => ReactNode) | undefined;
}) {
  const id = useId();
  // A player never sees a handle: an option's detail shows only when it is
  // not the handle of the object it names.
  const shown = (option: Option | undefined) => !option?.detail ? '' : showHandles || option.detail !== option.object ? option.detail : '';
  // Only a detail that is the option's handle is tagged as one; a source name is not.
  const tagged = (option: Option | undefined) => shown(option) && (showHandles && option?.detail === option?.object ? `Handle ${shown(option)}` : shown(option));
  const error = draftError(control, draft);
  const key = validationKey ?? JSON.stringify(control);
  const [validation, setValidation] = useState({ key, attempted: false });
  if (key !== validation.key) setValidation({ key, attempted: false });
  const showError = validation.key === key && validation.attempted && error !== null;
  const errorSummary = useRef<HTMLParagraphElement>(null);
  const [invalidSubmission, setInvalidSubmission] = useState(0);
  const [move, setMove] = useState<{ key: string; draft: LocalDraft; selected: string; message: string; focus: HTMLButtonElement | null } | null>(null);
  const currentMove = move?.key === key && move.draft === draft ? move : null;
  useLayoutEffect(() => {
    const button = currentMove?.focus;
    // Keyed rows survive a reorder, but moving a DOM node can drop focus.
    if (button?.isConnected && button.ownerDocument.activeElement === button.ownerDocument.body) {
      button.focus({ preventScroll: true });
    }
  }, [currentMove]);
  const moveItem = (selected: string, label: string, offset: -1 | 1, button: HTMLButtonElement) => {
    const next = reorderDraft(draft, selected, offset);
    if (next === draft) return;
    setMove({ key, draft: next, selected, message: `${label} moved to position ${next.selected.indexOf(selected) + 1} of ${next.selected.length}.`,
      focus: button.ownerDocument.activeElement === button ? button : null });
    onChange(next);
  };
  // Only an explicit failed submit routes focus; remote identity/option changes
  // reset validation without disturbing the player's active control.
  useLayoutEffect(() => {
    if (invalidSubmission > 0 && validation.key === key && validation.attempted) errorSummary.current?.focus();
  }, [invalidSubmission]);
  // A grouped split names each source above its first field.
  const groupHead = (control: Extract<LocalControl, { kind: 'quantities' }>, index: number) => {
    const at = control.fields[index]?.group;
    const group = at === undefined || control.fields[index - 1]?.group === at ? undefined : control.groups?.[at];
    return group && <h3 className={styles.subject}>{media?.(group)}{group.label}: {group.total} damage</h3>;
  };
  return <form className={styles.control} noValidate aria-labelledby={`${id}-title`} onSubmit={event => {
    event.preventDefault();
    if (error) {
      setValidation({ key, attempted: true });
      setInvalidSubmission(value => value + 1);
    } else if (!blocked) onComplete();
  }} aria-describedby={`${id}-help`}>
    <fieldset><legend id={`${id}-title`} className={sharedHeading ? styles.srOnly : undefined}>{control.title}</legend><p id={`${id}-help`}>{control.description}</p>
      {control.kind === 'quantity' ? <div className={styles.quantity}>{control.subject && <span className={styles.subject}>{media?.(control.subject)}{control.subject.label}</span>}<label htmlFor={`${id}-quantity`}>Exact quantity</label><input id={`${id}-quantity`} name="quantity" type="text" inputMode="numeric" enterKeyHint="done" autoComplete="off" autoCorrect="off" autoCapitalize="none" spellCheck={false} required pattern="0|[1-9][0-9]*" value={draft.quantity}
        aria-invalid={showError || undefined} aria-describedby={`${id}-help${showError ? ` ${id}-error` : ''}`} onBlur={() => {
          if (draft.quantity.length) setValidation({ key, attempted: true });
        }} onChange={event => onChange({ ...draft, quantity: event.currentTarget.value })} /></div>
        : control.kind === 'counts' ? control.slots.map((slot,index)=><fieldset key={index}><legend>{slot.label}</legend>
          {slot.options.map(option=>{
            const key=`${index}/${option.id}`;
            return <label key={key} className={styles.quantity}>{media?.(option)}{option.label} {shown(option)}
              <input type="text" inputMode="numeric" placeholder="0" value={draftValue(draft,key)} aria-invalid={showError || undefined}
                onChange={event=>onChange(setDraftValue(draft,key,event.currentTarget.value))} />
            </label>;
          })}
        </fieldset>)
        : control.kind === 'mapping' ? <div>{control.rows.map((row, index) => <div key={row.id} className={styles.quantity}>
          <label htmlFor={`${id}-row-${index}`}>{media?.(row)}{row.label}{tagged(row) && <small>{' '}{tagged(row)}</small>}</label>
          <select id={`${id}-row-${index}`} name={`choice-${index}`} required value={draftValue(draft, row.id)}
            aria-invalid={showError || undefined} aria-describedby={`${id}-help${showError ? ` ${id}-error` : ''}`}
            onChange={event => onChange(setDraftValue(draft, row.id, event.currentTarget.value))}>
            <option value="" disabled>Choose an option</option>
            {row.options.map(option => <option key={option.id} value={option.id}>{option.label}{shown(option) ? ` (${shown(option)})` : ''}</option>)}
          </select>
        </div>)}</div>
        : control.kind === 'quantities' ? <div>{control.fields.map((field, index) => <div key={field.id} className={styles.quantity}>
          {groupHead(control, index)}
          <label htmlFor={`${id}-amount-${index}`}>{media?.(field)}{field.label}{shown(field) && <small>{' '}{shown(field)}</small>}</label>
          <input id={`${id}-amount-${index}`} name={`amount-${index}`} type="text" inputMode="numeric" enterKeyHint="done" autoComplete="off" autoCorrect="off" autoCapitalize="none" spellCheck={false} required pattern="0|[1-9][0-9]*" maxLength={control.maxDigits}
            value={draftValue(draft, field.id)} aria-invalid={showError || undefined} aria-describedby={`${id}-help${showError ? ` ${id}-error` : ''}`}
            onBlur={() => { if (draftValue(draft, field.id).length) setValidation({ key, attempted: true }); }}
            onChange={event => onChange(setDraftValue(draft, field.id, event.currentTarget.value))} />
        </div>)}</div>
        : <div className={styles.options}>{control.options.map((option, index) => <label key={option.id} htmlFor={`${id}-option-${index}`} className={styles.option}>
          <input id={`${id}-option-${index}`} aria-describedby={`${id}-help${showError ? ` ${id}-error` : ''}`} type={control.kind === 'choice' ? 'radio' : 'checkbox'} name={id} value={option.id} checked={draft.selected.includes(option.id)} onChange={() => onChange(toggleDraft(control, draft, option.id))} />
          {media?.(option)}<span>{option.label}{tagged(option) && <small>{tagged(option)}</small>}</span>
        </label>)}</div>}
      {control.kind === 'selection' && <p className={styles.count}>Selected {draft.selected.length}, required {control.minimum === control.maximum ? control.minimum : `${control.minimum}–${control.maximum}`}</p>}
      {control.kind === 'selection' && control.ordered && <><h3>Chosen order, first to last</h3><ol className={styles.order}>{draft.selected.map((selected, index) => {
        const option=control.options.find(value=>value.id===selected);
        const label=option?.label ?? 'Unavailable object';
        const row = `${id}-order-${index}`;
        return <li key={selected}>{option && media?.(option)}<span><span id={`${row}-label`}>{label}</span>{tagged(option) && <small>{tagged(option)}</small>}</span>
          <span id={`${row}-position`} className={styles.srOnly}>position {index + 1} of {draft.selected.length}</span>
          <button type="button" id={`${row}-earlier`} aria-labelledby={`${row}-earlier ${row}-label ${row}-position`} aria-disabled={index === 0}
            onClick={event => moveItem(selected, label, -1, event.currentTarget)}>Earlier</button>
          <button type="button" id={`${row}-later`} aria-labelledby={`${row}-later ${row}-label ${row}-position`} aria-disabled={index === draft.selected.length - 1}
            onClick={event => moveItem(selected, label, 1, event.currentTarget)}>Later</button></li>;
      })}</ol><p className={styles.srOnly} role="status">{currentMove && <span key={currentMove.selected}>{currentMove.message}</span>}</p></>}
    </fieldset>
    <p ref={errorSummary} id={`${id}-error`} tabIndex={-1} className={styles.hint}>{showError ? error : feedback ?? (quiet ? null : error ? 'Complete your choice, then confirm to review it.' : readyText)}</p>
    <button className={styles.complete} disabled={blocked} type="submit">{confirmLabel}</button>
  </form>;
}
