// The one table of printed verbs. A row says how a verb is written and reads
// what stands after it: `look` as something that happened before ("you
// attacked this turn"), `event` as something to watch for ("whenever you
// attack"). `result` names the objects a step left behind ("exiled this way").
import type { HappenedAct, HappenedPeriod, ObjectRelation } from "../ast.ts";
import type { Cursor } from "./cursor.ts";
import * as on from "./events.ts";
import { type Complement, parseAttack, parseBlock, parseCast, parseCycled, parseDamage, parseDescent, parseDone, parseEnergy, parseLife, parseMove, parsePut, parseSearch, parseWarped } from "./happened.ts";

export type Form = "past" | "participle" | "base" | "third";
/** What an earlier instruction of the same resolution produced (CR 608.2c). */
export type StepResult = Extract<ObjectRelation, { relation: "event-result" }>["event"];
export interface Verb {
  base: string; past?: string; participle?: string;
  act?: HappenedAct;
  look?: Complement; periods?: readonly HappenedPeriod[];
  event?: on.Watched;
  result?: StepResult;
}

const TURNS = ["this-turn", "last-turn"] as const;
const COMBATS = ["this-turn", "last-turn", "this-combat"] as const;
const { by, of, was, words, thing } = on;

/** Rows of one verb are tried in order, and the first that reads the rest of
 * the phrase is meant. */
