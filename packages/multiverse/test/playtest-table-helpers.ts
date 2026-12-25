/** Shared placeholder cards and frame builders for playtest table and board-bridge tests. */
import type { PlaytestView, TableCard, TableObject } from "../web/src/api/client.ts";
import type { ModelOptions } from "../web/src/features/playtest/playModel.ts";

export type Frame = PlaytestView["session"]["frame"];
export const options: ModelOptions = { drawn: [] };

export const cards: Record<string, TableCard> = {
  creature: { oracle_id: "creature", name: "Test Creature", type_line: "Creature — Test", faces: [] },
  walker: { oracle_id: "walker", name: "Test Walker", type_line: "Legendary Planeswalker — Test", faces: [] },
  sword: { oracle_id: "sword", name: "Test Sword", type_line: "Artifact — Equipment", faces: [] },
  aura: { oracle_id: "aura", name: "Test Aura", type_line: "Enchantment — Aura", faces: [] },
  twoFaced: { oracle_id: "twoFaced", name: "Front // Back", faces: [{ name: "Front", type_line: "Creature" }, { name: "Back", type_line: "Creature" }] },
  instant: { oracle_id: "instant", name: "Test Instant", type_line: "Instant", faces: [] },
  sorcery: { oracle_id: "sorcery", name: "Test Sorcery", type_line: "Sorcery", faces: [] },
  treasure: { oracle_id: "treasure", name: "Treasure", type_line: "Token Artifact — Treasure", faces: [] },
  land: { oracle_id: "land", name: "Test Land", type_line: "Land", faces: [] },
  adventurer: { oracle_id: "adventurer", name: "Giant // Stomp", faces: [{ name: "Giant", type_line: "Creature" }, { name: "Stomp", type_line: "Instant — Adventure" }] },
  room: { oracle_id: "room", name: "Hall // Yard", faces: [{ name: "Hall", type_line: "Enchantment — Room", mana_cost: "{1}{R}" }, { name: "Yard", type_line: "Enchantment — Room", mana_cost: "{4}{R}" }] },
};

export function object(id: string, oracle_id: string, extra: Partial<TableObject> = {}): TableObject {
  return { id, oracle_id, token: false, role: "card", owner: 0, controller: 0, tapped: false, face: 0, face_down: false,
    row: "creatures", counters: {}, power: null, toughness: null, attached_to: null, cast_count: 0, attacking: null, control: [], ...extra };
}

export const opponent = (seat: number, extra: Partial<Frame["opponents"][number]> = {}): Frame["opponents"][number] =>
  ({ name: `Opponent ${seat}`, life: 40, counters: {}, monarch: false, initiative: false, commander_damage: {}, defeated_turn: null,
    deck: null, opening: null, top_revealed: false, ...extra });

export function table(objects: TableObject[], zones: Partial<Frame["zones"]>, opponents: Frame["opponents"] = []): PlaytestView {
  const empty = { library: [], hand: [], battlefield: [], command: [], companion: [], graveyard: [], exile: [], stack: [] };
  return {
    session: {
      format: 1, starting_life: 40, id: "session", deck_id: 1, deck_name: "Deck", deck_revision: 1, version: 1, updated_at: "", cards,
      frame: {
        objects: Object.fromEntries(objects.map((o) => [o.id, o])), zones: { ...empty, ...zones }, life: 40,
        player: { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} }, turn: 1, step: 0, day_night: "neither",
        revealed: null, stats: { drawn: 0, lands: 0, spells: 0, since_turn: null },
        opening: { stage: "playing", mode: "commander", mulligans: 0, bottom: [] }, opponents, active: 0, phase: "main", fired: { untap: false, draw: false },
      },
      past: [], future: [], log: [], ui: { selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: "r" } },
    },
    computed: { counts: {} as never, can_undo: false, can_redo: false },
  } as PlaytestView;
}
