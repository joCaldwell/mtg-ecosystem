/** Whether a key press takes the prompt's primary action: a bare Space (no
 * modifier, Shift included, and not held; Ctrl only when the host opts in)
 * with focus inside the table or the bar, or on something around it (the
 * page body when a played card leaves its zone and takes focus with it, or
 * the main region a route change focuses), not on a control that answers
 * Space itself, while no native dialog is open. Page scrolling and host
 * dialogs never pass priority. */
export function takesPrimaryKey(e: Pick<KeyboardEvent, 'key' | 'repeat' | 'defaultPrevented' | 'altKey' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'target'>,
  scope: Element | null, options: SpaceOptions = {}): boolean {
  if (e.key !== ' ' || e.repeat || e.defaultPrevented || e.altKey || (e.ctrlKey && !options.ctrl) || e.metaKey || e.shiftKey || !scope) return false;
  const target = e.target as Element | null;
  if (!target || typeof target.closest !== 'function') return false;
  if (!scope.contains(target) && !(scope.isConnected && typeof target.contains === 'function' && target.contains(scope))) return false;
  if (target.closest('input, textarea, select, button, a[href], [contenteditable], [role="menu"], [role="dialog"], dialog')) return false;
  return !scope.ownerDocument?.querySelector('dialog[open]');
}

export interface SpaceOptions {
  /** Space with Ctrl held also takes it (a table where holding Ctrl keeps
   * every stop, so Ctrl and Space step through them). */
  readonly ctrl?: boolean | undefined;
}
