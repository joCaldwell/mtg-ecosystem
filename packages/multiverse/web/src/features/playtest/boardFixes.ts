import { MAX_OPPONENTS, playedCard, predict } from "@mtg-ecosystem/deck-builder/playtest";
import { MANA_NAMES } from "@multiverse/game-ui/badges";
import type { BoardRefusal, PlaytestAction, PlaytestView, TableObject, Zone } from "../../api/client.ts";
import { dealtCards, effectAsked, engineCounter, exiledBy, hasType, leftOut, liveSeats, looseEffect, permanentOf, pileCards, rememberedBy, saidNoEffect, seatMode, shownBy, type BoardChoices, type Chosen, type FaceDownKind, type Remembered } from "./boardStart.ts";
import { faceOf } from "../../domain/table.ts";
import type { NameFilter } from "./cardNames.ts";
import { resolvesInto } from "./playPicks.ts";
import { commanderIn, counterLabel, playedName, playerState, publicNames, seatName } from "./playModel.ts";

// What the rules engine refuses of a table, in the player's words, each with
// what settles it: an edit of the playtest, or a choice for this game alone.
type Code = BoardRefusal["code"];
type Named = Extract<Code, string>;
type Detailed = Exclude<Code, string>;
type KeyOf<T> = T extends unknown ? keyof T : never;
type DetailOf<K extends PropertyKey> = Detailed extends infer T ? T extends Record<K, infer D> ? D : never : never;
type Fact = DetailOf<"unexplained">["fact"];

export interface Fix {
  label: string;
  act?: PlaytestAction;
  choose?: (choices: BoardChoices) => BoardChoices;
  /** It leaves a card out of this game. */
  out?: true;
}
interface Answer {
  reason: string;
  /** One is a button; several are asked for with `ask`; none is left to the player. */
  fixes: Fix[];
  ask?: string;
  /** Only the player knows, or may decide: "Fix all" leaves it, however few its fixes. */
  question?: true;
  /** Cards to tick, any number of them, beside the fixes. */
  pick?: { cards: { id: string; name: string }[]; choose: (ids: string[]) => Fix };
  /** Any card's name that fits, or a number in this range, beside the fixes. */
  name?: { filter: NameFilter; choose: (name: string) => Fix };
  number?: { minimum: string; maximum: string | null; choose: (number: string) => Fix };
}
/** Whose card it is, if not yours. */
export interface Owner { seat: number; name: string }
export interface FixRow extends Answer {
  key: string;
  title: string;
  from?: Owner;
  /** The table's object it is about, if the playtest has it. */
  card?: string;
  /** The playtest seat it is about. */
  seat?: number;
}
/** What a refusal is about. A dealt deck's card has no object. */
interface Subject { view: PlaytestView; choices: BoardChoices; id: string | null; obj: TableObject | null; seat: number | null }

const FACE_DOWN_KINDS: readonly { kind: FaceDownKind; label: string }[] = [
  { kind: "morph", label: "Morph" }, { kind: "manifest", label: "Manifest" }, { kind: "disguise", label: "Disguise" }, { kind: "cloak", label: "Cloak" },
];
const PRINTED = /^-?\d+$/;
/** The most tokens a board start may hold (`BOARD_TOKENS`), and cards one player owns (`OWNED_LIMIT`). */
const TOKENS = 256, OWNED = 100;

const plus = (set: ReadonlySet<string>, id: string) => new Set([...set, id]);
const leaveOut = (id: string, label = "Leave it out of this game"): Fix => ({ label, out: true, choose: (c) => ({ ...c, removed: plus(c.removed, id) }) });
const zoneOf = (s: Subject): Zone | null => {
  const zones = s.view.session.frame.zones;
  return (Object.keys(zones) as Zone[]).find((zone) => zones[zone].includes(permanentOf(s.view.session.frame, s.id!))) ?? null;
};
/** What it plays as: every question about a permanent is about the card it copies, if any. */
const played = (s: Subject) => playedCard(s.view.session.cards, s.obj!);
const face = (s: Subject) => faceOf(played(s), s.obj!.face);
const remove = (s: Subject, reason: string): Answer => ({ reason, fixes: s.id ? [leaveOut(s.id)] : [] });
/** A pile settles whole: taken apart, its cards are asked about one by one. */
const apart = (id: string, reason: string): Answer => ({ reason, ask: "Choose a fix", question: true, fixes: [{ label: "Split pile", act: { type: "split", id } }, leaveOut(id)] });
/** A card's name; one face down under another shows its own only in your pile. */
function nameIn(view: PlaytestView): (id: string) => string {
  const f = view.session.frame, name = publicNames(view);
  return (id) => {
    const top = permanentOf(f, id);
    return top === id || !f.objects[id]!.face_down ? name(id) : f.objects[top]!.controller ? "Face-down card" : `${name(id)} (face down)`;
  };
}
/** A card's owner as the table names them, with the deck once several bots have one. */
function ownerOf(view: PlaytestView, choices: BoardChoices, id: string): { from?: Owner } {
  const f = view.session.frame, inDeal = Object.entries(choices.deals).find(([, deal]) => dealtCards(deal).some((card) => card.handle === id));
  const seat = f.objects[id]?.owner ?? Number(inDeal?.[0] ?? 0);
  if (!seat) return {};
  const deck = (n: number) => seatMode(f, n, choices) === "bot" ? (f.opponents[n - 1]!.deck ?? choices.deals[n]?.deck)?.name : undefined;
  const several = liveSeats(f).slice(1).filter(deck).length > 1;
  return { from: { seat, name: several && deck(seat) ? `${seatName(view, seat)}, ${deck(seat)}` : seatName(view, seat) } };
}
/** Your things first, then each other player's under their name. */
export function byOwner<T extends { from?: Owner }>(all: readonly T[]): { from: Owner | undefined; mine: T[] }[] {
  const seats = [...new Set(all.map(({ from }) => from?.seat ?? 0))].sort((a, b) => a - b);
  return seats.map((seat) => { const mine = all.filter(({ from }) => (from?.seat ?? 0) === seat); return { from: mine[0]!.from, mine }; });
}
/** Cards by name; those that share one say whose they are, then which. */
function toTick(view: PlaytestView, ids: readonly string[]): { id: string; name: string }[] {
  const { objects } = view.session.frame, name = nameIn(view), owner = (id: string) => objects[id]!.owner;
  const owned = ids.map((id) => ids.some((other) => name(other) === name(id) && owner(other) !== owner(id)) ? `${name(id)}, ${owner(id) ? seatName(view, owner(id)) : "yours"}` : name(id));
  return ids.map((id, i) => ({ id, name: owned.indexOf(owned[i]!) === owned.lastIndexOf(owned[i]!) ? owned[i]! : `${owned[i]} (${owned.slice(0, i + 1).filter((other) => other === owned[i]).length})` }));
}
/** A card put down by hand whose own text makes it a copy: of a permanent that
 * text could name, which only the player knows. */
