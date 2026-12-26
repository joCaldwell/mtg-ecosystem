import { attackedBadge, attackedShort, blockedBadge, blockingBadge, castCostMark, commanderShort, costCutMark, exertedBadge, groupCards, linesCrowded, spokenMana } from '@multiverse/game-ui/badges';
import type { PlayBadge, PlayCard, PlayLane, PlayPile, PlayTableModel } from '@multiverse/game-ui';
import type { DecisionContext, DecisionRequest } from '../../decisions/controls.ts';
import { COMBAT_STEPS, type AbilityMute, type TriggerRule } from '../../decisions/priority-stops.ts';
import { seatHandle, namedSlots, type TableDraft, type TablePick } from '../../decisions/table-choice.ts';
import { draftedPairs, dropped, dropTablePairs, pairCharge, pairPrice, pairTablePick, subjectSlots, type PairSlot, type TablePairing } from '../../decisions/table-pairing.ts';
import type { BeatSpeed } from '../../presentation/live-beats.ts';
import type { LiveTableModel } from '../../presentation/live-play.ts';
import type { View } from '../../presentation/live-printings.ts';
import { words } from '../../presentation/live-faces.ts';
import { isType } from '../../presentation/log-lines.ts';
import type { TrailStep } from '../../session/read-state.ts';
import { seatAim } from '../../presentation/seat-names.ts';
import { pickMarks } from './choosing.ts';

/** The live stack's resolution beats: the session's committed views with
 * their events, each view's stack zone, and the speed setting. */
export interface LiveBeats {
  /** From the last step shown to the one that is: nothing before it plays. */
  readonly trail: readonly TrailStep[];
  /** The session's own steps, for what the bar says of the open decision. */
  readonly recent: readonly TrailStep[];
  readonly onStackIdle?: (() => void) | undefined;
  readonly until?: number | undefined;
  /** What the live view's last steps did lands in one go (`live-playback.ts`). */
  readonly brief?: boolean | undefined;
  readonly liveDuringCombat?: TrailStep['observation'] | null;
  readonly stackAt: (step: TrailStep) => readonly PlayCard[] | null;
  readonly speed: BeatSpeed;
  readonly onSpeedChange: (speed: BeatSpeed) => void;
}

/** Trigger rules as the host keeps them, every game's and this game's, and
 * this game's ability mutes. */
export interface TableRules {
  readonly every: readonly TriggerRule[];
  readonly game: readonly TriggerRule[];
  readonly mutes: readonly AbilityMute[];
}

export const NO_RULES: TableRules = { every: [], game: [], mutes: [] };
export const NO_CARDS: readonly PlayCard[] = [];

/** A cost being paid for stack entry `stack`: its mana cost, and the
 * permanents already tapped when payment began. */
export interface Payment {
  readonly stack: string;
  readonly resolving: boolean;
  readonly cost: Extract<DecisionRequest['shape'], { shape: 'pay' }>['cost'];
  readonly tapped: ReadonlySet<string>;
  /** CR 400.7: keep the disclosed name even if the maker is sacrificed for mana. */
  readonly makers: ReadonlyMap<string, string>;
}

/** A move shown before core confirms it: where the card goes, or a pass. */
export type Move = { readonly token: string; readonly to: 'lands' | 'stack' | 'pass'; readonly id: string };
export const MOVES: Partial<Record<string, Move['to']>> = { play_land: 'lands', cast: 'stack', cast_granted: 'stack', pass: 'pass' };

/** The pile browsed in the Gallery, whether it shows or the table does, and
 * the decision answered from it: once that moves on, the browse closes. */
export interface BrowseState {
  readonly pile: string;
  readonly open: boolean;
  readonly served?: string | undefined;
}

/** `pack`: the copies of a stack armed together to attack, `armed` the first of them. */
export type LocalState = { readonly picks: TableDraft; readonly armed: number | null; readonly pack?: readonly string[] | null };
/** The draft at one step: the picks, a card whose several choices are open, a subject armed to pair. */
export type DraftStep = LocalState & { readonly focus: string | null };
export type DraftState = DraftStep & { readonly identity: string; readonly past: readonly DraftStep[] };

/** `pair` is core's only other pick with slot subjects: a target per player. */
export const PAIR_WORDS = {
  attack: { subject: 'Attack', partner: 'Attack', with: 'with', one: 'attacker', many: 'attackers' },
  block: { subject: 'Block', partner: 'Block', with: 'with', one: 'block', many: 'blocks' },
  pair: { subject: 'Choose', partner: 'Target', with: 'for', one: 'target', many: 'targets' },
} as const;

/** A target only one player's slot takes needs no player picked first: the
 * draft with it added, given back, or in place of that slot's one pick. */
function directPair(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string) {
  const slots = pairing.role === 'pair' ? pairing.slots.filter((slot) => slot.allowed.some((end) => end.handle === id)) : [];
  const slot = slots.length === 1 ? slots[0]! : null, held = slot ? state.picks[slot.slot] ?? [] : [];
  const end = slot?.allowed.find((e) => e.handle === id);
  if (!slot || !end) return null;
  const from = slot.max === 1 && !held.includes(end.index) ? state.picks.map((picks, i) => i === slot.slot ? [] : picks) : state.picks;
  const picks = pairTablePick(asked, from, slot.slot, end.index);
  return picks && { slot, picks, picked: held.includes(end.index) };
}

