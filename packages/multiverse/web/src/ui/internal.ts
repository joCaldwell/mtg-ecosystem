// Small helpers shared by the primitives. Not part of the public surface.

import type { Ref } from "react";

/** Join class names, skipping falsy entries. */
export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

/** Point several refs (callback or object) at one element. */
export function mergeRefs<T>(...refs: Array<Ref<T> | undefined>): (node: T | null) => void {
  return (node) => {
    for (const ref of refs) {
      if (typeof ref === "function") ref(node);
      else if (ref) (ref as { current: T | null }).current = node;
    }
  };
}

export const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), summary, [contenteditable="true"], [tabindex]:not([tabindex="-1"])';

// Fallback popovers share one Escape stack. Only the innermost surface
// dismisses; stopImmediatePropagation also protects other capture listeners.
// The stack lives on the document under a registered symbol, shared with
// game-ui's table menus.
const ESCAPE_LAYERS = Symbol.for("mtg.escapeLayers");
export function dismissOnEscape(close: () => void): () => void {
  const owner = document as Document & { [ESCAPE_LAYERS]?: Array<() => void> };
  const escapeLayers = owner[ESCAPE_LAYERS] ??= [];
  escapeLayers.push(close);
  const onKey = (event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229 || event.key !== "Escape" || escapeLayers.at(-1) !== close) return;
    event.preventDefault(); event.stopImmediatePropagation(); close();
  };
  document.addEventListener("keydown", onKey, true);
  return () => {
    const index = escapeLayers.indexOf(close);
    if (index >= 0) escapeLayers.splice(index, 1);
    document.removeEventListener("keydown", onKey, true);
  };
}
