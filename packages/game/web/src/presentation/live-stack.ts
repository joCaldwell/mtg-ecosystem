import type { PaidAction } from '@multiverse/game-server-sdk';
import { commanderTaxMark } from '@multiverse/game-ui/badges';
import type { PlayCard, PlayFace, PlayStackInfo, PlayStackTarget, PlayZone } from '@multiverse/game-ui';
import { counterName } from './counter-name.ts';
import { COLOR_WORDS, faceOf } from './live-faces.ts';
import { anonymousTrigger, artOf, departedToken, namedApart, seatHandle, type CardImages, type Printings, type View, type VisibleObject } from './live-printings.ts';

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
  // A stack target as its stack card names it.
  const stackName = (handle: string) => {
    const entry = view.stack.find((e) => e.handle === handle);
    if (!entry) return 'A stack entry';
    if (entry.spell) return named(entry.spell);
    const label = triggerLabel(entry);
    if (label) return label;
    const source = sourceFace(entry, byHandle, printed, images);
    const kind = entry.ability ? 'ability' : 'trigger';
    return source ? `${source.name}: ${kind}` : entry.ability ? 'An ability' : 'A trigger';
  };
  // A present illegal target keeps its handle, seat and name.
  type Target = View['stack'][number]['targets'][number];
  const targetInfo = (t: Target, label: string): PlayStackTarget => ({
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
  const targetsOf = (entry: View['stack'][number]): PlayStackTarget[] => [
    ...entry.targets.map(objectTarget),
    ...(entry.player_targets ?? []).map(playerTarget),
    ...(entry.stack_targets ?? []).map((t) => t.current ? { ...targetInfo(t, stackName(t.current)), stack: t.current } : targetInfo(t, 'a stack target that is gone')),
    ...(entry.entity_targets ?? []).map((t) => t.entity === 'player' ? playerTarget(t.player) : objectTarget(t.object)),
  ].map((target, i) => entry.divided?.[i] ? { ...target, share: entry.divided[i] } : target);
  // CR 700.2c: core's pairing of each chosen mode with its targets, as positions in `targetsOf`.
  const modesOf = (entry: View['stack'][number]): PlayStackInfo['modes'] => {
    const players = entry.targets.length, stack = players + (entry.player_targets?.length ?? 0), entities = stack + (entry.stack_targets?.length ?? 0);
    const start = { targets: 0, player_targets: players, stack_targets: stack, entity_targets: entities };
    const modes = (entry.mode_targets ?? []).flatMap((refs, mode) => refs.length
      ? [{ text: modeLine(entry.chosen_mode_labels?.[mode] ?? ''), targets: refs.map((ref) => start[ref.list] + ref.index) }] : []);
    return modes.length ? modes : undefined;
  };
  const stackInfo = (entry: View['stack'][number]): Omit<PlayStackInfo, 'lines' | 'run'> => {
    const modes = modesOf(entry);
    return {
      ability: !entry.spell, tone: entry.controller === view.viewer ? 0 : tones.get(entry.controller) ?? 1, controller: name(entry.controller),
      targets: targetsOf(entry), casting: announcing(entry), copy: Boolean(entry.copy),
      source: entry.ability?.source.current ?? entry.triggered?.source?.current ?? null,
      ...(modes ? { modes } : {}),
    };
  };
  return {
    id: 'stack', label: 'Stack',
    cards: view.stack.map((entry, index) => stackCard(entry, index, cursor, byHandle, printed, images, card, stackInfo(entry), name,
      (handle) => byHandle.get(view.stack.find((e) => e.handle === handle)?.spell ?? ''))),
  };
}

/** A chosen mode, as the log words it. */
const modeLine = (label: string) => `Mode: ${label.replace(/\.$/, '')}`;

function triggerLabel(entry: View['stack'][number]) {
  const ability = entry.triggered?.ability;
  if (ability?.origin === 'emblem') return `Emblem — ${ability.label}`;
  return ability?.origin === 'rule' ? ability.label : anonymousTrigger(entry.triggered);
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
  convoke: ['Convoked by', ''], improvise: ['Improvised with', ''], discard: ['Discarded', ''], reveal: ['Revealed', ''],
  return_to_hand: ['Returned', ' to hand'], sacrifice: ['Sacrificed', ''], tap: ['Tapped', ''],
};

/** CR 601.2h, 602.2b: what an entry's costs did, mana excluded: one line per
 * action with each object once, then counters moved, loyalty and life. */
function paidLines(paid: View['stack'][number]['paid_costs'], source: string | null): string[] {
  if (!paid) return [];
  const groups = new Map<string, { verb: string; after: string; hidden: boolean; names: (string | null)[] }>();
  for (const row of paid.objects ?? []) {
    const from = typeof row.action === 'string' ? null : row.action.exile.from;
    const [verb, after] = from == null ? paidVerb[row.action as keyof typeof paidVerb] : ['Exiled', from === 'battlefield' ? '' : ` from ${from}`];
    const group = groups.get(verb + after) ?? { verb, after, hidden: from === 'hand' || row.action === 'discard' || row.action === 'reveal', names: [] };
    group.names.push(row.source ? source ?? 'this' : row.name ?? null);
    groups.set(verb + after, group);
  }
  const lines = [...groups.values()].map((g) => paidLine(g.verb, g.names, g.hidden ? 'hidden card' : 'unnamed permanent', g.after));
  for (const row of paid.counters ?? []) {
    const n = `${row.count} ${row.on === 'payer' ? row.counter : counterName(row.counter)} counter${row.count === '1' ? '' : 's'}`;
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
      default: return action satisfies never;
    }
  }
  const counters = (amount: string, name: string) => `${amount} ${name}counter${amount === '1' ? '' : 's'}`;
  if ('exile' in action) return `Exiled ${names} from ${action.exile.from}`;
  if ('place_counters' in action) return `Put ${counters(action.place_counters.amount, `${counterName(action.place_counters.counter)} `)} on ${names}`;
  const { amount, counter } = action.remove_counters;
  return `Removed ${counters(amount, counter ? `${counterName(counter)} ` : '')} from ${names}`;
}