/** The draft with the armed pack sent to `id`, as many as core lets go there
 * together, wherever they went before, or taken back when they go there already. */
function sendPack(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string): TableDraft | null {
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined, end = armed?.allowed.find((e) => e.handle === id);
  if (!armed || !end || !state.pack) return null;
  return state.picks[armed.slot]?.includes(end.index) ? dropTablePairs(asked, pairing, state.picks, state.pack, null)
    : dropTablePairs(asked, pairing, state.picks, dropped(asked, pairing, state.picks, state.pack, id), id);
}

/** What a card or seat offers while pairing: with a creature armed, what it
 * may pair with; otherwise the creatures. A click on a player's card sends the
 * attacker there: that stays a draft until confirmed. */
export function pairCandidate(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string) {
  const words = PAIR_WORDS[pairing.role];
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined;
  if (armed) {
    const ends = armed.allowed.filter((end) => end.handle === id);
    const picked = ends.some((end) => state.picks[armed.slot]?.includes(end.index));
    if (state.pack ? sendPack(pairing, asked, state, id) : ends.some((end) => pairTablePick(asked, state.picks, armed.slot, end.index)))
      return { label: `${words.partner} ${words.with} ${(state.pack?.length ?? 0) > 1 ? `${state.pack!.length} × ${armed.subject.label.split(' · ')[0]}` : armed.subject.label}`, short: words.partner, picked, ...(pairing.role === 'attack' ? { surface: true } : {}) };
  }
  const slots = subjectSlots(pairing, id);
  if (!slots.length) {
    const direct = directPair(pairing, asked, state, id);
    return direct && { label: `${words.partner} ${words.with} ${direct.slot.subject.label}`, short: words.partner, picked: direct.picked };
  }
  return { label: armed && slots.some((slot) => slot.slot === armed.slot) ? 'Done' : words.subject,
    picked: !!state.pack?.includes(id) || slots.some((slot) => slot.slot === state.armed || (state.picks[slot.slot]?.length ?? 0) > 0) };
}

/** A click while pairing: on an armed creature's partner, pairs or unpairs
 * them, with as many of its pack as core lets go there together; on a creature, arms it, or pairs it at once when it has exactly one
 * choice; on the armed creature, disarms it. */
export function pairChoose(pairing: TablePairing, asked: DecisionRequest, state: LocalState, id: string): LocalState | null {
  const armed = state.armed !== null ? pairing.slots[state.armed] : undefined;
  if (armed) {
    const sent = sendPack(pairing, asked, state, id);
    if (sent) return { picks: sent, armed: null };
    const end = state.pack ? undefined : armed.allowed.find((e) => e.handle === id && state.picks[armed.slot]?.includes(e.index))
      ?? armed.allowed.find((e) => e.handle === id && pairTablePick(asked, state.picks, armed.slot, e.index));
    if (end) {
      const picks = pairTablePick(asked, state.picks, armed.slot, end.index);
      if (!picks) return null;
      // A creature that may take more pairs, such as a blocker of several attackers, stays armed.
      return { picks, armed: (picks[armed.slot]?.length ?? 0) >= armed.max ? null : armed.slot };
    }
  }
  const slot: PairSlot | undefined = subjectSlots(pairing, id)[0];
  if (!slot) {
    const direct = directPair(pairing, asked, state, id);
    return direct && { picks: direct.picks, armed: null };
  }
  if (state.armed === slot.slot) return { picks: state.picks, armed: null };
  if (slot.allowed.length === 1) {
    const picks = pairTablePick(asked, state.picks, slot.slot, slot.allowed[0]!.index);
    return picks ? { picks, armed: null } : null;
  }
  return { picks: state.picks, armed: slot.slot };
}

/** The table with the drafted pairs on it: an attacker points at the seat
 * it will attack, in that seat's colour; blockers and what they block carry
 * a badge naming each other. A creature with an attack requirement carries
 * core's words for it from the start, and an attacker in `exerted` says so.
 * Display only; the answer is the draft. */
