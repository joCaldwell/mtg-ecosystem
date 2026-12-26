import type { PaidAction } from '@multiverse/game-server-sdk';
import { commanderTaxMark } from '@multiverse/game-ui/badges';
import type { PlayCard, PlayFace, PlayStackInfo, PlayStackTarget, PlayZone } from '@multiverse/game-ui';
import { COLOR_WORDS, faceOf } from './live-faces.ts';
import { costText } from '../mana/cost.ts';
import { triggerTitle, artOf, departedSource, emblemName, namedApart, seatHandle, sourceOracle, type CardImages, type Printings, type View, type VisibleObject } from './live-printings.ts';
import { MAX_NAMES } from './log-lines.ts';

type CostChoiceAction = NonNullable<NonNullable<View['stack'][number]['bound']>['action']>;

/** The table card that stands for an object on the stack: a spell's object
 * handle maps to its stack entry's card when the entry has its own handle,
 * so a decision naming the spell's object (an X announcement's source)
 * finds the card the table shows. */
export function stackAliases(view: Pick<View, 'stack'>): ReadonlyMap<string, string> {
  return new Map(view.stack.flatMap((entry) => entry.handle && entry.spell && entry.handle !== entry.spell ? [[entry.spell, entry.handle] as const] : []));
}

/** Builds the stack zone from core's stack rows, with targets, paid costs,
 * event reads and source art. */