function whatCopied(s: Subject): Answer | null {
  const { id, obj, view } = s, { frame: f, cards } = view.session;
  if (!id || !obj || obj.token || obj.face_down || obj.copied !== undefined || obj.covered) return null;
  const what = /\bcopy of\b([^.]*)/i.exec(face(s).oracle_text ?? "")?.[1];
  if (what === undefined) return null;
  const could = ({ type_line }: { type_line?: string | null }) => /\bpermanent\b/i.test(what) ? !(/\bnonland\b/i.test(what) && /\bLand\b/.test(type_line ?? ""))
    : ["Artifact", "Creature", "Enchantment", "Land", "Planeswalker"].some((type) => new RegExp(`\\b${type}\\b`, "i").test(what) && new RegExp(`\\b${type}\\b`).test(type_line ?? ""));
  // A copy of a copy is a copy of what that one copies (CR 707.3).
  const others = f.zones.battlefield.map((other) => f.objects[other]!).filter((o) => !o.face_down && playedCard(cards, o).oracle_id !== obj.oracle_id && could(faceOf(playedCard(cards, o), o.face)));
  const kinds = new Map(others.map((o) => [playedName(cards, o), o]));
  return !kinds.size ? null : { reason: `It is ${face(s).power}/0 unless it copied something.`, ask: "Choose a fix", question: true,
    fixes: [...[...kinds].map(([name, o]): Fix => ({ label: `It copied ${name}`, act: { type: "copied", id, oracle_id: playedCard(cards, o).oracle_id, face: o.face } })), bury(s), leaveOut(id)] };
}
/** Off the battlefield for good: a card to its owner's graveyard, a token gone. */
const bury = (s: Subject): Fix => s.obj?.token ? { label: "Remove token", act: { type: "remove-token", ids: [s.obj.id] } }
  : s.obj ? { label: "Move to graveyard", act: { type: "move", ids: [s.obj.id], zone: "graveyard" } } : leaveOut(s.id!);
/** Several permanents gone at once. A pile goes whole, so a token in one moves as a card does. */
const putAway = (f: PlaytestView["session"]["frame"], ids: string[]): PlaytestAction => ids.every((id) => f.objects[id]?.token && !f.objects[id].covered)
  ? { type: "remove-token", ids } : { type: "move", ids, zone: "graveyard" };
const dropCounters = (obj: TableObject, keys: readonly string[]): PlaytestAction =>
  ({ type: "batch", actions: keys.map((name) => ({ type: "counter" as const, ids: [obj.id], name, delta: -obj.counters[name]! })) });
const seatArg = (s: Subject) => s.seat ? { seat: s.seat } : {};
const state = (s: Subject) => playerState(s.view, s.seat ?? 0);
const whose = (s: Subject) => s.seat ? "Their" : "Your";
const tokenGone = (s: Subject, reason: string): Answer => asCopy(s) ?? { reason, fixes: s.obj ? [bury(s)] : [] };
const turnUp = (obj: TableObject): Fix => ({ label: "Turn face up", act: { type: "face-down", ids: [obj.id], face_down: false } });
const asItself = (obj: TableObject): Fix => ({ label: "Play it as itself", act: { type: "copied", id: obj.id, oracle_id: null } });
/** What a card copies can't be loaded: the card itself is still the player's. */
const asCopy = ({ obj, view }: Subject): Answer | null => {
  if (obj?.copied === undefined) return null;
  const f = view.session.frame, pile = f.objects[permanentOf(f, obj.id)]?.covered;
  return { reason: `The game can't start with it as a copy of ${playedName(view.session.cards, obj)}${pile ? " in a pile" : ""}.`, ask: "Choose a fix", fixes: [asItself(obj), leaveOut(obj.id)] };
};
const askFaceDown = (s: Subject, reason: string): Answer => s.obj?.token ? {
  // CR 111.6: a token isn't a card, so nothing the game knows turns one down.
  reason: "The game can't start with a face-down token.", ask: "Choose a fix",
  fixes: [turnUp(s.obj), bury(s)],
} : s.obj?.copied !== undefined ? {
  reason: "The game can't start with a face-down copy.", ask: "Choose a fix", fixes: [turnUp(s.obj), asItself(s.obj), leaveOut(s.obj.id)],
} : ({
  // Said once: the playtest keeps it on the card.
  reason, ask: "Choose how", fixes: turnedDown(s.id!),
});
const turnedDown = (id: string): Fix[] => FACE_DOWN_KINDS.map(({ kind, label }) => ({ label, act: { type: "face-down", ids: [id], face_down: true, kind } }));
/** The engine's question about a remembered choice. A new kind of answer fails
 * the typecheck in these two. */