export function withPairs(model: PlayTableModel, pairing: TablePairing, asked: DecisionRequest, picks: TableDraft, exerted: readonly string[] = []): PlayTableModel {
  const pairs = draftedPairs(pairing, picks);
  const required = pairing.slots.filter((slot) => slot.requirement && slot.subject.handle);
  if (!pairs.length && !required.length) return model;
  const tones = new Map(model.opponents?.map((seat) => [seat.id, seat.tone ?? 0]));
  const seatOf = new Map<string, string>();
  // A planeswalker is named by its type, as once the attack is declared.
  const walkers = new Map<string, string | undefined>();
  model.opponents?.forEach((seat) => seat.cards.forEach((card) => { seatOf.set(card.id, seat.id); walkers.set(card.id, attackedShort(card.face.typeLine)); }));
  const extra = new Map<string, { attack?: PlayCard['attack']; marks: PlayBadge[] }>();
  const at = (id: string) => { let e = extra.get(id); if (!e) extra.set(id, e = { marks: [] }); return e; };
  for (const slot of required) at(slot.subject.handle!).marks.push({ key: 'requirement', short: '', icon: 'attack', label: slot.requirement!, tone: 'accent' });
  const into = new Map<string, string[]>();
  const blocked = new Map<string, string[]>();
  // A row's pairs that share a charge are paid once (CR 509.1d), so they make one price mark.
  const owed = new Map<string, { subject: string; price: string; names: string[] }>();
  for (const { slot, partner } of pairs) {
    const subject = slot.subject.handle;
    if (!subject) continue;
    const c = asked.candidates[partner.index];
    if (pairing.role === 'attack') {
      const seat = c?.candidate === 'player' ? seatHandle(c.player) : partner.handle ? seatOf.get(partner.handle) : undefined;
      const aim = c?.candidate === 'player' ? seatAim(c.player) : { short: `→ ${walkers.get(partner.handle ?? '') ?? commanderShort(partner.label)}` };
      at(subject).attack = { seat: seat ?? '', ...aim, label: `Will attack ${partner.label}`, tone: seat ? tones.get(seat) ?? 0 : 0, ...(c?.candidate === 'object' ? { planeswalker: true } : {}) };
      if (exerted.includes(subject)) at(subject).marks.push(exertedBadge(['you']));
    } else if (pairing.role === 'block') blocked.set(subject, [...blocked.get(subject) ?? [], partner.label]);
    else {
      // A copy's number ("Saproling · 2") is nowhere on the table: only the label has it.
      const [name = ''] = partner.label.split(' · ');
      at(subject).marks.push({ key: `pair:${partner.index}`, short: '→', named: commanderShort(name), label: `Chose ${partner.label}`, tone: 'accent' });
    }
    // What core says this declaration costs stands by it (CR 508.1h, 509.1d).
    const price = pairPrice(asked, slot.slot, partner.index);
    if (price) {
      const key = `price:${pairCharge(asked, slot.slot, partner.index)}`, mark = owed.get(`${subject}:${key}`) ?? { subject, price, names: [] };
      mark.names.push(partner.label.split(' · ')[0]!);
      owed.set(`${subject}:${key}`, mark);
    }
    if (partner.handle && !partner.handle.startsWith('seat:')) into.set(partner.handle, [...(into.get(partner.handle) ?? []), slot.subject.label]);
  }
  for (const [key, { subject, price, names }] of owed) at(subject).marks.push({ key, short: price, label: `Costs ${spokenMana(price)} to ${pairing.role} ${names.join(', ')}`, tone: 'accent' });
  const blocks = pairing.role !== 'block' ? [] : pairs.flatMap(({ slot, partner }) => slot.subject.handle && partner.handle ? [{ blocker: slot.subject.handle, attacker: partner.handle }] : []);
  // One mark for all it blocks: a name for one, whole where no line shows it, else how many.
  const crowded = linesCrowded(blocks.map(({ attacker }) => attacker));
  for (const [id, names] of blocked) at(id).marks.push({ key: 'blocks', label: `Will block ${names.join(', ')}`, tone: 'accent',
    ...(names.length > 1 ? { short: `Blocks ${names.length}` } : ((name) => crowded ? { short: `Blocks ${name}`, wraps: true } : { short: 'Blocks', named: name })(commanderShort(names[0]!.split(' · ')[0]!))) });
  // A blocked attacker leaves its pile, so the next blocker takes one no one blocks; blockers of the same attackers share one.
  const parts = new Map<string, string>();
  if (pairing.role === 'block') for (const { slot, partner } of pairs) if (slot.subject.handle && partner.handle) {
    parts.set(partner.handle, partner.handle);
    parts.set(slot.subject.handle, [parts.get(slot.subject.handle), partner.handle].filter(Boolean).join(' '));
  }
  for (const [id, names] of into) {
    at(id).marks.push(pairing.role === 'block' ? blockedBadge(names, true) : pairing.role === 'attack' ? attackedBadge(names, true)
      : { key: 'paired', tone: 'bad', short: 'Target', label: `Target for ${names.join(', ')}` });
  }
  const card = (c: PlayCard): PlayCard => {
    const e = extra.get(c.id);
    const attachments = c.attachments?.map(card);
    return { ...c, ...(parts.has(c.id) ? { stackPart: parts.get(c.id)! } : {}), ...(e?.attack ? { attack: e.attack } : {}), ...(e?.marks.length ? { marks: [...(c.marks ?? []), ...e.marks.map((m) => ({ ...m, choice: true }))] } : {}), ...(attachments ? { attachments } : {}) };
  };
  const rows = (lanes: PlayTableModel['battlefield']) => lanes.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(card) })));
  return { ...model, battlefield: rows(model.battlefield), ...(blocks.length ? { blocks: [...model.blocks ?? [], ...blocks] } : {}),
    ...(model.opponents ? { opponents: model.opponents.map((seat) => ({ ...seat, cards: seat.cards.map(card), ...(seat.battlefield ? { battlefield: rows(seat.battlefield) } : {}) })) } : {}) };
}

