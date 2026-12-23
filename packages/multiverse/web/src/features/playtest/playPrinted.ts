// Printed oracle-text hints, mana chooser and stack-choice menu builders for the playtest table.
import type { PlayManaChoice, PlayMenuItem } from "@multiverse/game-ui";
import type { PlaytestAction, PlaytestView } from "../../api/client.ts";
import { faceOf } from "../../domain/table.ts";
import { playedFace, shownFaces } from "./playModel.ts";

/** A text's lines without their reminder text. */
const plainLines = (text: string | null | undefined) => (text ?? "").split("\n").map((line) => line.replace(/\s*\([^)]*\)/g, "").trim()).filter(Boolean);
/** A face's printed abilities by kind: a line with a cost and colon is
 * activated (CR 602.1), one starting When, Whenever or At is triggered
 * (CR 603.1). Reminder text and an ability word (CR 207.2c) are dropped. */
export function printedAbilities(text: string | null | undefined): { activated: string[]; triggered: string[] } {
  const lines = plainLines(text);
  const body = (line: string) => line.replace(/^[A-Z][\w' ,-]* — /, "");
  return {
    activated: lines.filter((line) => /^[^"]*?:/.test(body(line))),
    triggered: lines.filter((line) => /^(When|Whenever|At)\b/.test(body(line))),
  };
}
/** The modes printed under a spell's own "Choose …" line, or under an ability's
 * (`ability`, one of `printedAbilities`): the bulleted lines, a Spree card's +
 * lines or a Season's {P} lines (CR 700.2), and whether one may be chosen
 * again (CR 700.2d). A display hint only: nothing counts them. */
export function printedModes(text: string | null | undefined, ability?: string): { modes: string[]; again: boolean } {
  const lines = plainLines(text), { activated, triggered } = printedAbilities(text);
  const mode = /^([•+] |(\{P\})+ — )/;
  // A mode or a Saga's chapter that itself says "choose" is not the spell's line.
  const at = lines.findIndex((line, i) => mode.test(lines[i + 1] ?? "") && (ability === undefined
    ? /\bchooses?\b|^(Spree|Tiered)\b/i.test(line) && !mode.test(line) && !/^(As\b|[IVX, ]+ — )/.test(line) && !activated.includes(line) && !triggered.includes(line)
    : line === ability));
  if (at < 0) return { modes: [], again: false };
  const under = lines.slice(at + 1), end = under.findIndex((line) => !mode.test(line));
  return { modes: (end < 0 ? under : under.slice(0, end)).map((line) => line.replace(/^[•+] /, "").replace(/\.$/, "")), again: /same mode more than once/.test(lines[at]!) };
}
/** Keywords that add a cost to a spell: Buyback, Kicker, Multikicker, Entwine,
 * Offering, Replicate, Conspire, Retrace, Escalate, Jump-start, Casualty,
 * Squad, Bargain, Gift, Offspring and Teamwork (CR 702.27a, 702.33, 702.42a,
 * 702.48a, 702.56a, 702.78a, 702.81a, 702.120a, 702.133a, 702.153a, 702.157a,
 * 702.166a, 702.174a, 702.175a, 702.194a). Spree's and Tiered's go with their modes. */
const COST_KEYWORD = /^((?:Sticker k|K)icker|Multikicker|Buyback|Entwine|Replicate|Conspire|Retrace|Escalate|Jump-start|Casualty|Squad|Bargain|Gift an?|Offspring|Teamwork|[A-Z]\w+ offering)\b(?! costs\b| — Whenever\b)/;
const ADDITIONAL = /^(?:[^—]+ — )?As an additional cost to cast this spell, (?:you may )?/;
/** The additional costs printed on a face (CR 118.8), as printed, and which
 * may be paid several times. A display hint only: any other is the player's
 * own words. */
export function printedCosts(text: string | null | undefined): { cost: string; again: boolean }[] {
  const costs = plainLines(text).flatMap((line) => {
    if (ADDITIONAL.test(line)) {
      const cost = line.replace(ADDITIONAL, "").split(/\.(?: |$)/)[0]!;
      return [{ cost: cost[0]!.toUpperCase() + cost.slice(1), again: /any number of times/.test(cost) }];
    }
    if (!COST_KEYWORD.test(line)) return [];
    // "Kicker {A} and/or {B}" is two kickers (CR 702.33b).
    const [first, second] = line.replace(/\.$/, "").split(" and/or ");
    return [first!, ...(second ? [`Kicker ${second}`] : [])].map((cost) => ({ cost, again: /^(Multikicker|Replicate|Squad|Escalate)\b/.test(cost) }));
  });
  return costs.filter(({ cost }, i) => costs.findIndex((other) => other.cost === cost) === i);
}
type ManaColor = PlayManaChoice["mana"][number];
const MANA: readonly ManaColor[] = ["W", "U", "B", "R", "G", "C"];
const COUNTS = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
/** A face's printed mana productions, reminder text included (a basic land's
 * only text): each "Add" option of an activated ability (CR 605.1a), with its
 * cost, and a written count "in any combination of colors" (CR 106.1a) as
 * `combination`. A display hint only; the chooser offers every colour as well. */
export function printedMana(text: string | null | undefined): { mana: ManaColor[]; cost: string; combination?: number }[] {
  return (text ?? "").split("\n").flatMap((raw) => {
    const line = raw.trim().replace(/^\((.*)\)$/, "$1"), colon = line.indexOf(":");
    const cost = line.slice(0, colon).replace(/^[A-Z][\w' ,-]* — /, "").trim(), effect = line.slice(colon + 1);
    // A quoted ability is granted to other permanents, not this one's.
    if (colon < 0 || line.slice(0, colon).includes("\"") || !/\bAdd\b/.test(effect)) return [];
    const combination = COUNTS.indexOf(/\bAdd (\w+) mana in any combination of colors/.exec(effect)?.[1] ?? "") + 1;
    if (combination) return [{ mana: [], cost, combination }];
    const any = /any (color|type)/.test(effect) ? MANA.filter((c) => c !== "C" || /any type/.test(effect)).map((c) => [c]) : [];
    const parts = any.length ? any : effect.split(/,? or |, /).map((part) => [...part.matchAll(/\{([WUBRGC])\}/g)].map((m) => m[1] as ManaColor));
    return parts.filter((mana) => mana.length).map((mana) => ({ mana, cost }));
  });
}

type Frame = PlaytestView["session"]["frame"];
interface PrintedContext {
  s: PlaytestView["session"];
  f: Frame;
  act: (action: PlaytestAction) => void;
  later: (build: (frame: Frame, latest: PlaytestView) => PlaytestAction | null) => void;
  batch: (actions: Extract<PlaytestAction, { type: "batch" }>["actions"]) => void;
}

/** The printed modes of a stack object, each click choosing one or taking it
 * back; one that may repeat is added again, and Clear starts over. */
function modeItems(ctx: PrintedContext, obj: Frame["objects"][string]): PlayMenuItem[] {
  const { modes, again } = printedModes(shownFaces(ctx.s.cards[obj.oracle_id], obj).face.text, obj.ability?.text), chosen = obj.modes ?? [];
  if (!modes.length) return [];
  // As printed, however they were picked (CR 700.2, 608.2c).
  const choose = (next: (now: readonly string[]) => string[]) => ctx.later((frame) => frame.zones.stack.includes(obj.id)
    ? { type: "modes", id: obj.id, modes: next(frame.objects[obj.id]!.modes ?? []).sort((a, b) => modes.indexOf(a) - modes.indexOf(b)) } : null);
  return [{ id: "modes", label: "Mode", items: [
    ...modes.map((mode, i): PlayMenuItem => {
      const times = chosen.filter((m) => m === mode).length;
      return { id: `mode-${i}`, label: mode, keepOpen: true, detail: times > 1 ? `Chosen ×${times}` : times ? "Chosen" : undefined,
        onSelect: () => choose((now) => !again && now.includes(mode) ? now.filter((m) => m !== mode) : [...now, mode]) };
    }),
    ...(chosen.length ? [{ id: "mode-clear", label: "Clear modes", separated: true, onSelect: () => choose(() => []) }] : []),
  ] }];
}
/** The printed additional costs, then any other recorded: a click pays one
 * or takes it back, one payable several times is paid again. */
function costItems(ctx: PrintedContext, { id, costs: paid = [] }: Frame["objects"][string], printed: { cost: string; again: boolean }[]): PlayMenuItem {
  const rank = (cost: string) => { const at = printed.findIndex((p) => p.cost === cost); return at < 0 ? printed.length : at; };
  const pay = (next: (now: readonly string[]) => string[]) => ctx.later((frame) => frame.zones.stack.includes(id)
    ? { type: "costs", id, costs: next(frame.objects[id]!.costs ?? []).sort((a, b) => rank(a) - rank(b)).slice(0, 100) } : null);
  const own = [...new Set(paid)].filter((cost) => rank(cost) === printed.length).map((cost) => ({ cost, again: false }));
  return { id: "costs", label: "Extra costs", items: [
    ...[...printed, ...own].map(({ cost, again }, i): PlayMenuItem => {
      const times = paid.filter((c) => c === cost).length;
      // Taking back a typed cost removes its row, and with it the focus.
      return { id: `cost-${i}`, label: cost, keepOpen: i < printed.length, detail: times > 1 ? `Paid ×${times}` : times ? "Paid" : undefined,
        onSelect: () => pay((now) => !again && now.includes(cost) ? now.filter((c) => c !== cost) : [...now, cost]) };
    }),
    ...(paid.length ? [{ id: "cost-clear", label: "Clear extra costs", separated: true, onSelect: () => pay(() => []) }] : []),
    { id: "cost-other", label: "Other", separated: printed.length + paid.length > 0, input: { placeholder: "What was paid", submitLabel: "Add",
      onSubmit: (value) => pay((now) => [...now, value.slice(0, 500)]) } },
  ] };
}
/** What the player records as chosen while casting or activating (CR
 * 601.2b): modes, X, additional costs and both halves of a split card with
 * fuse (CR 702.102). Printed text decides which rows show, nothing more. */
export function choiceItems(ctx: PrintedContext, obj: Frame["objects"][string]): PlayMenuItem[] {
  if (obj.face_down) return [];
  const { face } = shownFaces(ctx.s.cards[obj.oracle_id], obj), text = plainLines(obj.ability?.text ?? face.text).join("\n");
  const { id, ability } = obj, halves = ctx.s.cards[obj.oracle_id]!.faces;
  const items = modeItems(ctx, obj);
  if (obj.x !== undefined || /\bX\b/.test(`${ability ? "" : face.manaCost ?? ""}\n${text}`)) items.push({ id: "x", label: "X", detail: obj.x === undefined ? undefined : String(obj.x),
    input: { placeholder: "Value of X", initial: obj.x === undefined ? "" : String(obj.x), submitLabel: "Set", number: true, clears: true,
      onSubmit: (value) => {
        const x = value ? Math.min(Number(value), 1000000) : null;
        if (x !== (obj.x ?? null) && (x === null || (Number.isInteger(x) && x >= 0))) ctx.act({ type: "x", id, x });
      } } });
  if (ability?.kind !== "triggered") items.push(costItems(ctx, obj, ability ? [] : printedCosts(face.text)));
  if (obj.fused || (!ability && halves.length === 2 && halves.some((half) => /^Fuse\b/m.test(half.oracle_text ?? ""))))
    items.push({ id: "fused", label: obj.fused ? `Cast only ${faceOf(ctx.s.cards[obj.oracle_id], obj.face).name}` : "Cast both halves", onSelect: () => ctx.act({ type: "fused", id, fused: !obj.fused }) });
  return items;
}
/** Records mana a permanent adds, tapping it when its cost has {T}. */
export function recordMana(ctx: PrintedContext, id: string, delta: Partial<Record<ManaColor, number>>, cost: string) {
  const obj = ctx.f.objects[id];
  if (!obj) return;
  ctx.batch([{ type: "mana", delta, ...(obj.controller ? { seat: obj.controller } : {}) },
    ...(cost.includes("{T}") && !obj.tapped ? [{ type: "tap" as const, ids: [id], tapped: true }] : [])]);
}
/** A permanent's mana options: its printed productions, then every other
 * colour, since the table records any mana. One with {T} in its cost also
 * taps the permanent, in the same step. A combination opens `combine` with
 * its count; `recordMana` then records the split. */
export function manaChoices(ctx: PrintedContext, id: string, done: () => void, combine: (total: number, cost: string) => void): PlayManaChoice[] {
  const obj = ctx.f.objects[id];
  if (!obj) return [];
  const printed = obj.face_down ? [] : printedMana(playedFace(ctx.s.cards, obj).oracle_text);
  const plain = new Set(printed.flatMap((p) => p.mana.length === 1 && p.cost === "{T}" ? p.mana : []));
  return [...printed, ...MANA.filter((c) => !plain.has(c)).map((c): ReturnType<typeof printedMana>[number] => ({ mana: [c], cost: "" }))].map(({ mana, cost, combination }) => ({
    mana, label: [cost !== "{T}" && cost, combination && `Any combination · ${combination}`].filter(Boolean).join(" · "),
    choose: () => {
      if (combination) { combine(combination, cost); return; }
      const delta: Partial<Record<ManaColor, number>> = {};
      for (const c of mana) delta[c] = (delta[c] ?? 0) + 1;
      recordMana(ctx, id, delta, cost);
      done();
    },
  }));
}
