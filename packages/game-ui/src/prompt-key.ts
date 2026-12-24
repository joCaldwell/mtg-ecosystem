/** Whether a key press takes the prompt's primary action: a bare Space (no
 * modifier, Shift included, and not held; Ctrl only when the host opts in)
 * with focus inside the table or the bar, on something around it (the page
 * body when a played card leaves its zone and takes focus with it), or where
 * a route change put it (a tabIndex −1 page heading or main region in the
 * table's main landmark), not on a control that answers Space itself (a
 * stage's card that a click only inspects leaves it to the prompt; an amount's
 * own field sends it too, with Enter as well),
 * while no native dialog is open and nothing is held in a drag, whose drop
 * comes first. Page scrolling and host dialogs never pass priority. */
export function takesPrimaryKey(e: Pick<KeyboardEvent, 'key' | 'repeat' | 'defaultPrevented' | 'altKey' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'target'>,
  scope: Element | null, options: SpaceOptions = {}): boolean {
  const field = (e.target as Element | null)?.matches?.('input[data-sends]');
  if ((e.key !== ' ' && !(field && e.key === 'Enter')) || e.repeat || e.defaultPrevented || e.altKey || (e.ctrlKey && !options.ctrl) || e.metaKey || e.shiftKey || !scope) return false;
  const target = e.target as Element | null;
  if (!target || typeof target.closest !== 'function') return false;
  const around = scope.isConnected && typeof target.contains === 'function' && target.contains(scope);
  const routed = (target as HTMLElement).tabIndex < 0 && !!scope.closest('main')?.contains(target);
  if (!scope.contains(target) && !around && !routed) return false;
  if (target.closest('input:not([data-sends]), textarea, select, button:not([data-leaves-space]), a[href], [contenteditable], [role="menu"], [role="dialog"], dialog')) return false;
  return !scope.ownerDocument?.querySelector('dialog[open]') && !scope.querySelector('[data-dragging]:not([data-drag-settling])');
}

export interface SpaceOptions {
  /** Space with Ctrl held also takes it (a table where holding Ctrl keeps
   * every stop, so Ctrl and Space step through them). */
  readonly ctrl?: boolean | undefined;
}