/** The table with each blocker whose attacker is on a board not in
 * `shown`, where no line can go, naming it on its mark. The front row
 * (withFront) is on the viewer's board, and its lines are there until damage. */
export function withAway(model: PlayTableModel, view: View, cards: ReadonlyMap<string, PlayCard>, shown: ReadonlySet<string>): PlayTableModel {
  const badges = new Map<string, PlayBadge>(), blocking = new Map<string, string[]>();
  const crowded = linesCrowded(model.blocks?.map((pair) => pair.attacker) ?? []);
  const front = new Set(model.fronted && model.blocks?.length && !crowded && shown.has(seatHandle(view.viewer)) ? model.battlefield[0]!.flatMap((lane) => lane.cards.map((card) => card.id)) : []);
  const away = (id: string) => { const seat = cards.get(id)?.seat; return seat !== undefined && !shown.has(seat) && !front.has(id); };
  const names = (ids: readonly string[]) => ids.map((id) => cards.get(id)?.face.name ?? 'a card');
  for (const { attacker, blockers } of view.combat) if (crowded || away(attacker)) for (const id of blockers) blocking.set(id, [...blocking.get(id) ?? [], attacker]);
  for (const [id, attackers] of blocking) badges.set(id, blockingBadge(names(attackers), true));
  return badges.size ? mapCards(model, (card) => { const badge = badges.get(card.id); return badge ? { ...card, marks: card.marks?.map((mark) => mark.key === badge.key ? badge : mark) ?? [] } : card; }) : model;
}

/** What decides a fight's damage, as the attackers and blockers show it. */
const FIGHTS = ['double strike', 'first strike', 'deathtouch', 'trample', 'indestructible', 'protection'];
/** What decides who can block an attacker. */
const EVASIONS = ['flying', 'menace'];

/** The table with each attacker's and blocker's keywords that decide a fight,
 * as core says it has them now, those that decide its damage first; then what decides
 * who can block an attacker, flying only while the viewer chooses (`blocking`). One a mark or counter already names stays with that. */
export function withFights(model: PlayTableModel, view: View, blocking: boolean): PlayTableModel {
  const attackers = new Set(view.combat.map((attack) => attack.attacker));
  const fighting = new Set([...view.combat.flatMap((attack) => [attack.attacker, ...attack.blockers]), ...(model.blocks ?? []).map((pair) => pair.blocker)]);
  if (!fighting.size) return model;
  const has = new Map(view.objects.flatMap(({ handle, keywords }) => {
    const names = fighting.has(handle) && keywords ? [...FIGHTS, ...attackers.has(handle) ? EVASIONS.slice(blocking ? 0 : 1) : []].flatMap((name) => keywords.filter((k) => k.name === name).map((k) => words(k.text))) : [];
    return names.length ? [[handle, names] as const] : [];
  }));
  return !has.size ? model : mapCards(model, (card) => {
    const marked = [...card.marks ?? [], ...card.counters ?? []].filter((mark) => !mark.struck).map((mark) => mark.label.toLowerCase());
    const fights = has.get(card.id)?.filter((name) => !marked.some((label) => label.startsWith(name.toLowerCase())));
    return fights?.length ? { ...card, fights } : card;
  });
}

/** A declaration of attackers or blockers as sent. */
export interface Declaration {
  readonly step: string;
  readonly pairing: TablePairing;
  readonly asked: DecisionRequest;
  readonly picks: TableDraft;
}
export const declareStep = (view: View) => `${view.turn.number}|${view.turn.step}`;

/** Whether core still asks what the sent declaration costs (CR 508.1g-j, 509.1d-f):
 * the view shows none of it until that is settled. A player with priority or
 * another seat's choice means it is, even with nothing left of it to show. */
export function undeclared({ step, pairing, picks }: Declaration, view: View): boolean {
  if (view.priority !== null || view.choosing?.chooser !== view.viewer) return false;
  const sent = draftedPairs(pairing, picks).map(({ slot }) => slot.subject.handle);
  const now = view.combat.flatMap((attack) => pairing.role === 'attack' ? [attack.attacker] : attack.blockers);
  return step === declareStep(view) && sent.length > 0 && !sent.some((id) => id && now.includes(id));
}

/** Keep the announced target visible when the draft changes. A hit marks
 * its damaging object, never the source of the replacement effect. */
