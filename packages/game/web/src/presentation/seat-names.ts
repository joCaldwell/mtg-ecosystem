/** The names of the people at the table, by seat; a solo game has none and
 * goes by seat numbers. The page sets them before the table renders. */
let people: readonly (string | null)[] = [];
export function nameSeats(names: readonly (string | null)[]) { people = names; }
/** What the host's record says of each seat's deck and the format's starting
 * life; the page sets it with the names. */
let table: { readonly decks: readonly (string | null)[]; readonly life: number | null } = { decks: [], life: null };
export function setTable(decks: readonly (string | null)[], life: number | null) { table = { decks, life }; }
/** The deck's name stands where a commander would, in a format without them. */
export const seatDeck = (seat: number) => table.decks[seat] ?? undefined;
/** Life at or below a quarter of the start reads as low. */
export const lowLife = () => table.life === null ? {} : { low: Math.floor(table.life / 4) };
export const seatName = (seat: number) => people[seat] ?? `Seat ${seat + 1}`;
/** The seat in an attack mark's few letters: its number, or the name of the person there, with the number for where names don't fit. */
export const seatAim = (seat: number) => people[seat]
  ? { short: `→ ${people[seat]}`, number: /^Bot (\d+)$/.test(people[seat]!) ? people[seat]!.replace(/^Bot /, 'B') : String(seat + 1) }
  : { short: `→ ${seat + 1}` };
/** Core's words and the log's call every player by seat: the same, by name. */
export const byName = (text: string) => people.length ? text.replace(/\bSeat (\d+)\b/g, (_, n: string) => seatName(Number(n) - 1)) : text;
/** `byName` for every text in what core says of a decision or an effect. */
export function allByName<T>(value: T): T {
  if (!people.length) return value;
  if (typeof value === 'string') return byName(value) as T;
  if (Array.isArray(value)) return value.map(allByName) as T;
  if (!value || typeof value !== 'object') return value;
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, allByName(inner)])) as T;
}
