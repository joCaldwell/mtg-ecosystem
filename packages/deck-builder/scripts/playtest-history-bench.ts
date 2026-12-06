// Measures a solo playtest's stored row, per-action server time and reread
// size on a disposable copy of the browser-check seed (never owner data):
//   sh scripts/engine-env.sh node packages/deck-builder/scripts/playtest-history-bench.ts \
//     --seed ~/.cache/deck-builder-browser-checks/seed-tokens/seed.db
// Rowan (user 1) plays Najeela against Kinnan, Caesar and Bombadil.
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";
import { parseArgs } from "node:util";
import { openDb } from "../src/db.ts";
import { changePlaytest, readPlaytest, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import type { Actor } from "../src/actor.ts";

const { values } = parseArgs({ options: { seed: { type: "string" }, runs: { type: "string", default: "15" } } });
if (!values.seed) throw new Error("--seed PATH (a disposable browser-check seed) is required");
const ROWAN: Actor = { user_id: 1, via: "ui", label: "ui" };
const DECK = 2, SEATS = [3, 4, 5], RUNS = Number(values.runs);
const dir = mkdtempSync(join(tmpdir(), "playtest-bench-"));
copyFileSync(values.seed, join(dir, "seed.db"));
const db = openDb(join(dir, "seed.db"));
// The reply the current client asks for, serialized as the server sends it.
const send = (data: unknown) => JSON.stringify(data);
let view = startPlaytest(db, ROWAN, DECK, { mode: "commander", replace: true }) as PlaytestView;
const act = (action: PlaytestAction) => {
  const s = view.session;
  view = changePlaytest(db, ROWAN, DECK, { session_id: s.id, expected_version: s.version, action });
  return view;
};
/** One timed write as the current client sends it, its reply serialized. */
const timed = (action: PlaytestAction) => {
  const s = view.session, t = performance.now();
  const reply = changePlaytest(db, ROWAN, DECK, { session_id: s.id, expected_version: s.version, action }, { steps: true, lean: true });
  send(reply);
  const ms = performance.now() - t;
  view = readPlaytest(db, ROWAN, DECK, null, { steps: true }).playtest as PlaytestView;
  return ms;
};
const rowBytes = () => (db.prepare("SELECT length(CAST(payload_json AS BLOB)) AS n FROM playtest_sessions WHERE deck_id = ? AND user_id = ?")
  .get(DECK, ROWAN.user_id) as { n: number }).n;

act({ type: "opponents", count: SEATS.length });
SEATS.forEach((deck, i) => act({ type: "seat-deck", seat: i + 1, deck_id: deck }));
for (let seat = 0; seat <= SEATS.length; seat++) act({ type: "keep", seat });
let steps = 0;
/** A plausible turn's worth of single steps for one seat. */
function step() {
  const f = view.session.frame, seat = f.active;
  const own = (zone: "hand" | "battlefield") => f.zones[zone].filter((id) => f.objects[id]!.controller === seat);
  const k = steps++ % 6, hand = own("hand"), field = own("battlefield");
  const type = (id: string) => { const c = view.session.cards[f.objects[id]!.oracle_id]!; return (c.faces[0] ?? c).type_line ?? ""; };
  const land = hand.find((id) => /\bLand\b/.test(type(id)));
  const spell = hand.find((id) => !/\b(Land|Instant|Sorcery)\b/.test(type(id)));
  if (k === 0) act({ type: "draw", count: 1, seat });
  else if (k === 1 && land) act({ type: "move", ids: [land], zone: "battlefield", row: "lands", intent: "land" });
  else if (k === 2 && spell) act({ type: "move", ids: [spell], zone: "battlefield", intent: "cast" });
  else if (k === 3 && field[0]) act({ type: "tap", ids: field.slice(0, 2), tapped: true });
  else if (k === 4) act({ type: "life", value: (seat ? f.opponents[seat - 1]!.life : f.life) - 1, seat: seat || undefined } as PlaytestAction);
  else act({ type: "next-turn" });
}
const sizes: Record<string, number> = {};
for (const [name, n] of [["short (10 steps)", 10], ["medium (40 steps)", 40], ["long (120 steps)", 120]] as const) {
  while (steps < n) step();
  sizes[name] = rowBytes();
}
const median = (xs: number[]) => xs.sort((a, b) => a - b)[Math.floor(xs.length / 2)]!;
const times: Record<string, number[]> = { move: [], draw: [], undo: [], redo: [], "new game": [] };
for (let i = 0; i < RUNS; i++) {
  const f = view.session.frame, hand = f.zones.hand.filter((id) => f.objects[id]!.controller === 0);
  times.move!.push(timed({ type: "move", ids: [hand[0]!], zone: "graveyard" }));
  times.undo!.push(timed({ type: "undo" }));
  times.draw!.push(timed({ type: "draw", count: 1 }));
  times.undo!.push(timed({ type: "undo" }));
  times.redo!.push(timed({ type: "redo" }));
  timed({ type: "undo" });
}
for (let i = 0; i < Math.min(RUNS, 5); i++) {
  times["new game"]!.push(timed({ type: "new-game" }));
  timed({ type: "undo" });
}
// What another tab rereads: the current client asks for steps, a tab from
// before them gets whole frames.
const brotli = (s: string) => brotliCompressSync(s, { params: { [constants.BROTLI_PARAM_QUALITY]: 5, [constants.BROTLI_PARAM_LGWIN]: 22 } }).length;
const reread = send(readPlaytest(db, ROWAN, DECK, null, { steps: true }));
const framed = send(readPlaytest(db, ROWAN, DECK));
console.log(JSON.stringify({
  rows: sizes,
  history: { past: view.session.past.length, future: view.session.future.length },
  ms: Object.fromEntries(Object.entries(times).map(([k, v]) => [k, Number(median(v).toFixed(1))])),
  reread: { json: Buffer.byteLength(reread), brotli: brotli(reread) },
  reread_whole_frames: { json: Buffer.byteLength(framed), brotli: brotli(framed) },
}, null, 2));
db.close();
rmSync(dir, { recursive: true, force: true });