export function withSlotMarks(table: PlayTableModel, { view, chipNames, tones, request, current, pick, asked, explanation, picks, aliases }: {
  readonly view: View;
  readonly chipNames: ReadonlyMap<string, string>;
  readonly tones: ReadonlyMap<number, number>;
  readonly request: DecisionRequest | null;
  readonly current: boolean;
  readonly pick: TablePick | null;
  readonly asked: DecisionRequest | null;
  readonly explanation: DecisionContext | null;
  readonly picks: TableDraft;
  readonly aliases: ReadonlyMap<string, string>;
}): PlayTableModel {
  const marks = new Map<string, PlayBadge[]>();
  const mark = (id: string, badge: PlayBadge) => {
    const handle = aliases.get(id) ?? id;
    const list = marks.get(handle) ?? [];
    if (!list.some((item) => item.key === badge.key)) list.push(badge);
    marks.set(handle, list);
  };
  for (const [handle, badge] of pickMarks(view, chipNames, tones, request?.player === view.viewer)) mark(handle, badge);
  if (current && pick && asked && explanation) {
    for (const { hit, text } of explanation.candidates ?? []) {
      const id = hit?.damage_source.current;
      if (id && hit?.source_ordinal) mark(id, { key: 'hit', short: String(hit.source_ordinal), label: text, tone: 'accent' });
    }
    explanation.slots?.forEach(({ original, name }, i, all) => {
      if (!original) return;
      const offered = pick.options.find((option) => option.slot === i && option.index === original.candidate);
      const id = offered?.handle ?? original.object ?? original.stack;
      if (id) mark(id, { key: `original-${i}`, short: all.length > 1 ? `↩${i + 1}` : offered ? 'Keep target' : 'Old target', label: name, tone: 'neutral' });
    });
    namedSlots(asked, explanation)?.forEach(({ slot, name }, i) => {
      for (const index of picks[slot] ?? []) {
        const handle = pick.options.find((option) => option.index === index && option.slot === slot)?.handle;
        if (handle) mark(handle, { key: `slot-${slot}`, short: String(i + 1), label: name, tone: 'accent' });
      }
    });
  }
  if (!marks.size) return table;
  const marked = (card: PlayCard) => {
    const rows = marks.get(card.id);
    if (!rows) return card;
    // Identical sources need separate badges even when normally piled.
    const split = rows.some((row) => row.key.startsWith('original-') || row.key === 'hit' || row.key === 'kept' || row.key === 'chosen');
    // Picks for different targets keep their own numbers; alike picks for one share a pile.
    const stackKey = split || !card.stackKey ? null : JSON.stringify([card.stackKey, ...rows.map((row) => row.key)]);
    return { ...card, stackKey, marks: [...rows.map((row) => ({ ...row, choice: true })), ...(card.marks ?? [])] };
  };
  const next = mapCards(table, marked);
  return table.stack ? { ...next, stack: { ...table.stack, cards: table.stack.cards.map(marked) } } : next;
}

/** The creatures attacking the viewer, and those blocking the viewer's own
 * attackers with the attackers each blocks. */
export function foesOf(view: View, cards: ReadonlyMap<string, PlayCard>): Map<string, string[]> {
  const foes = new Map<string, string[]>(), own = seatHandle(view.viewer);
  for (const { attacker, blockers, defender } of view.combat) {
    if (defender === view.viewer) foes.set(attacker, []);
    else if (cards.get(attacker)?.seat === own) for (const id of blockers) foes.set(id, [...foes.get(id) ?? [], attacker]);
  }
  return foes;
}

/** The one board all these cards show on: another seat's, null the viewer's,
 * undefined several. The viewer's front row (withFront) holds `foes`, unless
 * the board in `focus` holds them all. */
export function sharedBoard(ids: readonly (string | null | undefined)[], boards: ReadonlyMap<string, string>, foes: ReadonlyMap<string, unknown>, focus: string | null): string | null | undefined {
  const all = new Set(ids.map((id) => (id && boards.get(id)) ?? null)), one = all.size === 1 ? [...all][0]! : undefined;
  return one !== focus && ids.length && ids.every((id) => id && foes.has(id)) ? null : one;
}

/** Where each card of these rows stands, counted in the piles they show as. */
function standsAt(rows: PlayTableModel['battlefield']): Map<string, number> {
  return new Map(rows.flat().flatMap((lane) => groupCards(lane.cards)).flatMap(({ ids }, i) => ids.map((id) => [id, i] as const)));
}

/** The table with the blocked copies of each pile that attacks the viewer, on their board or its
 * own, in the order of their blockers, so that lines onto alike attackers don't cross. */
export function withUncrossed(model: PlayTableModel): PlayTableModel {
  if (!model.blocks?.length) return model;
  const blockers = new Map<string, string[]>(), front = model.battlefield[0]?.some((lane) => lane.id === 'attackers') ? 1 : 0, own = model.battlefield.slice(front);
  for (const { attacker, blocker } of model.blocks) blockers.set(attacker, [...blockers.get(attacker) ?? [], blocker]);
  const stand = standsAt(own);
  // Blockers in one pile share a line.
  const at = ({ id }: PlayCard) => { const all = [...new Set(blockers.get(id)!.map((blocker) => stand.get(blocker) ?? 0))]; return all.reduce((sum, place) => sum + place, 0) / all.length; };
  const order = (rows: PlayTableModel['battlefield']) => rows.map((row) => row.map((lane) => {
    const alike = new Map<string, PlayCard[]>();
    for (const card of lane.cards) if (card.stackKey && blockers.has(card.id)) alike.set(card.stackKey, [...alike.get(card.stackKey) ?? [], card]);
    for (const copies of alike.values()) copies.sort((a, b) => at(a) - at(b));
    return { ...lane, cards: lane.cards.map((card) => card.stackKey && blockers.has(card.id) ? alike.get(card.stackKey)!.shift()! : card) };
  }));
  return { ...model, battlefield: [...order(model.battlefield.slice(0, front)), ...own],
    ...(model.opponents ? { opponents: model.opponents.map((seat) => seat.battlefield ? { ...seat, battlefield: order(seat.battlefield) } : seat) } : {}) };
}

