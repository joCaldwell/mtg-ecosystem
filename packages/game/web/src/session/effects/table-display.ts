/** How one account likes the live table shown, in this browser only and
 * keyed like phase stops (priority-stops.ts): whether the Effects panel
 * opens by itself when effects begin (the Settings switch, on by default;
 * stored as open or closed), whether ongoing
 * effects are marked on cards and players (off by default), how many
 * battlefield rows show (auto by default) and whether card marks such as
 * marked damage show on table cards (on by default). Without an
 * account, or with unreadable or blocked storage, a choice lasts for this
 * page only. */
type DisplayStorage = Pick<Storage, 'getItem' | 'setItem'>;
const PANEL_KEY = 'multiverse.game.effects-panel.v1';
const MARKS_KEY = 'multiverse.game.effect-marks.v1';
const SOUND_KEY = 'multiverse.game.move-sound.v1';
const MATS_KEY = 'multiverse.game.mats';
const ROWS_KEY = 'multiverse.game.rows.v1';
const CARD_MARKS_KEY = 'multiverse.game.card-marks.v1';
const TEXT_CARDS_KEY = 'multiverse.game.text-cards.v1';
export function effectsPanelKey(account: string): string {
  return `${PANEL_KEY}:${account}`;
}
export function effectMarksKey(account: string): string {
  return `${MARKS_KEY}:${account}`;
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
export function loadEffectMarks(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): boolean {
  return load(account && effectMarksKey(account), storage) === 'on';
}
export function saveEffectMarks(account: string | undefined, on: boolean, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && effectMarksKey(account), on ? 'on' : 'off', storage);
}
/** Battlefield rows (PlaySettings.rows): auto by default. */
export type TableRows = 'auto' | 2 | 3;
export function loadRows(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): TableRows {
  const value = load(account && `${ROWS_KEY}:${account}`, storage);
  return value === '2' ? 2 : value === '3' ? 3 : 'auto';
}
export function saveRows(account: string | undefined, rows: TableRows, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${ROWS_KEY}:${account}`, String(rows), storage);
}
/** The panorama's capacity includes the viewer. Layout and seats stay local to a game. */
export function loadMats(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): number {
  const value = load(account && `${MATS_KEY}:${account}`, storage);
  return value === '2' || value === '3' ? Number(value) : 4;
}
export function saveMats(account: string | undefined, count: number, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${MATS_KEY}:${account}`, String(count), storage);
}
/** Card marks on table cards (PlaySettings.cardMarks): on by default. */
export function loadCardMarks(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): boolean {
  return load(account && `${CARD_MARKS_KEY}:${account}`, storage) !== 'off';
}
export function saveCardMarks(account: string | undefined, on: boolean, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${CARD_MARKS_KEY}:${account}`, on ? 'on' : 'off', storage);
}
/** Cards drawn as text instead of images: off by default. */
export function loadTextCards(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): boolean {
  return load(account && `${TEXT_CARDS_KEY}:${account}`, storage) === 'text';
}
export function saveTextCards(account: string | undefined, on: boolean, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${TEXT_CARDS_KEY}:${account}`, on ? 'text' : 'images', storage);
}
/** The list of others' actions folded to its title line: open by default. */
export function loadCastsFolded(account: string | undefined): boolean {
  return load(account && `multiverse.game.casts:${account}`, browserStorage()) === 'folded';
}
export function saveCastsFolded(account: string | undefined, folded: boolean): void {
  save(account && `multiverse.game.casts:${account}`, folded ? 'folded' : 'open', browserStorage());
}
/** The Gallery's grid or list and card size as stored, for game-ui's
 * `galleryDisplay` to read; null when absent or unreadable. */
export function loadGallery(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): unknown {
  try { return JSON.parse(load(account && `game.gallery:${account}`, storage) ?? 'null'); } catch { return null; }
}
export function saveGallery(account: string | undefined, display: object, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `game.gallery:${account}`, JSON.stringify(display), storage);
}
/** A short tone when it becomes the viewer's move: off by default. */
export function loadMoveSound(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): boolean {
  return load(account && `${SOUND_KEY}:${account}`, storage) === 'on';
}
export function saveMoveSound(account: string | undefined, on: boolean, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${SOUND_KEY}:${account}`, on ? 'on' : 'off', storage);
}

/** Interrupt passes that could empty the pool, unless explicitly disabled. */
export function loadManaWarning(account: string | undefined): boolean {
  return load(account && `multiverse.game.mana-warning:${account}`, browserStorage()) !== 'off';
}
export function saveManaWarning(account: string | undefined, on: boolean): void {
  save(account && `multiverse.game.mana-warning:${account}`, on ? 'on' : 'off', browserStorage());
}
/** How long the live stack's resolution beats play (Instant, Normal or
 * Slow): normal by default. */
export type ResolutionSpeed = 'instant' | 'normal' | 'slow';
const SPEED_KEY = 'multiverse.game.resolution-speed.v1';
export function loadResolutionSpeed(account: string | undefined, storage: DisplayStorage | undefined = browserStorage()): ResolutionSpeed {
  const value = load(account && `${SPEED_KEY}:${account}`, storage);
  return value === 'instant' || value === 'slow' ? value : 'normal';
}
export function saveResolutionSpeed(account: string | undefined, speed: ResolutionSpeed, storage: DisplayStorage | undefined = browserStorage()): void {
  save(account && `${SPEED_KEY}:${account}`, speed, storage);
}
