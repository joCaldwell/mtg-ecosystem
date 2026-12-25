/** The names of the people at the table, by seat; a solo game has none and
 * goes by seat numbers. The page sets them before the table renders. */
let people: readonly (string | null)[] = [];
export function nameSeats(names: readonly (string | null)[]) { people = names; }
export const seatName = (seat: number) => people[seat] ?? `Seat ${seat + 1}`;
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