/** The creatures attacking the viewer, or blocking the viewer's own attackers,
 * as a front row on their board, so that each fight has both its ends there.
 * They keep their controller's seat: only core's offers act on them. One on
 * a visible battlefield stays there alone. Blockers stand in the order their
 * attackers have on the board, and keep it in `places` as others come and go.
 * The hand leaves room for the row through the whole of another player's
 * combat, whoever is attacked, so its cards never move as attackers do; on
 * the viewer's own turn nothing moves until there are blocks. */
export function withFront(model: PlayTableModel, view: View, cards: ReadonlyMap<string, PlayCard>, visibleSeats?: readonly string[], places: Map<string, number> = new Map()): PlayTableModel {
  const blocked = view.turn_owner === view.viewer, foes = new Map<string, number>();
  const stand = standsAt(model.battlefield);
  // By the first of a blocker's attackers on the board; those that share it as core has them on it.
  const at = (attacker: string | undefined) => stand.get(attacker ?? '') ?? 0, combat = [...view.combat].sort((a, b) => at(a.attacker) - at(b.attacker));
  for (const [id, attackers] of foesOf({ ...view, combat }, cards)) foes.set(id, at(attackers[0]));
  for (const id of places.keys()) if (!foes.has(id)) places.delete(id);
  for (const [id, place] of foes) if (!places.has(id)) places.set(id, place);
  const seats = new Map(model.opponents?.map((seat) => [seat.id, seat]));
  const row = [...foes.keys()].sort((a, b) => places.get(a)! - places.get(b)!).flatMap((id) => {
    const card = cards.get(id);
    if (!card || card.seat && visibleSeats?.includes(card.seat)) return [];
    // Equal blockers stand apart, each near its own attacker.
    return blocked && card.stackKey ? { ...card, stackKey: JSON.stringify([card.stackKey, card.stackPart]) } : card;
  }).map((card, _, all): PlayCard => {
    // Creatures of several seats in one row each say whose they are.
    const seat = all.some((other) => other.seat !== card.seat) ? seats.get(card.seat ?? '') : undefined;
    return seat ? { ...card, side: { seat: seat.id, tone: seat.tone ?? 0 }, marks: [...card.marks ?? [], { key: 'side', short: seat.name, label: `${seat.name}'s`, seat: seat.tone ?? 0, wraps: true, choice: true }] } : card;
  });
  const ahead = !blocked && (COMBAT_STEPS as readonly string[]).includes(view.turn.step) ? { ...model, rowsAhead: model.battlefield.length + 1 } : model;
  return !row.length ? ahead : { ...ahead, fronted: true, battlefield: [[blocked ? { id: 'blockers', label: 'Blocking you', cards: row } : { id: 'attackers', label: 'Attacking you', cards: row }], ...model.battlefield] };
}

/** The table as a move from the hand leaves it: a land in its matching
 * stack or a new slot, a spell on top of the stack. Display only. */
export function withMove(model: PlayTableModel, move: Move | null): PlayTableModel {
  const card = move && move.to !== 'pass' ? model.hand.cards.find((c) => c.id === move.id) : undefined;
  if (!move || !card) return model;
  const hand = { ...model.hand, cards: model.hand.cards.filter((c) => c !== card) };
  if (move.to === 'stack') return { ...model, hand, stack: { id: 'stack', label: 'Stack', ...model.stack, cards: [...model.stack?.cards ?? [], card] } };
  const land = { ...card, tapped: false };
  return { ...model, hand, battlefield: model.battlefield.map((row) => row.map((lane) => lane.id === 'lands' ? { ...lane, cards: [...lane.cards, land] } : lane)) };
}

/** The table with card `id`, in hand, on the battlefield or on top of a pile
 * (a clash, CR 701.30), shown as what the viewer is answering, out of its
 * stack of copies. Display only. */
export function withCurrent(model: PlayTableModel, id: string): PlayTableModel {
  const tops = (piles: readonly PlayPile[]) => piles.map((pile) => pile.top?.id === id ? { ...pile, top: { ...pile.top, current: true } } : pile);
  const next = mapCards(model, (card) => card.id === id ? { ...card, current: true, stackKey: null } : card);
  return { ...next, piles: tops(next.piles), ...(next.opponents ? { opponents: next.opponents.map((seat) => seat.piles ? { ...seat, piles: tops(seat.piles) } : seat) } : {}) };
}

/** The table with each copy a choice can turn on out of its alike copies'
 * pile, the reason among its facts: a creature that can't attack or tap yet
 * (CR 302.6), what the stack or an effect points at, and those `answered`
 * for one by one. Copies with the same reasons share a pile. */
