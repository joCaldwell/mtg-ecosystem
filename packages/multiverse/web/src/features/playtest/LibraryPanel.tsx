import { CountPrompt, float } from "@multiverse/game-ui";
import styles from "./LibraryPanel.module.css";

export type LibraryVerb = "look" | "scry" | "surveil" | "put-back" | "draw" | "mill";
export const LIBRARY_VERBS: readonly LibraryVerb[] = ["look", "scry", "surveil", "put-back", "draw", "mill"];
const VERBS: { value: LibraryVerb; label: string; title: string }[] = [
  { value: "look", label: "Look", title: "Look at the top (S)" },
  { value: "scry", label: "Scry", title: "Scry" },
  { value: "surveil", label: "Surveil", title: "Surveil" },
  { value: "put-back", label: "Put back", title: "Put cards from your hand on top" },
  { value: "draw", label: "Draw", title: "Draw (D, several Shift+D)" },
  { value: "mill", label: "Mill", title: "Mill (M, several Shift+M)" },
];

/** A one-click library action; `checked` marks a setting that is on. */
export interface LibraryAction {
  id: string;
  label: string;
  hint?: string;
  checked?: boolean;
  disabled?: boolean;
  onSelect: () => void;
}

/** The library's one panel, opened by a click or a right-click on the pile:
 * look at, scry, surveil, put back from hand, draw or mill a count of cards, then the library's one-click
 * actions, a setting saying On or Off. A press on the pile's card toggles it; any other outside press closes it. */
export function LibraryPanel({ verb, onVerb, value, onChange, disabled, onSubmit, actions, onClose }: {
  verb: LibraryVerb;
  onVerb: (verb: LibraryVerb) => void;
  value: string;
  onChange: (value: string) => void;
  /** The count is unavailable: the table is busy, not yet played, or the library is empty. */
  disabled: boolean;
  onSubmit: (count: number) => void;
  actions: readonly LibraryAction[];
  onClose: (escaped: boolean) => void;
}) {
  const label = VERBS.find((v) => v.value === verb)!.label;
  return (
    <CountPrompt stepper title="Library" verb={label} value={value} disabled={disabled} onChange={onChange} onSubmit={onSubmit} onClose={onClose}
      keep='[data-play-pile="library"] > button'
      head={<div className={float.chips} role="group" aria-label="Library action">
        {VERBS.map((v) => <button key={v.value} type="button" title={v.title} aria-pressed={v.value === verb}
          onClick={() => onVerb(v.value)}>{v.label}</button>)}
      </div>}
      foot={<>
        <hr className={float.rule} />
        <div className={styles.actions}>
          {actions.map((a) => (
            <button key={a.id} type="button" className={float.row} disabled={a.disabled}
              aria-pressed={a.checked === undefined ? undefined : a.checked} onClick={a.onSelect}>
              <span className={float.label}>{a.label}</span>
              {a.checked !== undefined && <span className={float.detail}>{a.checked ? "On" : "Off"}</span>}
              {a.hint && <kbd className={float.kbd}>{a.hint}</kbd>}
            </button>
          ))}
        </div>
      </>} />
  );
}
