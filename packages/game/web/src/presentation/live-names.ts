import type { NamesFound } from '@multiverse/game-ui';
import type { CardNamesRequest, CardNamesResponse } from '@multiverse/game-server-sdk';
import type { CardImages } from './live-printings.ts';

type NameFilter = NonNullable<CardNamesRequest['filter']>;
type Find = (request: { text: string; filter: NameFilter }, signal: AbortSignal) => Promise<CardNamesResponse['found'] | null>;
export type FindNames = (text: string, filter: NameFilter, signal: AbortSignal) => Promise<NamesFound | null>;

/** What may be named (CR 201.4a): "nonland card", "card other than a basic land". */
export function nameRule({ card_type, without = [], not_basic_land }: NameFilter): string {
  const kinds = [...without.map((type) => `non${type}`), ...(card_type ? [card_type] : [])];
  return `${kinds.length ? `${kinds.join(', ')} ` : ''}card${not_basic_land ? ' other than a basic land' : ''}`;
}

/** The host's answer as cards to show, one for each name. */
export const cardsNamed = (find: Find, images: CardImages): FindNames => async (text, filter, signal) => {
  const found = await find({ text, filter }, signal);
  return found && { total: found.total, misfit: found.misfit,
    cards: found.names.map(({ name, image_url }) => ({ id: `name:${name}`, face: { name, image: image_url && images(image_url, 'hand') } })) };
};
