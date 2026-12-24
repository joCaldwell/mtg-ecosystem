import { ServiceError } from "../errors.ts";

// Storage and dealing limit, independent of format legality. Check the final
// count so adding copies and repeating import lines cannot bypass it.
export const MAX_COPIES = 1000;

export function checkCopies(quantity: number): void {
  if (!Number.isInteger(quantity) || quantity < 1 || quantity > MAX_COPIES)
    throw new ServiceError(`Use a whole number from 1 to ${MAX_COPIES} copies per card.`);
}
