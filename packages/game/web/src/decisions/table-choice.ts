import type { Answer, Decision } from '@multiverse/game-server-sdk';
import { candidateObject, candidateOption, declareSlots, keysHold, pickError, pickedWeight, seatHandle, type DecisionContext, type Label, type Option, type PickShape } from './controls.ts';
import { priceText } from './payment.ts';

export { seatHandle };

/** One candidate the table offers: on the table object or seat `handle`, or
 * as a prompt button when it names nothing on the table. */
export interface TableOption {
  readonly index: number;
  readonly slot: number;
  /** What choosing it does, short: "Cast", "Target". Never core's copy
   * number: alike copies must offer the same to share a pile. */
  readonly verb: string;
  /** Core's own action word ("Target") when `verb` names a target slot instead, for a seat's chip. */
  readonly action?: string;
  /** The full option text, as the decision context words it. */
  readonly label: string;
  /** A cost option's label without its mana. */
  readonly bare?: string;
  /** The number in `label` that tells it from options core words the same. */
  readonly ordinal?: number;
  readonly handle: string | null;
  readonly detail: string;
  readonly object: string | null;
  readonly oracle: string | null;
  /** The objects a created trigger to order is about, those it would still find. */
  readonly about?: readonly string[];
  /** The choice is which effect changes one hit: the effect, its source while that is seen, and the line it came from. */
  readonly hit?: { readonly effect: string; readonly source: string | null; readonly line: string | null };
  /** The colour whose mana symbol the option carries. */
  readonly color?: Option['color'];
}

/** A pick the table answers by clicking: every slot is a plain choice or
 * target list without a subject, or one choice of at most one candidate
 * about a subject, such as what an entering land's controller reveals or
 * pays (CR 614.12). Subject pairings such as attackers and their defenders,
 * and other shapes, use the compact form. Legality is core's: the table
 * offers exactly the supplied candidates and follows only the supplied slot
 * counts, repeat policy and joint rules. */
export interface TablePick {
  readonly options: readonly TableOption[];
  /** The card a one-slot choice is about, never itself a pick: its name
   * and the handle it lights on the table. */
  readonly subject: { readonly label: string; readonly handle: string | null } | null;
  /** One click completes the answer: one slot, one pick or a named empty answer. */
  readonly single: boolean;
  /** An `order` decision: clicks append to the order, confirmed as a whole. */
  readonly ordered: boolean;
  /** The candidate Space takes when nothing is drafted: passing priority. */
  readonly pass: number | null;
}

type Candidate = Decision['candidates'][number];

/** The pick the table drafts: a pick as given, a declaration's creatures, or
 * an `order` (trigger placement, cost order) as one slot of its items in click
 * order. Core's min and max bound how many items the order holds. */
function tableShape(request: Decision): PickShape | null {
  const { shape } = request;
  if (shape.shape === 'pick') return shape;
  if (shape.shape === 'declare') return declareSlots(shape);
  if (shape.shape === 'order')
    return { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: shape.items, min: shape.min, max: shape.max, repeat: false }], rules: [] };
  return null;
}

/** The answer a complete table draft gives: an order's items in click order,
 * or the picks per slot. */
export function tableAnswer(request: Decision, draft: TableDraft): Answer {
  return request.shape.shape === 'order' ? { answer: 'order', order: [...(draft[0] ?? [])] } : { answer: 'pick', picks: draft.map((slot) => [...slot]) };
}

/** The handle a candidate lights on the table, if it names one there: the
 * object, seat or stack item it is, else the permitted source object core
 * attaches (two triggers from two copies of one card light their own copy).
 * A cost choice (overload, an alternative or additional cost) names its
 * spell, never a card to click: it stays a button in the bar. */
export function candidateHandle(c: Candidate | undefined, context?: DecisionContext | null, index?: number): string | null {
  if (!c) return null;
  if (c.candidate === 'player') return seatHandle(c.player);
  if (c.candidate === 'stack') return c.stack;
  const own = candidateObject(c);
  if (own || c.candidate === 'action' || c.candidate === 'cast_option' || index === undefined) return own;
  // Several hits may come from one source. Each pair keeps its own button.
  const label = context?.candidates?.[index];
  return label?.hit ? null : label?.source?.object ?? null;
}

/** An option's label without the number that tells it from its twins. */
export const unnumbered = ({ label, ordinal }: Pick<TableOption, 'label' | 'ordinal'>) => (ordinal ? label.replace(` · ${ordinal}`, '') : label);

/** `names`, each that repeats numbered to tell it from its twins. */
export const numberTwins = (names: readonly string[]): string[] => names.map((name, i) => {
  const twins = names.flatMap((other, j) => other === name ? [j] : []);
  return twins.length > 1 ? `${name} · ${twins.indexOf(i) + 1}` : name;
});

/** Triggers to order by name, `alike` without the number that tells one from
 * its twins. Core words and numbers one whose source has left by its rules
 * text, which its row says already: `source` names that one's card. */
export function triggerNames(options: readonly TableOption[], source: (option: TableOption, text: string) => string | undefined): ReadonlyMap<number, { readonly name: string; readonly alike: string }> {
  const alike = options.map((option) => { const said = unnumbered(option); return (option.detail.endsWith(said) && source(option, said)) || said; });
  const names = numberTwins(alike);
  return new Map(options.map((option, i) => [option.index, { alike: alike[i]!, name: names[i]! }]));
}