export const VERBS: readonly Verb[] = [
  // Combat (CR 508, 509).
  { base: "attack", past: "attacked", participle: "attacked", act: "attacks", look: parseAttack, periods: COMBATS, event: of(on.attacking) },
  { base: "attack", participle: "attacked", act: "declares-attack", event: by(on.declaring) },
  { base: "attack", participle: "attacked", act: "declares-attack", event: was(on.attacked) },
  { base: "block", past: "blocked", participle: "blocked", act: "blocks", look: parseBlock, periods: COMBATS, event: of(on.meeting("attacker")) },
  { base: "become blocked", act: "becomes-blocked", event: of(on.meeting("blocker")) },
  // Damage and life (CR 119, 120).
  { base: "deal", past: "dealt", participle: "dealt", act: "deals-damage", look: parseDamage, periods: COMBATS, event: of(on.dealing) },
  { base: "deal", participle: "dealt", act: "is-dealt-damage", event: was(on.dealt) },
  { base: "gain", past: "gained", participle: "gained", act: "gains-life", look: parseLife, periods: TURNS, event: by(words("life")) },
  { base: "lose", past: "lost", participle: "lost", act: "loses-life", look: parseLife, periods: TURNS, event: by(words("life"), "together") },
  { base: "pay", participle: "paid", act: "pays-upkeep", event: by(on.payingUpkeep, "declined") },
  { base: "pay", participle: "paid", act: "pays-life", event: by(words("life")) },
  { base: "pay or lose", past: "paid or lost", participle: "paid or lost", act: "counters-removed", look: parseEnergy, periods: TURNS },
  // Zone changes (CR 400.7, 603.6, 603.10).
  { base: "die", past: "died", participle: "died", act: "dies", look: parseMove, periods: COMBATS, result: "die", event: of() },
  { base: "enter", past: "entered", participle: "entered", act: "enters", look: parseMove, periods: COMBATS, event: of(on.entering) },
  { base: "leave", past: "left", participle: "left", act: "leaves", look: parseMove, periods: COMBATS, event: of(on.leaving) },
  { base: "put", past: "put", participle: "put", act: "moves", look: parsePut, periods: COMBATS, event: was(on.put) },
  { base: "put", participle: "put", act: "counters-put", event: by(on.counters("put")) },
  { base: "put", participle: "put", act: "enters", event: by(thing("onto", "the", "battlefield")) },
  { base: "put", participle: "put", act: "puts-sticker", event: by(on.sticking) },
  { base: "remove", participle: "removed", act: "counters-removed", event: by(on.counters("removed")) },
  { base: "get", participle: "gotten", act: "counters-put", event: by(on.gettingEnergy) },
  { base: "descend", past: "descended", participle: "descended", act: "moves", look: parseDescent, periods: TURNS },
  { base: "exile", past: "exiled", participle: "exiled", act: "moves", result: "exile", event: was(on.exiled) },
  { base: "return", past: "returned", participle: "returned", act: "moves", result: "return", event: was(on.returned) },
  { base: "mill", past: "milled", participle: "milled", act: "mills", result: "mill", event: by(thing()) },
  { base: "mill", participle: "milled", act: "mills", event: was() },
  { base: "sacrifice", past: "sacrificed", participle: "sacrificed", act: "sacrifices", look: parseDone, periods: TURNS, result: "sacrifice", event: by(thing()) },
  // CR 702.29a: cycling discards the card as a cost, so every card cycled is a
  // card discarded and "cycled or discarded" is the discarded set.
  { base: "cycle or discard", past: "cycled or discarded", participle: "cycled or discarded", act: "discards", look: parseDone, periods: TURNS },
  { base: "discard", past: "discarded", participle: "discarded", act: "discards", look: parseDone, periods: TURNS, result: "discard", event: by(thing()) },
  { base: "cycle", past: "cycled", participle: "cycled", act: "discards", look: parseCycled, periods: TURNS, event: by(on.cycling) },
  { base: "create", past: "created", participle: "created", act: "is-created", look: parseDone, periods: TURNS, result: "create", event: by(thing()) },
  { base: "draw", past: "drew", participle: "drawn", act: "draws", look: parseDone, periods: TURNS, result: "draw", event: by(on.drawing) },
  // Spells and abilities (CR 601, 602, 707.10).
  { base: "cast", past: "cast", participle: "cast", act: "casts", look: parseCast, periods: [...TURNS, "this-game"], event: by(on.casting) },
  { base: "warp", past: "warped", participle: "warped", act: "casts", look: parseWarped, periods: TURNS },
  { base: "copy", participle: "copied", act: "copies", event: by(thing()) },
  { base: "play", past: "played", participle: "played", act: "plays", look: parseDone, periods: TURNS, event: by(on.playing) },
  { base: "activate", past: "activated", participle: "activated", act: "activates", look: parseDone, periods: TURNS, event: by(on.activating) },
  { base: "become the target of", act: "becomes-target", event: of(on.targeted, "player") },
  { base: "commit", past: "committed", participle: "committed", act: "commits-crime", look: parseDone, periods: TURNS, event: by(words("a", "crime")) },
  { base: "expend", act: "expends", event: by(on.expending) },
  // What a permanent becomes or does (CR 701, 702).
  { base: "tap", past: "tapped", participle: "tapped", act: "taps-for-mana", event: by(on.tappingForMana), result: "tap" },
  { base: "tap", participle: "tapped", act: "taps-for-mana", event: was(on.forMana) },
  { base: "tap", participle: "tapped", act: "becomes-tapped", event: by(thing()) },
  { base: "become tapped", participle: "become tapped", act: "becomes-tapped", event: of() },
  { base: "become untapped", act: "becomes-untapped", event: of() },
  { base: "turn", participle: "turned", act: "turned-face-up", event: by(thing("face", "up")) },
  { base: "turn", participle: "turned", act: "turned-face-up", event: was(words("face", "up")) },
  { base: "transform", act: "transforms", event: of(on.transforming) },
  { base: "mutate", act: "mutates", event: of() },
  { base: "become level", act: "gains-mark", event: of(on.level) },
  ...(["monstrous", "renowned", "saddled", "plotted"] as const).map((mark): Verb =>
    ({ base: `become ${mark}`, act: "gains-mark", event: of(on.marked(mark)) })),
  { base: "become the monarch", act: "gains-mark", event: by(on.marked("monarch")) },
  { base: "unlock", act: "gains-mark", event: by(on.unlocking) },
  { base: "fully unlock", act: "gains-mark", event: by(on.fullyUnlocking) },
  { base: "become crewed", act: "becomes-crewed", event: of() },
  { base: "become attached to", act: "attached", event: of(on.hosted) },
  { base: "become unattached from", act: "unattached", event: of(on.hosted) },
  { base: "gain control of", act: "gains-control", event: by(on.gainingControl) },
  { base: "lose control of", act: "loses-control", event: by(thing()) },
  { base: "phase in", act: "phases-in", event: of() },
  { base: "phase out", act: "phases-out", event: of() },
  { base: "exert", act: "exerts", event: by(thing()) },
  { base: "crank", act: "cranks", event: by(on.cranking) },
  { base: "crew", act: "becomes-tapped", event: of(on.paying("crew")) },
  { base: "saddle", act: "becomes-tapped", event: of(on.paying("saddle")) },
  { base: "enlist", act: "enlists", event: of(on.acting("recipient")) },
  { base: "mentor", act: "mentors", event: of(on.acting("recipient")) },
  { base: "exploit", act: "exploits", event: of(on.acting("sacrificed")) },
  ...([["explore", "explores"], ["connive", "connives"], ["fight", "fights"], ["evolve", "evolves"], ["train", "trains"]] as const)
    .map(([base, act]): Verb => ({ base, act, event: of() })),
  // What a player does (CR 701, 702).
  { base: "scry", past: "scried", participle: "scried", act: "scries", look: parseDone, periods: TURNS, event: by() },
  { base: "surveil", past: "surveilled", participle: "surveilled", act: "surveils", look: parseDone, periods: TURNS, event: by() },
  { base: "search", past: "searched", participle: "searched", act: "searches", look: parseSearch, periods: [], event: by(on.ownLibrary) },
  { base: "shuffle", act: "shuffles", event: by(on.ownLibrary) },
  { base: "proliferate", act: "proliferates", event: by() },
  { base: "investigate", act: "investigates", event: by() },
  { base: "forage", act: "forages", event: by() },
  { base: "collect", act: "collects-evidence", event: by(words("evidence")) },
  { base: "foretell", act: "foretells", event: by(words("a", "card")) },
  { base: "discover", act: "discovers", event: by() },
  { base: "manifest", act: "manifests-dread", event: by(words("dread")) },
  { base: "waterbend", act: "waterbends", event: by() },
  { base: "open", act: "opens-attraction", event: by(words("an", "attraction")) },
  { base: "visit", act: "visits-attraction", event: by(words("an", "attraction")) },
  { base: "give", act: "gives-gift", event: by(words("a", "gift")) },
  { base: "solve", act: "solves-case", event: by(words("a", "case")) },
  { base: "complete", act: "completes-dungeon", event: by(words("a", "dungeon")) },
  { base: "choose", act: "chooses-ring-bearer", event: by(on.choosingRingBearer) },
  { base: "clash and win", act: "wins-clash", event: by() },
  { base: "win", act: "wins-clash", event: by(words("a", "clash")) },
  { base: "clash", act: "clashes", event: by() },
  { base: "win", act: "flips-coin", event: by(on.flipping("won")) },
  { base: "lose", act: "flips-coin", event: by(on.flipping("lost")) },
  { base: "lose", act: "loses-game", event: by(words("the", "game")) },
  { base: "roll", act: "rolls-dice", event: by(on.rolling) },
  // What only a step leaves behind.
  ...([["reveal", "revealed"], ["destroy", "destroyed"], ["counter", "countered"], ["choose", "chosen", "chose"], ["goad", "goaded"]] as [StepResult, string, string?][])
    .map(([result, participle, past = participle]): Verb => ({ past, participle, base: result, result })),
];