export function buildStack({ view, cursor, byHandle, printed, images, tones, name, card }: {
  view: View;
  cursor: string;
  byHandle: ReadonlyMap<string, VisibleObject>;
  printed: Printings;
  images: CardImages;
  tones: ReadonlyMap<number, number>;
  name: (player: number) => string;
  card: (object: VisibleObject) => PlayCard;
}): PlayZone {
  const named = (handle: string) => faceOf(byHandle.get(handle), printed, images).name;
  const labelOf = (entry: View['stack'][number]) => triggerLabel(entry, view.emblems, printed);
  // A stack entry an event names, by what it is: ward's may be an ability (CR 702.21a).
  const stackRead = (handle: string) => {
    const entry = view.stack.find((e) => e.handle === handle);
    if (!entry) return null;
    if (entry.spell) return `Spell: ${byHandle.has(entry.spell) ? named(entry.spell) : 'a spell'}`;
    const label = labelOf(entry) ?? sourceFace(entry, byHandle, printed, images)?.name;
    return label ? `Ability: ${label}` : 'An ability';
  };
  // A stack target as its stack card names it.
  const stackName = (handle: string) => {
    const entry = view.stack.find((e) => e.handle === handle);
    if (!entry) return 'A stack entry';
    if (entry.spell) return named(entry.spell);
    const label = labelOf(entry);
    if (label) return label;
    const source = sourceFace(entry, byHandle, printed, images);
    const kind = entry.ability ? 'ability' : 'trigger';
    return source ? `${source.name}: ${kind}` : entry.ability ? 'An ability' : 'A trigger';
  };
  // A present illegal target keeps its handle, seat and name.
  type StackTarget = View['stack'][number]['targets'][number];
  type Target = Extract<StackTarget, { entity: 'object' }>['object'];
  const targetInfo = (t: { readonly current?: string | null; readonly legal?: boolean | null }, label: string): PlayStackTarget => ({
    label: t.current && t.legal === false ? `${label} (illegal)` : label,
    ...(t.legal == null ? {} : { legal: t.legal }),
    ...(!t.current ? { gone: true } : {}),
  });
  const objectTarget = (t: Target): PlayStackTarget => {
    if (!t.current) return targetInfo(t, 'a target that is gone');
    const object = byHandle.get(t.current);
    // A card in a graveyard or exile pile: the arrow can end on its owner's pile.
    const zone = object?.zone.zone;
    const pile = object && (zone === 'graveyard' || zone === 'exile') ? `${object.owner === view.viewer ? '' : `${seatHandle(object.owner)}:`}${zone}` : null;
    return { ...targetInfo(t, named(t.current)), card: t.current, ...(object ? { seat: seatHandle(object.controller) } : {}), ...(pile ? { pile } : {}) };
  };
  const playerTarget = (player: number): PlayStackTarget => ({ label: name(player), seat: seatHandle(player) });
  // CR 601.2d: a divided amount's shares follow the targets in order.
  const targetOf = (t: StackTarget): PlayStackTarget => t.entity === 'player' ? playerTarget(t.player) : t.entity === 'object' ? objectTarget(t.object)
    : t.current ? { ...targetInfo(t, stackName(t.current)), stack: t.current } : targetInfo(t, 'a stack target that is gone');
  const targetsOf = (entry: View['stack'][number]): PlayStackTarget[] => entry.targets.map((t, i) => {
    const target = targetOf(t), share = entry.divided?.[i];
    return share ? { ...target, share } : target;
  });
  // CR 700.2c: core's pairing of each chosen mode with its targets, as positions in `targetsOf`.
  const modesOf = (entry: View['stack'][number], text: string | null | undefined): PlayStackInfo['modes'] => {
    const modes = (entry.mode_targets ?? []).flatMap((targets, mode) => targets.length
      ? [{ text: modeLine(entry.chosen_mode_labels?.[mode] ?? '', entry.mode_chooser == null ? null : name(entry.mode_chooser)), targets }] : []);
    return modes.length ? modes : entry.chosen_mode_labels?.length ? undefined : sentenceTargets(text, entry.targets.length);
  };
  const stackInfo = (entry: View['stack'][number]): Omit<PlayStackInfo, 'lines' | 'run'> => {
    const spell = entry.spell ? byHandle.get(entry.spell) : undefined;
    const modes = modesOf(entry, spell ? faceOf(spell, printed, images).text : entry.ability?.text ?? entry.triggered?.text);
    const ability = entry.triggered?.ability, source = sourceFace(entry, byHandle, printed, images);
    // Core's text lists every mode; the chosen ones have their own lines.
    const does = entry.chosen_mode_labels?.length ? undefined
      : ability?.origin === 'room' || ability?.origin === 'rule' ? ability.label
      : triggerDoes(ability?.origin === 'emblem' ? ability.label : withReminder(entry.triggered?.text, source?.text), source?.name);
    return {
      ability: !entry.spell, tone: entry.controller === view.viewer ? 0 : tones.get(entry.controller) ?? 1, controller: name(entry.controller),
      targets: targetsOf(entry), casting: announcing(entry), copy: Boolean(entry.copy),
      source: entry.ability?.source.current ?? entry.triggered?.source?.current ?? null,
      ...(modes ? { modes } : {}), ...(does ? { does } : {}),
    };
  };
  return {
    id: 'stack', label: 'Stack',
    cards: view.stack.map((entry, index) => stackCard(entry, index, cursor, byHandle, printed, images, card, stackInfo(entry), name, stackRead,
      (handle) => view.stack.find((e) => e.handle === handle)?.spell, labelOf(entry))),
  };
}

