import { forwardRef, type ButtonHTMLAttributes } from "react";
import { cx } from "./internal.ts";
import styles from "./IconButton.module.css";

export interface IconButtonProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "aria-label" | "title"> {
  /** What the button does. Becomes the accessible name and the tooltip. */
  label: string;
  /** `touch` is one touch target tall (--tap), for phone and touch layouts. */
  size?: "sm" | "md" | "touch";
  /** `round` is raised (fill, ring edge, highlight): the compact accept or
   *  reject where a labelled Button does not fit. */
  shape?: "round";
  /** Meaning, never an outline. Round: the icon is always in colour and the
   *  fill tints on hover. Otherwise grey until hover or focus, for a row action
   *  (delete, remove) that should not dominate the row. */
  tone?: "add" | "cut";
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, size = "md", shape, tone, type = "button", className, children, ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      aria-label={label}
      title={label}
      className={cx(styles.iconButton, size === "sm" && styles.sm, size === "touch" && styles.touch, className)}
      data-shape={shape} data-tone={tone}
      {...rest}
    >
      {children}
    </button>
  );
});
