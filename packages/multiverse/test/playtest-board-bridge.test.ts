/** Playtest-to-rules-engine board start, keep-back roundtrip and fix contracts. */
import { test } from "node:test";
import assert from "node:assert/strict";
import { cardMaker, publicNames } from "../web/src/features/playtest/playModel.ts";
import { commanderless, faceDownSaid, fixAll, fixRow, fixRows, settled, tableRow } from "../web/src/features/playtest/boardFixes.ts";
import { boardStart, NO_CHOICES, opponentModes, shownBy } from "../web/src/features/playtest/boardStart.ts";
import { keepBoard } from "../web/src/features/playtest/keepBoard.ts";
import { cards, object, opponent, options, table } from "./playtest-table-helpers.ts";

/** A mid-game table with one of everything a rules game can start from. */
function midGame() {
  const seen = { entered: { turn: 6, seat: 0 }, timestamp: 9 }, theirs = { owner: 1, controller: 1 };
  const view = table([
    object("big", "creature", { power: "5", toughness: "5", damage: 2, counters: { p1p1: 1 }, timestamp: 1 }), object("aura", "aura", { attached_to: "big", timestamp: 2 }),
    object("boss", "walker", { role: "commander", cast_count: 2, controller: 3, tapped: true, ...seen }), object("odd", "sorcery", { timestamp: 3 }),
    object("gold", "treasure", { token: true, timestamp: 4 }), object("copy", "creature", { token: true, timestamp: 5, counters: { p1p1: 1 } }), object("hidden", "creature", { face_down: true, timestamp: 6 }),
    object("trip", "adventurer"), object("spare", "land"), object("bot", "creature", { ...theirs, timestamp: 7 }), object("deck", "land", theirs),
  ], { battlefield: ["boss", "big", "aura", "odd", "gold", "copy", "hidden", "bot"], exile: ["trip"], hand: ["spare"], library: ["deck"] }, [
    opponent(1, { deck: { id: 2, name: "Bot" } as never, commander_damage: { boss: 7 } }), opponent(2, { defeated_turn: 4 }), opponent(3, { life: 12 }),
  ]);
  const f = view.session.frame;
  Object.assign(f, { turn: 6, lands_played: 1, phase: "main2" });
  Object.assign(f.player, { temptations: 2, ring_bearer: "big", mana: { R: 1 } });
  f.effects = [{ id: "e", text: "Can't block", cards: ["gone"], seats: [] }] as never;
  return { view, f };
}
const treasure = { ...cards.treasure, oracle_text: "Sac it.", colors: [], power: null, toughness: null, keywords: [], makers: Array.from({ length: 20 }, (_, n) => `maker${n}`) };

test("a mid-game table reaches the rules engine whole: what it recorded, what the engine can't take, and what nobody knows", () => {
  const { view, f } = midGame();
  const choices = { ...NO_CHOICES, removed: new Set(["spare"]) }, before = structuredClone(view), board = boardStart(view.session, { treasure } as never, choices);
  const [you, bot, idle] = board.seats as [any, any, any], on = Object.fromEntries(board.battlefield.map((x) => [x.handle, x]));
  assert.partialDeepStrictEqual(board, { active: 0, turn: 16, round: 6, step: "postcombat_main", lands_played: 1, unexplained: ["note"] });
  assert.deepEqual(Object.keys(on), ["big", "aura", "odd", "gold", "copy", "hidden", "bot", "boss"], "in timestamp order");
  assert.partialDeepStrictEqual(on, {
    big: { damage: "2", counters: [["+1/+1", "1"]], marks: [{ name: "ring_bearer" }], unexplained: ["power_toughness_set"], ready: true }, aura: { attached_to: { permanent: "big" } },
    boss: { owner: 0, controller: 2, tapped: true, entered_this_turn: true, ready: false }, bot: { owner: 1, controller: 1 }, hidden: { face_down: "unknown" },
    gold: { kind: { token: { name: "Treasure", types: ["artifact"], subtypes: ["Treasure"], makers: treasure.makers.slice(0, 16) } } }, copy: { kind: { copy: { of: { card: { oracle_id: "creature" } }, card: null } }, counters: [["+1/+1", "1"]] },
  });
  assert.partialDeepStrictEqual(you, { ring_temptations: "2", mana: { R: "1" }, commanders: [{ card: "boss", casts: "2", damage: { 1: "7" } }], hand: [], exile: [{ handle: "trip", exiled: null }] });
  assert.deepEqual([board.seats.length, bot.library.length, idle.life, idle.library.length], [3, 1, "12", 100], "a seat that does nothing gets lands to draw");
  assert.deepEqual(opponentModes(f, choices), ["bot", "passive"]);
  assert.deepEqual(view, before);
  Object.assign(f.objects.big!, { prepared: true, monstrous: true });
  assert.deepEqual(fixRow(view, choices, { at: { card: "big" }, code: "status_not_allowed" }).fixes.map((x) => x.label), ["Clear prepared", "Clear monstrous"], "the player says which mark is wrong");
  f.opponents[1]!.monarch = true;
  assert.deepEqual(tableRow(view)!.fixes.map((x) => x.label), ["You", "Opponent 1", "Opponent 3"], "a monarch who left passes it on");
});

