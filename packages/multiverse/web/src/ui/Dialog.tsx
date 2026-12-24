import { useId, useLayoutEffect, useRef, type PointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Icon } from "./Icon.tsx";
import { IconButton } from "./IconButton.tsx";
import { cx } from "./internal.ts";
import styles from "./Dialog.module.css";

export interface DialogProps {
  title: ReactNode;
  /** The body supplies its own toolbar and close button. Keep the accessible title. */
  hideHeader?: boolean;
  onClose: () => void;
  /** An inner inspection view can go back before Escape closes the sheet. */
  onEscape?: () => void;
  /** A pending write keeps the dialog open until the result is known. */
  busy?: boolean;
  /** `sm` is the confirmation: narrow, a smaller question, soft body text.
   *  `gallery` fits five deck covers across. */
  width?: "sm" | "md" | "lg" | "wide" | "xl" | "gallery";
  /** `sheet` rises from the bottom edge at full width: the touch form (DESIGN.md). */
  placement?: "center" | "sheet" | "drawer";
  children: ReactNode;
  footer?: ReactNode;
  /** A workflow with its own scrolling region can size the body. */
  bodyClassName?: string;
  /** Stored, credited art of the one deck or card the dialog is about
   *  (Scryfall art_crop with a named artist; DESIGN.md, Art). */
  art?: ArtRef;
}

export interface ArtRef {
  image_art_crop: string;
  artist: string;
}

/** Native modal semantics keep the surrounding document inert and restore focus. */
export function Dialog({ title, hideHeader, onClose, onEscape, busy = false, width = "md", placement = "center", children, footer, bodyClassName, art }: DialogProps) {
  const titleId = useId();
  const panel = useRef<HTMLDialogElement>(null);
  const pressedOutside = useRef(false);

  useLayoutEffect(() => {
    const dialog = panel.current;
    if (!dialog) return;
    // Keep the existing data-autofocus convention for composed workflow footers.
    const target = dialog.querySelector<HTMLElement>("[data-autofocus]");
    target?.setAttribute("autofocus", "");
    dialog.showModal();
    return () => dialog.close();
  }, []);

  function outside(event: PointerEvent<HTMLDialogElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    return event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom;
  }

  return createPortal(
    <dialog
      ref={panel}
      aria-labelledby={titleId}
      {...({ closedby: busy ? "none" : onEscape ? "closerequest" : "any" } as Record<string, string>)}
      className={cx(styles.dialog, placement === "sheet" ? styles.sheet : placement === "drawer" ? styles.drawer : styles[width], art && styles.withArt)}
      onCancel={(event) => {
        // The controlled workflow can refuse dismissal while a write is in flight,
        // or go back from an inner inspection without closing the sheet.
        event.preventDefault();
        if (!busy) (onEscape ?? onClose)();
      }}
      onClose={(event) => { if (!busy && !event.currentTarget.open) onClose(); }}
      onPointerDown={(event) => {
        pressedOutside.current = !busy && (!!onEscape || !("closedBy" in event.currentTarget)) && outside(event);
      }}
      onPointerUp={(event) => {
        if (!busy && pressedOutside.current && outside(event)) onClose();
        pressedOutside.current = false;
      }}
      onPointerCancel={() => { pressedOutside.current = false; }}
    >
      {art ? (
        <div className={styles.art}>
          <img src={art.image_art_crop} alt="" decoding="async"
            ref={(img) => { if (img?.complete && img.naturalWidth) img.dataset.loaded = ""; }}
            onLoad={(event) => { event.currentTarget.dataset.loaded = ""; }}
            onError={(event) => { event.currentTarget.parentElement!.dataset.failed = ""; }} />
          <span className={styles.credit}><span className="visually-hidden">Art by </span>{art.artist}</span>
        </div>
      ) : null}
      <div className={styles.main}>
        {hideHeader ? <h2 id={titleId} className="visually-hidden">{title}</h2> : <div className={styles.head}>
          <h2 id={titleId} className={styles.title}>{title}</h2>
          <IconButton label="Close" size={placement !== "center" ? "touch" : "sm"} onClick={onClose} disabled={busy}>
            <Icon name="close" />
          </IconButton>
        </div>}
        <div className={cx(styles.body, bodyClassName)}>{children}</div>
        {footer ? <div className={styles.footer}>{footer}</div> : null}
      </div>
    </dialog>,
    document.body,
  );
}
