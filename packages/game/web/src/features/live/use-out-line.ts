import { useEffect, useRef, useState } from 'react';
import { outWords } from '../../presentation/out-words.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { TrailStep } from '../../session/read-state.ts';

/** How long the line stands, as a passed stop's does. */
const LINE_MS = 2800;

/** Who has just gone out of the game and by whom, as one line held for a while, and what put the viewer out, kept to the end. */
export function useOutLine(trail: readonly TrailStep[], view: View, seatName: (player: number) => string, cardName: (oracle: string) => string | undefined) {
  const [line, setLine] = useState<{ readonly key: string; readonly text: string } | null>(null);
  const told = useRef(new Set<number>());
  const name = (player: number) => player === view.viewer ? 'you' : seatName(player);
  const [fell, setFell] = useState<ReturnType<typeof outWords>>(null);
  const cursor = trail.at(-1)?.cursor;
  useEffect(() => {
    const lines: string[] = [];
    for (const step of trail) for (const event of step.events ?? []) {
      if (event.kind !== 'player_left' || told.current.has(event.player)) continue;
      told.current.add(event.player);
      const words = outWords(step, step.observation.view, event.player, name, cardName), mine = event.player === view.viewer;
      if (mine) setFell(words);
      if (words) lines.push(`${mine ? 'You are' : `${seatName(event.player)} is`} out: ${mine && words.n ? `${words.n} ` : ''}${words.text}`);
    }
    if (lines.length) setLine({ key: cursor!, text: lines.join(' · ') });
  }, [cursor]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!line) return;
    const timer = setTimeout(() => setLine(null), LINE_MS);
    return () => clearTimeout(timer);
  }, [line]);
  const left = view.players.some((player) => player.player === view.viewer && player.status === 'left');
  return { line, fell: left ? fell ?? outWords(undefined, view, view.viewer, name, cardName) : null };
}
