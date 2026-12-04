/** Whether a key press takes the prompt's primary action: a bare Space (no
 * modifier, Shift included, and not held) with focus inside the table or the
 * bar, not on a control that answers Space itself, while no native dialog is
 * open. Page scrolling and host dialogs never pass priority. */
export function takesPrimaryKey(e: Pick<KeyboardEvent, 'key' | 'repeat' | 'defaultPrevented' | 'altKey' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'target'>,
  scope: Element | null): boolean {
  if (e.key !== ' ' || e.repeat || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !scope) return false;
  const target = e.target as Element | null;
  if (!target || typeof target.closest !== 'function' || !scope.contains(target)) return false;
  if (target.closest('input, textarea, select, button, a[href], [contenteditable], [role="menu"], [role="dialog"], dialog')) return false;
  return !scope.ownerDocument?.querySelector('dialog[open]');
}
