import { withReadContext } from "../read-context.ts";
import { priceResolver } from "../prices.ts";
import type { Actor } from "../actor.ts";
// Text for agents (contract §10): compact, meant to be read, grouped the way
// the deck is organized. No JSON blobs and no ids the agent will not need.
// Counts are always the app's, stated outright, so the reader never counts.

import type { Database } from "../sqlite.ts";
import type { CardRow, ResolutionFailure } from "../cards.ts";
import type { ActivityEntry } from "../activity.ts";
import { type BracketMapping, getPower, profileLines, targetText } from "../deck/power.ts";
import { deckTokens, type DeckToken } from "../deck/tokens.ts";
import type { tokenStatus } from "../token-catalog.ts";
import type { PublicDeckState } from "../state.ts";
import { getBrief } from "../deck/brief.ts";
import { type Finding, checkDeck } from "../deck/checks.ts";
import type { DeckComparison } from "../deck/fork.ts";
import { type CardDecision, type LogEntry, listLog } from "../deck/log.ts";
import { type ProposalView, listProposals } from "../deck/proposals.ts";
import {
  type DeckCardView,
  type DeckSummary,
  type DeckView,
  getDeck,
  requireDeck,
} from "../deck/service.ts";
import { type DocumentEditView, listDocumentEdits } from "../documents.ts";
import { type Format, formatOf, inDeck, sizeText } from "../formats.ts";
import { type LoadedScope, type MemoryView, loadScope } from "../memory.ts";
import { type CostEstimate, type Currency, type PriceMetadata, formatPrice } from "../prices.ts";
import type { PlayerStats } from "../stats.ts";

// The corner stat as the card prints it: power/toughness, or loyalty.
function statline(c: { power: string | null; toughness: string | null; loyalty: string | null }): string {
  return c.power != null && c.toughness != null
    ? ` ${c.power}/${c.toughness}`
    : c.loyalty != null
      ? ` [${c.loyalty}]`
      : "";
}

const indent = (text: string, by = "    ") =>
  text
    .split("\n")
    .map((l) => `${by}${l}`)
    .join("\n");

// Spec §4.4: a card's price is the cheapest printing's, and is part of how
// the card is shown everywhere. A card with no price shows none.
function priceTag(cents: number | null | undefined, quantity = 1, currency: Currency = "USD"): string {
  if (cents == null) return "";
  return ` · ${formatPrice(cents, currency)}${quantity > 1 ? " each" : ""}`;
}

/** Amount and unpriced count; source/date appears once in the response. */
function costPhrase(cost: CostEstimate & PriceMetadata): string {
  const missing = cost.unpriced
    ? `; ${cost.unpriced} card${cost.unpriced === 1 ? " has" : "s have"} no price and ${cost.unpriced === 1 ? "is" : "are"} not counted`
    : "";
  return `${formatPrice(cost.cents, cost.currency)} at the cheapest printing of each card${missing}`;
}

/** One card: name, cost, type, stats, price; oracle text beneath when asked. */
export function cardLine(
  c: Pick<
    CardRow,
    "name" | "mana_cost" | "type_line" | "oracle_text" | "power" | "toughness" | "loyalty" | "cents" | "currency"
  >,
  opts: { text?: boolean; quantity?: number; suffix?: string } = {},
): string {
  const qty = opts.quantity && opts.quantity > 1 ? `${opts.quantity}x ` : "";
  const cost = c.mana_cost ? ` ${c.mana_cost}` : "";
  const head = `- ${qty}${c.name}${cost} — ${c.type_line}${statline(c)}${priceTag(c.cents, opts.quantity, c.currency)}${opts.suffix ?? ""}`;
  return opts.text === false || !c.oracle_text ? head : `${head}\n${indent(c.oracle_text)}`;
}

function range(min: number | null, max: number | null): string {
  if (min == null && max == null) return "no target";
  if (min != null && max != null) return min === max ? `target ${min}` : `target ${min}–${max}`;
  return min != null ? `target ${min}+` : `target up to ${max}`;
}

// ---------- memories and decisions, as they attach to other things ----------

export function memoryLine(m: MemoryView): string {
  const where = m.scope === "global" ? "global" : `deck "${m.deck_name}"`;
  const flags = [where, m.basis === "inferred" ? "inferred — a hypothesis" : "stated"];
  if (m.owner_touched) flags.push("the owner's");
  if (m.status !== "active") flags.push(m.status);
  return `- memory #${m.id} (${flags.join(", ")}): ${m.text}`;
}

export function decisionLine(r: CardDecision): string {
  const what = r.action === "printing" ? `printing change (${r.kind})` :
    r.kind === "reject"
      ? `the owner rejected ${r.action === "add" ? "adding" : "cutting"} it`
      : r.kind === "accept"
        ? `the owner accepted ${r.action === "add" ? "adding" : "cutting"} it`
        : r.kind === "undo"
          ? `undone (${r.action})`
          : r.kind === "import"
            ? `${r.action === "add" ? "added" : "cut"} by an import`
            : `${r.action === "add" ? "added" : r.action === "cut" ? "cut" : "role changed"} directly by ${r.author}`;
  const where = r.from_deck ? `in "${r.from_deck}", which this deck was forked from` : `at revision ${r.revision}`;
  const parts = [`- decision #${r.log_id} ${where}: ${what}`];
  if (r.decision_reason) parts.push(`the owner's reason: "${r.decision_reason}"`);
  if (r.reason && r.kind !== "edit") parts.push(`it was proposed because: "${r.reason}"`);
  if (r.undone) parts.push("(later undone)");
  return parts.join(" — ");
}