test("a game's board goes back into the playtest: one just begun there and back is the same, and a played one keeps what it can and names the rest", () => {
  const { view, f } = midGame(), choices = { ...NO_CHOICES, removed: new Set(["spare"]), adventure: { trip: false } };
  Object.assign(f.objects, { heron: object("heron", "creature", { covered: ["king"], timestamp: 10 }), king: object("king", "walker", { role: "commander", cast_count: 1 }), z: object("z", "land"), y: object("y", "land") });
  f.zones.battlefield.push("heron");
  f.zones.hand = ["z", "spare", "y"];
  f.day_night = "night";
  f.objects.hidden!.face_down_kind = "morph";
  f.objects.copy!.links = { rows: [{kind:"exiled",other:"trip"}], known:true, controller:0, shown: shownBy(f, "copy") };
  f.objects.heron!.remembered = { answer: [{ chosen: "card_name", name: "Sol Ring" }], shown: shownBy(f, "heron") };
  const before = structuredClone(view);
  const start = (session: typeof view.session) => JSON.parse(JSON.stringify(boardStart(session, { treasure } as never, choices), (key, value) => key === "unexplained" ? [] : value));
  let n = 0;
  const started = start(view.session), keep = (board: object, dropped: object[] = [], session = view.session, left = [0, 1, 2]) => keepBoard({ session, started, kept: { board, seats: left, dropped } as never, seats: [0, 1, 3], cards: {},
    printings: { maker0: [treasure as never] }, decks: { 9: "Dealt" }, game: "game", newId: () => `new${++n}` });
  const sorted = structuredClone(started);
  sorted.seats[0].hand.reverse();
  const same = keep(sorted);
  assert.deepEqual(start({ ...view.session, frame: { ...f, ...same.action.frame } as never }), started);
  assert.deepEqual([same.action.frame.zones.hand, same.rows], [["z", "spare", "y"], []], "the hand keeps its order, and a card left out of the game stays where it was");

  const played = structuredClone(started), at = (handle: string) => played.battlefield.find((p: { handle: string }) => p.handle === handle);
  const token = Object.assign(at("gold").kind.token, { name: "Treasure Token" }), [you, bot] = played.seats;
  played.battlefield = played.battlefield.filter((p: { handle: string }) => !["odd", "hidden"].includes(p.handle));
  Object.assign(at("bot"), { controller: 0, merged: [{ handle: "odd", kind: at("aura").kind, owner: 0, back_face: false, face_down: null }] });
  for (const [handle, name] of [["e1", "Treasure Token"], ["e2", "Golem Token"], ["e3", "Golem Token"]]) played.battlefield.push({ ...structuredClone(at("gold")), handle, kind: { token: { ...token, name } } });
  played.battlefield.push({ ...structuredClone(at("copy")), handle: "e4", links: [] });
  played.day_night = "day";
  you.hand = you.hand.filter((card: { handle: string }) => card.handle === "y");
  you.hand.unshift({ handle: "drawn", oracle_id: "land", counters: [], exiled: null, unexplained: [] });
  bot.library.push({ handle: "dealt:1:9:1:0", oracle_id: "land", counters: [], exiled: null, unexplained: [] });
  // The game's third player left; what they had taken went back.
  played.seats.pop();
  at("boss").controller = 0;
  const lost = (card: string, kind: string, source: string | null = "aura") => ({ at: { card }, kind, source });
  // With the second gone, the game's third player is the board's second.
  const second = structuredClone(started);
  second.seats.splice(1, 1);
  second.battlefield = second.battlefield.filter((p: { owner: number }) => p.owner !== 1);
  second.battlefield.find((p: { handle: string }) => p.handle === "boss").controller = 1;
  const without = keep({ ...second, step: "precombat_main", active: 1, round: 7 }, [], view.session, [0, 2]);
  assert.deepEqual([keep(sorted).moment, without.moment], [{ turn: "your turn 6", phase: "second main phase" }, { turn: "Seat 3's turn 7", phase: "first main phase" }]);
  assert.partialDeepStrictEqual(without.action.frame, { turn: 7, active: 3, objects: { boss: { controller: 3 } }, opponents: [{ defeated_turn: 7 }, { defeated_turn: 4 }, { defeated_turn: null, life: 12 }] });
  played.round = 8;
  const { action: { frame, made }, rows } = keep(played, [lost("bot", "temporary_effect"), lost("bot", "temporary_effect"), lost("e2", "delayed_trigger"), lost("e3", "delayed_trigger"), lost("deck", "play_permission")], view.session, [0, 1]);
  assert.deepEqual(rows.map((row) => `${row.count} ${row.title}: ${row.reason} ${row.source}`), ["1 Test Creature: An effect that would end later is lost. It stays under your control. Test Aura",
    "2 Golem: Something due to happen later won't. Test Aura", "1 A card in Opponent 1's library: Permission to play it is lost. null"], "alike rows are one, each card counted once, and a card you can't see stays unnamed");
  assert.partialDeepStrictEqual(frame, { turn: 8, day_night: "day", objects: { bot: { controller: 0, control: [0], covered: ["odd"] }, copy: { counters: { p1p1: 1 }, links: { rows: [{kind:"exiled",other:"trip"}] } } } });
  assert.deepEqual(frame.zones.battlefield.map((id) => frame.objects[id]!).filter((o) => o.token).map((o) => o.oracle_id), ["treasure", "creature", "treasure", made[0]!.oracle_id, made[0]!.oracle_id, "creature"], "the catalog's token, one made from the facts, or a copy of a card");
  assert.deepEqual([made.length, frame.opponents.map((o) => o.defeated_turn), frame.zones.library.length, frame.zones.hand], [1, [null, 4, 8], 2, ["spare", "y", "game:drawn"]], "a player who left is out, the added lands are gone, and a drawn card comes last");
  assert.deepEqual(keep(played, [], { ...view.session, cards: { ...view.session.cards, ...Object.fromEntries(made.map((card) => [card.oracle_id, card])) }, frame: { ...f, ...frame } as never }, [0, 1]).action, { type: "board", frame, made: [] }, "keeping it again changes nothing");
  token.colors = ["R"];
  assert.notEqual(keep(played, [], view.session, [0, 1]).action.frame.objects.gold!.oracle_id, "treasure", "a token that became another of its name isn't the old card");
  assert.deepEqual(at("heron").remembered, [{ chosen: "card_name", name: "Sol Ring" }]);
  // Cards that are copies: of a card's back with a choice, of the catalog's token, and one under another.
  const copyOf = (handle: string, of: object) => { at(handle).kind = { copy: { of, card: at(handle).kind.card.oracle_id } }; };
  copyOf("heron", { card: { oracle_id: "twoFaced" } });
  at("heron").back_face = true;
  copyOf("big", { token: { ...token, colors: [] } });
  copyOf("aura", { card: { oracle_id: "room" } });
  at("aura").marks = [{ name: "unlocked", half: "left" }];
  at("bot").merged[0].kind = { copy: { of: { card: { oracle_id: "walker" } }, card: "aura" } };
  const copies = keep(played, [], view.session, [0, 1]), again = start({ ...view.session, cards: { ...view.session.cards, ...Object.fromEntries(copies.action.made.map((card) => [card.oracle_id, card])) }, frame: { ...f, ...copies.action.frame } as never });
  assert.deepEqual(["heron", "big", "aura", "odd"].map((id) => copies.action.frame.objects[id]!.copied), ["twoFaced", "treasure", "room", "walker"]);
  assert.deepEqual(copies.rows, []);
  for (const handle of ["heron", "aura", "bot"]) {
    const { kind, back_face, remembered, marks, merged } = again.battlefield.find((p: { handle: string }) => p.handle === handle), was = at(handle);
    assert.deepEqual({ kind, back_face, remembered, marks, merged }, { kind: was.kind, back_face: was.back_face, remembered: was.remembered, marks: was.marks, merged: was.merged });
  }
  assert.deepEqual(view, before);
});