function asked(kind: Chosen["chosen"]): { reason: string; ask: string } {
  switch (kind) {
    case "color": return { reason: "Which color was chosen?", ask: "Choose a color" };
    case "creature_type": return { reason: "Which creature type was chosen?", ask: "Choose a type" };
    case "card_type": return { reason: "Which card type was chosen?", ask: "Choose a type" };
    case "land_type": return { reason: "Which land type was chosen?", ask: "Choose a type" };
    case "number": return { reason: "Which number was chosen?", ask: "Choose a number" };
    case "parity": return { reason: "Was odd or even chosen?", ask: "Choose one" };
    case "card_name": return { reason: "Which card was named?", ask: "Choose a card" };
    case "word": return { reason: "Which was chosen?", ask: "Choose one" };
  }
}
function answerWords(answer: Chosen): { label: string; what: string } {
  switch (answer.chosen) {
    case "color": return { label: MANA_NAMES[answer.color], what: `Chosen color: ${MANA_NAMES[answer.color]}` };
    case "creature_type": return { label: answer.kind, what: `Chosen creature type: ${answer.kind}` };
    case "card_type": { const kind = answer.kind[0]!.toUpperCase() + answer.kind.slice(1); return { label: kind, what: `Chosen card type: ${kind}` }; }
    case "land_type": return { label: answer.kind, what: `Chosen land type: ${answer.kind}` };
    case "number": return { label: answer.number, what: `Chosen number: ${answer.number}` };
    case "parity": { const said = answer.odd ? "Odd" : "Even"; return { label: said, what: `Chosen: ${said}` }; }
    case "card_name": return { label: answer.name, what: `Named card: ${answer.name}` };
    case "word": return { label: answer.word, what: `Chosen: ${answer.word}` };
  }
}
/** A player who is out of the game at once: an opponent may simply be out. */
const lost = (s: Subject, reason: string, back: Fix | null): Answer => ({
  reason, ask: "Choose a fix",
  fixes: [...(back ? [back] : []), ...(s.seat ? [{ label: "Take them out", act: { type: "out" as const, seat: s.seat } }] : [])],
});

/** A mark a card can't have, and what clears it. The engine doesn't say which
 * mark it refused, so the player picks when a permanent wears several. */
function wrongMark(s: Subject): Answer {
  const { obj, view } = s;
  if (!obj) return remove(s, "It has something the rules don't allow.");
  const f = view.session.frame, card = played(s), zone = zoneOf(s), ids = [obj.id];
  const counters = Object.keys(obj.counters);
  if (zone !== "battlefield") {
    if (obj.foretold) return { reason: "This card can't be foretold.", fixes: [faceUp(obj)] };
    const loose = zone === "exile" ? counters.filter((key) => key === "loyalty") : counters;
    return loose.length ? { reason: "It can't have these counters here.", fixes: [{ label: "Remove counters", act: dropCounters(obj, loose) }] }
      : remove(s, "It has a mark this card can't have.");
  }
  if (obj.face_down && obj.copied !== undefined) return askFaceDown(s, "");
  const marks: Answer[] = [];
  if (obj.face > 0) marks.push({ reason: "It can't be on this face.", fixes: [{ label: "Turn to its front", act: { type: "edit", id: obj.id, face: 0 } }] });
  if ((obj.attached_to || obj.attached_player !== undefined) && (obj.face_down || !["Aura", "Equipment"].some((type) => hasType(card, type))))
    marks.push({ reason: "Only an Aura or Equipment can be attached.", fixes: [{ label: "Detach", act: { type: "attach", id: obj.id, host: null } }] });
  if (obj.class_level) marks.push({ reason: "It can't have this Class level.", fixes: [{ label: "Clear level", act: { type: "class-level", id: obj.id, level: 1 } }] });
  if (obj.prepared) marks.push({ reason: "It can't be prepared.", fixes: [{ label: "Clear prepared", act: { type: "prepared", ids, prepared: false } }] });
  if (obj.monstrous) marks.push({ reason: "It can't be monstrous.", fixes: [{ label: "Clear monstrous", act: { type: "monstrous", ids, monstrous: false } }] });
  if (marks.length) return marks.length === 1 ? marks[0]! : { reason: "It has a mark it can't have.", ask: "Clear one", fixes: marks.flatMap((mark) => mark.fixes) };
  if (obj.face_down) return askFaceDown(s, "This card can't be face down that way.");
  if (obj.phased_out) return { reason: "It can't be phased out like this.", fixes: [{ label: "Phase in", act: { type: "phasing", ids, phased_out: false } }] };
  return remove(s, "It has a mark it can't have.");
}
/** A Ring-bearer whose controller was never tempted, or has another (CR 701.54a). */
function ringTrouble({ view, obj }: Subject): Answer | null {
  const f = view.session.frame, seats = liveSeats(f), chose = obj && seats.find((seat) => playerState(view, seat).ring_bearer === obj.id);
  if (!obj || chose === undefined || chose === null) return null;
  const by = obj.controller, who = by ? seatName(view, by) : "You", clear: Fix = { label: "Clear Ring-bearer", act: { type: "ring-bearer", seat: chose, id: null } };
  const rival = seats.map((seat) => playerState(view, seat).ring_bearer).find((id) => id && id !== obj.id && f.objects[id]?.controller === by);
  if (rival) return { reason: `${who} can have only one Ring-bearer, and ${publicNames(view)(rival)} is one too.`, question: true, fixes: [clear] };
  return playerState(view, by).temptations ? null : { reason: `It is a Ring-bearer, but the Ring never tempted ${by ? who : "you"}.`, ask: "Choose a fix",
    fixes: [{ label: "Tempted once", act: { type: "temptations", seat: by, delta: 1 } }, clear] };
}
/** Face up in exile: a card turns up as it leaves, so it leaves and comes back in one step. */
const faceUp = (obj: TableObject): Fix => ({ label: "Turn face up", act: { type: "batch", actions: [
  { type: "move", ids: [obj.id], zone: "graveyard" }, { type: "move", ids: [obj.id], zone: "exile" }] } });