export function withReasons(model: PlayTableModel, view: View | null, answered: readonly string[]): PlayTableModel {
  const reasons = new Map<string, Set<string>>();
  const add = (id: string, why: string) => { reasons.set(id, (reasons.get(id) ?? new Set()).add(why)); };
  for (const o of view?.objects ?? []) {
    if (o.zone.zone === 'battlefield' && isType(o, 'creature') && !o.attack_ready && !o.keywords?.some((k) => k.name === 'haste')) add(o.handle, 'Summoning sick');
  }
  if (view) {
    for (const card of model.stack?.cards ?? []) for (const target of card.onStack?.targets ?? []) if (target.card) add(target.card, `Targeted by ${card.face.name}`);
    for (const effect of model.effects ?? []) for (const id of effect.cards ?? []) add(id, `Affected by ${effect.source.name}`);
  }
  for (const id of answered) add(id, 'Already answered for');
  return reasons.size ? mapCards(model, (card) => {
    const why = [...reasons.get(card.id) ?? []].sort();
    return why.length && card.stackKey ? { ...card, stackKey: JSON.stringify([card.stackKey, why]), facts: [...card.facts ?? [], ...why] } : card;
  }) : model;
}

/** The table with what casting costs now on the viewer's cards in hand and in
 * the command zone, for those `costs` names (`castCosts`). */
export function withCosts(model: PlayTableModel, costs: ReadonlyMap<string, string>): PlayTableModel {
  if (!costs.size) return model;
  const card = (c: PlayCard): PlayCard => { const cost = costs.get(c.id); return cost ? { ...c, marks: [castCostMark(cost), ...c.marks ?? []] } : c; };
  return { ...model, hand: { ...model.hand, cards: model.hand.cards.map(card) },
    player: { ...model.player, zones: model.player.zones.map((zone) => ({ ...zone, cards: zone.cards.map(card) })) } };
}

/** The table with what each pick takes off the price, for those `cuts` names (`costCuts`). */
export function withCuts(model: PlayTableModel, cuts: ReadonlyMap<string, string>): PlayTableModel {
  return cuts.size ? mapCards(model, (c) => { const less = cuts.get(c.id); return less === undefined ? c : { ...c, marks: [costCutMark(less), ...c.marks ?? []] }; }) : model;
}

/** Every card in play and in hand, opponents' included, through `card`. */
export function mapCards(model: PlayTableModel, card: (c: PlayCard) => PlayCard): PlayTableModel {
  const each = (c: PlayCard): PlayCard => { const next = card(c); return next.attachments ? { ...next, attachments: next.attachments.map(each) } : next; };
  const rows = (rows: readonly (readonly PlayLane[])[]) => rows.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(each) })));
  return { ...model, hand: { ...model.hand, cards: model.hand.cards.map(each) }, battlefield: rows(model.battlefield),
    ...(model.opponents ? { opponents: model.opponents.map((seat) => ({ ...seat, cards: seat.cards.map(each), ...(seat.battlefield ? { battlefield: rows(seat.battlefield) } : {}) })) } : {}) };
}

/** The table with these permanents shown tapped. While a cost is paid
 * (`held`: what was tapped when it began), one tapped since is committed
 * instead, in its untapped place. Display only. */
export function withTapped(model: PlayTableModel, ids: ReadonlySet<string>, held: ReadonlySet<string> | null): PlayTableModel {
  if (!ids.size && !held) return model;
  const card = (c: PlayCard): PlayCard => {
    if (ids.has(c.id)) return { ...c, committed: true };
    const attachments = c.attachments?.map(card);
    return { ...c, ...(attachments && { attachments }), ...(held && c.tapped && !held.has(c.id) && { tapped: false, committed: true }) };
  };
  return { ...model, battlefield: model.battlefield.map((row) => row.map((lane) => ({ ...lane, cards: lane.cards.map(card) }))) };
}

/** The viewer's cards that a source used for the payment gives up or taps, marked with the word for it. A stack
 * with free copies left says how many go, for its face is one of those. */
export function withGivenUp(model: PlayTableModel, given: ReadonlyMap<string, { readonly word: string; readonly label: string }>): PlayTableModel {
  if (!given.size) return model;
  const { opponents: _, ...own } = model, going = new Map<string, number>();
  const stack = (c: PlayCard) => JSON.stringify([c.stackKey, given.get(c.id)?.label]);
  own.battlefield.flat(2).flatMap(({ cards }) => cards).forEach((c) => { if (c.stackKey && given.has(c.id)) going.set(stack(c), (going.get(stack(c)) ?? 0) + 1); });
  const uses = [...new Map([...given.values()].map((use) => [use.label, use])).values()];
  return { ...model, ...mapCards(own, (c) => {
    const use = given.get(c.id), marks = use ? [{ key: 'given', short: use.word, label: use.label, choice: true }]
      : c.stackKey ? uses.flatMap(({ word, label }, i) => { const n = going.get(JSON.stringify([c.stackKey, label])); return n ? [{ key: `given:${i}`, short: `${word} ×${n}`, label: `${n} ${label.charAt(0).toLowerCase()}${label.slice(1)}`, choice: true }] : []; }) : [];
    return marks.length ? { ...c, marks: [...marks, ...c.marks ?? []] } : c;
  }) };
}