test("a merged pile goes to the rules engine whole, its cards are asked about under their own names, and it is left out or split as one", () => {
  const view = table([object("heron", "creature", { covered: ["boss", "down"], timestamp: 1 }), object("boss", "walker", { role: "commander", cast_count: 2 }), object("down", "twoFaced", { face_down: true }),
    object("aura", "aura", { attached_to: "heron", timestamp: 2 })], { battlefield: ["heron", "aura"] });
  const sent = (choices = NO_CHOICES) => { const board = boardStart(view.session, {}, choices); return { field: board.battlefield, commanders: (board.seats[0] as any).commanders }; };
  const row = (card: string, code: unknown) => fixRow(view, NO_CHOICES, { at: { card }, code } as never), labels = (card: string, code: unknown) => row(card, code).fixes.map((x) => x.label);
  const how = row("down", "face_down_kind_unknown"), under = { owner: 0, back_face: false };
  assert.deepEqual([how.title, how.card, how.fixes.find((x) => x.label === "Manifest")!.act], ["Front (face down)", "heron", { type: "face-down", ids: ["down"], face_down: true, kind: "manifest" }]);
  view.session.frame.objects.down!.face_down_kind = "manifest";
  const [said] = faceDownSaid(view, NO_CHOICES);
  assert.deepEqual([said!.name, said!.fixes[said!.now]!.label, said!.fixes.map((x) => x.act)], ["Front (face down)", "Manifest", how.fixes.map((x) => x.act)], "an answer can be changed where it was given");
  const whole = sent();
  assert.partialDeepStrictEqual(whole, { commanders: [{ card: "boss", casts: "2" }], field: [{ handle: "heron", unexplained: [], merged: [
    { handle: "boss", kind: { card: { oracle_id: "walker" } }, face_down: null, ...under }, { handle: "down", kind: { card: { oracle_id: "twoFaced" } }, face_down: "manifest", ...under }] }, { handle: "aura", attached_to: { permanent: "heron" } }] });
  const refused = row("boss", "cannot_merge"), out = refused.fixes[1]!.choose!(NO_CHOICES), [kept] = settled(view, out);
  assert.deepEqual([refused.title, refused.card, refused.key, labels("boss", "cannot_merge"), refused.fixes[0]!.act], ["Test Creature", "heron", row("down", "cannot_merge").key, ["Split pile", "Leave it out of this game"], { type: "split", id: "heron" }]);
  assert.deepEqual([sent(out).field.map((x) => [x.handle, x.attached_to]), sent(out).commanders, kept!.name, sent(kept!.undo(out)).field.length], [[["aura", null]], [], "Test Creature", 2]);
  assert.deepEqual([NO_CHOICES, out].map((choices) => commanderless(view, choices)), [false, true], "only a game without the commander says what that costs");
  assert.deepEqual([row("boss", "remembers_x").title, labels("boss", "remembers_x")], ["Test Walker", ["Split pile", "Leave it out of this game"]]);
  const two = table([object("top", "creature", { covered: ["hall"] }), object("hall", "room"), object("heron", "creature", { covered: ["boss"] }), object("boss", "walker", { role: "commander" })], { battlefield: ["top", "heron"] });
  const legend = fixRow(two, NO_CHOICES, { at: { card: "top" }, code: { same_legend: { with: ["heron"] } } } as never);
  assert.deepEqual([boardStart(two.session, {}, NO_CHOICES).battlefield[0]!.marks.map((mark) => mark.half), legend.fixes.map((x) => x.label)], [["left", "right"], ["The card", "The commander"]]);
  two.session.frame.objects.heron = object("heron", "creature", { copied: "walker" });
  assert.deepEqual(fixRow(two, NO_CHOICES, { at: { card: "top" }, code: { same_legend: { with: ["heron"] } } } as never).fixes.map((x) => x.label), ["The card", "The copy (Test Creature)"]);
  const copies = table([object("a", "walker", { token: true }), object("b", "walker", { token: true, face_down: true })], { battlefield: ["a", "b"] });
  const on = (card: string, code: unknown) => fixRow(copies, NO_CHOICES, { at: { card }, code } as never).fixes;
  assert.deepEqual([on("a", { same_legend: { with: ["b"] } })[0]!.act, on("b", "status_not_allowed").map((x) => x.label)], [{ type: "remove-token", ids: ["b"] }, ["Turn face up", "Remove token"]], "a token copy goes as a token");
});

