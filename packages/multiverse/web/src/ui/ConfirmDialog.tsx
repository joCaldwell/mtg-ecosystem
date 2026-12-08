import type { ReactNode } from "react";
import { Button } from "./Button.tsx";
import { Dialog } from "./Dialog.tsx";

export interface ConfirmDialogProps {
  /** The question, ending in "?". */
  title: ReactNode;
  /** One line of consequence. */
  children: ReactNode;
  confirmLabel: string;
  /** What declining keeps ("Keep deck"); a danger confirm always names it. */
  cancelLabel?: string;
  tone?: "default" | "danger";
  onConfirm: () => void;
  onClose: () => void;
  busy?: boolean;
  /** The touch form: a bottom sheet with tap-sized buttons. */
  sheet?: boolean;
}

/** A yes/no question. A dangerous confirm is a solid red action and starts
 *  with focus on the ghost "Keep …" choice. */
export function ConfirmDialog({ title, children, confirmLabel, cancelLabel = "Cancel", tone = "default", onConfirm, onClose, busy = false, sheet = false }: ConfirmDialogProps) {
  const danger = tone === "danger";
  const size = sheet ? "touch" : "md";
  return (
    <Dialog
      title={title}
      onClose={onClose}
      busy={busy}
      width="sm"
      placement={sheet ? "sheet" : "center"}
      footer={
        <>
          <Button variant="ghost" size={size} onClick={onClose} disabled={busy} data-autofocus={danger ? "" : undefined}>
            {cancelLabel}
          </Button>
          <Button
            variant="primary"
            tone={danger ? "cut" : undefined}
            size={size}
            onClick={() => { if (!busy) onConfirm(); }}
            aria-disabled={busy || undefined}
            data-autofocus={danger ? undefined : ""}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      {children}
    </Dialog>
  );
}
