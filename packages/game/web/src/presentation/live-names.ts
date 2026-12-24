import type { NamesFound } from '@multiverse/game-ui';
import type { DecisionRequest } from '../decisions/controls.ts';
import type { FindCardNames } from '../session/controller.ts';
import type { CardImages } from './live-printings.ts';

type NameFilter = Extract<DecisionRequest['shape'], { shape: 'name' }>['filter'];
export type FindNames = (text: string, filter: NameFilter, signal: AbortSignal) => Promise<NamesFound | null>;

/** What may be named (CR 201.4a): "nonland card", "card other than a basic land". */
export function nameRule({ card_type, without = [], not_basic_land }: NameFilter): string {
  const kinds = [...without.map((type) => `non${type}`), ...(card_type ? [card_type] : [])];
  return `${kinds.length ? `${kinds.join(', ')} ` : ''}card${not_basic_land ? ' other than a basic land' : ''}`;
}

/** The host's answer as cards to show, one for each name. */
export const cardsNamed = (find: FindCardNames, images: CardImages): FindNames => async (text, filter, signal) => {
  const found = await find({ text, filter }, signal);
  return found && { total: found.total, misfit: found.misfit,
    cards: found.names.map(({ name, image_url }) => ({ id: `name:${name}`, face: { name, image: image_url && images(image_url, 'hand') } })) };
};