test("Fix all makes every clear fix once, in one step, takes nothing twice, and leaves what only the player knows", () => {
  const goblin = { token: true, counters: {} }, view = table([object("t1", "treasure", goblin), object("t2", "treasure", goblin), object("big", "creature", { damage: 5, attacking: 1 }), object("aura", "aura"), object("odd", "sorcery"), object("land", "land"),
    object("lone", "creature", { attacking: 1 })], { battlefield: ["t1", "t2", "big", "aura", "odd", "land", "lone"] }, [opponent(1)]);
  view.session.frame.effects = [{ id: "e", text: "Can't block", cards: ["odd", "lone"], seats: [], ends: "turn", tone: "bad", source: null, controller: 0 }] as never;
  const note = { unexplained: { fact: "note" } }, attacking = { unexplained: { fact: "attacking" } };
  const rows = fixRows(view, NO_CHOICES, [["t1", "token_not_loaded"], ["t2", "token_not_loaded"], ["big", attacking], ["big", "remembers_x"], ["odd", "zone_not_allowed"], ["odd", note], ["lone", note], ["lone", attacking],
    ["aura", { remembers_choice: { asks: [] } }], ["aura", { remembers_exiled_card: { ask: [] } }], ["aura", "controller_mismatch"], ["land", { unexplained: { fact: "opening_hand" } }]] .map(([card, code]) => ({ at: { card }, code }) as never));
  const plan = fixAll(view, rows), said = plan.lines.map((x) => `${x.count} ${x.title}: ${x.label}${x.loses ? " (gone)" : ""}`);
  assert.deepEqual([rows.length, plan.rows, said], [12, 8, ["1 Test Creature: Leave it out of this game (gone)", "2 Treasure: Remove token (gone)", "1 Test Sorcery: Move to graveyard (gone)", "1 Test Sorcery: Clear effect", "1 Test Creature: Stop attacking"]]);
  assert.deepEqual([[...plan.choose(NO_CHOICES).removed], (plan.act as { actions: object[] }).actions], [["big"], [{ type: "effect-remove", ids: ["e"] }, { type: "remove-token", ids: ["t1"] }, { type: "remove-token", ids: ["t2"] }, { type: "move", ids: ["odd"], zone: "graveyard" },
    { type: "attack", ids: ["lone"], defender: null }]]);
});