export function tablePick(request: Decision, labels: readonly Label[], context: DecisionContext | null | undefined): TablePick | null {
  const shape = tableShape(request);
  const ordered = request.shape.shape === 'order';
  if (!shape || shape.slots.length === 0 || request.shape.shape === 'declare') return null;
  // A single choice about a card is direct. Other subjects require a pairing.
  const only = shape.slots.length === 1 ? shape.slots[0]! : null;
  const about = only?.role.role === 'choice' && only.max === 1 && only.subject != null && request.candidates[only.subject]?.candidate === 'object' ? only.subject : null;
  if (about == null && shape.slots.some((slot) => slot.subject != null)) return null;
  const hits = only?.allowed.map((index) => context?.candidates?.[index]?.hit) ?? [];
  const oneHit = hits.length > 1 && hits.every((hit) => hit && hit.damage === hits[0]!.damage);
  const options: TableOption[] = shape.slots.flatMap((slot, i) => slot.allowed.map((index) => {
    const option = candidateOption(request, labels, context, index);
    const label = context?.candidates?.[index];
    const slotLabel = context?.slots?.[i];
    // The tray names the prior target. Seat chips use the shorter action.
    const role = namedSlot(request, slot) && shape.slots.length > 1 && !slotLabel?.original ? slotLabel?.name : null;
    // A seat's chip names it already.
    const verb = role ?? label?.verb ?? (request.candidates[index]?.candidate === 'player' ? 'Choose' : null);
    return { index, slot: i, verb: verb ?? option.label, label: option.label,
      ...(role && label?.verb ? { action: label.verb } : {}),
      handle: candidateHandle(request.candidates[index], context, index), detail: option.detail,
      object: option.object ?? null, oracle: option.oracle ?? null, ...(label?.ordinal ? { ordinal: label.ordinal } : {}), ...(label?.about ? { about: label.about } : {}),
      ...(oneHit ? { hit: { effect: label!.hit!.effect, source: label!.hit!.effect_source.current ?? null, line: label!.hit!.label ?? null } } : {}),
      ...(option.bare ? { bare: option.bare } : {}), ...(option.color ? { color: option.color } : {}) };
  }));
  const pass = options.find((option) => request.candidates[option.index]?.candidate === 'action'
    && (request.candidates[option.index] as Extract<Candidate, { candidate: 'action' }>).action.action === 'pass');
  const subject = about == null ? null
    : { label: candidateOption(request, labels, context, about).label, handle: candidateHandle(request.candidates[about], context, about) };
  return { options, subject, single: !ordered && only?.max === 1 && !shape.rules.some(rule => rule.rule === 'weight_at_least'), ordered, pass: pass?.index ?? null };
}

const plain = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}{}+-]+/gu, ' ').trim();

/** Core's `detail`, unless it only repeats the question. */
export function detailNote({ prompt, detail }: Pick<DecisionContext, 'prompt' | 'detail'>): string | null {
  return detail && plain(detail) !== plain(prompt) ? detail : null;
}

/** What a "you may" still asks: from its own sentence on, without the cost paid and what the lines before it did.
 * The whole text where no single sentence is the offer. */