/** Something the table shows that a rules game can't start with. */
const FACTS: { [F in Fact]: (s: Subject) => Answer } = {
  power_toughness_set: (s) => {
    const { obj } = s, now = obj && [obj.power, obj.toughness], printed = obj && face(s);
    const plain = obj && !obj.face_down && !Object.keys(obj.counters).length && PRINTED.test(printed?.power ?? "") && PRINTED.test(printed?.toughness ?? "");
    const both = now?.every((side) => side !== null);
    return { reason: both ? `You set its power and toughness to ${now!.join("/")}.` : "You set its power or toughness by hand.",
      fixes: obj ? [{ label: plain ? `Use printed ${printed!.power}/${printed!.toughness}` : "Use calculated stats", act: { type: "edit", id: obj.id, power: null, toughness: null } }] : [] };
  },
  note: (s) => {
    const notes = (s.view.session.frame.effects ?? []).filter((e) => s.id ? e.cards.includes(s.id) : s.seat !== null ? e.seats.includes(s.seat) : looseEffect(s.view.session.frame, s.choices, e));
    return { reason: `The game can't read your ${notes.length === 1 ? `effect “${notes[0]!.text}”` : "effects"}.`,
      fixes: [{ label: notes.length === 1 ? "Clear effect" : "Clear effects", act: { type: "effect-remove", ids: notes.map((e) => e.id) } }] };
  },
  keyword_given: (s) => {
    const name = state(s).keywords[0]!;
    return { reason: `You gave ${s.seat ? "them" : "yourself"} ${name} by hand.`, fixes: [{ label: `Clear ${name}`, act: { type: "toggle-keyword", name, seat: s.seat! } }] };
  },
  top_card_revealed: (s) => ({ reason: `${whose(s)} top card is kept revealed by hand.`, fixes: [{ label: "Stop revealing", act: { type: "top-revealed", value: false, ...seatArg(s) } }] }),
  on_stack: (s) => {
    const { session } = s.view, top = session.frame.zones.stack.at(-1);
    return { reason: "The game starts with an empty stack.", question: true, fixes: top ? [{ label: "Resolve top", act: { type: "move", ids: [top], zone: resolvesInto(session, top), intent: "resolve" } }] : [] };
  },
  attacking: (s) => ({ reason: "The game can't start during an attack.", fixes: [{ label: "Stop attacking", act: { type: "attack", ids: [s.id!], defender: null } }] }),
  blocking: (s) => ({ reason: "The game can't start during a block.", fixes: [{ label: "Stop blocking", act: { type: "block", ids: [s.id!], attackers: null } }] }),
  opening_hand: (s) => ({ reason: `${whose(s)} opening hand isn't kept yet.`, question: true, fixes: [{ label: "Keep hand", act: { type: "keep", ...seatArg(s) } }] }),
  emblem: (s) => {
    const { frame: f, cards } = s.view.session;
    const ids = f.zones.command.filter((id) => { const o = f.objects[id]!, card = cards[o.oracle_id]!; return o.owner === s.seat && card.emblem && !/^The Ring\b/.test(card.name); });
    return { reason: "The game can't use emblems yet.", fixes: [{ label: ids.length === 1 ? "Remove emblem" : "Remove emblems", act: { type: "remove-token", ids } }] };
  },
  companion: (s) => {
    const { frame: f } = s.view.session;
    return { reason: "The game can't use a companion yet.", fixes: [{ label: "Put companion in hand", act: { type: "move", ids: f.zones.companion.filter((id) => f.objects[id]!.owner === s.seat), zone: "hand" } }] };
  },
  initiative: (s) => ({ reason: "The game can't use the initiative yet.", fixes: [{ label: "Clear initiative", act: { type: "designation", name: "initiative", value: false, ...seatArg(s) } }] }),
  dungeon: (s) => remove(s, "The game can't use dungeons yet."),
};

