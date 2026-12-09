import { useId } from "react";
import styles from "./BrandMark.module.css";

// A card in front of a tapped card: the tapped one is an outline behind,
// cut back around the front card so the two read apart at 16 px. The same
// geometry is inlined in web/index.html as the favicon and the boot mark.
const FRONT = { x: 2, y: 8.5, width: 10, height: 14, rx: 1.6 };
const TAPPED = { x: 9, y: 2.8, width: 14, height: 10, rx: 1.6 };
const GAP = 2.6;
const STROKE = 1.6;

/**
 * The product mark in `currentColor`. Decorative; the wordmark or the link
 * around it carries the name. Its height is the surrounding text's cap
 * height unless a host sets `--brand-mark-h`.
 */
export function BrandMark({ className }: { className?: string }) {
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  return (
    <svg className={className ? `${styles.mark} ${className}` : styles.mark} viewBox="1.5 1.8 22.6 21.2"
      fill="currentColor" aria-hidden="true" focusable="false">
      <defs>
        <mask id={id} maskUnits="userSpaceOnUse">
          <rect x="-10" y="-10" width="44" height="44" fill="white" />
          <rect {...FRONT} fill="black" stroke="black" strokeWidth={GAP} />
        </mask>
      </defs>
      <rect {...TAPPED} fill="none" stroke="currentColor" strokeWidth={STROKE} mask={`url(#${id})`} />
      <rect {...FRONT} />
    </svg>
  );
}
