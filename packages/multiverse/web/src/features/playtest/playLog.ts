import type { PlaytestView, Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { DESIGNATED, rollLine } from "@multiverse/game-ui/badges";
import { COUNTER_LABELS, counted, counterLabel, PLAYER_COUNTERS } from "./playModel.ts";

type Session = PlaytestView["session"];
export type LogEntry = Session["log"][number];
export interface TurnCounts { drawn: number; lands: number; spells: number }
/** A run of text, or a card's name the reader can point at. */
export type LogPart = string | { readonly oracle: string; readonly name: string };
/** `seat` is the player who acted; `entry` is the public view it was worded
 * from (absent on the line a new game opens with). */
export interface LogLine { key: string; parts: LogPart[]; text: string; seat: number; entry?: LogEntry }
/** `played`: the lands and spells the turn put on the table, as everyone
 * saw them, in order. */
export interface LogTurn { turn: number; label: string; counts: TurnCounts; lines: LogLine[]; played: { oracle: string; seat: number }[] }

/** The entries of the current game's timeline: the session keeps undone
 * entries for redo, and each entry names the step that produced it. A new
 * game starts its own log at the step its frame names; undoing it shows the
 * game before. */
export function visibleLog(session: Session): LogEntry[] {
  const start = session.frame.game?.step ?? 0;
  return session.log.filter((entry) => entry.step > start && entry.step <= session.frame.step);
}

const COUNTED = { draw: "drawn", land: "lands", cast: "spells" } as const;

/** The log as lines grouped by turn, oldest first, each turn with its own
 * draws, lands and spells. Every line is worded from the entry's public view,
 * so a drawn card or a face-down permanent is never named. Game totals are
 * the frame's `stats`, which survive log trimming. */
export function logTurns(session: Session): LogTurn[] {
  const turns: LogTurn[] = [];
  // A game started on this table opens its log with that line.
  const game = session.frame.game?.step;
  if (game) turns.push({ turn: 0, label: "Opening hand", counts: { drawn: 0, lands: 0, spells: 0 }, played: [], lines: [{ key: `game.${game}`, parts: ["Started a new game"], text: "Started a new game", seat: 0 }] });
  visibleLog(session).forEach((entry, index) => {
    let group = turns.at(-1);
    if (!group || group.turn !== entry.turn) {
      group = { turn: entry.turn, label: entry.turn ? `Turn ${entry.turn}` : "Opening hand", counts: { drawn: 0, lands: 0, spells: 0 }, lines: [], played: [] };
      turns.push(group);
    }
    const counted = COUNTED[entry.kind as keyof typeof COUNTED];
    if (counted) group.counts[counted] += entry.count ?? entry.cards?.length ?? 1;
    const parts = describe(session, entry), shown = publicEntry(entry), seat = entry.seat ?? 0;
    if ((entry.kind === "land" || entry.kind === "cast") && shown.cards) group.played.push(...shown.cards.map((oracle) => ({ oracle, seat })));
    group.lines.push({ key: `${entry.step}.${index}`, parts, text: lineText(parts), seat, entry: shown });
  });
  return turns;
}

/** What every player may know of an entry: a private entry keeps its kind,
 * count and public labels, never its cards. A face-down entry is private
 * whatever an older session recorded. */
export function publicEntry(entry: LogEntry): LogEntry {
  if (!entry.private && entry.kind !== "face-down") return entry;
  const { cards: _cards, ...rest } = entry;
  return { ...rest, private: true };
}

export function lineText(parts: readonly LogPart[]): string {
  return parts.map((part) => (typeof part === "string" ? part : part.name)).join("");
}

/** An entry's cards by name. A nameless card, such as a copy of a face-down
 * permanent, is described by what everyone sees of it, never as an empty name. */
const chipsOf = (session: Session, entry: LogEntry): LogPart[] => (entry.cards ?? []).map((oracle) => {
  const card = session.cards[oracle];
  if (card?.name) return { oracle, name: card.name };
  return card?.power != null && card.toughness != null
    ? `a nameless ${card.power}/${card.toughness} ${(card.type_line || "card").toLowerCase()}` : "a card";
});
/** A line that lists several cards after its words, as the log panel opens
 * it: the words, and each different card with how many of it. */
export function listedCards(session: Session, line: LogLine): { head: LogPart[]; cards: { card: LogPart; n: number }[] } | null {
  const at = line.parts.indexOf(": ");
  if (at < 0 || !line.entry || line.entry.kind === "target") return null;
  return { head: line.parts.slice(0, at), cards: alike(chipsOf(session, line.entry)) };
}
/** Each different card with how many of it, in the order first named. */
function alike(chips: readonly LogPart[]): { card: LogPart; n: number }[] {
  const cards = new Map<string, { card: LogPart; n: number }>();
  for (const card of chips) {
    const key = typeof card === "string" ? card : card.oracle, n = cards.get(key)?.n ?? 0;
    cards.set(key, { card, n: n + 1 });
  }
  return [...cards.values()];
}

const MAX_NAMES = 5;
/** The cards an entry acted on: one named card in the sentence; several as
 * a count, listed after a colon; unnamed cards as a count, their public
 * labels closing the line. `bare` drops "cards" after the count ("Milled 2: A, B"). */
function subject(session: Session, entry: LogEntry, bare = false): { inline: LogPart[]; list: LogPart[]; listed: boolean } {
  const n = entry.count ?? entry.cards?.length ?? 0;
  if (entry.cards?.length) {
    const cards = alike(chipsOf(session, entry));
    // One card several times reads as its chip and a count: "Warrior ×3".
    if (cards.length === 1) return { inline: n > 1 ? [cards[0]!.card, ` ×${n}`] : [cards[0]!.card], list: [], listed: false };
    const shown = cards.slice(0, MAX_NAMES), more = cards.slice(MAX_NAMES).reduce((sum, { n }) => sum + n, 0);
    const list = shown.flatMap(({ card, n }, i) => [...(i ? [", "] : []), card, ...(n > 1 ? [` ×${n}`] : [])]);
    return { inline: [bare ? String(n) : `${n} cards`], list: more > 0 ? [...list, ` and ${more} more`] : list, listed: true };
  }
  const labels = entry.labels?.length ? ` (${entry.labels.join(", ")})` : "";
  return { inline: [n === 1 ? "a card" : `${n} cards`], list: labels ? [labels] : [], listed: false };
}
/** A zone in a sentence; `their` for another player's hand. */
const the = (z: Zone, their = false) => (z === "hand" ? (their ? "their hand" : "your hand") : z === "command" ? "the command zone" : z === "companion" ? "the companion zone" : `the ${ZONE_LABELS[z].toLowerCase()}`);
const ordinal = (n: number) => {
  const tens = n % 100, ones = n % 10;
  return `${n}${tens >= 11 && tens <= 13 ? "th" : ones === 1 ? "st" : ones === 2 ? "nd" : ones === 3 ? "rd" : "th"}`;
};
/** Where a move put its cards, from the position the server recorded. */
function into(entry: LogEntry, their: boolean): string {
  const to = entry.to;
  if (!to) return "";
  if (to === "library") {
    if (entry.position === "bottom") return "on the bottom of the library";
    if (entry.position === undefined || entry.position === 1) return "on top of the library";
    return `${ordinal(entry.position)} from the top of the library`;
  }
  return `${to === "battlefield" || to === "stack" ? "onto" : "into"} ${the(to, their)}`;
}
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** A seat's name; a seat removed since keeps its number. */
const seatName = (session: Session, seat: number) => session.frame.opponents?.[seat - 1]?.name || `Opponent ${seat}`;
const LOSSES: Record<string, string> = { life: "at 0 life or less", poison: "to 10 poison counters", commander: "to 21 commander damage" };

/** Entries that name their player themselves, or belong to the table. */
const NAMED = new Set<LogEntry["kind"]>(["attack", "player-counter", "life", "designation", "defeat", "opponents", "deck", "day-night", "goad", "monstrous"]);

/** One entry as a sentence that leads with a verb (or, for another player,
 * with their name), from its public view. */
export function describe(session: Session, raw: LogEntry): LogPart[] {
  const parts = sentence(session, raw);
  const by = raw.seat ? seatName(session, raw.seat) : null;
  const [first, ...rest] = parts;
  // Another player's own act leads with their name: "Opponent 1 drew 2".
  return by && !NAMED.has(raw.kind) && typeof first === "string" ? [`${by} ${first[0]!.toLowerCase()}${first.slice(1)}`, ...rest] : parts;
}

const ability = (kind: string | undefined) => kind === "triggered" ? "a trigger" : "an ability";

function sentence(session: Session, raw: LogEntry): LogPart[] {
  const entry = publicEntry(raw);
  const who = entry.target ? seatName(session, entry.target) : null;
  // The player who acted, when it is not you.
  const by = entry.seat ? seatName(session, entry.seat) : null;
  /** The entry's cards as a plain list: "A, B". */
  const names = (): LogPart[] => {
    const { inline, list, listed } = subject(session, entry);
    return listed ? list : [...inline, ...list];
  };
  const n = entry.count ?? entry.cards?.length ?? 0;
  const their = !!by;
  const from = entry.from && entry.from !== entry.to ? ` from ${the(entry.from, their)}` : "";
  const line = (before: string, after = "", bare = false): LogPart[] => {
    const { inline, list, listed } = subject(session, entry, bare);
    return [before, ...inline, after, ...(listed ? [": "] : []), ...list].filter((part) => part !== "");
  };
  switch (entry.kind) {
    case "merge": {
      // The host is the last label; a face-down permanent goes by its own.
      const labels = entry.labels ?? [], side = ` ${entry.on ? "over" : "under"} ${labels.at(-1)}`;
      return entry.cards?.length ? ["Merged ", ...chipsOf(session, entry), side] : [`Merged ${labels[0]}${side}`];
    }
    case "attach": {
      // A face-down attachment goes by its own label, first.
      const labels = entry.labels ?? [], card: LogPart[] = entry.cards?.length ? chipsOf(session, entry) : [labels[0] ?? "a card"];
      return entry.on ? ["Attached ", ...card, ` to ${labels.at(-1)}`] : ["Detached ", ...card];
    }
    case "board": return ["Kept the board from a rules game"];
    case "split": return ["Split ", ...(entry.cards?.length ? chipsOf(session, entry) : [entry.labels?.[0] ?? "a pile"]), ` into its ${entry.value} cards`];
    case "draw": return line("Drew ", entry.position === "bottom" ? " from the bottom" : "", true);
    case "mill": return line("Milled ", "", true);
    case "reveal": return line("Revealed ", entry.from === "hand" ? from : "", true);
    case "look": return [`Looked at the top ${n === 1 ? "card" : `${n} cards`}`];
    case "top-revealed": return [entry.on ? "Started playing with the top card revealed" : "Stopped revealing the top card"];
    case "land": return line("Played ");
    case "cast": return line("Cast ", entry.from && entry.from !== "hand" ? from : "");
    case "resolve": return entry.name ? line(`Resolved ${ability(entry.name)} of `) : line("Resolved ", entry.to === "graveyard" ? " into the graveyard" : entry.to === "exile" ? " into exile" : "");
    case "ability": return entry.on ? (entry.from ? line(`Copied ${ability(entry.name)} of `) : entry.name === "triggered" ? line("", " triggered") : line("Activated an ability of "))
      : line(`Removed ${ability(entry.name)} of `, " from the stack");
    case "move":
      if (entry.from === "library" && entry.to === "library") return line("Put ", ` ${into(entry, their)}`);
      if (entry.to === "exile") return line("Exiled ", from);
      if (entry.to === "hand" && entry.from && entry.from !== "library") return line("Returned ", ` to ${the("hand", their)}${from}`);
      return line("Put ", ` ${into(entry, their)}${from}`);
    case "token": return line("Created ", who ? ` for ${who}` : "");
    case "copied": return entry.on ? line("Marked ", ` as a copy of ${entry.labels?.[0] || "a nameless 2/2"}`) : line("Cleared the copy mark from ");
    case "copy": return line("Copied ");
    case "shuffle": return ["Shuffled the library"];
    case "face-down": return line("Turned ", " face down");
    case "face-up": return line("Turned ", " face up");
    case "foretell": return line("Foretold ");
    case "phase-out": return line("Phased out ");
    case "phase-in": return line("Phased in ");
    case "counter": {
      const key = entry.name ?? "", d = entry.delta ?? 0;
      const label = Object.hasOwn(COUNTER_LABELS, key) ? counterLabel(key).toLowerCase() : key;
      return d >= 0 ? line(`Added ${plural(d, `${label} counter`)} to `) : line(`Removed ${plural(-d, `${label} counter`)} from `);
    }
    case "roll": return entry.roll ? [rollLine(entry.roll)] : [];
    case "damage": {
      const d = entry.delta ?? 0;
      if (entry.on === false) return [`Cleared damage from ${plural(n, "permanent")}`];
      return d >= 0 ? line(`Marked ${d} damage on `) : line(`Removed ${-d} damage from `);
    }
    case "block": return entry.on === false ? line("Stopped blocking with ") : line("Blocked with ");
    case "target": return entry.on === false ? line(`Cleared the targets of ${entry.name ? `${ability(entry.name)} of ` : ""}`)
      : [...line(`Chose targets for ${entry.name ? `${ability(entry.name)} of ` : ""}`), `: ${entry.labels?.join(", ") ?? ""}`];
    case "mode": {
      const of = entry.name ? `${ability(entry.name)} of ` : "";
      return entry.on === false ? line(`Cleared the modes of ${of}`) : [...line(`Chose ${(entry.labels?.length ?? 0) > 1 ? "modes" : "a mode"} for ${of}`), `: ${entry.labels?.join(" · ") ?? ""}`];
    }
    case "x": case "cost": case "fuse": {
      const of = entry.name ? `${ability(entry.name)} of ` : "";
      if (entry.kind === "fuse") return entry.on ? line("Cast both halves of ") : line("Went back to one half of ");
      if (entry.kind === "x") return entry.on === false ? line(`Cleared X of ${of}`) : line(`Chose X = ${entry.value} for ${of}`);
      return entry.on === false ? line(`Cleared the extra costs of ${of}`)
        : [...line(`Paid ${(entry.labels?.length ?? 0) > 1 ? "extra costs" : "an extra cost"} for ${of}`), `: ${counted(entry.labels ?? []).join(" · ")}`];
    }
    // The same words as the live log (CR 701.15a, 701.37a).
    case "goad": return entry.on ? line(by ? `${by} ${DESIGNATED.goaded.toLowerCase()} ` : `${DESIGNATED.goaded} `) : line("", ` ${n > 1 ? "are" : "is"} no longer goaded by ${by ?? "you"}`);
    case "monstrous": return entry.on ? line("", DESIGNATED.monstrous) : line("Cleared the monstrous mark from ");
    case "prepared": return entry.on ? line("Marked ", " prepared") : line("Cleared the prepared mark from ");
    case "class-level": return line("Set ", ` to level ${entry.value ?? 1}`);
    // The door by its half's printed name; the entry names the Room.
    case "door": {
      const oracle = entry.cards?.[0] ?? "", door = session.cards[oracle]?.faces[entry.value ?? 0]?.name;
      return door ? [entry.on ? "Unlocked " : "Locked ", { oracle, name: door }] : line(entry.on ? "Unlocked a door of " : "Locked a door of ");
    }
    // From the face it showed to the one it shows now.
    case "transform": {
      const oracle = entry.cards?.[0] ?? "", faces = session.cards[oracle]?.faces ?? [], to = entry.value ?? 0;
      return faces.length === 2 ? ["Transformed ", { oracle, name: faces[1 - to]!.name }, ` into ${faces[to]!.name}`] : line("Transformed ");
    }
    case "ring-bearer": return entry.on ? line("Chose ", " as Ring-bearer") : line("Cleared the Ring-bearer mark from ");
    case "proliferate":
      if (!entry.cards?.length && !entry.count) return [entry.on ? "Proliferated you" : "Proliferated nothing"];
      return line("Proliferated ", entry.on ? " and you" : "");
    case "player-counter": {
      const d = entry.delta ?? 0;
      const label = entry.name === "temptations" ? (Math.abs(d) === 1 ? "Ring temptation" : "Ring temptations")
        : (PLAYER_COUNTERS.find((c) => c.key === entry.name)?.label ?? entry.name ?? "").toLowerCase();
      const text = d >= 0 ? `got ${d} ${label}` : `lost ${-d} ${label}`;
      return [who ? `${who} ${text}` : text[0]!.toUpperCase() + text.slice(1)];
    }
    case "life": {
      const d = entry.delta ?? 0;
      const text = `${d >= 0 ? "gained" : "lost"} ${Math.abs(d)} life (${entry.value})`;
      return [who ? `${who} ${text}` : text[0]!.toUpperCase() + text.slice(1)];
    }
    case "designation": {
      const text = entry.name === "citys_blessing"
        ? (entry.on ? "marked the city's blessing" : "removed the city's blessing marker")
        : entry.name === "initiative"
        ? (entry.on ? "took the initiative" : "lost the initiative")
        : (entry.on ? "became the monarch" : "stopped being the monarch");
      return [who ? `${who} ${text}` : text[0]!.toUpperCase() + text.slice(1)];
    }
    case "opponents": return [`Set the table to ${plural(entry.value ?? 0, "opponent")}`];
    // A dummy's own attack leads with its name.
    case "attack": {
      const text = entry.on === false ? "removed " : `attacked ${entry.name ?? who ?? "you"} with `;
      return [by ? `${by} ${text}` : text[0]!.toUpperCase() + text.slice(1), ...names(), ...(entry.on === false ? [" from combat"] : [])];
    }
    case "commander-damage": {
      const d = entry.delta ?? 0;
      return d >= 0 ? [`Added ${d} commander damage from `, ...names(), ` to ${who ?? "you"}`]
        : [`Removed ${-d} commander damage from `, ...names(), ` on ${who ?? "you"}`];
    }
    case "control": return who ? line("Gave control of ", ` to ${who}`) : line("Took control of ");
    // Older sessions logged the loss the table once detected, with its reason.
    case "defeat": return [entry.name ? `${who} lost the game ${LOSSES[entry.name] ?? ""}`.trimEnd() : `Marked ${who} out of the game`];
    case "day-night": return [entry.state === "neither" ? "Cleared day and night" : `Made it ${entry.state}`];
    case "mulligan": return ["Mulliganed"];
    case "keep": return entry.count ? line(`Kept ${entry.value}, bottomed `) : [`Kept ${entry.value}`];
    case "deck": return [entry.on ? `Dealt ${entry.name ?? "a deck"} to ${who}` : `Put ${who} back to board only`];
    case "effect": return entry.on ? (entry.cards?.length || entry.labels?.length ? line(`Added "${entry.name}" from `) : [`Added "${entry.name}"`]) : [`Ended "${entry.name}"`];
  }
}

/** A run of consecutive lines by one player. */
export interface LogRun { seat: number; lines: LogLine[] }
const drawnCount = (line: LogLine | undefined) => {
  const e = line?.entry;
  return e?.kind === "draw" && !e.cards?.length && e.position !== "bottom" ? e.count ?? 1 : 0;
};
/** A turn's lines as the log panel shows them, without changing the log: one
 * player's consecutive lines form a run, and a run by another player is named
 * once, so its lines drop their leading name; consecutive unnamed draws read
 * as one line ("Drew 9 cards"). */
export function logRuns(session: Session, lines: readonly LogLine[]): LogRun[] {
  const runs: LogRun[] = [];
  for (const line of lines) {
    let run = runs.at(-1);
    if (!run || run.seat !== line.seat) runs.push(run = { seat: line.seat, lines: [] });
    const prev = run.lines.at(-1), n = drawnCount(line), before = drawnCount(prev);
    if (n && before && prev?.entry) {
      const entry = { ...prev.entry, count: before + n };
      const parts = describe(session, entry);
      run.lines[run.lines.length - 1] = { ...prev, entry, parts, text: lineText(parts) };
    } else run.lines.push(line);
  }
  for (const run of runs) {
    if (!run.seat) continue;
    const lead = `${seatName(session, run.seat)} `;
    run.lines = run.lines.map((line) => {
      const [first, ...rest] = line.parts;
      // The actor's name only: a line led by another player's longer name
      // that starts the same ("Bob Smith lost 3 life" in Bob's run) keeps it.
      const target = line.entry?.target;
      if (target && target !== run.seat && typeof first === "string" && first.startsWith(`${seatName(session, target)} `)) return line;
      if (typeof first !== "string" || !first.startsWith(lead) || first.length === lead.length) return line;
      const head = first.slice(lead.length), parts = [head[0]!.toUpperCase() + head.slice(1), ...rest];
      return { ...line, parts, text: lineText(parts) };
    });
  }
  return runs;
}

/** The opening as one phrase: your keep and mulligans, else its last line. */
export function openingSummary(turn: LogTurn): string {
  const yours = turn.lines.filter((line) => line.seat === 0);
  const mulligans = yours.filter((line) => line.entry?.kind === "mulligan").length;
  const kept = [...yours].reverse().find((line) => line.entry?.kind === "keep")?.entry?.value;
  const m = mulligans ? plural(mulligans, "mulligan") : "";
  if (kept != null) return m ? `Kept ${kept}, ${m}` : `Kept ${kept}`;
  return m || (turn.lines.at(-1)?.text ?? "");
}
