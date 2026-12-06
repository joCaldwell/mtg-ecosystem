/** How one account likes the live table shown, in this browser only and
 * keyed like phase stops (priority-stops.ts): whether the Effects panel is
 * open (open by default). Without an account, or with unreadable or blocked
 * storage, a choice lasts for this page only. */
type DisplayStorage = Pick<Storage, 'getItem' | 'setItem'>;
const PANEL_KEY = 'multiverse.game.effects-panel.v1';
export function effectsPanelKey(account: string): string {
  return `${PANEL_KEY}:${account}`;
}
function browserStorage(): DisplayStorage | undefined {
  try { return globalThis.localStorage ?? undefined; } catch { return undefined; }
}
function load(key: string | undefined, storage: DisplayStorage | undefined): string | null {
  if (!key || !storage) return null;
  try { return storage.getItem(key); } catch { return null; }
}
function save(key: string | undefined, value: string, storage: DisplayStorage | undefined): void {
  if (!key || !storage) return;
  try { storage.setItem(key, value); } catch { /* kept for this page only */ }
}
export function loadEffectsPanel(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): boolean {
  return load(account && effectsPanelKey(account), storage) !== 'closed';
}
export function saveEffectsPanel(account: string | undefined, open: boolean, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && effectsPanelKey(account), open ? 'open' : 'closed', storage);
}