test("a Clone nobody knows the copy of is asked what it copied, and one the game refuses as a copy is played as itself", () => {
  const view = table([object("clone", "clone", { role: "commander" }), object("bear", "creature"), object("land", "land"), object("other", "clone", { copied: "twoFaced", face: 1 }), object("hidden", "creature", { face_down: true })],
    { battlefield: ["clone", "bear", "land", "other", "hidden"] }), { objects } = view.session.frame;
  view.session.cards = { ...cards, clone: { oracle_id: "clone", name: "Clone", type_line: "Creature — Shapeshifter", oracle_text: "You may have this creature enter as a copy of any creature on the battlefield.", power: "0", toughness: "0", faces: [] } };
  const row = (card: string, code: unknown) => fixRow(view, NO_CHOICES, { at: { card }, code } as never), labels = (card: string, code: unknown) => row(card, code).fixes.map((x) => x.label);
  const dies = row("clone", { would_die: { reason: "zero_toughness" } }), leave = "Leave it out of this game", itself = { type: "copied", id: "other", oracle_id: null };
  assert.deepEqual([dies.fixes.map((x) => x.label), dies.fixes[1]!.act, fixAll(view, [dies]).rows], [["It copied Test Creature", "It copied Back", "Move to graveyard", leave], { type: "copied", id: "clone", oracle_id: "twoFaced", face: 1 }, 0]);
  const refused = row("other", "copy_not_loaded");
  assert.deepEqual([refused.fixes.map((x) => x.label), refused.fixes[0]!.act, fixAll(view, [refused]).act], [["Play it as itself", leave], itself, { type: "batch", actions: [itself] }]);
  Object.assign(objects.bear!, { copied: "clone", counters: { p1p1: 1 } });
  assert.equal(cardMaker(view, options)("bear").liveStats, "1/1", "counters change the size it copied");
  delete objects.bear!.copied;
  assert.deepEqual([publicNames(view)("other"), cardMaker(view, options)("other").marks!.map((mark) => mark.label)], ["Clone", ["Copy of Back"]]);
  for (const code of ["card_not_supported", "token_not_loaded", "token_size_unknown"]) assert.deepEqual(labels("other", code), ["Play it as itself", leave], "it is the copied card the game can't load");
  objects.other!.face_down = true;
  assert.deepEqual(labels("other", "status_not_allowed"), ["Turn face up", "Play it as itself", leave]);
  Object.assign(objects.other!, { face_down: false, face: 0, copied: "aura", attached_to: "bear" });
  assert.deepEqual([labels("other", "illegal_attachment"), labels("other", "status_not_allowed")], [["Move to graveyard"], [leave]], "a copy of an Aura is one");
});