/** "{1}{G}", as the decision bar writes an offer's mana (decisions/payment.ts
 * `costText`; presentation may not import decisions). */
function manaText(cost: { readonly generic: string; readonly colored: readonly string[] }): string {
  return `${cost.generic !== '0' || !cost.colored.length ? `{${cost.generic}}` : ''}${cost.colored.map((color) => `{${color}}`).join('')}`;
}

const eventRole = {
  caster: 'Caster', activating_player: 'Activating player', damaged_player: 'Damaged player',
  drawing_player: 'Drawing player', defending_player: 'Defending player', attacking_player: 'Attacking player',
  attacking_opponent: 'Attacking player', active_player: 'Active player', targeting_player: 'Targeting player',
  controller_of_event_object: 'Its controller',
};
type EventObjectRole = Extract<NonNullable<View['stack'][number]['event_reads']>[number], { kind: 'object' }>['role'];
const eventObjectRole: Record<EventObjectRole, string> = {
  entered: 'Entered', died: 'Died', dealt_damage: 'Dealt damage', damaged: 'Damaged', cast_spell: 'Cast',
  attacked: 'Attacked', sacrificed: 'Sacrificed', left_battlefield: 'Left the battlefield', mana_producer: 'Tapped for mana',
  ability_source: 'Ability source', combat_counterpart: 'Fought or blocked', chosen: 'Chosen', zone_change_successor: 'Became',
};

/** CR 603.2, 603.3b: what a trigger's event named, as core permits this seat. */
function eventLines(entry: View['stack'][number], objectName: (handle: string) => string | null,
  spell: (stack: string) => string | null, name: (seat: number) => string): string[] {
  return (entry.event_reads ?? []).map((read) => {
    switch (read.kind) {
      case 'object': return `${eventObjectRole[read.role]}: ${read.gone ? 'a card that left its zone' : objectName(read.object) ?? 'a card'}`;
      case 'player': return `${eventRole[read.role]}: ${name(read.player)}`;
      case 'amount': return `Amount: ${read.amount}`;
      case 'stack': return `Spell: ${read.gone ? 'a spell that left the stack' : spell(read.stack) ?? 'a spell'}`;
      default: return read satisfies never;
    }
  });
}