/** Every refusal the engine has. A new one fails the typecheck here. */
const ANSWERS: { [K in Named]: (s: Subject) => Answer } & { [K in KeyOf<Detailed>]: (s: Subject, detail: DetailOf<K>) => Answer } = {
  card_not_supported: (s) => asCopy(s) ?? remove(s, "The game can't use this card yet."),
  zone_not_allowed: (s) => {
    if (s.obj && zoneOf(s) === "command") return { reason: "Only a commander can be in the command zone.", ask: "Move it to",
      fixes: (["hand", "graveyard", "exile"] as const).map((zone) => ({ label: { hand: "Hand", graveyard: "Graveyard", exile: "Exile" }[zone], act: { type: "move", ids: [s.id!], zone } })) };
    const instant = s.obj && /\bInstant\b/.test(face(s).type_line ?? "");
    return { reason: `${instant ? "An instant" : "A sorcery"} can't be on the battlefield.`, fixes: [bury(s)] };
  },
  status_unknown: (s) => ({ reason: "The game must know if it is monstrous.", ask: "Is it?", fixes: s.obj ? [true, false].map((monstrous) => ({
    label: monstrous ? "Monstrous" : "Not monstrous", act: { type: "monstrous", ids: [s.obj!.id], monstrous } })) : [] }),
  controller_mismatch: (s) => ({ reason: "A card here says another player controls it.", ask: "Who controls it?", question: true,
    fixes: s.obj ? liveSeats(s.view.session.frame).filter((seat) => seat !== s.obj!.controller).map((seat) => ({ label: seatName(s.view, seat), act: { type: "control", ids: [s.obj!.id], seat } })) : [] }),
  not_main_phase: (s) => {
    const late = s.view.session.frame.phase === "end";
    return { reason: "The game starts in a main phase.", fixes: [{ label: late ? "Go to Main 2" : "Go to Main", act: { type: "phase", phase: late ? "main2" : "main" } }] };
  },
  out_of_turn_range: () => ({ reason: "The turn number is too high.", fixes: [] }),
  face_down_kind_unknown: (s) => askFaceDown(s, "How was it turned face down?"),
  remembers_paid_cost: (s) => remove(s, "It depends on what was paid for it."),
  remembers_exiled_card: (s, { ask }) => {
    const { id, obj, view, choices } = s, f = view.session.frame;
    // Without a list no answer can load.
    if (!id || !obj || !ask) return remove(s, "It depends on a card it exiled.");
    const shown = shownBy(f, id), exiled = (cards: string[]): Fix => ({ label: "Nothing", choose: (c) => ({ ...c, exiledWith: { ...c.exiledWith, [id]: { cards, shown } } }) });
    // One that can name no card may have exiled a face-down one, as hideaway does.
    // A foretold card's owner put it there (CR 702.143a).
    const hidden = f.zones.exile.some((card) => { const o = f.objects[card]!; return o.face_down && !o.foretold && [obj.owner, obj.controller].includes(o.owner) && !leftOut(f, choices, card); });
    if (!ask.length && hidden) return remove(s, "The game can't be told which face-down card it exiled.");
    // Only one permanent exiled a card, so another's isn't offered.
    const taken = new Set(f.zones.battlefield.flatMap((other) => other === id ? [] : exiledBy(f, choices, other) ?? [])), free = ask.filter((card) => !taken.has(card));
    return { reason: "Which cards did it exile?", question: true, ask: free.length ? "Choose cards" : "Choose a fix", fixes: [exiled([]), leaveOut(id)],
      ...(free.length ? { pick: { cards: toTick(view, free), choose: exiled } } : {}) };
  },
  remembers_x: (s) => remove(s, "It depends on the X chosen for it."),
  remembers_effect: (s) => {
    const { id, obj } = s;
    if (!id || !obj) return remove(s, "It depends on something that happened earlier.");
    const said = effectAsked(s.view.session.frame, id);
    return { reason: "Is something it did still going on (something it took, a card it lets you play), or was it unearthed?", question: true, ask: "Choose an answer",
      fixes: [{ label: "No", choose: (c) => ({ ...c, noEffect: { ...c.noEffect, [id]: said } }) }, leaveOut(id)] };
  },
  remembers_choice: (s, { asks }) => {
    const { id, obj, view, choices } = s;
    if (!id || !obj) return remove(s, "It depends on a choice made as it entered.");
    const shown = shownBy(view.session.frame, id), kept = rememberedBy(view.session.frame, choices, id);
    // Answers that settled nothing are asked for again from the first.
    const given = kept && kept !== "nothing" && kept.length < asks.length ? kept : [];
    const next = asks[given.length], answers = (next?.ask === "listed" ? next.answers : []) as Chosen[], kind = next?.ask === "listed" ? answers[0]?.chosen : next?.ask, question = kind ? asked(kind) : { reason: "It depends on a choice made as it entered.", ask: "Choose a fix" };
    const fix = (label: string, answer: Remembered): Fix => ({ label, choose: (c) => ({ ...c, remembered: { ...c.remembered, [id]: { answer, shown } } }) });
    const typed = next?.ask === "card_name" ? { name: { filter: next.filter, choose: (name: string) => fix(name, [...given, { chosen: "card_name", name }]) } }
      : next?.ask === "number" ? { number: { minimum: String(next.minimum), maximum: next.maximum == null ? null : String(next.maximum), choose: (number: string) => fix(number, [...given, { chosen: "number", number }]) } } : {};
    // `nothing_chosen` settles every such row, whatever the engine can list.
    return { ...question, ...typed, question: true, fixes: [...answers.map((answer) => fix(answerWords(answer).label, [...given, answer])), fix("Nothing was chosen", "nothing"), leaveOut(id)] };
  },
  copy_not_loaded: (s) => asCopy(s) ?? remove(s, "The game can't start with it as a copy."),
  cannot_merge: (s) => apart(s.id!, "The game can't merge these cards."),
  token_not_loaded: (s) => tokenGone(s, "The game can't make this token yet."),
  token_size_unknown: (s) => tokenGone(s, "This token's size isn't a fixed number."),
  too_many_tokens: (s) => {
    const { frame: f } = s.view.session, name = nameIn(s.view), kinds = new Map<string, string[]>();
    for (const id of f.zones.battlefield.flatMap((top) => pileCards(f, top))) if (f.objects[id]!.token) kinds.set(name(id), [...(kinds.get(name(id)) ?? []), id]);
    const over = Math.max(1, [...kinds.values()].flat().length - TOKENS);
    return { reason: `The game holds ${TOKENS} tokens.`, ask: "Remove some", question: true, fixes: [...kinds].map(([label, ids]) => ({
      label: `${Math.min(over, ids.length)} ${label}`, act: { type: "remove-token", ids: ids.slice(-over) } })) };
  },
  too_many_cards: (s) => {
    const { frame: f, cards } = s.view.session, own = new Map<string, string>();
    for (const c of s.choices.deals[s.seat!]?.library ?? []) if (!s.choices.removed.has(c.handle)) own.set(c.name, c.handle);
    for (const zone of ["battlefield", "graveyard", "exile", "hand", "library"] as const) for (const id of f.zones[zone]) {
      const o = f.objects[id]!, pile = pileCards(f, id);
      if (o.owner === s.seat && pile.every((card) => f.objects[card]!.role === "card") && pile.some((card) => !f.objects[card]!.token) && !leftOut(f, s.choices, id)) own.set(cards[o.oracle_id]!.name, id);
    }
    return { reason: `One player can have ${OWNED} cards.`, ask: "Remove a card", fixes: [...own].sort(([a], [b]) => a.localeCompare(b)).map(([name, id]) => leaveOut(id, name)) };
  },
  illegal_attachment: (s) => ({ reason: "It can't be attached there.",
    fixes: [s.obj && !hasType(played(s), "Aura") ? { label: "Detach", act: { type: "attach", id: s.obj.id, host: null } } : bury(s)] }),
  no_loyalty: (s) => {
    const start = s.obj ? (face(s).loyalty ?? played(s).loyalty) : null;
    return { reason: "It has no loyalty, so it would be put away at once.",
      fixes: [s.obj && start && /^[1-9]\d*$/.test(start) ? { label: `Set loyalty to ${start}`, act: { type: "counter", ids: [s.obj.id], name: "loyalty", delta: Number(start) } } : bury(s)] };
  },
  saga_finished: (s) => ({ reason: "This Saga has reached its last chapter.", fixes: [bury(s)] }),
  counters_cancel: (s) => {
    const n = Math.min(s.obj?.counters.p1p1 ?? 0, s.obj?.counters.m1m1 ?? 0);
    return { reason: "Its +1/+1 and −1/−1 counters cancel each other.", fixes: s.obj ? [{ label: `Remove ${n} of each counter`, act: { type: "batch",
      actions: ["p1p1", "m1m1"].map((name) => ({ type: "counter", ids: [s.obj!.id], name, delta: -n })) } }] : [] };
  },
  counter_unknown: (s, { name }) => {
    const key = s.obj && Object.keys(s.obj.counters).find((k) => engineCounter(k) === name);
    return { reason: `The game doesn't know what a ${counterLabel(key ?? name)} counter does.`, fixes: key ? [{ label: `Remove ${counterLabel(key)} counters`, act: dropCounters(s.obj!, [key]) }] : [] };
  },
  status_not_allowed: wrongMark,
  unexplained: (s, { fact }) => FACTS[fact](s),
  exile_status_unknown: (s) => {
    if (s.obj?.face_down) return { reason: "The game must know who may look at it.", fixes: [faceUp(s.obj)] };
    return { reason: "Is it on an adventure?", ask: "Choose", fixes: [true, false].map((on) => ({
      label: on ? "On an adventure" : "Not on an adventure", choose: (c) => ({ ...c, adventure: { ...c.adventure, [s.id!]: on } }) })) };
  },
  bad_reference: (s) => s.id ? remove(s, "It points at a player or card that isn't in the game.") : { reason: "Something here points at a player who isn't in the game.", fixes: [] },
  bad_value: (s) => ringTrouble(s) ?? (s.id ? remove(s, "It has a number the rules don't allow.") : lost(s, "Something here has a number the rules don't allow.", null)),
  would_die: (s, { reason }) => reason === "zero_toughness" ? whatCopied(s) ?? { reason: "Its toughness is 0, so it would die at once.", fixes: [bury(s)] }
    : { reason: "Its damage would destroy it at once.", fixes: s.obj ? [{ label: "Clear damage", act: { type: "damage", ids: [s.obj.id], delta: -(s.obj.damage ?? 0) } }] : [] },
  loses_now: (s, { reason }) => {
    const has = s.seat ? "They have" : "You have", { counters, commander_damage } = state(s);
    if (reason === "poison") return lost(s, `${has} ten poison counters.`, { label: "Set poison to 9", act: { type: "player-counter", name: "poison", delta: 9 - (counters.poison ?? 0), ...seatArg(s) } });
    if (reason === "life") return lost(s, `${has} no life left.`, { label: "Set life to 1", act: { type: "life", value: 1, ...seatArg(s) } });
    const [id, n] = Object.entries(commander_damage).find(([, damage]) => damage >= 21) ?? [];
    if (reason === "commander_damage" && id) return lost(s, `${has} taken 21 damage from a commander.`, { label: "Set commander damage to 20", act: { type: "commander-damage", seat: s.seat!, id, delta: 20 - n! } });
    return lost(s, `${has} already lost the game.`, null);
  },
  same_legend: (s, { with: others }) => {
    const all = [s.id!, ...others], f = s.view.session.frame, names = all.map((id) => {
      const o = f.objects[id];
      if (!o) return "The card";
      const n = Object.values(o.counters).reduce((sum, x) => sum + x, 0);
      return [commanderIn(f, o) ? "The commander" : o.token ? "The token" : o.copied !== undefined ? `The copy (${s.view.session.cards[o.oracle_id]!.name})` : "The card", o.tapped && "tapped", n && `${n} ${n === 1 ? "counter" : "counters"}`].filter(Boolean).join(", ");
    });
    return { reason: "A player can keep only one with this name.", ask: "Keep one", fixes: all.map((id, i) => ({
      label: names.filter((name) => name === names[i]).length > 1 ? `${names[i]} (${names.slice(0, i + 1).filter((name) => name === names[i]).length})` : names[i]!,
      act: putAway(f, all.filter((other) => other !== id)) })) };
  },
};

