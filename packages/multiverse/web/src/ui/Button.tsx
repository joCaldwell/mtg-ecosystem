import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { Kbd } from "./Kbd.tsx";
import { cx } from "./internal.ts";
import styles from "./Button.module.css";

export interface ButtonLookProps {
  variant?: "default" | "ghost" | "primary" | "glass";
  /** Meaning. Colours the leading icon of a default or ghost button (its label
   *  when there is no icon) and fills a primary: `add` accepts, `cut` destroys. */
  tone?: "add" | "cut" | "agent";
  /** Leading `<Icon>`; with a tone it carries the meaning. An element, not a
   *  name, so the shell's buttons do not pull every icon path in. */
  icon?: ReactNode;
  /** `touch` is one touch target tall (--tap), for phone and touch layouts. */
  size?: "sm" | "md" | "touch";
}

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement>, ButtonLookProps {
  /** Shortcut hint shown as a key cap after the label. */
  kbd?: string;
  /** Extends the hit area to one touch target (--tap) tall with invisible
   *  padding, keeping the drawn size. Leave room around it in the layout. */
  reach?: boolean;
}

/** The class list shared by Button and ButtonLink; each sets `data-tone` itself. */
export function buttonClass({ variant = "default", size = "md" }: ButtonLookProps, className?: string): string {
  return cx(styles.button, variant !== "default" && styles[variant], size === "sm" && styles.sm, size === "touch" && styles.touch, className);
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant, tone, icon, size, kbd, reach = false, type = "button", className, children, ...rest },
  ref,
) {
  return (
    <button ref={ref} type={type} className={buttonClass({ variant, size }, cx(reach && styles.reach, className))} data-tone={tone} {...rest}>
      {icon}
      {children}
      {kbd ? <Kbd>{kbd}</Kbd> : null}
    </button>
  );
});
