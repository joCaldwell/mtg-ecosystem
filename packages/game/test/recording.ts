import { readFileSync } from "node:fs";
import { REPLAY_SCHEMA_VERSION } from "../web/src/presentation/replay-format.ts";

/** What the browser in `seat` uploads: cursors 1 to `last`, the opening first, then a round of play at a time, for the tests' `identity`. */
export function recordingOf(match_id: string, seat: number, last: number, outcome: object | null): Buffer {
  const opening = JSON.parse(readFileSync(new URL("../fixtures/foundations-opening/opening-seat0.json", import.meta.url), "utf8")).resume;
  const { view: first, decision, ...observed } = opening.state.observation, { objects, stack, players, commanders } = first;
  const all = (items: unknown[]) => items.map((_, i) => i), view = { ...first, viewer: seat, objects: all(objects), stack: all(stack), players: all(players), commanders: all(commanders) };
  const steps = Array.from({ length: last }, (_, i) => ({ cursor: String(i + 1), ...(i === 1 && { looks: [0] }), events: [], observation: i + 1 === last
    ? { ...observed, view: { ...view, setup: null, turn: { ...view.turn, number: 5, round: i } }, decision: null, decision_context: null }
    : { ...observed, view: i ? { ...view, setup: null, turn: { ...view.turn, number: i, round: i } } : view, decision: { ...decision, player: seat, ...(i && { token: "tok-final" }) } } }));
  return Buffer.from(JSON.stringify({ schema_version: REPLAY_SCHEMA_VERSION, partial: false, choices: [], steps, pools: { objects, stack, players, commanders, looks: [[objects[0].handle, "art"]] },
    read: { match_id, viewer: seat, profile: "fixture", protocol_version: 2, engine_build_id: "fixture-engine", server_build_id: "fixture-server", next: String(last), outcome },
    cards: opening.cards.map((card: { faces: object[] }) => ({ ...card, faces: card.faces.map(face => ({ ...face, image_url: null })) })) }));
}