/** A refusal as a row: which card or player, why, and what settles it. A card
 * under a permanent is named itself, and shown on the table by its pile. */
export function fixRow(view: PlaytestView, choices: BoardChoices, { at, code }: BoardRefusal): FixRow {
  const f = view.session.frame;
  const named = typeof at === "object" && "card" in at ? at.card : null, top = named && permanentOf(f, named);
  // Cards that can't merge are the pile's trouble, whichever the engine names.
  const id = code === "cannot_merge" ? top : named;
  const seat = typeof at === "object" && "player" in at ? liveSeats(f)[at.player] ?? null : null;
  const obj = id ? f.objects[id] ?? null : null;
  const s: Subject = { view, choices, id, obj, seat };
  const [name, detail] = typeof code === "string" ? [code, null] : Object.entries(code)[0]!;
  const dealt = id && !obj ? Object.values(choices.deals).flatMap(dealtCards).find((c) => c.handle === id)?.name : undefined;
  const answer = (ANSWERS[name as keyof typeof ANSWERS] as (s: Subject, detail: unknown) => Answer)(s, detail), { fixes } = answer;
  // The table can't edit a card under another, save to say how it was turned face down, and leaving any card out takes its pile along.
  const edits = fixes.some(({ act }) => act && !(act.type === "face-down" && act.kind));
  const whole = top && f.objects[top]?.covered && (top !== id && edits || fixes.length === 1 && fixes[0]!.choose);
  return {
    key: JSON.stringify([id ?? at, code]), title: id ? obj ? nameIn(view)(id) : dealt ?? "A card" : seat !== null ? seatName(view, seat) : "This table",
    ...(id ? ownerOf(view, choices, id) : {}), ...(obj ? { card: top! } : {}), ...(seat !== null ? { seat } : {}),
    ...(whole ? apart(top, answer.reason) : answer),
  };
}
/** Each refusal's row once, your cards' first. A card that can only be left out is one row, however
 * many reasons it has. */