/** "clash and win" → "clashes and wins", "fully unlock" → "fully unlocks". */
export function thirdPerson(base: string): string {
  const finite = (verb: string): string => /[^aeiou]y$/.test(verb) ? `${verb.slice(0, -1)}ies` : verb + (/(ch|sh|s|x)$/.test(verb) ? "es" : "s");
  const words = base.split(" ");
  return words.map((word, index) => index === (words[0].endsWith("ly") ? 1 : 0) || ["and", "or"].includes(words[index - 1]) ? finite(word) : word).join(" ");
}

/** Rows by the first word of each written form. */
const index = new Map<Form, Map<string, { verb: Verb; rest: string[] }[]>>();
function rowsOf(form: Form, first: string): { verb: Verb; rest: string[] }[] {
  let rows = index.get(form);
  if (!rows) {
    index.set(form, rows = new Map());
    for (const verb of VERBS) {
      const written = form === "third" ? thirdPerson(verb.base) : verb[form];
      if (written === undefined) continue;
      const [head, ...rest] = written.split(" ");
      rows.set(head, [...rows.get(head) ?? [], { verb, rest }]);
    }
  }
  return rows.get(first) ?? [];
}

/** The first row written here, in this form, that `read` accepts; `read` goes
 * on after the verb. */
export function readVerbs<T>(c: Cursor, form: Form, read: (verb: Verb) => T | null): T | null {
  const token = c.peek();
  if (token?.kind !== "word" || token.possessive) return c.fail("verb");
  for (const { verb, rest } of rowsOf(form, token.value)) {
    const found = c.attempt(c => { c.pos++; return c.words(...rest) ? read(verb) : null; }, "preserve");
    if (found !== null) return found;
  }
  return c.fail("verb");
}

export function parseVerb<V extends Verb>(c: Cursor, form: Form, reads: (verb: Verb) => verb is V): V | null {
  return readVerbs(c, form, verb => reads(verb) ? verb : null);
}
