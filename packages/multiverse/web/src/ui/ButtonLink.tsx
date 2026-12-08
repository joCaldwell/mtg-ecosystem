import { forwardRef, type AnchorHTMLAttributes } from "react";
import { buttonClass, type ButtonLookProps } from "./Button.tsx";

export interface ButtonLinkProps extends AnchorHTMLAttributes<HTMLAnchorElement>, ButtonLookProps {
  href: string;
}

/** A link drawn as a Button, for an action that goes somewhere else. */
export const ButtonLink = forwardRef<HTMLAnchorElement, ButtonLinkProps>(function ButtonLink(
  { variant, tone, icon, size, className, children, ...rest },
  ref,
) {
  return (
    <a ref={ref} className={buttonClass({ variant, size }, className)} data-tone={tone} {...rest}>
      {icon}
      {children}
    </a>
  );
});