export function fixRows(view: PlaytestView, choices: BoardChoices, refusals: readonly BoardRefusal[]): FixRow[] {
  const rows = refusals.map((refusal) => fixRow(view, choices, refusal));
  const keys = rows.map((row) => row.card && row.fixes.length === 1 && row.fixes[0]!.choose ? row.card : row.key);
  return byOwner(rows.filter((_, i) => keys.indexOf(keys[i]!) === i)).flatMap(({ mine }) => mine);
}
type Edits = Extract<PlaytestAction, { type: "batch" }>["actions"];
/** Every row with one clear fix, settled together. */
export interface FixAll {
  /** The rows it settles. */
  rows: number;
  /** Its changes, those that take something away first; alike ones once. */
  lines: { title: string; from?: Owner; label: string; count: number; loses: boolean }[];
  /** The playtest's part, one undo step. */
  act: PlaytestAction | null;
  choose: (choices: BoardChoices) => BoardChoices;
}
/** Fixes no batch holds: each keeps its own button. */
const ALONE: ReadonlySet<PlaytestAction["type"] | undefined> = new Set(["opponents", "out", "next-turn"] as const);
/** The one fix a row has beside leaving its card out, if it asks nothing. */
function clearFix({ question, fixes }: FixRow): Fix | null {
  const steps = question ? [] : fixes.length === 1 ? fixes : fixes.filter((fix) => !fix.out);
  return steps.length === 1 && !ALONE.has(steps[0]!.act?.type) ? steps[0]! : null;
}
/** Whether a fix takes a card off the table or out of the game. */
const loses = ({ out, act }: Fix) => !!out || act?.type === "remove-token" || act?.type === "move" && act.zone === "graveyard";
export function fixAll(view: PlaytestView, rows: readonly FixRow[]): FixAll {
  // Trying each fix by itself is slow on a big table, and nearly always they all fit.
  const plan = planFixes(view, rows, false);
  return !plan.act || predict(view, plan.act) ? plan : planFixes(view, rows, true);
}
/** Every clear fix in one plan; `each` tries them one by one and leaves out what the
 * table refuses. */
function planFixes(view: PlaytestView, rows: readonly FixRow[], each: boolean): FixAll {
  // An effect outlives the card it is noted on. Beyond that, a card that goes needs nothing more.
  const order = (fix: Fix) => fix.act?.type === "effect-remove" ? 0 : fix.out ? 1 : loses(fix) ? 2 : 3;
  const clear = rows.flatMap((row) => { const fix = clearFix(row); return fix ? [{ row, fix }] : []; }).sort((a, b) => order(a.fix) - order(b.fix));
  const gone = new Set<string>(), done = new Set<string>(), edits: Edits = [], chosen: Fix[] = [], lines = new Map<string, FixAll["lines"][number]>();
  /** What no earlier row's fix already does: two rows may name one effect or pile. */
  const fresh = (act: PlaytestAction) => {
    const parts = act.type === "batch" ? act.actions : act.type === "effect-remove" ? act.ids.map((id) => ({ ...act, ids: [id] })) : [act];
    return parts.filter((part) => !done.has(JSON.stringify(part)));
  };
  let now = view, settles = 0;
  for (const { row, fix } of clear) {
    const over = !!row.card && gone.has(row.card), mine = over || !fix.act ? [] : fresh(fix.act) as Edits;
    if (mine.length) {
      const next = each ? predict(now, { type: "batch", actions: mine }) : now;
      if (!next) continue;
      now = next;
      edits.push(...mine);
      for (const part of mine) done.add(JSON.stringify(part));
    }
    settles++;
    if (over || fix.act && !mine.length) continue;
    if (fix.choose) chosen.push(fix);
    if (row.card && loses(fix)) gone.add(row.card);
    const key = JSON.stringify([row.title, row.from, fix.label]), line = lines.get(key);
    lines.set(key, { title: row.title, ...(row.from ? { from: row.from } : {}), label: fix.label, loses: loses(fix), count: (line?.count ?? 0) + 1 });
  }
  return { rows: settles, lines: [...lines.values()].sort((a, b) => Number(b.loses) - Number(a.loses)), act: edits.length ? { type: "batch", actions: edits } : null,
    choose: (choices) => chosen.reduce((c, fix) => fix.choose!(c), choices) };
}
/** What no board can say, settled before it is checked: nobody to play against, or
 * the turn, monarchy or initiative of one who left. */