export function openPart(text: string): string {
  const bare = text.replace(/\([^)]*\)/g, (aside) => ' '.repeat(aside.length)), offers = [...bare.matchAll(/\byou may\b/gi)];
  // Another "may" is another player's offer, which can be the one still open.
  if (offers.length !== 1 || bare.match(/\bmay\b/gi)!.length > 1 || /["“]/.test(bare)) return text;
  const before = bare.slice(0, offers[0]!.index), start = Math.max(before.lastIndexOf('. ') + 2, before.lastIndexOf('\n') + 1, before.lastIndexOf('}: ') + 3, 0);
  if (start < 3) return text;
  const open = text.slice(start).trim().replace(/^Then /, '');
  return open.charAt(0).toUpperCase() + open.slice(1);
}

/** Decisions that take a player's own cards. */
const TAKES: ReadonlySet<Decision['reason']['reason']> = new Set(['chosen_object_cost', 'sacrifice_cost', 'sacrifice', 'forced_sacrifice', 'discard', 'resolve_discard']);
/** What core asks where its own words are too long for a prompt (`overflow_prompt`, decision_context/wording.rs). */
const STAND_INS: ReadonlySet<string> = new Set(['Choose cards', 'Choose what pays the cost']);

/** How many a pick of several from one set takes, where that is no one number: "any number", "up to 3", "at least 2". */
function pickRange(request: Decision): string | null {
  const { shape } = request, slot = shape?.shape === 'pick' && shape.slots.length === 1 ? shape.slots[0]! : null;
  if (!slot || shape.shape !== 'pick' || slot.repeat || slot.subject != null || slot.max < 2 || slot.min === slot.max || totalRule(shape)) return null;
  // A joint rule can hold the picks below all that are offered.
  const all = slot.max >= slot.allowed.length && !shape.rules.length;
  return slot.min === 0 ? all ? 'any number' : `up to ${slot.max}` : !all ? `${slot.min} to ${slot.max}` : slot.min === 1 ? 'one or more' : `at least ${slot.min}`;
}

const WORDS = ['zero', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'];
const numberWord = (n: string) => WORDS[Number(n)] ?? n;

/** The numbers core spells out (decision_context/wording/nouns.rs `number`). */
const SPELLED: Readonly<Record<string, number>> = { two: 2, three: 3 };

/** The bar's question. A cost core words at length ("Sacrifice a creature with
 * power 3 or greater") moves to its `detail`, under a prompt that only says
 * something is due, so the cost itself is asked. A discard, which core words
 * by the most it takes ("Discard two cards"), says what it allows. */
export function askedPrompt(request: Decision, { prompt, detail, source }: Pick<DecisionContext, 'prompt' | 'detail'> & Partial<Pick<DecisionContext, 'source'>>): string {
  // CR 106.6: how much mana this adds, and what its source lets it pay for, one color or split.
  if (request.reason.reason === 'mana_color') {
    const { amount } = request.reason, only = /\bSpend this mana only (to [^.]+)\./.exec(source?.text ?? '')?.[1];
    const said = amount && amount !== '1' && request.shape.shape === 'pick' && request.candidates.every((c) => c.candidate === 'color') ? `Add ${numberWord(amount)} mana of one color` : prompt;
    return only ? `${said} (only ${only})` : said;
  }
  const said = TAKES.has(request.reason.reason) && detail && STAND_INS.has(prompt) ? detail : prompt;
  const range = pickRange(request), [, verb, most, what] = (range && /^(\p{L}+) (two|three|\d+) (?!.*\bcounters?\b)(.+)$/u.exec(said)) || [];
  return range && request.shape.shape === 'pick' && (SPELLED[most!] ?? Number(most)) === request.shape.slots[0]!.max ? `${verb} ${range}${range === 'any number' ? ' of' : ''} ${what}` : said;
}

/** The draft's progress, and how many may be picked where the question doesn't say: "2 chosen, up to 3". */
export function pickProgress(request: Decision, draft: TableDraft, asked: string): string {
  const range = pickRange(request), progress = tableProgress(request, draft);
  return range && !/\d|\b(any|up to|at least|or more|or both)\b/i.test(asked) ? `${progress}, ${range}` : progress;
}

/** The printed lines of a spell or activated ability that say what becomes of its targets, without its cost: for an Aura,
 * what it gives (CR 303.4a), and for a keyword its reminder. Null where they only say that the target is hit. */
function aimedText(text: string, spell: boolean): string | null {
  const aura = spell && /^Enchant /m.test(text), lines = text.split('\n').map((line) => {
    const bare = line.replace(/\s*\([^)]*\)/g, '').trim(), said = spell || /\btarget/i.test(bare) ? bare : /\(([^)]*)\)/.exec(line)?.[1] ?? bare;
    return spell ? said : said.replace(/^[^"“]*?: /, '').replace(/ (?:Activate|\p{Lu}[\p{L} ]*) only as a sorcery\.$/u, '');
  }).filter((line) => !spell || aura || !/^(?:When|Whenever|At the|As an additional cost)|^[^"“]*: /.test(line));
  const aimed = lines.filter((line) => aura ? /\benchanted\b/i.test(line) : /\b(?:target|(?:that|those) (?:creature|permanent|player|card|spell)s?)\b/i.test(line));
  const plainly = aimed.length === 1 && /^(?:(?:Destroy|Exile|Counter|Tap|Untap) (?:up to \w+ )?target [^.,]+|[^.,]+ deals (?:\d+|X) damage to (?:any target|target [^.,]+))\.$/.test(aimed[0]!)
    && !/\b(?:until|unless|if|then|and|equal|where)\b/.test(aimed[0]!);
  return !plainly && (aura || aimed.some((line) => /\btarget/i.test(line))) && aimed.join(' ') || null;
}

/** What a spell or ability asking for its targets does with them (CR 601.2c, 603.3d), its mode's line if it has modes. */
export function targetNote(request: Decision, { source, slots }: Pick<DecisionContext, 'source' | 'slots'>): string | null {
  if (request.reason.reason !== 'targets' || !source) return null;
  if (source.kind === 'triggered') return slots?.[0]?.mode ?? source.text;
  return slots?.some((slot) => slot.mode || slot.original) ? null : aimedText(source.text, source.kind === 'spell');
}

/** What the line a resolving spell or ability is at says about the choice it asks for: core's `detail`
 * where that settles it, which a look's only does by saying what becomes of the cards left; else the printed
 * line, without the question it opens with. Null for one that only sets an order or places looked-at cards
 * by name (scry), and for a line that says no more than the question. */
function resolvingNote(request: Decision, { prompt, detail, instruction, slots }: Pick<DecisionContext, 'prompt' | 'detail' | 'instruction' | 'slots'>): string | null {
  const { reason: { reason }, shape } = request, line = instruction?.text, asked = askedPrompt(request, { prompt, detail: detail ?? null });
  const said = detailNote({ prompt: asked, detail: detail ?? null });
  if (!line || shape?.shape === 'order' || reason === 'library_partition' || slots?.some((slot) => slot.original)) return null;
  if (said && (reason !== 'choose_inspected' || /\b(rest|other)\b/i.test(said))) {
    // Leaving a card can do something more (Dihada, Binder of Wills): the printed sentence that says so follows.
    const after = /^The (?:rest|other)/.test(said) ? line.split(/(?<=\.)\s+/).filter((part) => /\bthis way\b/i.test(part) && !said.includes(part)) : [];
    return after.length ? `${said.replace(/\.$/, '')}. ${after.join(' ')}` : said;
  }
  const question = [prompt, asked].find((q) => line.startsWith(`${q}. `));
  if (question) return line.slice(question.length + 2);
  // Wishclaw Talisman: the ability's cost and what it did before are behind the player who is asked for an opponent.
  const asks = prompt === 'Choose an opponent' ? line.split(/(?<=\.) /) : [], at = asks.findIndex((part) => /^(then )?an opponent\b/i.test(part));
  if (at > 0) return asks.slice(at).filter((part) => !part.startsWith('Activate only ')).join(' ');
  return !/[.;] /.test(line) && [prompt, asked].some((q) => plain(line).endsWith(plain(q))) ? null : line;
}

/** What a cost's own card decides ("If the discarded card wasn't a land card, …"): the printed line that says so, without the cost. */
function costNote({ reason: { reason } }: Decision, source: DecisionContext['source'] | undefined): string | null {
  if (reason !== 'chosen_object_cost' && reason !== 'sacrifice_cost') return null;
  const lines = (source?.text ?? '').split('\n').filter((line) => !/^As an additional cost\b/.test(line));
  const said = source?.kind === 'spell' ? lines : lines.map((line) => line.slice(line.lastIndexOf(': ') + 1).trim());
  return said.filter((line) => /\b(discarded|sacrificed|exiled|returned|revealed|tapped) /i.test(line)).join('\n') || null;
}

/** The whole question about another spell's targets (CR 115.7), where only a short one fits the bar. */
export const keepsWords = (context: Pick<DecisionContext, 'prompt' | 'detail' | 'slots'> | null | undefined): string | null =>
  context?.slots?.some((slot) => slot.original) ? detailNote(context) : null;

/** What a choice does, to read beside its question: for an offer (an accept,
 * or plays or cards to pay with beside a decline, as ward's sacrifice) core's `detail`, unless that only repeats the
 * question or `shown` elsewhere, after why a decline is all there is; for exerting attackers (CR 701.43a), what it costs;
 * for targets, their `targetNote`; for a cost, what its card decides; for who chooses modes, the modes; for a vote, what each outcome does; for any other choice as something resolves, its `resolvingNote`. */
export function choiceNote(request: Decision, context: Pick<DecisionContext, 'prompt' | 'detail' | 'instruction' | 'among' | 'source' | 'slots' | 'vote'>, shown = false): string | null {
  const flag = (name: 'accept' | 'decline') => request.candidates.some((c) => c.candidate === 'flag' && c.flag === name);
  const over = context.among?.length ?? 0, plays = request.candidates.some((c) => c.candidate === 'action');
  const offer = request.reason.reason === 'optional_attack_costs' || flag('accept') || (flag('decline') && (!!over || plays || request.candidates.some((c) => c.candidate === 'object')));
  const none = !over || plays ? null : over === 1 ? "It can't be played now" : 'None of the cards can be played now', detail = offer && !shown ? detailNote({ prompt: askedPrompt(request, context), detail: context.detail ?? null }) : null;
  if (offer) return none && detail ? `${none}. ${detail}` : none ?? (detail && openPart(detail));
  // Core lists every permanent a limit covers: like ones read once, with their number.
  if (request.reason.reason === 'untap_step') return detailNote({ prompt: context.prompt, detail: context.detail ?? null })
    ?.replace(/(among |, )([^,·]+)((?:, \2(?=,| ·|$))+)/g, (_, before: string, name: string, more: string) => `${before}${name} ×${more.split(`, ${name}`).length}`) ?? null;
  if (request.reason.reason === 'choose_value' && context.vote != null) return shown ? null : context.instruction?.text || context.source?.text || null;
  const whole = request.reason.reason === 'choose_modes' ? detailNote(context) : keepsWords(context);
  return targetNote(request, context) || (shown ? null : costNote(request, context.source) ?? whole ?? resolvingNote(request, context));
}

/** A number's commit at none: "Draw none", "Set X to 0". */
export const noneOf = (submit: string): string => /^Set\b/.test(submit) ? `${submit} to 0` : `${submit} none`;

/** The question about another player's cards in two piles (CR 700.3) says whose they are, which core's doesn't:
 * a card put into a hand goes to its owner's (CR 400.3). `of` is their one owner, or null. */
export function pilePrompt({ reason: { reason } }: Decision, { prompt, candidates }: Pick<DecisionContext, 'prompt' | 'candidates'>, of: string | null): string {
  if (!of) return prompt;
  if (reason === 'separate_piles') return `Split ${of}'s cards into two piles`;
  return reason === 'choose_value' && candidates?.every((c) => c.objects) && /\bgoes to hand$/.test(prompt) ? `Which pile does ${of} get?` : prompt;
}

/** What the Gallery or a list of choices says above what it offers, so the bar needn't: the choice's `resolvingNote`, else core's `detail`. */
export function listNote(request: Decision, context: Pick<DecisionContext, 'prompt' | 'detail' | 'instruction' | 'slots'>): string | null {
  return resolvingNote(request, context) ?? context.detail ?? null;
}

/** Whether the prompt already says the name, whole: "Use Agent's Toolkit?". */
export function saysName(prompt: string, name: string): boolean {
  return ` ${plain(prompt)} `.includes(` ${plain(name)} `);
}

/** The pass a priority decision offers, read from the decision itself: a
 * single one-of-one choice slot holding a `pass` action. Independent of
 * whether the table can show the rest of the decision. */
export function offeredPass(request: Decision): number | null {
  const { shape } = request;
  if (request.reason.reason !== 'priority' || shape.shape !== 'pick' || shape.slots.length !== 1) return null;
  const slot = shape.slots[0]!;
  if (slot.subject != null || slot.role.role !== 'choice' || slot.min !== 1 || slot.max !== 1) return null;
  return slot.allowed.find((index) => {
    const c = request.candidates[index];
    return c?.candidate === 'action' && c.action.action === 'pass';
  }) ?? null;
}

/** The pick with each option's handle mapped to the card the table shows
 * for it: a spell's object handle to its stack entry's card. */
export function onTableHandles(pick: TablePick, aliases: ReadonlyMap<string, string>): TablePick {
  const at = (handle: string | null) => handle && aliases.has(handle) ? aliases.get(handle)! : handle;
  return { ...pick, options: pick.options.map((o) => ({ ...o, handle: at(o.handle) })), subject: pick.subject && { ...pick.subject, handle: at(pick.subject.handle) } };
}

/** One action a card offers, as its hover list shows it. */
export interface CardOffer {
  readonly label: string;
  /** A mana ability, listed last, or one core says the player can't pay for now. */
  readonly quiet: boolean;
}

/** The candidates core says the player lacks the mana for: legal, marked as such wherever they are offered. */
export const shortCasts = ({ mana_hint: hint, reason, candidates }: Decision): readonly number[] => hint?.kind === 'short_casts' ? hint.candidates
  // An offer to pay mana ("unless you pay"): every answer but the refusal.
  : hint?.kind === 'insufficient' && reason.reason === 'optional_effect' ? candidates.flatMap((c, index) => c.candidate === 'flag' && c.flag === 'decline' ? [] : [index]) : [];

/** Whether core says a spell can't be paid for with none of its options either: its printed price. */
export const noneShort = ({ mana_hint: hint }: Decision): boolean => hint?.kind === 'short_casts' && !!hint.none_short;

/** A mana ability during priority, or a cast short on mana, stays clickable
 * without a glow. Any other action keeps the card lit. Mana abilities come
 * last in the preview (CR 605.1a, 605.3a). */
export function cardOffers(request: Decision, options: readonly TableOption[]): { quiet: boolean; offers: CardOffer[] } {
  const action = (option: TableOption) => {
    const c = request.candidates[option.index];
    return c?.candidate === 'action' ? c.action.action : null;
  };
  const seen = new Set<number>(), short = shortCasts(request);
  const offers = options.flatMap((option) => {
    const kind = action(option);
    if (kind === null || seen.has(option.index)) return [];
    seen.add(option.index);
    const mana = kind === 'activate_mana', unpaid = short.includes(option.index);
    return [{ mana, offer: { label: unpaid ? `${option.label}: not enough mana` : option.label, quiet: mana || unpaid } }];
  });
  return { quiet: options.length > 0 && options.every(option =>
      request.reason.reason === 'priority' && action(option) === 'activate_mana' || short.includes(option.index)),
    offers: [false, true].flatMap((last) => offers.flatMap(({ mana, offer }) => mana === last ? [offer] : [])) };
}

/** The offered cards that picking would leave as they are, such as an untapped
 * land when core says the picks untap (CR 701.26b). Still legal, but not worth
 * advertising; empty when that is so of every one. */
export function idlePicks(pick: TablePick, fate: DecisionContext['fate'], tapped: (handle: string) => boolean): ReadonlySet<string> {
  if (fate !== 'untapped' && fate !== 'tapped') return new Set();
  const handles = pick.options.flatMap((option) => option.handle ?? []);
  const idle = handles.filter((handle) => tapped(handle) === (fate === 'tapped'));
  return new Set(idle.length < handles.length ? idle : []);
}

/** What each card costs to cast now where core says so (CR 601.2f): from hand or
 * the command zone only when that is not its printed cost. A card core names no
 * cost for, or two, has none here: it may be unknown (hybrid symbols). */
export function castCosts(request: Decision, context: Pick<DecisionContext, 'candidates'> | null): ReadonlyMap<string, string> {
  const said = new Map<string, Set<string>>();
  if (request.reason.reason === 'priority') for (const [i, c] of request.candidates.entries()) {
    if (c.candidate !== 'action' || c.action.action !== 'cast') continue;
    const label = context?.candidates?.[i];
    said.set(c.action.card, (said.get(c.action.card) ?? new Set()).add(label ? priceText(label) : ''));
  }
  return new Map([...said].flatMap(([card, [cost, ...more]]) => cost && !more.length ? [[card, cost]] : []));
}

/** What the spell costs with each target, by candidate, where core prices them apart
 * (CR 601.2f): nothing when all that have a price have the same. */
export function targetPrices(request: Decision, context: Pick<DecisionContext, 'candidates'> | null): ReadonlyMap<number, string> {
  const prices = request.reason.reason === 'targets' ? request.candidates.flatMap((_, i) => {
    const label = context?.candidates?.[i], price = label ? priceText(label) : '';
    return price ? [[i, price] as const] : [];
  }) : [];
  return new Map(new Set(prices.map(([, price]) => price)).size > 1 ? prices : []);
}

/** Whether the payment asked now can go back to the choice of its targets, as core says. */
export const reopensTargets = (request: Pick<Decision, 'back'> | null | undefined): boolean => request?.back === 'targets';

/** The way back to that choice, in the words it was asked with: "Choose a creature" is "Choose another creature".
 * Several targets, a long description and one core no longer words are "target". */
export function anotherTarget(prompt: string | undefined): string {
  const what = /^Choose an? (.+)$/.exec(prompt ?? '')?.[1];
  return `Choose another ${what && what.length <= 24 ? what : 'target'}`;
}

/** What picking each object takes off the price of the spell being cast, where
 * core says so (CR 601.2f): emerge's creatures, harmonize's. */
export function costCuts(request: Decision, context: Pick<DecisionContext, 'candidates'> | null): ReadonlyMap<string, string> {
  return new Map(request.candidates.flatMap((c, i) => {
    const less = context?.candidates?.[i]?.less;
    return c.candidate === 'object' && less != null ? [[c.object, less] as const] : [];
  }));
}

/** The options that play or cast a card from hand, one per candidate:
 * a hand card dragged to the battlefield takes the only one, or opens the
 * card's menu when core offers several (or none). "cast" leaves out land
 * plays, which never use the stack. */
export function playOffers(request: Decision, options: readonly TableOption[], only?: 'cast'): TableOption[] {
  const plays = new Set([...only ? [] : ['play_land', 'play_land_back_face'], 'cast', 'cast_back_face', 'cast_fused', 'cast_granted', 'cast_face_down']);
  return [...new Map(options.flatMap((option) => {
    const c = request.candidates[option.index];
    return c?.candidate === 'action' && plays.has(c.action.action) ? [[option.index, option] as const] : [];
  })).values()];
}

/** Whether every target asked for anew may stay what it was (CR 115.7d, 707.10c). */
export const keepsTargets = (context: Pick<DecisionContext, 'slots'> | null | undefined): boolean => !!context?.slots?.length && context.slots.every((slot) => slot.original && slot.empty);

/** The button that picks nothing: core's words, or for a lone pick that may stay
 * empty its question's verb ("Tap none"), as such a pick has no confirm. */
export function noneLabel(request: Decision, context: Pick<DecisionContext, 'prompt' | 'detail' | 'empty'>, pick: Pick<TablePick, 'single' | 'pass'>): string | null {
  if (context.empty) return context.empty;
  if (!pick.single || pick.pass !== null || !tableDraftComplete(request, emptyTableDraft(request))) return null;
  const verb = /^(Tap|Sacrifice|Exile|Discard|Return|Reveal)\b/.exec(askedPrompt(request, context))?.[1];
  return verb ? `${verb} none` : 'None';
}

/** Picks drafted on the table, one list per slot. */
export type TableDraft = readonly (readonly number[])[];

export function emptyTableDraft(request: Decision): TableDraft {
  return tableShape(request)?.slots.map(() => []) ?? [];
}

/** Whether a slot leaves nothing to choose: a required term, every one of
 * its candidates taken (min = max = how many it allows, no repeats). */
export function lockedSlot(slot: PickShape['slots'][number]): boolean {
  return !slot.repeat && slot.min > 0 && slot.min === slot.max && slot.allowed.length === slot.min;
}

/** Whether a slot opens taken and stays so: a cost announcement's required
 * terms (CR 601.2b), or a type only one permanent can be kept for. */
export function takenSlot(request: Decision, slot: PickShape['slots'][number]): boolean {
  return (request.reason.reason === 'additional_costs' || request.reason.reason === 'choose_for_each') && lockedSlot(slot);
}

/** The draft a decision opens with: empty but for the taken slots, and for the one card an offer
 * over a `pool` of cards lets be played, which its question names. */
export function openingTableDraft(request: Decision, pool = 0): TableDraft {
  const plays = pool ? request.candidates.flatMap((c, index) => c.candidate === 'action' ? [index] : []) : [];
  if (plays.length === 1) return [plays];
  return tableShape(request)?.slots.map((slot) => takenSlot(request, slot) ? [...slot.allowed] : []) ?? [];
}

/** The draft with the option picked `count` times in its slot, a repeatable
 * mode or multikicker (CR 700.2d, 702.33c): its latest picks dropped, or
 * picks added while core's slot and joint rules admit them. */
export function countTablePick(request: Decision, draft: TableDraft, option: Pick<TableOption, 'index' | 'slot'>, count: number): TableDraft {
  const shape = tableShape(request);
  if (!shape) return draft;
  let all: TableDraft = lists(shape, draft);
  const held = () => all[option.slot]!.filter((index) => index === option.index).length;
  while (held() > count) all = removeTablePick(all, option.slot, all[option.slot]!.lastIndexOf(option.index));
  while (held() < count && admitsTablePick(request, all, option)) all = all.map((picks, i) => i === option.slot ? [...picks, option.index] : picks);
  return all;
}

/** One list per slot, whatever was passed in. */
function lists(shape: PickShape, draft: TableDraft): (readonly number[])[] {
  return shape.slots.map((_, i) => draft[i] ?? []);
}

type WeightRule = Extract<PickShape['rules'][number], { rule: 'weight_at_least' }>;

/** A weight rule no pick can help meet: it caps how many of some candidates
 * are picked, where any other asks for a total such as power. */
function onlyCosts(rule: WeightRule): boolean {
  return rule.weights.every((weight) => BigInt(weight) <= 0n);
}

/** The candidates of which core takes this one only along with some: a joint rule it breaks alone and they make room for (conspire with bestow alone). */
export function tiedTo({ shape }: Decision, index: number): readonly number[] {
  if (shape.shape !== 'pick') return [];
  const tie = shape.rules.find((rule): rule is WeightRule => rule.rule === 'weight_at_least' && BigInt(rule.min) <= 0n && BigInt(rule.weights[index] ?? 0) < BigInt(rule.min));
  return tie?.weights.flatMap((weight, i) => (BigInt(weight) > 0n ? [i] : [])) ?? [];
}

/** Whether adding the option keeps within its slot's room and repeat policy
 * and core's joint rules or a declaration's maximums. A minimum never blocks
 * adding; confirming checks it. */
export function admitsTablePick(request: Decision, draft: TableDraft, option: Pick<TableOption, 'index' | 'slot'>): boolean {
  const shape = tableShape(request);
  if (!shape) return false;
  const slot = shape.slots[option.slot];
  const all = lists(shape, draft);
  const at = all[option.slot] ?? [];
  if (!slot || !slot.allowed.includes(option.index) || at.length >= slot.max) return false;
  if (!slot.repeat && at.includes(option.index)) return false;
  const flat = all.flat();
  if (request.shape.shape === 'declare') {
    const { ends, limits } = request.shape;
    // CR 508.1c, 509.1b: a limit counts the other creatures already declared there.
    const room = (most: number | null | undefined, named: (index: number) => boolean) => most == null || !named(option.index)
      || all.filter((picks, i) => i !== option.slot && picks.some(named)).length < most;
    return ends.every((end) => room(end.most, (index) => index === end.candidate))
      && limits.every((limit) => room(limit.most, (index) => limit.candidates?.includes(index) ?? true));
  }
  return shape.rules.every((rule) => {
    if (rule.rule === 'distinct') return !rule.slots.includes(option.slot) || !rule.slots.some((i) => all[i]?.includes(option.index));
    if (rule.rule === 'picked_at_most') return !rule.candidates.includes(option.index) || flat.filter((i) => i === option.index).length < rule.count;
    if (rule.rule === 'filled') {
      // A slot listed n times counts n times once it holds a pick.
      const filled = rule.slots.filter((i) => (all[i]?.length ?? 0) > 0).length;
      return at.length > 0 || filled + rule.slots.filter((i) => i === option.slot).length <= rule.max;
    }
    if (rule.rule === 'keys') return !rule.slots.includes(option.slot) || keysHold(rule, all.map((picks, i) => (i === option.slot ? [...picks, option.index] : picks)));
    // Where no pick adds weight, one that breaks the rule can't be made up for.
    if (!onlyCosts(rule)) return true;
    const sum = pickedWeight(rule.weights, [...all, [option.index]]);
    return sum !== null && sum >= BigInt(rule.min);
  });
}

/** The draft with every candidate that is `own` added, for a choice of any
 * number of them, such as what to proliferate; null with fewer than two. */
export function ownTablePicks(request: Decision, pick: TablePick, draft: TableDraft, own: (handle: string) => boolean): TableDraft | null {
  const slots = tableShape(request)?.slots ?? [], slot = slots[0];
  if (pick.single || pick.ordered || slots.length !== 1 || slot!.min > 0) return null;
  const mine = pick.options.flatMap((option) => option.handle && own(option.handle) ? [option.index] : []);
  if (mine.length < 2) return null;
  let next = emptyTableDraft(request);
  for (const index of slot!.allowed) {
    if (!admitsTablePick(request, next, { index, slot: 0 })) return null;
    next = [[...next[0]!, index]];
  }
  const held = draft[0] ?? [];
  return [[...held, ...mine.filter((index) => !held.includes(index))]];
}

/** The order slots fill in: those still short of their minimum first, then
 * those with room left, each in slot order. The prompt's "next" slot and a
 * click's placement both follow it, so they never disagree. */
export function tableSlotOrder(request: Decision, draft: TableDraft): number[] {
  const shape = tableShape(request);
  if (!shape) return [];
  const all = lists(shape, draft);
  const count = (i: number) => all[i]?.length ?? 0;
  const slots = shape.slots.map((slot, i) => ({ slot, i }));
  return [...slots.filter(({ slot, i }) => count(i) < slot.min), ...slots.filter(({ slot, i }) => count(i) >= slot.min && count(i) < slot.max)].map(({ i }) => i);
}

/** A click on a card, seat or prompt button offering `options`: the option
 * in the earliest slot of `tableSlotOrder` that can take another pick does,
 * so a candidate core lets repeat fills the next open slot. Otherwise a held
 * one gives up its latest pick, else a held pick moves aside to make room.
 * A taken slot never changes. Null when none applies. */
export function chooseTablePick(request: Decision, draft: TableDraft, offered: readonly Pick<TableOption, 'index' | 'slot'>[], prefer?: number | null): TableDraft | null {
  const shape = tableShape(request);
  if (!shape) return null;
  const all = lists(shape, draft), options = offered.filter((option) => !takenSlot(request, shape.slots[option.slot]!));
  // A slot the player made active takes the click first, or gives it back.
  const there = prefer == null ? undefined : options.find((option) => option.slot === prefer);
  if (there && all[prefer!]?.includes(there.index)) return removeTablePick(all, prefer!, all[prefer!]!.lastIndexOf(there.index));
  if (there && admitsTablePick(request, all, there)) return all.map((picks, i) => i === prefer ? [...picks, there.index] : picks);
  // A full active slot takes the new pick in place of its last.
  if (there) {
    const freed = all.map((picks, i) => i === prefer ? picks.slice(0, -1) : picks);
    return admitsTablePick(request, freed, there) ? freed.map((picks, i) => i === prefer ? [...picks, there.index] : picks) : null;
  }
  const order = tableSlotOrder(request, all);
  const add = order.flatMap((slot) => options.filter((option) => option.slot === slot)).find((option) => admitsTablePick(request, all, option));
  if (add) return all.map((picks, i) => i === add.slot ? [...picks, add.index] : picks);
  const held = [...options].reverse().find((option) => all[option.slot]?.includes(option.index));
  // A required choice between costs always has one answer: another takes its place.
  const instead = held || request.reason.reason !== 'additional_costs' ? undefined : options.find((option) => shape.slots[option.slot]!.min === 1 && shape.slots[option.slot]!.max === 1);
  if (instead) return all.map((picks, i) => i === instead.slot ? [instead.index] : picks);
  if (!held) return moveTablePick(request, all, options);
  return removeTablePick(all, held.slot, all[held.slot]!.lastIndexOf(held.index));
}

/** The rule asking the picks for a total, such as power (crew). One that no pick
 * at all meets only ties options together (conspire to bestow). */
function totalRule(shape: PickShape | null): WeightRule | undefined {
  return shape?.rules.find((rule): rule is WeightRule => rule.rule === 'weight_at_least' && BigInt(rule.min) > 0n);
}

/** The cards one number can pick from their stack: those of a pick of several
 * from one set, by handle. Copies with one `key` are alike to the question.
 * None for an order, several targets or a repeatable option, where each pick stands for itself. */
export function pileOptions(request: Decision, pick: TablePick): ReadonlyMap<string, { readonly key: string; readonly index: number }> {
  const { shape } = request, slot = shape.shape === 'pick' && shape.slots.length === 1 ? shape.slots[0]! : null;
  if (shape.shape !== 'pick' || !slot || slot.repeat || slot.max === 1 || pick.single || takenSlot(request, slot)) return new Map();
  const found = new Map<string, { key: string; index: number }>(), twice = new Set<string>();
  for (const { handle, index, verb, action } of pick.options) {
    if (!handle) continue;
    if (found.has(handle)) twice.add(handle);
    found.set(handle, { index, key: JSON.stringify([verb, action, shape.rules.map((rule) => rule.rule === 'weight_at_least' ? rule.weights[index] : null)]) });
  }
  for (const handle of twice) found.delete(handle);
  return found;
}

/** How many of a stack's `copies` are held and how many it can hold now. `click`
 * is what a click on the stack makes it: all still needed of an exact number,
 * else one more, as how many is the player's to say; none once it is full. */
export function pileCount(request: Decision, draft: TableDraft, copies: readonly number[]) {
  const shape = tableShape(request)!, slot = shape.slots[0]!, own = new Set(copies), picks = draft[0] ?? [];
  const held = picks.filter((index) => own.has(index)), exact = slot.min === slot.max && !totalRule(shape);
  /** The draft holding `count` of them: the last ones picked go back first. */
  const to = (count: number): TableDraft => {
    if (count <= held.length) { const back = new Set(held.slice(count)); return [picks.filter((index) => !back.has(index))]; }
    let next: TableDraft = [picks], room = count - held.length;
    for (const index of [...copies].reverse()) {
      if (!room) break;
      if (admitsTablePick(request, next, { index, slot: 0 })) { next = [[...next[0]!, index]]; room--; }
    }
    return next;
  };
  const most = held.length + to(copies.length)[0]!.length - picks.length;
  return { held: held.length, most, exact, needed: slot.max - picks.length, limit: slot.max, to, click: most === held.length ? 0 : exact ? most : held.length + 1 };
}

/** A click no open slot takes, placed by moving one held pick to another
 * slot it also fits ({G}{W}: a G/W creature first in W, then a W-only one).
 * Null when no single move makes room. */
function moveTablePick(request: Decision, all: TableDraft, options: readonly Pick<TableOption, 'index' | 'slot'>[]): TableDraft | null {
  for (const option of options) {
    const picks = all[option.slot] ?? [];
    for (let k = picks.length - 1; k >= 0; k--) {
      const freed = removeTablePick(all, option.slot, k);
      if (!admitsTablePick(request, freed, option)) continue;
      const placed = freed.map((p, i) => i === option.slot ? [...p, option.index] : p);
      const to = tableSlotOrder(request, placed).find((slot) => slot !== option.slot && admitsTablePick(request, placed, { index: picks[k]!, slot }));
      if (to != null) return placed.map((p, i) => i === to ? [...p, picks[k]!] : p);
    }
  }
  return null;
}

/** Drops the pick at `position` in `slot`. */
function removeTablePick(draft: TableDraft, slot: number, position: number): TableDraft {
  return draft.map((picks, i) => i === slot ? picks.filter((_, at) => at !== position) : picks);
}

/** Choices the prompt bar offers as buttons: every candidate the table itself
 * does not carry (`carried`), such as a player choice or a card in a
 * graveyard, so every candidate core offers stays reachable. A
 * card's candidates each stay (two casts of one card); one offered in
 * several slots shows once. */
export function promptTableOptions(pick: TablePick, carried: (handle: string, option: TableOption) => boolean): TableOption[] {
  return pick.options.filter((option, i, all) => (option.handle === null || !carried(option.handle, option))
    && (!option.handle || all.findIndex((other) => other.handle === option.handle && other.index === option.index) === i));
}

/** Whether an offered permanent has left the battlefield: it still takes its
 * turn (CR 701.44c, 701.50b), but the view holds no object for it. */
export function hasLeft(request: Decision, option: TableOption, objects: readonly { readonly handle: string }[]): boolean {
  return request.reason.reason === 'resolve_object_choice' && option.handle !== null && !objects.some((o) => o.handle === option.handle);
}

/** Whether a draft is a complete answer for the supplied shape; an
 * unfinished draft is never an error, only not yet complete. */
export function tableDraftComplete(request: Decision, draft: TableDraft): boolean {
  const shape = tableShape(request);
  return !!shape && pickError(shape, draft) === null;
}

/** The most picks the shape takes in all: the slots' maxima summed. */
export function tableMost(request: Decision): number {
  return tableShape(request)?.slots.reduce((n, slot) => n + slot.max, 0) ?? 0;
}

/** The draft's progress beside the bar's name: filled slots of a
 * joint `filled` rule over every slot (entwine) or of several one-pick
 * slots, else picks of the most the shape takes; "of" only when that many
 * are required, else a plain count ("2 chosen"), so it never reads as a
 * requirement. */
export function tableProgress(request: Decision, draft: TableDraft): string {
  const shape = tableShape(request);
  const threshold = totalRule(shape);
  if (threshold) {
    const power = request.reason.reason === 'chosen_object_cost' && request.reason.action === 'tap';
    return `${power ? 'Power ' : ''}${pickedWeight(threshold.weights, draft) ?? '–'} of ${threshold.min}`;
  }
  const slots = shape?.slots ?? [];
  const filledSlots = (of: readonly number[]) => of.filter((i) => (draft[i]?.length ?? 0) > 0).length;
  const joint = shape?.rules.find((rule) => rule.rule === 'filled' && slots.every((_, i) => rule.slots.includes(i)));
  const [done, least, most] = joint?.rule === 'filled' ? [filledSlots(joint.slots), joint.min, joint.max]
    : slots.length > 1 && slots.every((slot) => slot.max === 1) ? [filledSlots(slots.map((_, i) => i)), slots.filter((slot) => slot.min > 0).length, slots.length]
    : [draft.reduce((n, picks) => n + picks.length, 0), slots.reduce((n, slot) => n + slot.min, 0), tableMost(request)];
  const chosen = least >= most && most <= 99 ? `${done} of ${most}` : `${done} chosen`;
  // CR 601.2c: "with total mana value 8 or less" says how much of it is used.
  const cap = request.reason.reason === 'chosen_object_cost' ? undefined : shape?.rules.find((rule): rule is WeightRule => rule.rule === 'weight_at_least' && onlyCosts(rule) && rule.weights.some((weight) => BigInt(weight) < -1n));
  const used = cap && pickedWeight(cap.weights, draft);
  return cap && used != null ? `${chosen} · total ${-used} of ${-BigInt(cap.min)}` : chosen;
}

/** Repeated instructions show both the round and its draft, e.g. "Round 1 of 3 · 2 chosen". */
export function stepProgress(progress: DecisionContext['progress'], picked: string | null): string | null {
  if (!progress) return picked;
  return [`Round ${progress.chosen + 1} of ${progress.total}`, ...picked ? [/^\d+ of \d+$/.test(picked) ? `${picked} chosen` : picked] : []].join(' · ');
}

/** The context with each modal target slot named by the mode it belongs to
 * (CR 601.2c, 700.2c), `modes` being the announced modes' printed lines; a
 * mode with several slots keeps core's name after its own. The source's
 * text is then its mode's line, or empty beside several slots, whose names say it. */
export function modeSlotNames(context: DecisionContext | null, request: Decision | null, modes: readonly string[] | undefined): DecisionContext | null {
  if (!context?.slots || !modes?.length || request?.reason.reason !== 'targets' || request.shape.shape !== 'pick') return context;
  const { specs } = request.reason;
  const at = request.shape.slots.map(({ role }) => role.role === 'target' ? specs.find((spec) => spec.slot === role.spec)?.mode ?? null : null);
  const lines = at.map((mode, i) => mode == null || context.slots![i]?.original ? null : modes[mode] ?? null), { source } = context;
  return { ...context, ...(source && lines[0] ? { source: { ...source, text: lines.length > 1 ? '' : lines[0] } } : {}), slots: context.slots.map((slot, i) => {
    const line = lines[i]?.replace(/\.$/, '');
    return line ? { ...slot, name: at.filter((other) => other === at[i]).length > 1 ? `${line} · ${slot.name}` : line } : slot;
  }) };
}

/** Whether core's name for the slot tells it apart: a target (CR 601.2c), or
 * a type one object is kept for. */
function namedSlot(request: Decision, slot: PickShape['slots'][number]): boolean {
  return slot.role.role === 'target' || request.reason.reason === 'choose_for_each';
}

/** Each named slot of a pick with several, for the bar's slot buttons; null for fewer than two. */
export function namedSlots(request: Decision, context: DecisionContext | null | undefined): { slot: number; name: string }[] | null {
  const slots = tableShape(request)?.slots.flatMap((slot, i) => namedSlot(request, slot) ? [{ slot: i, name: context?.slots?.[i]?.name ?? '' }] : []) ?? [];
  return slots.length > 1 ? slots : null;
}
