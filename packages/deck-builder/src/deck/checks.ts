import { memoRead } from "../read-context.ts";
import { requireDeck } from "./service.ts";
import type { Actor } from "../actor.ts";
// Deterministic checks (contract §9): computed on request from the current list,
// never stored, never a model's arithmetic. Judgement about a deck is an
// agent's work and reaches the app as proposals and memories, not here.

import type { Database } from "../sqlite.ts";
import { formatOf, inDeck, sizeText, type DeckProblem, type Format } from "../formats.ts";
import { getPower } from "./power.ts";
import { getBrief } from "./brief.ts";
import { getDeck } from "./service.ts";
import { commanderPair, isBackground, roleEligibility } from "./roles.ts";

export interface Finding {
  key: string;
  severity: "error" | "warn";
  title: string;
  detail: string;
  oracle_id?: string;
  card_name?: string;
}

const cardCount = (n: number) => `${n} ${n === 1 ? "card" : "cards"}`;

/** What a problem is called and what it means, for the deck page and agents. */
function problemText(format: Format, p: DeckProblem, identity: string): Pick<Finding, "key" | "title" | "detail"> {
  switch (p.code) {
    case "size": {
      const short = p.count < p.min;
      return { key: "card_count", title: `Deck is ${p.count}/${sizeText(format)}`,
        detail: `${cardCount(short ? p.min - p.count : p.count - p.max!)} ${short ? "short of" : "over"} ${short ? p.min : p.max}.` +
          (short && format.commanders ? " Commanders count toward it; companions don't." : "") };
    }
    case "sideboard_size": return { key: "sideboard_size", title: p.max ? `Sideboard is ${p.count} of ${p.max}` : `${format.name} decks have no sideboard`,
      detail: p.max ? `${cardCount(p.count - p.max)} over ${p.max}.` : "Move its cards into the deck or cut them." };
    case "commanders": return !format.commanders ? { key: "commander_count", title: `${format.name} decks have no commander`, detail: "Make it an ordinary card." }
      : p.count ? { key: "commander_count", title: `More than ${p.max} commanders`, detail: `The deck has ${p.count}.` }
      : { key: "no_commander", title: "No commander", detail: "The deck has no card in the command zone." };
    case "legality_unknown": return { key: "legality_unknown", title: `${format.name} card data isn't loaded yet`,
      detail: `Nothing here says which cards are legal in ${format.name} until the next full card refresh.` };
    case "color_identity": return { key: `identity:${p.oracle_id}`, title: `${p.name} is outside the deck's color identity`,
      detail: `Card identity ${p.color_identity || "C"} does not fit ${identity || "C"}.` };
    case "copies": return { key: `copies:${p.oracle_id}`, title: `${p.quantity}× ${p.name} exceeds its copy limit`, detail: `Limit is ${p.limit}.` };
    case "restricted": return { key: `restricted:${p.oracle_id}`, title: `${p.name} is restricted in ${format.name}`, detail: `One copy is allowed; the deck has ${p.quantity}.` };
    case "banned": return { key: `banned:${p.oracle_id}`, title: `${p.name} is banned in ${format.name}`, detail: `On the ${format.name} banned list.` };
    case "not_legal": return { key: `not_legal:${p.oracle_id}`, title: `${p.name} is not legal in ${format.name}`, detail: `Scryfall marks this card as not legal in ${format.name}.` };
  }
}

export function checkDeck(db: Database, actor: Actor, deckId: number): Finding[] {
  return memoRead(db, `checks:${actor.user_id}:${deckId}`, () => readChecks(db, actor, deckId));
}
function readChecks(db: Database, actor: Actor, deckId: number): Finding[] {
  requireDeck(db, actor, deckId);
  const { deck, cards, computed } = getDeck(db, actor, deckId);
  const format = formatOf(deck.format);
  const main = cards.filter(inDeck);
  const findings: Finding[] = [];

  for (const p of computed.problems) findings.push({ severity: "error", ...problemText(format, p, deck.color_identity),
    ...("oracle_id" in p ? { oracle_id: p.oracle_id, card_name: p.name } : {}) });

  for (const c of cards.filter(c => c.retired)) findings.push({
    key: `retired:${c.oracle_id}`, severity: "warn", title: `${c.name}: retired printing/oracle id`,
    detail: "Absent from the latest Scryfall bulk data; retained for this deck and its history. Verify the current card identity.",
    oracle_id: c.oracle_id, card_name: c.name,
  });

  const commanders = main.filter((c) => c.role === "commander");
  const pair = commanders.length === 2 ? commanderPair(commanders[0], commanders[1]) : null;
  for (const c of commanders) {
    if (!roleEligibility(c).can_be_commander && !(pair === "background" && isBackground(c))) {
      findings.push({
        key: `commander_ineligible:${c.oracle_id}`,
        severity: "error",
        title: `${c.name} cannot be your commander`,
        detail: "Not a legendary creature, Vehicle, or Spacecraft with power/toughness, and has no “can be your commander” text.",
        oracle_id: c.oracle_id,
        card_name: c.name,
      });
    }
  }
  if (commanders.length === 2 && !pair) {
    findings.push({
      key: "commander_pair",
      severity: "error",
      title: "These commanders can't be partners",
      detail: `${commanders.map(c => c.name).join(" + ")}: two commanders need a shared partner ability, Partner with each other, a Background, or Doctor's companion with a Doctor.`,
    });
  }

  for (const s of computed.slot_deltas) {
    if (s.status === "under" || s.status === "over") {
      findings.push({
        key: `slot_${s.status}:${s.slot_id}`,
        severity: "warn",
        title: `${s.name} is ${s.status} target, ${s.count} of ${s.target_min ?? 0}–${s.target_max ?? "∞"}`,
        detail: `${cardCount(Math.abs(s.delta))} ${s.status === "under" ? "below the minimum" : "above the maximum"}. Targets are soft, so change the target if this count is deliberate.`,
      });
    }
  }

  // Spec §6: an engine's pieces are card references so this is a lookup.
  for (const engine of getBrief(db, actor, deckId).engines) {
    const missing = engine.pieces.filter((p) => !p.in_deck);
    if (missing.length)
      findings.push({
        key: `engine_incomplete:${engine.id}`,
        severity: "warn",
        title: `Engine "${engine.name}" is missing ${missing.length} of ${engine.pieces.length} piece(s)`,
        detail: `Not in the deck: ${missing.map((p) => p.name).join(", ")}.`,
      });
  }

  for (const c of main.filter((c) => c.role === "companion")) {
    findings.push({
      key: `companion_unchecked:${c.oracle_id}`,
      severity: "warn",
      title: `${c.name}'s companion condition is not checked`,
      detail: "Deck-building conditions need rules evaluation this app does not have; verify by hand.",
      oracle_id: c.oracle_id,
      card_name: c.name,
    });
  }

  const power = getPower(db, actor, deckId);
  if (power.assessment?.stale) findings.push({
    key: "power_assessment_stale", severity: "warn", title: "Power assessment needs review",
    detail: `Assessed at r${power.assessment.revision}; the current list is r${deck.revision}. Reassess before comparing it with the target.`,
  });
  if (power.differences.length) findings.push({
    key: "power_target_gap", severity: "warn", title: "Power profile differs from target",
    detail: power.differences.map(d => `${d.field}: target ${d.target}, current ${d.current}`).join("; "),
  });
  return findings;
}