/** An ability's text as its source prints it: core sends a keyword's bare name and cost, whose reminder text is on the card. */
export function withReminder<T extends string | null | undefined>(text: T, printed: string | null | undefined): T | string {
  return text && /^[A-Z][a-z' -]+(?: (?:\{[^}]+\})+)?$/.test(text) && printed?.split('\n').find((line) => line.startsWith(`${text} (`)) || text;
}

/** What a trigger does, without what set it off (CR 603.1): "draw a card". A keyword leads its reminder text's
 * effect ("Storm: copy it for each …"). Undefined where the condition's end is not plain, as before a list. */
export function triggerDoes(printed: string | null | undefined, name = ''): string | undefined {
  // A legend's own comma ends no condition.
  const text = name.includes(',') ? printed?.replaceAll(name, name.split(',')[0]!) : printed;
  const keyword = /^([^(—]+?) \(((?:When|Whenever|At)\b.*)\)$/s.exec(text ?? '');
  const effect = /^(?:[^—.(]+ — )?(?:When|Whenever|At)\b[^,.]*, (.+)$/s.exec(keyword ? keyword[2]! : text?.replace(/ \([^)]*\)/g, '') ?? '')?.[1];
  if (!effect || /^[^.]*?, (?:and|or) [^,.]*, /.test(effect)) return undefined;
  const said = effect.replace(/\.$/, '');
  return keyword ? `${keyword[1]}: ${said}` : said[0]!.toUpperCase() + said.slice(1);
}

/** Which sentence of its text each of an entry's targets belongs to, as positions in `targetsOf`, where each printed
 * "target" is one choice (CR 601.2c). Core keeps targets in printed order. */
export function sentenceTargets(text: string | null | undefined, targets: number): { readonly text: string; readonly targets: readonly number[] }[] | undefined {
  const plain = text?.replace(/ ?\([^)]*\)/g, '') ?? '';
  const counted = /\b(?:up to \w+|two|three|four|five|six|X|number of|or more) (?:other |another )?targets?\b/i;
  if (plain.includes('"') || counted.test(plain)) return undefined;
  let seen = 0;
  const rows = plain.split(/(?<=\.)\s+/).flatMap((sentence) => {
    const found = [...sentence.matchAll(/\bany (?:other |one )?target\b|\btarget \w+/gi)].map(() => seen++);
    return found.length ? [{ text: sentence.replace(/\.$/, ''), targets: found }] : [];
  });
  return rows.length > 1 && seen === targets ? rows : undefined;
}

/** What a target may be: "nonblack creature you control", "artifact card". */
const KIND = '(?:(?:non-?[a-z]+|basic|legendary|attacking|blocking|tapped|untapped|white|blue|black|red|green|colorless|multicolored|activated|triggered|creature|artifact|enchantment|land|planeswalker|instant|sorcery) )*'
  + "(?:creature|artifact|enchantment|land|planeswalker|permanent|token|player|opponent|spell|ability|instant|sorcery)(?: (?:spell|card|token))?(?: (?:you control|you don't control|an opponent controls))?";
/** An ability as its payment names it, once its targets are chosen: "Dispeller's Capsule: destroy Midnight Clock". Its
 * price stays out, which the payment shows beside it. A sentence too long for the bar, or whose targets
 * don't each stand for one printed "target", gives way to the names alone. */
export function abilitySays(source: string, text: string, targets: readonly string[]): string {
  const said = (effect: string) => `${source}: ${effect.startsWith(source.split(/[ ,]/)[0]!) ? effect[0] : effect[0]!.toLowerCase()}${effect.slice(1)}`;
  const aimed = targets.length ? `${source} → ${targets.join(', ')}` : source;
  const plain = text.replace(/ ?\([^)]*\)/g, '').trim();
  const effect = /^(?:[A-Z][^{}:"(—]* — )?[^:"]+: (.+)$/s.exec(plain)?.[1];
  // A keyword's line, as "Equip {1}" or "Cycling {2}".
  if (!effect) return /^[A-Z][A-Za-z' ]+?(?: ?—)?(?: ?\{[^{}]+\})+\.?$/.test(plain) ? [said(plain.replace(/ ?—?(?: ?\{[^{}]+\})+\.?$/, '')), ...targets].join(' ') : aimed;
  const sentence = effect.split(/(?<=\.)\s+/)[0]!.replace(/\.$/, '');
  if (/["\n—]/.test(sentence)) return aimed;
  let seen = 0, plainly = true;
  // Only words known to say what a target is: one that isn't may be the verb, and what narrows it further is left whole.
  const phrase = new RegExp(`\\b(?:any (?:other )?target|(?:another |up to one (?:other )?)?target ${KIND}(?:(?:,? (?:and/)?or |, )${KIND})*)(?!,? (?:or|that|whose|with|without|named|of|other than)\\b)(?![\\w/-])`, 'gi');
  const named = sentence.replace(phrase, (_, at: number) => {
    const name = targets[seen++];
    if (!name || name === 'You' && !/\b(?:to|on)\s$/i.test(sentence.slice(0, at))) plainly = false;
    return name === 'You' ? 'you' : name ?? '';
  });
  if (!plainly || seen !== targets.length || /\btargets?\b/i.test(named) || source.length + named.length > 76) return aimed;
  return /^target|^another|^any|^up to/i.test(sentence) ? `${source}: ${named}` : said(named);
}

/** A chosen mode, as the log words it. */
/** "Mode: …", or who chose it where that was an opponent (CR 700.2e). */
const modeLine = (label: string, chooser: string | null) => `${chooser ? `${chooser} chose the mode` : 'Mode'}: ${label.replace(/\.$/, '')}`;

function triggerLabel(entry: View['stack'][number], emblems: View['emblems'], printed: Printings): string | null {
  const ability = entry.triggered?.ability;
  if (ability?.origin === 'emblem') return emblemName(ability.label, emblems, printed);
  return triggerTitle(entry.triggered);
}

/** Group repeated payments by their public name at payment, including departed tokens. */
function paidLine(verb: string, names: readonly (string | null)[], unnamed: string, after = ''): string {
  const counts = new Map<string, number>();
  for (const name of names) {
    const label = name ?? unnamed;
    counts.set(label, (counts.get(label) ?? 0) + 1);
  }
  const labels = [...counts].map(([label, n]) => {
    if (n === 1) return label;
    if (label === unnamed) return `${n} ${unnamed}s`;
    // Shorten regular token plurals and keep printed card names intact.
    const token = label.match(/^(.+[bdgklmnprt]) Token$/u);
    return token ? `${n} ${token[1]}s` : `${label} ×${n}`;
  });
  return `${verb} ${labels.join(', ')}${after}`;
}

const paidVerb: Record<Exclude<PaidAction, { exile: unknown }>, [string, string]> = {
  convoke: ['Convoked by', ''], improvise: ['Improvised with', ''], waterbend: ['Waterbent with', ''], discard: ['Discarded', ''], reveal: ['Revealed', ''],
  return_to_hand: ['Returned', ' to hand'], sacrifice: ['Sacrificed', ''], tap: ['Tapped', ''],
  untap: ['Untapped', ''], exert: ['Exerted', ''], behold: ['Beheld', ''], unattach: ['Unattached', ''],
};
/** What only pays mana: no cost of its own. */
const PAYS_MANA = ['convoke', 'improvise', 'waterbend'] as const;

/** CR 601.2h, 602.2b: what an entry's costs did, mana excluded: one line per
 * action with each object once, then counters moved, loyalty and life. */
function paidLines(paid: View['stack'][number]['paid_costs'], source: string | null): string[] {
  if (!paid) return [];
  const groups = new Map<string, { verb: string; after: string; hidden: boolean; names: (string | null)[] }>();
  for (const row of paid.objects ?? []) {
    const from = typeof row.action === 'string' ? null : row.action.exile.from;
    const [verb, after] = from == null ? paidVerb[row.action as keyof typeof paidVerb] : ['Exiled', from === 'battlefield' ? '' : ` from ${from}`];
    const group = groups.get(verb + after) ?? { verb, after, hidden: from === 'hand' || row.action === 'discard' || row.action === 'reveal' || row.action === 'behold', names: [] };
    group.names.push(row.source ? source ?? 'this' : row.name ?? null);
    groups.set(verb + after, group);
  }
  const lines = [...groups.values()].map((g) => paidLine(g.verb, g.names, g.hidden ? 'hidden card' : 'unnamed permanent', g.after));
  for (const row of paid.counters ?? []) {
    const n = `${row.count} ${row.counter} counter${row.count === '1' ? '' : 's'}`;
    const removed = row.on === 'payer' || row.removed;
    const on = row.on === 'object' ? ` ${removed ? 'from' : 'on'} ${row.name ?? 'a permanent'}` : '';
    lines.push(`${removed ? 'Removed' : 'Put'} ${n}${on}`);
  }
  if (paid.loyalty != null) lines.push(`Loyalty: ${/^[-0]/u.test(paid.loyalty) ? paid.loyalty : `+${paid.loyalty}`}`);
  if (paid.life != null) lines.push(`Paid ${paid.life} life`);
  return lines;
}

/** How a cost's chosen objects were paid (CR 601.2h), in core's action. */
function boundLine(action: CostChoiceAction | null | undefined, names: string): string {
  if (!action) return `Paid with ${names}`;
  if (typeof action === 'string') {
    switch (action) {
      case 'discard': return `Discarded ${names}`;
      case 'reveal': return `Revealed ${names}`;
      case 'return_to_hand': return `Returned ${names} to hand`;
      case 'sacrifice': return `Sacrificed ${names}`;
      case 'tap': return `Tapped ${names}`;
      case 'untap': return `Untapped ${names}`;
      case 'exert': return `Exerted ${names}`;
      case 'behold': return `Beheld ${names}`;
      case 'unattach': return `Unattached ${names}`;
      default: return action satisfies never;
    }
  }
  const counters = (amount: string, name: string) => `${amount} ${name}counter${amount === '1' ? '' : 's'}`;
  if ('exile' in action) return `Exiled ${names} from ${action.exile.from}`;
  if ('place_counters' in action) return `Put ${counters(action.place_counters.amount, `${action.place_counters.counter} `)} on ${names}`;
  const { amount, counter } = action.remove_counters;
  return `Removed ${counters(amount, counter ? `${counter} ` : '')} from ${names}`;
}

type EventReads = NonNullable<View['stack'][number]['event_reads']>;
type Departed = NonNullable<Extract<EventReads[number], { kind: 'object' }>['was']>;

/** CR 400.7: an object that moved and the card it became read alike ("Died")
 * and are one thing to a player: of the two, those `named` for this seat, or
 * by what they were, stay, the object that moved first. */
export function oncePerMove(reads: EventReads | undefined, named: (handle: string) => boolean): EventReads {
  const became = (read: EventReads[number]) => read.kind === 'object' && read.role === 'zone_change_successor';
  return (reads ?? []).filter((read, _, all) => {
    if (read.kind !== 'object') return true;
    const alike = all.flatMap((other) => other.kind === 'object' && other.label === read.label ? [other] : []);
    const shown = (after: boolean) => alike.filter((other) => became(other) === after && (other.was || !other.gone && named(other.object))).length;
    const twins = alike.some(became) && !alike.every(became);
    return !twins || became(read) === shown(true) > shown(false);
  });
}

/** CR 608.2h: a creature's last size, after its name: " (3/3)". */
export const lastSize = ({ power, toughness }: Pick<Departed, 'power' | 'toughness'>): string => power != null && toughness != null ? ` (${power}/${toughness})` : '';

/** CR 603.2, 603.3b: what a trigger's event named, as core permits this seat;
 * `own` of the trigger's own source. */
function eventLines(entry: View['stack'][number], objectName: (handle: string) => string | null,
  stackRead: (stack: string) => string | null, name: (seat: number) => string, spellOf: (stack: string) => string | null | undefined): { line: string; own: boolean }[] {
  const source = entry.triggered?.source;
  const words = (read: EventReads[number]) => {
    switch (read.kind) {
      case 'object': return `${read.label}: ${read.was ? `${read.was.name}${lastSize(read.was)}` : read.gone ? 'a card that left its zone' : objectName(read.object) ?? 'a card'}`;
      case 'player': return `${read.label}: ${name(read.player)}`;
      case 'amount': return `Amount: ${read.amount}`;
      case 'stack': return (read.gone ? null : stackRead(read.stack)) ?? 'Spell or ability that left the stack';
      default: return read satisfies never;
    }
  };
  return oncePerMove(entry.event_reads, (handle) => objectName(handle) !== null)
    // A spell's own cast trigger is named by that spell already (storm, CR 702.40a).
    .filter((read) => read.kind !== 'stack' || !source || ![source.announced, source.current].includes(spellOf(read.stack) ?? ''))
    .map((read) => ({ line: words(read), own: read.kind === 'object' && (read.object === source?.announced || read.object === source?.current) }));
}

/** The cards a created trigger ("Return those cards …") is about, those core would still find, each name
 * once with a count; `own` when they are no more than its own card. */
function aboutLines(entry: View['stack'][number], byHandle: ReadonlyMap<string, VisibleObject>, named: (object: VisibleObject) => string): { line: string; own: boolean }[] {
  const ability = entry.triggered?.ability, objects = (ability?.origin === 'followup' ? ability.about ?? [] : []).map((handle) => byHandle.get(handle));
  return objects.length ? [{ line: aboutLine(objects, named), own: objects.every((o) => !!o?.oracle_id && o.oracle_id === sourceOracle(entry.triggered)) }] : [];
}
/** "About: Hill Giant, Grizzly Bears ×2", each as this seat may name it. */
export function aboutLine(objects: readonly (VisibleObject | undefined)[], named: (object: VisibleObject) => string): string {
  const counts = new Map<string, number>();
  for (const o of objects) { const name = !o ? 'a card' : o.face_down && !o.oracle_id ? 'a face-down card' : named(o); counts.set(name, (counts.get(name) ?? 0) + 1); }
  const names = [...counts].map(([name, n]) => (n > 1 ? `${name} ×${n}` : name)), rest = [...counts.values()].slice(MAX_NAMES).reduce((sum, n) => sum + n, 0);
  return `About: ${names.slice(0, MAX_NAMES).join(', ')}${rest ? ` and ${rest} more` : ''}`;
}

/** The asking trigger's name with what its event named, as its stack row says
 * it: "Stalking Vengeance · Died: Runeclaw Bear (2/2)". The topmost entry of
 * its line asks: it is being put on the stack or resolving (CR 603.3d, 608.2).
 * An emblem's or a face-down card's row names no source card. */
export function askedBy(name: string, source: { kind: string; oracle_id?: string | null; text: string } | null | undefined, view: Pick<View, 'stack'>, cards: readonly PlayCard[]): string {
  const entry = source?.kind === 'triggered' && view.stack.findLast(({ triggered }) => triggered?.text === source.text && (!triggered.oracle_id || triggered.oracle_id === source.oracle_id));
  return [name, ...entry && cards.find((card) => card.id === entry.handle)?.onStack?.saw || []].join(' · ');
}

function stackCard(entry: View['stack'][number], index: number, cursor: string, byHandle: ReadonlyMap<string, VisibleObject>,
  printed: Printings, images: CardImages, card: (object: VisibleObject) => PlayCard, info: Omit<PlayStackInfo, 'lines' | 'run'>, name: (seat: number) => string,
  stackRead: (stack: string) => string | null, spellOf: (stack: string) => string | null | undefined, rule: string | null): PlayCard {
  const object = entry.spell ? byHandle.get(entry.spell) : undefined;
  const id = entry.handle ?? entry.spell ?? `stack:${cursor}:${index}`;
  // CR 601.2b: announced options, including alternative costs, in core's order and words.
  const costs = (entry.declared ?? []).map(({ label, mana, times, player }) =>
    `${label}${player != null ? ` to ${name(player)}` : ''}${mana ? ` ${costText(mana)}` : ''}${times > 1 ? ` ×${times}` : ''}`);
  // Life paid for a Phyrexian symbol is in the paid life line already.
  const payments = entry.hybrid_colors?.filter((choice) => choice !== 'pay_two_life' || entry.paid_costs?.life == null)
    .map((choice) => choice === 'pay_two_life' ? '2 life' : choice === 'pay_two_generic' ? '2 generic mana' : COLOR_WORDS[choice]);
  const targetNames = (info.targets ?? []).map((t) => t.share ? `${t.label} (${t.share})` : t.label);
  const grantor = entry.permission_oracle_id ? printed.cards.get(entry.permission_oracle_id)?.faces.map((f) => f.name).join(' // ') : null;
  const bound = entry.bound?.objects.map(({ current }) =>
    current ? faceOf(byHandle.get(current), printed, images).name : entry.bound?.action ? 'a card' : 'a card that left its zone').join(', ');
  const amount = entry.bound?.amount;
  const paidBound = entry.paid_costs?.objects?.some((row) => !row.source && !PAYS_MANA.some((action) => action === row.action));
  const named = (object: VisibleObject | undefined) => object ? faceOf(object, printed, images).name : null;
  const xLine = entry.x != null ? `X = ${entry.x}` : null;
  const did = paidLines(entry.paid_costs, entry.ability ? sourceFace(entry, byHandle, printed, images)?.name ?? null : null);
  const boundText = bound && !paidBound ? `${entry.copy ? 'Original ' : ''}${((line: string) => entry.copy ? line[0]!.toLowerCase() + line.slice(1) : line)(boundLine(entry.bound?.action, bound))}${amount != null ? ` · Amount: ${amount}` : ''}`
    : amount != null ? `Amount: ${amount}` : null;
  const about = aboutLines(entry, byHandle, (object) => named(object)!);
  const events = [...eventLines(entry, (handle) => named(byHandle.get(handle)), stackRead, name, spellOf), ...about];
  // Who an ability's Curse enchants, unless its event already names that player.
  const sourceHandle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const enchanted = sourceHandle ? byHandle.get(sourceHandle)?.attached_player : undefined;
  const chooser = entry.mode_chooser == null ? null : name(entry.mode_chooser);
  // Modes, X and costs, as the stack section shows them.
  const lines = [
    // A copy cast from exile (prepare, CR 723.3a) is no `copy` entry, but its object names the copied card.
    entry.copy || object?.copied_oracle_id ? 'Copy' : null,
    // One line per chosen mode, but those with targets, which `info.modes` names.
    ...(entry.chosen_mode_labels ?? []).filter((_, mode) => !entry.mode_targets?.[mode]?.length).map((label) => modeLine(label, chooser)),
    xLine,
    ...did,
    // Only a paid object binds here, a copy's being the original's (CR 707.10);
    // the paid line already names it.
    boundText,
    ...events.map(({ line }) => line),
    // CR 702.40a: a storm-like ability says how many copies it will make, as that stands now.
    entry.copies != null ? `Will make ${entry.copies} ${entry.copies === '1' ? 'copy' : 'copies'}` : null,
    enchanted != null && !entry.event_reads?.some((read) => read.kind === 'player' && read.player === enchanted) ? `Enchanted player: ${name(enchanted)}` : null,
    ...costs,
    payments?.length ? `Payment choices: ${payments.join(', ')}` : null,
    grantor ? (entry.flashback ? `Flashback (${grantor})` : `Cast with permission from ${grantor}`) : entry.flashback ? 'Cast for its flashback cost' : null,
    entry.cant_be_countered ? "Can't be countered" : null,
  ].filter((line): line is string => line !== null);
  // X and what a spell's extra costs took; an ability's own costs are not
  // extra, and convoke, improvise or waterbend only pays its mana.
  const extra = entry.spell ? [...did.filter((line) => !PAYS_MANA.some((action) => line.startsWith(paidVerb[action][0]))), boundText] : [];
  const paid = [xLine, ...costs, ...extra].flatMap((line) => line !== null && lines.includes(line) ? [lines.indexOf(line)] : []);
  const saw = events.flatMap(({ line, own }) => own ? [] : [line]);
  const said = { lines, ...(paid.length ? { paid } : {}), ...(saw.length ? { saw } : {}) };
  const paired = info.modes?.map((mode) => `${mode.text} → ${mode.targets.map((i) => targetNames[i]).join(', ')}`);
  const facts = [
    ...paired ?? [],
    ...lines,
    entry.mana_value != null ? `Mana value: ${entry.mana_value}` : null,
    targetNames.length && !paired ? `Target${targetNames.length > 1 ? 's' : ''}: ${targetNames.join(', ')}` : null,
    announcing(entry) ?? null,
  ].filter((fact): fact is string => fact !== null);
  // Copies and triggers that read alike, with the same targets, fold into one row.
  const run = (face: PlayFace) => entry.copy || entry.triggered
    ? JSON.stringify([entry.controller, face.name, face.text ?? null, targetNames, paired, lines]) : null;
  if (object) {
    const shown = card(object);
    // The commander tax core locked into this cast (CR 903.8); never counted here.
    const tax = entry.tax != null ? commanderTaxMark(entry.tax) : null;
    return { ...shown, id, face: { ...shown.face, art: artOf(shown.face.image) }, ...(tax ? { marks: [...shown.marks ?? [], tax] } : {}),
      facts: [...facts, ...(shown.facts ?? [])], onStack: { ...info, ...said, run: run(shown.face) } };
  }
  const source = sourceFace(entry, byHandle, printed, images);
  const kind = entry.ability ? 'ability' : 'trigger', trigger = entry.triggered?.ability;
  const face: PlayFace = {
    name: rule ?? (source ? `${source.name}: ${kind}` : entry.ability ? 'Ability' : 'Trigger'),
    image: source?.image ?? null,
    ...(source?.fallbackImage && { fallbackImage: source.fallbackImage }),
    art: artOf(source?.image),
    typeLine: entry.ability ? 'Activated ability' : 'Triggered ability',
    // Core's line for the ability as it was put on the stack; else its source's text.
    text: entry.ability?.text ?? withReminder(entry.triggered?.text, source?.text) ?? (trigger && 'label' in trigger ? trigger.label : source?.text) ?? null,
  };
  return { id, seat: seatHandle(entry.controller), face, ...(facts.length ? { facts } : {}),
    onStack: { ...info, ...(source && !rule ? { name: source.name, kind } : {}), ...said, run: run(face) } };
}

/** An entry core has not finished announcing, in words for its kind: a
 * spell is being cast (CR 601.2), an activated ability activated (CR 602.2),
 * a trigger put on the stack (CR 603.3). A copy is never cast (CR 707.10). */
function announcing(entry: View['stack'][number]): string | undefined {
  return entry.cast_complete ? undefined : entry.spell ? 'Being cast' : entry.ability ? 'Being activated' : 'Being put on the stack';
}

/** The face of an ability's source, with art as the stack shows it: the
 * object's face while the source is still visible, so a double-faced source
 * names its active face; once it has gone or become a copy of another card
 * (`namedApart`), what the entry kept (`departedSource`). */
function sourceFace(entry: View['stack'][number], byHandle: ReadonlyMap<string, VisibleObject>, printed: Printings, images: CardImages): PlayFace | null {
  // CR 727.2. The initiative has no source object. Show its reference
  // card (reverse of Undercity in the pinned Scryfall Default Cards).
  const rule = entry.triggered?.ability;
  if (rule?.origin === 'rule' && rule.designation === 'initiative') return {
    name: rule.name, image: images('https://cards.scryfall.io/normal/back/2/c/2c65185b-6cf0-451d-985e-56aa45d9a57d.jpg?1788840929', 'stack'),
  };
  if (triggerTitle(entry.triggered)) return null;
  const source = entry.ability ?? entry.triggered;
  const handle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const object = handle ? byHandle.get(handle) : undefined;
  if (object && !namedApart(object, sourceOracle(source))) return faceOf(object, printed, (url) => images(url, 'stack'));
  return source ? departedSource(source, printed, images) : null;
}