/** Handles a click on the visible table reaches: cards that take a choice
 * and every seat. Pile tops only show; their choices are prompt buttons. */
export function clickable(model: PlayTableModel): Set<string> {
  const all = new Set<string>();
  const add = (card: PlayCard) => { all.add(card.id); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => { all.add(seat.id); seat.cards.forEach(add); });
  if (model.player.id) all.add(model.player.id);
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  return all;
}

/** Every card on the table by handle, for names and images, then every
 * other visible object (graveyard and exile cards below the top, library
 * cards a search shows). */
export function tableCards(model: LiveTableModel): Map<string, PlayCard> {
  const all = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { all.set(card.id, card); card.attachments?.forEach(add); };
  model.battlefield.flat().forEach((lane) => lane.cards.forEach(add));
  model.opponents?.forEach((seat) => seat.cards.forEach(add));
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  model.player.zones.forEach((zone) => zone.cards.forEach(add));
  model.piles.forEach((pile) => { if (pile.top) add(pile.top); });
  for (const [id, card] of model.objects) if (!all.has(id)) all.set(id, card);
  return all;
}

/** A stack card's name without its kind: "Impact Tremors: trigger" is Impact Tremors. */
export function sourceName(name: string | undefined): string | undefined {
  return name?.replace(/: (trigger|ability)$/, '');
}

/** JSON with object keys sorted: one yield as both the client and the host write it. */
export function canonical(value: unknown): string {
  return JSON.stringify(value, (_key, v: unknown) => v && typeof v === 'object' && !Array.isArray(v)
    ? Object.fromEntries(Object.entries(v).filter(([, x]) => x != null).sort(([a], [b]) => a < b ? -1 : 1)) : v);
}

/** `names`, a hand as its owner arranged it, as the ids of these cards. A card
 * of two faces goes by its front; identical cards are taken in turn. */
export function handByName(cards: readonly PlayCard[], names: readonly string[]): readonly string[] {
  const front = (name: string) => name.split(' // ')[0];
  const left = [...cards];
  return names.flatMap((name) => {
    const at = left.findIndex((card) => front(card.face.name) === front(name));
    return at < 0 ? [] : left.splice(at, 1).map((card) => card.id);
  });
}

/** The hand in the player's order: cards they placed keep their places and
 * any others follow in core's order. */
export function withHandOrder(model: PlayTableModel, order: readonly string[]): PlayTableModel {
  if (!order.length) return model;
  const rank = new Map(order.map((id, i) => [id, i]));
  const cards = [...model.hand.cards].sort((a, b) => (rank.get(a.id) ?? order.length) - (rank.get(b.id) ?? order.length));
  return cards.every((card, i) => card === model.hand.cards[i]) ? model : { ...model, hand: { ...model.hand, cards } };
}

/** A pick or declaration that offers nothing and needs nothing: its only answer is none. */
export function nothingToChoose(request: DecisionRequest): boolean {
  return request.shape.shape === 'declare' ? request.shape.rows.every((row) => row.allowed.length === 0)
    : request.shape.shape === 'pick' && request.shape.slots.every((slot) => slot.allowed.length === 0 && slot.min === 0);
}

/** The payment a mana step belongs to: what it is for, across its steps. */
export const paymentOf = (request: DecisionRequest): string => JSON.stringify([request.shape.shape === 'pay' ? request.shape.anchor ?? null : null, 'source' in request.reason ? request.reason.source : null]);

/** CR 601.2h: the one legal way to spend (core's `forced`) in a payment the player already said Pay to
 * (`said`, its `paymentOf`), else null: before that, its click is the one that spends the mana. */
export function spendsItself(request: DecisionRequest, said: string | null) {
  const { shape } = request;
  return shape.shape === 'pay' && shape.step.step === 'spend' && said === paymentOf(request) ? shape.step.forced ?? null : null;
}

export function listNames(names: readonly string[]): string {
  return names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}

/** The ids with the moving ones lifted out and put back before `before`
 * (at the end for null); unchanged when `before` is itself moving. */
export function moveBefore(ids: readonly string[], moving: readonly string[], before: string | null): readonly string[] {
  if (before && moving.includes(before)) return ids;
  const rest = ids.filter((id) => !moving.includes(id));
  const at = before ? rest.indexOf(before) : rest.length;
  return [...rest.slice(0, at < 0 ? rest.length : at), ...moving, ...rest.slice(at < 0 ? rest.length : at)];
}

/** The seat picked to pair with something on its own board, as with a target
 * for each opponent; null for any other pairing. */
export function partnerBoard(pairing: TablePairing | null, armed: number | null, boardOf: ReadonlyMap<string, string>): string | null {
  const slot = pairing?.role === 'pair' && armed !== null ? pairing.slots[armed] : undefined, seat = slot?.subject.handle;
  return seat && slot.allowed.some((end) => end.handle && boardOf.get(end.handle) === seat) ? seat : null;
}
