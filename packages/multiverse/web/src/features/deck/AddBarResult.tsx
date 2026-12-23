import { memo } from "react";
import type { AnnotatedResult } from "../../domain/search.ts";
import { CardResult, Price } from "../../mtg/index.ts";
import { Chip } from "../../ui/index.ts";

export interface AddBarResultProps {
  result: AnnotatedResult;
  id: string;
  highlighted: boolean;
  onPick: (shift: boolean) => void;
  onHighlight: () => void;
}

export const AddBarResult = memo(function AddBarResult({ result, id, highlighted, onPick, onHighlight }: AddBarResultProps) {
  const { card, inDeck, onMaybe, proposed, lastRejection, memories, legal, unplayable } = result;
  // The owner's own words beat the card text: they are why it is not here.
  const said = lastRejection?.reason.trim();
  return (
    <CardResult card={card} id={id} highlighted={highlighted} onPick={onPick} onHighlight={onHighlight}
      end={<Price currency={card.currency} cents={card.cents} />}
      flags={<>
        {!legal && <Chip tone="cut">not legal in Commander</Chip>}
        {legal && unplayable && <Chip tone="warn">not playable in live games yet</Chip>}
        {inDeck && <Chip>in deck</Chip>}
        {onMaybe && <Chip>maybe list</Chip>}
        {proposed && <Chip tone="agent">proposed</Chip>}
        {memories > 0 && <Chip tone="agent">memory</Chip>}
        {lastRejection && <Chip tone="cut">Previously rejected</Chip>}
      </>}
      note={said ? { text: `You said: “${said}”`, tone: "cut" } : undefined} />
  );
});