test("the cards a permanent exiled are ticked from the engine's list, sent only while they fit, and come back with the board", () => {
  const view = table([object("ring", "land"), object("light", "land"), object("x", "creature"), object("y", "creature"), object("z", "walker"), object("down", "creature", { face_down: true })],
    { battlefield: ["ring", "light"], exile: ["x", "y", "z"] }), f = view.session.frame, field = f.zones.battlefield;
  const row = (card: string, ask: string[] | null, choices = NO_CHOICES) => fixRow(view, choices, { at: { card }, code: { remembers_exiled_card: { ask } } });
  const labels = (ask: string[] | null) => row("ring", ask).fixes.map((x) => x.label), leave = "Leave it out of this game";
  const first = row("ring", ["x", "y", "z"]), choices = first.pick!.choose(["x", "z"]).choose!(NO_CHOICES);
  const sent = (picked = choices) => boardStart(view.session, {}, picked).battlefield.map((x) => x.links?.map(l => l.other) ?? (x.nothing_exiled ? [] : null));
  assert.deepEqual([first.pick!.cards.map((x) => x.name), labels([]), labels(null)], [["Test Creature (1)", "Test Creature (2)", "Test Walker"], ["Nothing", leave], [leave]]);
  assert.equal(fixRows(view, NO_CHOICES, ["remembers_x", { remembers_exiled_card: { ask: null } }].map((code) => ({ at: { card: "ring" }, code }) as never)).length, 1, "one row where leaving it out is all there is");
  assert.deepEqual([sent(), row("light", ["x", "y", "z"], choices).pick!.cards.map((x) => x.id), sent(settled(view, choices)[0]!.undo(choices))], [[["x", "z"], null], ["y"], [null, null]]);
  assert.deepEqual(sent(first.fixes[0]!.choose!(choices)), [[], null]);
  f.objects.ring!.links = { rows: [{ kind: "paired", other: "light" }], known: false, controller: 0, shown: shownBy(f, "ring") };
  const paired = (answer: typeof choices) => boardStart(view.session, {}, answer).battlefield[0]!;
  assert.deepEqual([paired(NO_CHOICES).links, paired(NO_CHOICES).nothing_exiled, paired(first.fixes[0]!.choose!(choices)).nothing_exiled],
    [[{ kind: "paired", other: "light" }], undefined, true]);
  delete f.objects.ring!.links;
  f.zones.exile.push("down");
  assert.deepEqual(labels([]), [leave], "it may have exiled the face-down card, so it isn't said to have exiled nothing");

  const start = (removed: string[] = []) => JSON.parse(JSON.stringify(boardStart(view.session, {}, { ...choices, removed: new Set(removed) })));
  const keep = (dropped: object[] = [], started = start()) => keepBoard({ session: view.session, started, kept: { board: started, seats: [0], dropped } as never, seats: [0], cards: {}, printings: {}, decks: {}, game: "game", newId: () => "new" }).action.frame;
  assert.deepEqual([keep([{ at: { card: "down" }, kind: "linked_exile", source: "land" }]), keep([], start(["x"]))].map((frame) => frame.objects.ring!.links), [undefined, undefined], "one that also exiled a face-down card, or one left out, is asked about again");
  Object.assign(f, keep());
  assert.deepEqual(sent(NO_CHOICES), [["x", "z"], null], "starting again doesn't ask");
  f.zones.exile = f.zones.exile.filter((id) => id !== "x");
  assert.deepEqual([sent(), sent(NO_CHOICES)], [[["z"], null], [["z"], null]], "a card that left exile is dropped");
  f.objects[field[0]!]!.face_down = true;
  assert.deepEqual([sent(), settled(view, choices)], [[null, null], []], "a permanent that changed is asked about again");
});
