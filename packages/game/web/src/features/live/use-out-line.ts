import { useEffect, useRef, useState } from 'react';
import { outWords, type OutWords } from '../../presentation/out-words.ts';
import type { View } from '../../presentation/live-printings.ts';
import type { TrailStep } from '../../session/read-state.ts';

/** How long the line stands, as a passed stop's does. */
const LINE_MS = 2800;

/** Who has just gone out of the game and by whom, as one line held for a while, and what put the viewer out, kept to the end. */
export function useOutLine(shown: readonly TrailStep[], recent: readonly TrailStep[], view: View, seatName: (player: number) => string, cardName: (oracle: string) => string | undefined,
  sourceName: Parameters<typeof outWords>[5]) {
  const [line, setLine] = useState<{ readonly key: string; readonly text: string } | null>(null);
  const told = useRef<Set<number>>(null);
  // Who was out before the table opened is no news.
  told.current ??= new Set(view.players.flatMap((p) => p.status === 'left' ? [p.player] : []));
  const name = (player: number) => player === view.viewer ? 'you' : seatName(player);
  const [fell, setFell] = useState<OutWords | null>(null);
  const cursor = shown.at(-1)?.cursor;
  useEffect(() => {
    const lines: string[] = [];
    // The steps as they came, up to the one on show: its own view keeps a player at the table until its moment is
    // over, and a skip passes some by.
    const at = recent.findIndex((step) => step.cursor === cursor);
    for (const step of at < 0 ? shown : recent.slice(0, at + 1)) for (const event of step.events ?? []) {
      if (event.kind !== 'player_left' || told.current!.has(event.player)
        || !step.observation.view.players.some((p) => p.player === event.player && p.status === 'left')) continue;
      told.current!.add(event.player);
      const words = outWords(step, step.observation.view, event.player, name, cardName, sourceName), mine = event.player === view.viewer;
      if (mine) setFell(words);
      if (mine && words?.took) lines.push(words.took.map((part) => typeof part === 'string' ? part : part.name).join(''));
      else if (words) lines.push(`${mine ? 'You are' : `${seatName(event.player)} is`} out: ${mine && words.n ? `${words.n} ` : ''}${words.text}`);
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