/** The context the app attaches to a card wherever it appears (contract §7, §8). */
export interface CardContext {
  memories?: MemoryView[];
  decisions?: CardDecision[];
  /** Other decks holding the card; only present when the call asked for it (§4.2). */
  myDecks?: string[];
  /** "banned in Pioneer"; absent for a legal card. */
  legality?: string;
  /** "in the deck" / "on the maybe list", when a deck was named. */
  membership?: string;
}

export function cardWithContext(card: CardRow, ctx: CardContext = {}, text = true): string {
  const lines = [cardLine(card, { text, suffix: ctx.membership ? `  (${ctx.membership})` : "" })];
  const notes: string[] = [];
  if (ctx.legality) notes.push(`- ${ctx.legality}`);
  for (const r of ctx.decisions ?? []) notes.push(decisionLine(r));
  for (const m of ctx.memories ?? []) notes.push(memoryLine(m));
  if (ctx.myDecks?.length) notes.push(`- in your decks: ${ctx.myDecks.join(", ")}`);
  if (notes.length) lines.push(indent(notes.join("\n"), "  "));
  return lines.join("\n");
}

export function resolutionFailureLine(f: ResolutionFailure): string {
  if (f.problem === "ambiguous")
    return (
      `- "${f.ref}" is the name of more than one card. Use an oracle_id: ` +
      f.candidates.map((c) => `${c.name} (${c.oracle_id})`).join("; ")
    );
  return f.suggestions.length
    ? `- "${f.ref}" is NOT a card name. Closest names: ${f.suggestions.join("; ")}`
    : `- "${f.ref}" is NOT a card name, and nothing similar exists.`;
}

// ---------- the deck ----------

export const DECK_SECTIONS = [
  "brief",
  "power",
  "list",
  "maybe",
  "tokens",
  "state",
  "checks",
  "memories",
  "proposals",
  "decisions",
] as const;
export type DeckSection = (typeof DECK_SECTIONS)[number];

function header(view: { deck: DeckView["deck"]; computed: { card_count: number; cost: PriceMetadata } }): string {
  const d = view.deck;
  const format = formatOf(d.format);
  const bits = [
    `format ${format.name}`,
    `lifecycle ${d.category}`,
    `revision ${d.revision}`,
    `edit version ${d.edit_version}`,
    ...(format.commanders ? [`identity ${d.color_identity || (d.ci_mask === 0 ? "colourless" : "none yet (no commander)")}`] : []),
    `${view.computed.card_count}/${sizeText(format)} cards`,
  ];
  if (d.parent) bits.push(`forked from deck ${d.parent.id} "${d.parent.name}"`);
  else if (d.upstream) bits.push(`forked from ${d.upstream.owner_handle}/${d.upstream.name} (shared deck ${d.upstream.slug})`);
  if (d.visibility !== "private") bits.push(`${d.visibility}, link /d/${d.slug}`);
  const rule = d.category === "archived"
    ? "Archived: read-only. View, export or fork it; only the owner can restore it."
    : (d.category === "paper"
      ? "Paper: change its cards only with propose_changes."
      : "Theorycrafted: edit its cards directly with edit_cards.") + " Brief and power target changes always require proposals.";
  return `# Deck ${d.id} "${d.name}" — ${bits.join(" · ")}\n${rule}\n${priceSourceLine(view.computed.cost)}`;
}

function compactHeader(db: Database, actor: Actor, deckId: number): string {
  const deck = requireDeck(db, actor, deckId);
  const { n } = db.prepare("SELECT TOTAL(quantity) n FROM deck_cards WHERE deck_id=? AND maybe=0 AND role<>'companion'").get(deckId) as { n: number };
  const parent = deck.parent_id == null ? null : db.prepare("SELECT id,name FROM decks WHERE id=? AND user_id=?").get(deck.parent_id, actor.user_id) as { id: number; name: string } | undefined;
  return header({ deck: { ...deck, publish_decisions: !!deck.publish_decisions, parent: parent ?? null,
    upstream: deck.parent_slug && deck.parent_owner_handle ? { slug: deck.parent_slug, owner_handle: deck.parent_owner_handle, name: deck.parent_name ?? "" } : null },
    computed: { card_count: n, cost: priceResolver(db, actor) } });
}