export function tableRow(view: PlaytestView): FixRow | null {
  const { active, opponents } = view.session.frame, live = liveSeats(view.session.frame), others = live.slice(1);
  if (active && !others.includes(active)) return { key: "left", title: seatName(view, active), reason: "They left the game during their turn.", seat: active,
    fixes: [{ label: "Next turn", act: { type: "next-turn" } }] };
  // CR 726.4, 727.4: another player gets it, and the table doesn't say who.
  for (const [name, reason] of [["monarch", "They left the game as the monarch."], ["initiative", "They left the game with the initiative."]] as const) {
    const left = opponents.findIndex((o) => o.defeated_turn !== null && o[name]) + 1;
    if (left) return { key: name, title: seatName(view, left), reason, ask: name === "monarch" ? "Who is it now?" : "Who has it now?",
      fixes: live.map((seat) => ({ label: seat ? seatName(view, seat) : "You", act: { type: "designation", name, value: true, ...(seat ? { seat } : {}) } })) };
  }
  return others.length ? null : { key: "alone", title: "This table", reason: "At least one opponent must be in the game.",
    fixes: opponents.length < MAX_OPPONENTS ? [{ label: "Add an opponent", act: { type: "opponents", count: opponents.length + 1 } }] : [] };
}
/** Each card that says how it was turned face down: `now` is its place in `fixes`. */
export function faceDownSaid(view: PlaytestView, choices: BoardChoices): { id: string; name: string; from?: Owner; now: number; fixes: Fix[] }[] {
  const f = view.session.frame, name = nameIn(view);
  return f.zones.battlefield.flatMap((top) => [top, ...(f.objects[top]!.covered ?? [])]).flatMap((id) => {
    const now = FACE_DOWN_KINDS.findIndex(({ kind }) => kind === f.objects[id]!.face_down_kind);
    return now < 0 || leftOut(f, choices, id) ? [] : [{ id, name: name(id), ...ownerOf(view, choices, id), now, fixes: turnedDown(id) }];
  });
}
/** Whether your deck had a commander and none of them comes along: the rules game then finds no commander's colors. */
export function commanderless({ session: { frame: f } }: PlaytestView, choices: BoardChoices): boolean {
  const own = Object.values(f.objects).filter((obj) => obj.role === "commander" && obj.owner === 0);
  return own.length > 0 && own.every((obj) => leftOut(f, choices, obj.id));
}
/** What the player settled for this game alone, each with its way back. */
export function settled(view: PlaytestView, choices: BoardChoices): { id: string; name: string; from?: Owner; what: string; undo: (choices: BoardChoices) => BoardChoices }[] {
  const f = view.session.frame, { objects } = f, name = nameIn(view);
  const dealt = new Map(Object.values(choices.deals).flatMap(dealtCards).map((c) => [c.handle, c.name]));
  const omit = <T,>(from: Readonly<Record<string, T>>, id: string) => Object.fromEntries(Object.entries(from).filter(([x]) => x !== id));
  return [
    ...[...new Set([...choices.removed].map((id) => permanentOf(f, id)))].map((id) => ({ id, what: "Not in this game",
      undo: (c: BoardChoices) => ({ ...c, removed: new Set([...c.removed].filter((x) => permanentOf(f, x) !== id)) }) })),
    ...Object.entries(choices.adventure).map(([id, on]) => ({ id, what: on ? "On an adventure" : "Not on an adventure", undo: (c: BoardChoices) => ({ ...c, adventure: omit(c.adventure, id) }) })),
    ...Object.keys(choices.remembered).flatMap((id) => {
      const answer = rememberedBy(f, choices, id);
      return answer ? [{ id, what: answer === "nothing" ? "Nothing was chosen" : answer.map((one) => answerWords(one).what).join(", "), undo: (c: BoardChoices) => ({ ...c, remembered: omit(c.remembered, id) }) }] : [];
    }),
    ...Object.keys(choices.exiledWith).flatMap((id) => {
      const exiled = exiledBy(f, choices, id);
      return exiled ? [{ id, what: exiled.length ? `Exiled ${exiled.map(name).join(", ")}` : "Exiled nothing", undo: (c: BoardChoices) => ({ ...c, exiledWith: omit(c.exiledWith, id) }) }] : [];
    }),
    ...Object.keys(choices.noEffect).filter((id) => saidNoEffect(f, choices, id)).map((id) => ({ id, what: "Nothing it did is still going on",
      undo: (c: BoardChoices) => ({ ...c, noEffect: omit(c.noEffect, id) }) })),
  ].flatMap((x) => objects[x.id] || dealt.has(x.id) ? [{ ...x, ...ownerOf(view, choices, x.id), name: objects[x.id] ? name(x.id) : dealt.get(x.id)! }] : []);
}
