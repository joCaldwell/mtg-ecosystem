/** CR 401.7: a place from the top of a library (2 or more), worded as the host's prompts word it. */
export const fromTop = (depth: number): string => `${['second', 'third', 'fourth', 'fifth', 'sixth', 'seventh'][depth - 2] ?? `number ${depth}`} from the top`;