export function stateLines(view: Pick<DeckView, "slots" | "computed"> & { deck: { format: string } }): string {
  const c = view.computed, format = formatOf(view.deck.format), size = sizeText(format);
  const lines = [
    `- Cards: ${c.card_count}/${size} (${countPhrase(format, c.card_count)})`,
    `- Lands: ${c.land_count} · average mana value of nonlands: ${
      c.average_mana_value == null ? "n/a" : c.average_mana_value.toFixed(2)
    }`,
    `- Curve (mana value: cards): ${Object.entries(c.curve).map(([b, n]) => `${b}: ${n}`).join(", ")}`,
    `- Legacy raw colour-letter count, all printed faces including flexible alternatives: ${
      Object.entries(c.pips).filter(([, n]) => n > 0).map(([k, n]) => `${k} ${n}`).join(", ") || "none"
    }`,
  ];
  const mana = c.mana;
  const face = mana.first_face;
  const manaColors = ["W", "U", "B", "R", "G"] as const;
  const manaTypes = [...manaColors, "C"] as const;
  lines.push(`- Mana comparison, first printed face (fixed cost symbols / recognized land copies / other permanent copies): ${manaColors.map(color => `${color} ${face.costs.fixed_symbols[color]}/${face.sources.land.by_type[color]}/${face.sources.nonland.by_type[color]}`).join("; ")}`);
  lines.push(`- Separate mana options: flexible costs ${Object.entries(face.costs.flexible_symbols).map(([symbol, count]) => `${symbol} ×${count}`).join(", ") || "none"}; any-colour sources ${face.sources.land.any_color_copies} land / ${face.sources.nonland.any_color_copies} other; C sources ${face.sources.land.by_type.C} land / ${face.sources.nonland.by_type.C} other.`);
  if (face.costs.generic_units || face.costs.snow_symbols || face.costs.fixed_symbols.C || Object.values(face.costs.variable_symbols).some(Boolean) || face.costs.no_printed_cost_nonland_copies) lines.push(`- Other first-face cost counts: generic units ${face.costs.generic_units}; fixed C ${face.costs.fixed_symbols.C}; snow ${face.costs.snow_symbols}; variable symbols ${Object.entries(face.costs.variable_symbols).map(([symbol, count]) => `${symbol} ${count}`).join(", ")}; no printed nonland cost ${face.costs.no_printed_cost_nonland_copies}.`);
  lines.push(`- Mana-source coverage: ${mana.coverage.recognized_source_copies} recognized (${mana.coverage.partial_source_copies} partial), ${mana.coverage.unresolved_source_copies} unresolved, ${mana.coverage.no_supported_source_pattern_copies} without a supported pattern; ${mana.coverage.cost_issue_copies} copies with cost issues.`);
  if (mana.coverage.other_face_copies > 0) lines.push(`- Other printed faces, separately (not simultaneous): ${manaTypes.map(color => `${color} ${mana.other_faces.costs.fixed_symbols[color]}/${mana.other_faces.sources.land.by_type[color]}/${mana.other_faces.sources.nonland.by_type[color]}`).join("; ")}; generic ${mana.other_faces.costs.generic_units}, snow ${mana.other_faces.costs.snow_symbols}, variables ${Object.entries(mana.other_faces.costs.variable_symbols).map(([symbol, count]) => `${symbol} ${count}`).join(", ")}, flexible ${Object.entries(mana.other_faces.costs.flexible_symbols).map(([symbol, count]) => `${symbol} ×${count}`).join(", ") || "none"}; any-colour sources ${mana.other_faces.sources.land.any_color_copies} land / ${mana.other_faces.sources.nonland.any_color_copies} other.`);
  lines.push("- The mana comparison counts printed symbols and narrow direct tap-source patterns, not available mana or casting odds. It keeps flexible costs, any-colour output and other faces separate; multicolour source rows overlap. Conditional, spell, fetch and granted production is not resolved.");
  // Nothing to say until prices have been loaded once.
  if (c.chosen) lines.push(`- Chosen printings: ${formatPrice(c.chosen.cents, c.cost.currency)} for ${c.chosen.copies - c.chosen.unpriced}/${c.chosen.copies} copies, ${c.chosen.selected} explicitly chosen.`);
  if (c.cost.as_of) lines.push(`- Estimated cost: ${costPhrase(c.cost)}`);
  if (c.pending.adds || c.pending.cuts)
    lines.push(
      `- Awaiting the owner's decision: +${c.pending.adds} / −${c.pending.cuts}; if all were accepted the deck would be ${c.pending.projected_count}/${size}`,
    );
  if ((c.pending.adds || c.pending.cuts) && c.cost.as_of)
    lines.push(`- Estimated cost if accepted: ${formatPrice(c.pending.projected_cost.cents, c.cost.currency)} (${c.pending.cost_delta.cents >= 0 ? "+" : "−"}${formatPrice(Math.abs(c.pending.cost_delta.cents), c.cost.currency)}); ${c.pending.projected_cost.unpriced} unpriced cards.`);
  if (view.slots.length) {
    lines.push(`- Slots:`);
    for (const s of c.slot_deltas) {
      const status =
        s.status === "under"
          ? ` — UNDER by ${-s.delta}`
          : s.status === "over"
            ? ` — OVER by ${s.delta}`
            : "";
      lines.push(`  - ${s.name}: ${s.count} primary (${range(s.target_min, s.target_max)})${status}; ${s.secondary_count} secondary; ${s.coverage_count} total coverage`);
    }
    lines.push(`  - unslotted: ${c.unslotted_count}`);
  }
  if (c.side_count) lines.push(`- Sideboard: ${c.side_count}/${format.sideboard}${c.cost.as_of ? ` · estimated cost ${formatPrice(c.side_cost.cents, c.cost.currency)}, not in the deck's` : ""}`);
  if (c.maybe_count) lines.push(`- On the maybe list (outside the deck): ${c.maybe_count}`);
  return lines.join("\n");
}

function countPhrase({ deck: { min, max } }: Format, count: number): string {
  if (count < min) return `${min - count} short`;
  if (max !== undefined && count > max) return `${count - max} over`;
  return min === max ? `exactly ${min}` : `at least ${min}`;
}

export function findingLines(findings: Finding[]): string {
  if (!findings.length) return "No problems found by the deterministic checks.";
  return findings
    .map((f) => `- ${f.severity === "error" ? "PROBLEM" : "note"}: ${f.title}. ${f.detail}`)
    .join("\n");
}

/** One line after a write: the numbers an agent would otherwise go and count. */
export function afterWrite(db: Database, actor: Actor, deckId: number): string {
  const view = getDeck(db, actor, deckId);
  const c = view.computed, format = formatOf(view.deck.format);
  const problems = checkDeck(db, actor, deckId);
  const off = c.slot_deltas
    .filter((s) => s.status === "under" || s.status === "over")
    .map((s) => `${s.name} ${s.status} by ${Math.abs(s.delta)}`);
  return [
    `Deck ${view.deck.id} "${view.deck.name}" is now at revision ${view.deck.revision}: ${c.card_count}/${sizeText(format)} cards (${countPhrase(format, c.card_count)}), format ${format.name}, ${c.land_count} lands.`,
    c.cost.as_of ? `Estimated cost: ${costPhrase(c.cost)}.` : null,
    off.length ? `Slots off target: ${off.join("; ")}.` : null,
    problems.length
      ? `Checks:\n${findingLines(problems)}`
      : "Checks: no problems.",
  ]
    .filter(Boolean)
    .join("\n");
}

function listSection(view: Pick<DeckView, "cards" | "slots" | "tags" | "computed"> & { deck: { format: string } }, withText: boolean): string {
  const tagName = new Map(view.tags.map((t) => [t.id, t.name]));
  const slotName = new Map(view.slots.map(s => [s.id, s.name]));
  const line = (c: DeckCardView, side = false) => {
    const printings = side ? c.side_printings : c.printings;
    const tags = c.tag_ids.map((id) => tagName.get(id)).filter(Boolean);
    return cardLine(c, {
      text: withText,
      quantity: side ? c.side : c.quantity,
      suffix: [printings?.map(p => `  [${p.quantity}x ${p.set} ${p.number} ${p.finish}, ${p.cents == null ? "unpriced" : formatPrice(p.cents, c.currency)}${p.printing ? "" : ", no longer listed"}]`).join(""), c.role !== "card" && c.slot_id != null ? `  [primary slot: ${slotName.get(c.slot_id)}]` : "",
        c.secondary_slot_ids.length ? `  [secondary slots: ${c.secondary_slot_ids.map(id => slotName.get(id)).join(", ")}]` : "",
        tags.length ? `  [tags: ${tags.join(", ")}]` : ""].join(""),
    });
  };
  const main = view.cards.filter(inDeck);
  const groups: string[] = [];
  const commanders = main.filter((c) => c.role === "commander");
  if (formatOf(view.deck.format).commanders) groups.push(
    `### Command zone (${commanders.length})\n${commanders.map((c) => line(c)).join("\n") || "(empty — no commander chosen)"}`,
  );
  const cards = main.filter((c) => c.role === "card");
  for (const s of view.slots) {
    const inSlot = cards.filter((c) => c.slot_id === s.id);
    const delta = view.computed.slot_deltas.find((d) => d.slot_id === s.id)!;
    groups.push(
      `### ${s.name} (${delta.count} primary; ${range(s.target_min, s.target_max)}; ${delta.secondary_count} secondary)\n${inSlot.map((c) => line(c)).join("\n") || "(no ordinary cards primarily filed here)"}` +
      (delta.secondary_count ? `\nSecondary contributors: ${main.filter(c => c.role !== "companion" && c.secondary_slot_ids.includes(s.id)).map(c => `${c.quantity > 1 ? `${c.quantity}x ` : ""}${c.name}`).join("; ")}` : ""),
    );
  }
  const unslotted = cards.filter((c) => c.slot_id == null);
  if (unslotted.length)
    groups.push(
      `### ${view.slots.length ? "Unslotted" : "Cards"} (${view.computed.unslotted_count})\n${unslotted.map((c) => line(c)).join("\n")}`,
    );
  const companion = main.filter((c) => c.role === "companion");
  if (companion.length)
    groups.push(`### Companion (outside the deck)\n${companion.map((c) => line(c)).join("\n")}`);
  if (view.computed.side_count)
    groups.push(`### Sideboard (${view.computed.side_count}; outside the deck)\n${view.cards.filter((c) => c.side).map((c) => line(c, true)).join("\n")}`);

  const vocab = [
    view.slots.length
      ? null
      : "This deck defines no slots; that is allowed. Define some with define_slots if filing would help.",
    view.slots.length ? "List grouped by primary purpose. Targets count only primary assignments; secondary purposes are shown separately." : null,
    view.tags.length ? `Tags in use: ${view.tags.map((t) => t.name).join(", ")}` : null,
  ].filter(Boolean);
  return [`## List`, ...vocab, ...groups].join("\n\n");
}

export function tokenLines(view: { tokens: DeckToken[]; tokens_status: ReturnType<typeof tokenStatus> }): string {
  const heading = `## Tokens and emblems (${view.tokens.length} types; maybe list excluded)`;
  if (!view.tokens_status.ready) return `${heading}\nToken data is not ready; refresh card data first.`;
  const note = `Scryfall related tokens as of ${view.tokens_status.as_of?.slice(0, 10)}; includes copy markers and conditional effects. This is a reference list, not a prediction of quantities.`;
  return [heading, note, ...view.tokens.map(t => `- ${t.name}${t.power != null && t.toughness != null ? ` ${t.power}/${t.toughness}` : ""} — ${t.type_line}${t.colors ? ` (${t.colors})` : ""}; from ${t.producer_count}: ${t.made_by.map(c => c.name).join("; ")}${t.oracle_text ? `\n${indent(t.oracle_text)}` : ""}`),
    ...(!view.tokens.length ? ["(no related tokens or emblems)"] : [])].join("\n");
}

export function renderScope(loaded: LoadedScope, label: string): string {
  if (!loaded.memories.length && !loaded.omitted) return `(no ${label} memories yet)`;
  const lines = loaded.memories.map(memoryLine);
  if (loaded.over)
    lines.push(
      `- OVER BUDGET: ${loaded.omitted} more ${label} memor${loaded.omitted === 1 ? "y" : "ies"} did not fit ` +
        `(${loaded.used}/${loaded.budget} estimated tokens loaded). Consolidate this scope: ` +
        `search_memories to read the rest, then merge, supersede or retire with revise_memory.`,
    );
  return lines.join("\n");
}

export function proposalLines(proposals: ProposalView[], edits: DocumentEditView[]): string {
  const lines: string[] = [];
  for (const p of proposals) {
    const pending = p.items.filter((i) => i.status === "pending");
    if (!pending.length) continue;
    lines.push(`- proposal #${p.id} by ${p.author}${p.summary ? `: ${p.summary}` : ""} [current; based on r${p.base_revision ?? "unknown"}${p.stale ? "; stale" : ""}]`);
    for (const i of pending)
      lines.push(
        `  - ${i.action} ${i.card_name}${i.to_maybe ? ", moving it to the maybe list" : ""}${i.side ? i.action === "add" ? " to the sideboard" : " from the sideboard" : ""}${i.secondary_slot_names.length ? ` [secondary slots: ${i.secondary_slot_names.join(", ")}]` : ""}${i.group_id ? ` (group "${i.group_id}")` : ""}: ${i.reason}`,
      );
  }
  for (const e of edits)
    lines.push(
      `- proposed ${e.kind === "profile" ? "profile" : `brief (${e.kind.replace("_", " ")})`} edit #${e.id} by ${e.author}: ${e.reason} [current${e.group_id ? `; approval group #${e.group_id}` : ""}; based on r${e.base_revision ?? "unknown"}${e.stale ? "; stale" : ""}]`,
    );
  return lines.join("\n") || "(nothing is awaiting the owner's decision)";
}

export function logLines(entries: LogEntry[]): string {
  if (!entries.length) return "(none)";
  return entries
    .map((e) => {
      const head = [`- #${e.id}`];
      if (e.deck_name) head.push(`deck ${e.deck_id} "${e.deck_name}" rev ${e.revision}`);
      else head.push("profile");
      head.push(e.ts.slice(0, 10), `by ${e.author}`);
      const verb =
        e.kind === "accept" ? "ACCEPTED" : e.kind === "reject" ? "REJECTED" : e.kind.toUpperCase();
      let line = `${head.join(" · ")} — ${verb}: ${e.summary}`;
      if (e.decision_reason) line += ` — the owner's reason: "${e.decision_reason}"`;
      if (e.undone_by) line += ` (undone by #${e.undone_by})`;
      if (e.reviewed_at == null) line += " [unreviewed]";
      // The cards of a decision carry the proposer's reasons; a long batch is
      // already summarized and is not repeated card by card.
      const cards =
        e.kind === "accept" || e.kind === "reject" || e.cards.length <= 6
          ? e.cards
              .map(
                (c) =>
                  `  - ${c.action} ${c.quantity > 1 ? `${c.quantity}x ` : ""}${c.card_name}${c.side ? " (sideboard)" : ""}${c.reason && c.action !== "role" ? `: ${c.reason}` : ""}`,
              )
              .join("\n")
          : "";
      return cards ? `${line}\n${cards}` : line;
    })
    .join("\n");
}

export function renderDeck(
  db: Database, actor: Actor,
  deckId: number,
  sections: readonly DeckSection[] = DECK_SECTIONS,
  withText = true,
): string {
  return withReadContext(() => {
    const want = new Set(sections);
    // Brief, memory, power, proposal and history reads need only a small header.
    // Materialize the list/computed composite only when those sections need it.
    const needsView = ["list", "maybe", "state", "checks"].some(section => want.has(section as DeckSection));
    const view = needsView ? getDeck(db, actor, deckId) : null;
    const out: string[] = [view ? header(view) : compactHeader(db, actor, deckId)];

    if (want.has("brief")) {
      const brief = getBrief(db, actor, deckId);
      const engines = brief.engines.map((e) => {
        const pieces = e.pieces
          .map((p) => `${p.name}${p.in_deck ? "" : " (NOT in the deck)"}${p.note ? ` — ${p.note}` : ""}`)
          .join("; ");
        return `- ${e.name}: ${e.description || "(no description)"}\n  pieces: ${pieces || "(none listed)"}`;
      });
      out.push(
        `## Brief (the owner's document)\n### Thesis\n${brief.thesis || "(not written yet)"}\n### Constraints\n${
          brief.constraints_md || "(none recorded)"
        }\n### Engines\n${engines.join("\n") || "(none defined)"}`,
      );
    }
    if (want.has("power")) out.push(renderPower(getPower(db, actor, deckId)));
    if (want.has("list")) out.push(listSection(view!, withText));
    if (want.has("tokens")) out.push(tokenLines(deckTokens(db, actor, deckId)));
    if (want.has("maybe")) {
      const maybe = view!.cards.filter((c) => c.maybe);
      if (maybe.length)
        out.push(
          `## Maybe list (${maybe.length}; outside the deck)\n` +
            maybe
              .map(c => cardLine(c, { text: withText, suffix: [
                c.slot_id == null ? "" : `  [primary slot: ${view!.slots.find(s => s.id === c.slot_id)?.name}]`,
                c.secondary_slot_ids.length ? `  [secondary slots: ${c.secondary_slot_ids.map(id => view!.slots.find(s => s.id === id)?.name).join(", ")}]` : "",
                c.maybe_note ? `  — ${c.maybe_note}` : "",
              ].join("") }))
              .join("\n"),
        );
    }
    if (want.has("state")) out.push(`## Computed state (the app's counts; do not recount)\n${stateLines(view!)}`);
    if (want.has("checks")) out.push(`## Checks\n${findingLines(checkDeck(db, actor, deckId))}`);
    if (want.has("memories"))
      out.push(`## Memories for this deck\n${renderScope(loadScope(db, actor, "deck", deckId), "deck")}`);
    if (want.has("proposals"))
      out.push(
        `## Awaiting the owner's decision\n${proposalLines(
          listProposals(db, actor, { deckId, status: "open" }),
          listDocumentEdits(db, actor, { deckId, status: "pending" }),
        )}`,
      );
    if (want.has("decisions"))
      out.push(`## Recent decisions and changes (newest first)\n${logLines(listLog(db, actor, { deckId, limit: 15 }))}`);
    return out.join("\n\n");
  });
}

/** A shared deck as its viewers may read it (contract §18.7): PublicDeckState only. */
export function renderPublicDeck(shared: PublicDeckState, sections: readonly DeckSection[] = DECK_SECTIONS, withText = true): string {
  const d = shared.deck;
  const want = new Set(sections);
  const format = formatOf(d.format);
  const bits = [
    `format ${format.name}`,
    `lifecycle ${d.category}`,
    ...(format.commanders ? [`identity ${d.color_identity || "none yet (no commander)"}`] : []),
    `${shared.computed.card_count}/${sizeText(format)} cards`,
  ];
  if (d.parent) bits.push(`forked from ${d.parent.owner_handle}/${d.parent.name}`);
  const out = [
    `# Shared deck ${d.slug} "${d.name}" — ${bits.join(" · ")}\n` +
      `${d.visibility === "public" ? "Public deck" : `Shared deck (${d.visibility})`} owned by ${d.owner.handle}; read-only. Nothing here can be changed. To build on it, fork it with fork_deck (deck: "${d.slug}"); ` +
      `the fork is the principal's own Theorycrafted deck and starts without memories or decisions. compare_decks takes it as other.`,
  ];
  if (want.has("brief")) {
    const engines = shared.engines.map((e) =>
      `- ${e.name}: ${e.description || "(no description)"}\n  pieces: ${e.pieces.map((p) => `${p.name}${p.in_deck ? "" : " (NOT in the deck)"}${p.note ? ` — ${p.note}` : ""}`).join("; ") || "(none listed)"}`);
    out.push(`## Brief (the owner's document)\n### Thesis\n${shared.brief.thesis || "(not written yet)"}\n### Constraints\n${shared.brief.constraints_md || "(none recorded)"}\n### Engines\n${engines.join("\n") || "(none defined)"}`);
  }
  if (want.has("power")) {
    const p = shared.power;
    const mapping = (m: BracketMapping) => `Suggested bracket: ${m.bracket == null ? "Undetermined" : `${m.bracket} — ${m.name}`}${m.provisional ? " (provisional)" : ""}`;
    out.push([
      "## Power — target and the owner's assessment",
      "### Target",
      p.target ? `${profileLines(p.target.profile).join("\n")}\nGame Changers: ${p.target.game_changers_max == null ? "No limit set" : `at most ${p.target.game_changers_max}`}${p.target.notes ? `\n${p.target.notes}` : ""}\n${mapping(p.target.mapping)}` : "Not set.",
      "### The owner's latest assessment",
      p.latest_owner_assessment
        ? `${p.latest_owner_assessment.confidence}, evidence: ${p.latest_owner_assessment.evidence}${p.latest_owner_assessment.stale ? " — the list has changed since" : ""}\n${profileLines(p.latest_owner_assessment.profile).join("\n")}\nReasoning: ${p.latest_owner_assessment.notes}\n${mapping(p.latest_owner_assessment.mapping)}`
        : "Not assessed by the owner.",
    ].join("\n"));
  }
  if (want.has("list")) out.push(listSection(shared, withText));
  if (want.has("tokens")) out.push(tokenLines(shared));
  if (want.has("maybe")) {
    const maybe = shared.cards.filter((c) => c.maybe);
    if (maybe.length) out.push(`## Maybe list (${maybe.length}; outside the deck)\n${maybe.map((c) => cardLine(c, { text: withText })).join("\n")}`);
  }
  // The cost line names the store and date, priced for this viewer; nothing is pending here.
  if (want.has("state")) out.push(`## Computed state (the app's counts; do not recount)\n${stateLines(shared)}`);
  if (want.has("checks")) out.push(`## Checks\n${findingLines(shared.checks)}`);
  if (want.has("decisions"))
    out.push(`## The owner's published decisions (newest first)\n${shared.decisions
      ? shared.decisions.slice(0, 15).map((e) => `- ${e.at.slice(0, 10)} ${e.kind} by the ${e.by}: ${e.summary}${e.reason ? ` — reason: ${e.reason}` : ""}`).join("\n") || "(none)"
      : "(the owner has not published this deck's decisions)"}`);
  if (want.has("memories") || want.has("proposals"))
    out.push("Memories and proposals belong to the deck's owner and are never shared.");
  return out.join("\n\n");
}

export function renderPower(power: ReturnType<typeof getPower>): string {
  const mapping = (m: ReturnType<typeof getPower>["history"][number]["mapping"]) => [
    `Suggested bracket: ${m.bracket == null ? "Undetermined" : `${m.bracket} — ${m.name}`}${m.provisional ? " (provisional)" : ""}`,
    ...m.reasons.filter(s => !m.conflicts.includes(s)).map(s => `  - ${s}`),
    ...m.conflicts.map(s => `  - REVIEW: ${s}`),
    ...(m.unknowns.length ? [`  - Unknown: ${m.unknowns.join("; ")}`] : []),
  ].join("\n");
  const lines = ["## Power — target and current assessment", "### Target", power.target
    ? `${targetText(power.target)}\n${mapping(power.target.mapping)}` : "Not set. Use propose_power_target to help the owner set one."];
  lines.push("### Current assessment");
  const a = power.assessment;
  if (a) lines.push(`Assessment #${a.id} by ${a.author}, r${a.revision}, ${a.confidence}, evidence: ${a.evidence}${a.owner_touched ? "; the owner's assessment takes precedence" : ""}${a.stale ? " — STALE: cards changed; assess the current revision again" : ""}`,
    profileLines(a.profile).join("\n"), `Reasoning: ${a.notes}`, mapping(a.mapping));
  else lines.push("Not assessed. Read the list, then use assess_deck_power with its revision and your evidence.");
  const g = power.game_changers;
  lines.push(`Game Changers in the current list (app's count): ${g.count}${g.unknown_cards ? ` known; ${g.unknown_cards} card(s) have no metadata — refresh card data` : ""}${g.cards.length ? ` — ${g.cards.map(c => c.name).join("; ")}` : ""}`);
  if (power.differences.length) lines.push("### Differences from target", ...power.differences.map(d => `- ${d.field}: target ${d.target}; current ${d.current}`));
  lines.push("Field anchors: " + power.fields.map(f => `${f.label}: ${f.options.map(o => `${o.value} (${o.hint})`).join(" / ")}`).join("\n"));
  lines.push(`Bracket suggestions use Wizards guidance of ${power.guidance.version}; they guide pregame discussion, not rules certification. Unknowns and conflicts require review. Consistency, resilience and interaction are descriptive, not averaged into a score.`);
  return lines.join("\n");
}

// ---------- everything else ----------

export function rosterLines(decks: DeckSummary[]): string {
  if (!decks.length) return "(no decks yet)";
  return decks
    .map((d) => {
      const format = formatOf(d.format);
      const bits = [
        format.name,
        ...(format.commanders ? [d.commanders.join(" + ") || "no commander", d.color_identity || "—"] : []),
        `${d.card_count}/${sizeText(format)}`,
        `lifecycle ${d.category}`,
      ];
      if (d.parent_name) bits.push(`fork of "${d.parent_name}"`);
      if (d.visibility !== "private") bits.push(d.visibility);
      const waiting = d.pending_items + d.pending_document_edits;
      if (waiting) bits.push(`${waiting} awaiting decision`);
      return `- deck ${d.id} "${d.name}" — ${bits.join(" · ")}`;
    })
    .join("\n");
}

export function renderMemories(memories: MemoryView[]): string {
  if (!memories.length) return "No memories match.";
  return memories
    .map((m) => {
      const extra = [`written by ${m.author} ${m.created_at.slice(0, 10)}`];
      if (m.revised_at !== m.created_at) extra.push(`revised ${m.revised_at.slice(0, 10)}`);
      if (m.deck_revision != null) extra.push(`at deck revision ${m.deck_revision}`);
      if (m.cards.length) extra.push(`cards: ${m.cards.map((c) => c.name).join(", ")}`);
      if (m.superseded_by) extra.push(`superseded by #${m.superseded_by}`);
      return `${memoryLine(m)}\n  (${extra.join("; ")})`;
    })
    .join("\n");
}

export function renderCompare(d: DeckComparison): string {
  const cards = (list: DeckComparison["only_in_a"]) =>
    list
      .map((c) => `- ${c.quantity > 1 ? `${c.quantity}x ` : ""}${c.name}${c.mana_cost ? ` ${c.mana_cost}` : ""} — ${c.type_line}${c.role !== "card" ? ` (${c.role})` : ""}`)
      .join("\n") || "(none)";
  const other = d.b.id != null
    ? `deck ${d.b.id} "${d.b.name}" (rev ${d.b.revision}, ${d.b.card_count} cards)`
    : `${d.b.owner_handle}'s shared deck ${d.b.slug} "${d.b.name}" (${d.b.card_count} cards)`;
  const out = [
    `# Deck ${d.a.id} "${d.a.name}" (rev ${d.a.revision}, ${d.a.card_count} cards) compared with ` +
      other + (d.b_is_parent ? " — its parent" : ""),
    `${d.shared_count} cards are in both. Maybe lists are not compared.`,
    `## Only in "${d.a.name}" (${d.only_in_a.length})\n${cards(d.only_in_a)}`,
    `## Only in "${d.b.name}" (${d.only_in_b.length})\n${cards(d.only_in_b)}`,
  ];
  if (d.quantity_differs.length)
    out.push(
      `## Different quantities\n${d.quantity_differs.map((q) => `- ${q.name}: ${q.in_a} vs ${q.in_b}`).join("\n")}`,
    );
  if (d.role_differs.length)
    out.push(
      `## Different roles\n${d.role_differs.map((q) => `- ${q.name}: ${q.in_a} vs ${q.in_b}`).join("\n")}`,
    );
  return out.join("\n\n");
}

export function renderStats(s: PlayerStats): string {
  const out = [
    `# What the owner builds — computed from ${s.deck_count} Paper deck(s) in ${s.families} famil${s.families === 1 ? "y" : "ies"}`,
    "These are the app's counts. A fork and its parent count as one family toward reuse.",
    `## Decks\n${
      s.decks
        .map(
          (d) =>
            `- deck ${d.id} "${d.name}" (Paper${d.forked_from ? `, fork of "${d.forked_from}"` : ""}): ` +
            `${d.commanders.join(" + ") || "no commander"} · ${d.color_identity || "—"} · ${d.card_count} cards · ` +
            `${d.land_count} lands · avg MV ${d.average_mana_value ?? "n/a"}`,
        )
        .join("\n") || "(none)"
    }`,
    `## Colours\nDecks including each colour: ${Object.entries(s.colors).map(([c, n]) => `${c} ${n}`).join(", ")}\n` +
      `By exact identity: ${s.identities.map((i) => `${i.identity} ×${i.decks}`).join(", ") || "(none)"}`,
    `## Commander creature types\n${s.commander_types.map((t) => `${t.type} ×${t.decks}`).join(", ") || "(none)"}`,
    `## Averages per deck\nMana value of nonlands: ${s.averages.mana_value ?? "n/a"} · lands: ${s.averages.lands ?? "n/a"}\n` +
      `Cards by type: ${Object.entries(s.averages.by_type).map(([k, n]) => `${k} ${n}`).join(", ") || "(none)"}\n` +
      `Curve: ${Object.entries(s.averages.curve).map(([k, n]) => `${k}: ${n}`).join(", ") || "(none)"}`,
  ];
  if (s.slots.length)
    out.push(
      `## Slots the owner uses\n${s.slots.map((x) => `- ${x.name}: in ${x.decks} deck(s), averaging ${x.average_count} cards`).join("\n")}`,
    );
  out.push(
    `## Nonbasic cards in more than one deck family (${s.reused_cards.length} shown)\n${
      s.reused_cards.map((c) => `- ${c.name} — ${c.type_line} — ${c.decks} families`).join("\n") || "(none)"
    }`,
  );
  return out.join("\n\n");
}

export function renderActivity(entries: ActivityEntry[]): string {
  return entries.map((e) => `- ${e.ts} ${e.actor} ${e.action}: ${e.summary}`).join("\n") || "(none)";
}

/** One source/date line per agent response; card lines stay compact. */
export function priceSourceLine(price: PriceMetadata): string {
  return `Prices: ${price.store === "tcgplayer" ? "TCGplayer" : "Cardmarket"} (${price.currency}), Scryfall daily estimates as of ${price.as_of?.slice(0,10) ?? "unknown (not loaded)"}.`;
}