function stackCard(entry: View['stack'][number], index: number, cursor: string, byHandle: ReadonlyMap<string, VisibleObject>,
  printed: Printings, images: CardImages, card: (object: VisibleObject) => PlayCard, info: Omit<PlayStackInfo, 'lines' | 'run'>, name: (seat: number) => string,
  spellOf: (stack: string) => VisibleObject | undefined): PlayCard {
  const object = entry.spell ? byHandle.get(entry.spell) : undefined;
  const id = entry.handle ?? entry.spell ?? `stack:${cursor}:${index}`;
  // CR 601.2b: announced choices, including alternative costs, in core's
  // order and words; a cost announced again in a row shows once, "×2".
  const runs: { line: string; n: number }[] = [];
  for (const cost of entry.selected_additional_costs ?? []) {
    const line = cost.mana ? `${cost.text} ${manaText(cost.mana)}` : cost.text, last = runs.at(-1);
    if (last?.line === line) last.n++;
    else runs.push({ line, n: 1 });
  }
  const costs = runs.map(({ line, n }) => n > 1 ? `${line} ×${n}` : line);
  // Life paid for a Phyrexian symbol is in the paid life line already.
  const payments = entry.hybrid_colors?.filter((choice) => choice !== 'pay_two_life' || entry.paid_costs?.life == null)
    .map((choice) => choice === 'pay_two_life' ? '2 life' : choice === 'pay_two_generic' ? '2 generic mana' : COLOR_WORDS[choice]);
  const targetNames = (info.targets ?? []).map((t) => t.share ? `${t.label} (${t.share})` : t.label);
  const grantor = entry.permission_oracle_id ? printed.cards.get(entry.permission_oracle_id)?.faces.map((f) => f.name).join(' // ') : null;
  const bound = entry.bound?.objects.map(({ current }) =>
    current ? faceOf(byHandle.get(current), printed, images).name : entry.bound?.action ? 'a card' : 'a card that left its zone').join(', ');
  const amount = entry.bound?.amount;
  const paidBound = entry.paid_costs?.objects?.some((row) => !row.source && row.action !== 'convoke' && row.action !== 'improvise');
  const named = (object: VisibleObject | undefined) => object ? faceOf(object, printed, images).name : null;
  const events = eventLines(entry, (handle) => named(byHandle.get(handle)), (stack) => named(spellOf(stack)), name);
  // Who an ability's Curse enchants, unless its event already names that player.
  const sourceHandle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const enchanted = sourceHandle ? byHandle.get(sourceHandle)?.attached_player : undefined;
  // Modes, X and costs, as the stack section shows them.
  const lines = [
    // A copy cast from exile (prepare, CR 723.3a) is no `copy` entry, but its object names the copied card.
    entry.copy || object?.copied_oracle_id ? 'Copy' : null,
    // One line per chosen mode, but those with targets, which `info.modes` names.
    ...(entry.chosen_mode_labels ?? []).filter((_, mode) => !entry.mode_targets?.[mode]?.length).map(modeLine),
    entry.x != null ? `X = ${entry.x}` : null,
    ...paidLines(entry.paid_costs, entry.ability ? sourceFace(entry, byHandle, printed, images)?.name ?? null : null),
    // Only a paid object binds here, a copy's being the original's (CR 707.10);
    // the paid line already names it.
    bound && !paidBound ? `${entry.copy ? 'Original ' : ''}${((line: string) => entry.copy ? line[0]!.toLowerCase() + line.slice(1) : line)(boundLine(entry.bound?.action, bound))}${amount != null ? ` · Amount: ${amount}` : ''}`
      : amount != null ? `Amount: ${amount}` : null,
    ...events,
    enchanted != null && !entry.event_reads?.some((read) => read.kind === 'player' && read.player === enchanted) ? `Enchanted player: ${name(enchanted)}` : null,
    ...costs,
    payments?.length ? `Payment choices: ${payments.join(', ')}` : null,
    grantor ? (entry.flashback ? `Flashback (${grantor})` : `Cast with permission from ${grantor}`) : entry.flashback ? 'Cast for its flashback cost' : null,
    entry.cant_be_countered ? "Can't be countered" : null,
  ].filter((line): line is string => line !== null);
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
      facts: [...facts, ...(shown.facts ?? [])], onStack: { ...info, lines, run: run(shown.face) } };
  }
  const source = sourceFace(entry, byHandle, printed, images);
  const rule = triggerLabel(entry), kind = entry.ability ? 'ability' : 'trigger';
  const face: PlayFace = {
    name: rule ?? (source ? `${source.name}: ${kind}` : entry.ability ? 'Ability' : 'Trigger'),
    image: source?.image ?? null,
    art: artOf(source?.image),
    typeLine: entry.ability ? 'Activated ability' : 'Triggered ability',
    // Core's line for the ability as it was put on the stack; else its source's text.
    text: entry.ability?.text ?? entry.triggered?.text ?? source?.text ?? null,
  };
  return { id, seat: seatHandle(entry.controller), face, ...(facts.length ? { facts } : {}),
    onStack: { ...info, ...(source && !rule ? { name: source.name, kind } : {}), lines, run: run(face) } };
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
 * (`namedApart`), its printed card by Oracle identity (all names of a several-faced card, with no text, since which
 * face it had is unknown), or a token by the name and creator the entry kept. */
function sourceFace(entry: View['stack'][number], byHandle: ReadonlyMap<string, VisibleObject>, printed: Printings, images: CardImages): PlayFace | null {
  if (anonymousTrigger(entry.triggered)) return null;
  const source = entry.ability ?? entry.triggered;
  const handle = entry.ability?.source.current ?? entry.triggered?.source?.current;
  const object = handle ? byHandle.get(handle) : undefined;
  if (object && !namedApart(object, source?.oracle_id)) return faceOf(object, printed, (url) => images(url, 'stack'));
  const faces = source?.oracle_id ? printed.cards.get(source.oracle_id)?.faces : undefined;
  const first = faces?.[0];
  if (!faces || !first) return source ? departedToken(source, printed.tokens, images) : null;
  return { name: faces.map((f) => f.name).join(' // '), image: first.image_url ? images(first.image_url, 'stack') : null, text: faces.length === 1 ? first.oracle_text : null };
}
