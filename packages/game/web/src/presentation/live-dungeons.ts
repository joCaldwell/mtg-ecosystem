import { DUNGEONS } from '@multiverse/game-server-sdk/dungeons';
import type { Decision, DecisionContext } from '@multiverse/game-server-sdk';
import type { PlayDungeonPanel } from '@multiverse/game-ui';
import type { View } from './live-printings.ts';
import { byName } from './seat-names.ts';

// Printed layout in engine room order. Oubliette spans the Tomb's two middle rows.
const layout = {
  lost_mine_of_phandelver: { widths: [6, 3, 3, 2, 2, 2, 6] },
  dungeon_of_the_mad_mage: { widths: [6, 6, 3, 3, 6, 3, 3, 6, 6] },
  tomb_of_annihilation: { widths: [6, 3, 3, 3, 6], tall: 3 },
  undercity: { widths: [6, 3, 3, 2, 2, 2, 3, 3, 6] },
} as const;

export function routeChoice(request: Decision | null) {
  const reason = request?.reason;
  return reason?.reason === 'choose_value' && (reason.kind === 'dungeon' || reason.kind === 'room') ? reason.kind : null;
}

/** Join the permitted answer indices to the named places in the public plans.
 * Keep every seat, even where Panorama has hidden its battlefield. */
export function liveDungeons(view: View, seatName: (seat: number) => string, tones: ReadonlyMap<number, number>,
  asked: Decision | null, explanation: DecisionContext | null, options: readonly { index: number }[], selected: number | undefined,
  current: boolean, choose: (index: number) => void): PlayDungeonPanel | null {
  const kind = options.length ? explanation && routeChoice(asked) : null;
  const byPlace = new Map((kind ? options : []).map(({ index }) => [explanation?.candidates?.[index]?.text,
    { selected: index === selected, disabled: !current, choose: () => choose(index) }] as const));
  const keys = Object.keys(DUNGEONS) as (keyof typeof DUNGEONS)[];
  const plan = (key: keyof typeof DUNGEONS, choosing: boolean) => ({
    name: DUNGEONS[key].name, ...layout[key],
    rooms: DUNGEONS[key].rooms.map((room) => ({ ...room, offer: choosing ? byPlace.get(room.name) : undefined })),
  });
  const offers = kind === 'dungeon' ? keys.flatMap((key) => {
    const offer = byPlace.get(DUNGEONS[key].name);
    return offer ? [{ plan: plan(key, false), offer }] : [];
  }) : [];
  const players = view.players.flatMap(({ player, dungeon, completed }) => {
    const done = keys.flatMap((key) => {
      const count = completed?.[key];
      return count ? [{ name: DUNGEONS[key].name, count }] : [];
    });
    if (!dungeon && !done.length) return [];
    const choosing = kind === 'room' && player === asked?.player;
    return [{ id: player, name: byName(seatName(player)), tone: tones.get(player) ?? 0,
      current: dungeon ? { plan: plan(dungeon.name, choosing), room: dungeon.room, choosing } : null, completed: done }];
  }).sort((a, b) => Number(b.id === view.viewer) - Number(a.id === view.viewer));
  return offers.length || players.length ? { offers, players, choosing: !!kind } : null;
}
