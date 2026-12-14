import { Icon, Kbd, Segmented } from "../../ui/index.ts";
import { CountPrompt } from "@multiverse/game-ui";
import styles from "./LibraryPanel.module.css";

export type LibraryVerb = "look" | "scry" | "draw" | "mill";
export const LIBRARY_VERBS: readonly LibraryVerb[] = ["look", "scry", "draw", "mill"];
const VERBS: { value: LibraryVerb; label: string; title: string }[] = [
  { value: "look", label: "Look", title: "Look at the top (S)" },
  { value: "scry", label: "Scry", title: "Scry" },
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
 * look at, scry, draw or mill a count of cards, then the library's one-click
 * actions. A press on the pile's card toggles it; any other outside press closes it. */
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
      head={<Segmented label="Library action" options={VERBS} value={verb} onChange={onVerb} className={styles.verbs} />}
      foot={<div className={styles.actions}>
        {actions.map((a) => (
          <button key={a.id} type="button" className={styles.action} disabled={a.disabled}
            aria-pressed={a.checked === undefined ? undefined : a.checked} onClick={a.onSelect}>
            <span className={styles.tick}>{a.checked && <Icon name="check" size={12} />}</span>
            <span className={styles.label}>{a.label}</span>
            {a.hint && <Kbd>{a.hint}</Kbd>}
          </button>
        ))}
      </div>} />
  );
}
