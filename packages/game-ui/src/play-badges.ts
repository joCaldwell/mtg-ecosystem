import { playerAttachments, type PlayEffect } from './play-effect-model.ts';
import { commanderShort, spokenMana, type PlayAmount, type PlayBadge, type PlayCard, type PlayFace, type PlayLimited, type PlayTableModel } from './play-model.ts';
export { groupCards } from './play-groups.ts';
export { attachedKind, attackedShort, commanderShort, MANA_NAMES, spokenMana } from './play-model.ts';

/** Badges and faces both tables build the same way; each host supplies its
 * own numbers and names. */

/** A counter on a card. Keys are canonical counter kinds: `p1p1`, `m1m1`,
 * `loyalty` and `shield` have their own tone or icon; any other key is a
 * plain badge named `label`, the kind's own name ("1 Charge counter"). */
export function counterBadge(key: string, label: string, value: PlayAmount, adjustable = false): PlayBadge {
  const base = { key, value, adjustable, label: `${label} ${String(value) === '1' ? 'counter' : 'counters'}` };
  if (key === 'p1p1') return { ...base, short: label, tone: 'good' };
  if (key === 'm1m1') return { ...base, short: label, tone: 'bad' };
  if (key === 'loyalty') return { ...base, short: '', icon: 'loyalty', tone: 'loyalty' };
  if (key === 'shield') return { ...base, short: label, icon: 'shield' };
  return { ...base, short: label };
}

/** Commander tax (CR 903.8) as the host states it, such as a stack entry's
 * locked tax; none while it is zero. */
export function commanderTaxMark(tax: PlayAmount): PlayBadge | null {
  return Number(tax) > 0 ? { key: 'tax', short: 'Tax', label: 'Commander tax', value: tax, icon: 'tax', tone: 'accent' } : null;
}

/** What casting a card costs now, as the host states it where that is not its
 * printed cost (CR 601.2f). `{0}` is free. */
export function castCostMark(cost: string): PlayBadge {
  return { key: 'cost', short: cost, label: cost === '{0}' ? 'Free to cast now' : `Costs ${spokenMana(cost)} to cast now`, tone: 'accent' };
}

/** What picking a card takes off the price of the spell being cast (CR 601.2f). */
export function costCutMark(less: string): PlayBadge {
  return { key: 'less', short: `{${less}} less`, label: `Takes {${less}} off the cost`, tone: 'accent', choice: true };
}

/** Commander damage one commander dealt a player (CR 903.10a), named by the
 * part of its name before a comma; it reads bad from 15 on, 21 being lethal. */
export function commanderDamageBadge(key: string, name: string, value: PlayAmount, adjustable = false): PlayBadge {
  return { key, short: name.split(',')[0]!.trim(), label: `Commander damage from ${name}`, value, adjustable,
    tone: Number(value) >= 15 ? 'bad' : 'accent' };
}

/** Damage marked on a permanent (CR 120.6). */
export function damageBadge(value: PlayAmount, adjustable = false): PlayBadge {
  return { key: 'damage', short: 'Dmg', label: 'Damage marked', value, adjustable, tone: 'bad' };
}

/** Whether so many block lines, by the attacker each goes to, can't be followed at once: only the
 * pointed-at creature's show then. Those onto one or two attackers always can. */
export const linesCrowded = (attackers: readonly string[]) => attackers.length > 8 && new Set(attackers).size > 2;

/** The attackers a permanent blocks, by name (CR 509.1a); `away` while one of them is on a board not shown, or its line isn't. */
export function blockingBadge(names: readonly string[], away = false): PlayBadge {
  return { key: 'blocking', ...(away ? { short: `Blocks ${names.length === 1 ? commanderShort(names[0]!) : names.length}`, wraps: true } : { short: 'Blocks' }), label: `Blocking ${names.join(', ')}`, tone: 'accent', choice: true };
}

/** An attacker's blockers by name (CR 509.1h: it stays blocked with none left); `will` while the block is still drafted. */
export function blockedBadge(names: readonly string[], will = false): PlayBadge {
  return { key: 'blocked', short: names.length > 1 ? `Blocked ×${names.length}` : 'Blocked', tone: 'bad', choice: true,
    label: `${will ? 'Will be blocked' : 'Blocked'}${names.length ? ` by ${names.join(', ')}` : ''}` };
}

/** What attacks a planeswalker, by name; `will` while the attack is still drafted. */
export function attackedBadge(names: readonly string[], will = false): PlayBadge {
  return { key: 'attacked', short: `Attacked ×${names.length}`, tone: 'bad', choice: true, label: `${will ? 'Will be attacked' : 'Attacked'} by ${names.join(', ')}` };
}

/** The permanent's designation, also named in its preview facts. */
export const RING_BEARER: PlayBadge = { key: 'ring-bearer', short: 'Ring', label: 'Ring-bearer' };

/** CR 723.3a: a permanent with the prepared designation. */
export const PREPARED: PlayBadge = { key: 'prepared', short: 'Prepared', label: 'Prepared' };

/** CR 701.37b: a permanent that became monstrous, also named in its facts. */
export const MONSTROUS: PlayBadge = { key: 'monstrous', short: 'Monstrous', label: 'Monstrous' };

/** The players who goaded a permanent (CR 701.15), by name; its label is its fact too. */
export function goadedBadge(names: readonly string[]): PlayBadge {
  return { key: 'goaded', short: 'Goaded', label: `Goaded by ${names.join(', ')}` };
}

/** The players who exerted a permanent, by name: it stays tapped through the
 * next untap step of each (CR 701.43a). */
export function exertedBadge(names: readonly string[]): PlayBadge {
  return { key: 'exerted', short: 'Exerted', label: `Exerted by ${names.join(', ')}` };
}

/** What a permanent has become, one badge for each name core's marks give it.
 * A Room's doors show on its art instead. */
export function markBadges(marks: readonly { readonly name: string; readonly number?: number | null; readonly by?: number | null }[] = [], who: (player: number) => string): PlayBadge[] {
  const givers = new Map<string, string[]>();
  for (const { name, by } of marks) givers.set(name, [...givers.get(name) ?? [], ...(by == null ? [] : [who(by)])]);
  return [...givers].flatMap(([name, by]) => {
    const badge = name === 'level' ? classLevelMark(marks.find((mark) => mark.name === name)!.number!)
      : name === 'goaded' ? goadedBadge(by) : name === 'exerted' ? exertedBadge(by) : FLAGS[name];
    return badge ? [badge] : [];
  });
}
const FLAGS: Readonly<Record<string, PlayBadge>> = { monstrous: MONSTROUS, prepared: PREPARED, ring_bearer: RING_BEARER, ...Object.fromEntries(
  ['Solved', 'Renowned', 'Suspected', 'Saddled'].map((label) => [label.toLowerCase(), { key: label.toLowerCase(), short: label, label }])) };

/** Whether an ability can be used now, within its limit alone. */
export const limitedState = ({ used, once }: PlayLimited) => !used ? 'Ready' : once ? 'Used' : 'Used this turn';
/** The ability's own line, without its full stop. */
export const limitedText = ({ word, text }: Pick<PlayLimited, 'word' | 'text'>) => `${word ? `${word} — ` : ''}${text.replace(/\.$/, '')}`;
/** Both, as spoken. */
export const limitedLine = (ability: PlayLimited) => `${limitedState(ability)}: ${spokenMana(limitedText(ability))}`;

/** Which abilities a permanent has used up, one mark for each keyword: "Exhaust 2/3 used". Those
 * of one turn are listed only once used, so they are never counted. */
export function usedMarks(abilities: readonly PlayLimited[] = []): PlayBadge[] {
  return [...new Set(abilities.filter((a) => a.used).map((a) => a.word))].map((word) => {
    const all = abilities.filter((a) => a.word === word), used = all.filter((a) => a.used), short = word ?? 'Ability';
    const base = { key: `used:${short}`, label: used.map(limitedLine).join('; ') };
    return all.length > 1 && all.every((a) => a.once) ? { ...base, short, value: `${used.length}/${all.length} used` } : { ...base, short: `${short} used` };
  });
}

/** What both logs say as a permanent is goaded (before its name) or becomes
 * monstrous (after it). */
export const DESIGNATED = { goaded: 'Goaded', monstrous: ' became monstrous', solved: ' became solved', renowned: ' became renowned', suspected: ' became suspected', saddled: ' became saddled', plotted: ' became plotted' } as const;

/** CR 717.2b: a Class above level 1 (level 1 is what the card prints). */
export function classLevelMark(level: number): PlayBadge {
  return { key: 'class-level', short: `Level ${level}`, label: `Level ${level}` };
}

/** Times the Ring has tempted a player, even when they have no bearer. */
export function temptationsBadge(value: PlayAmount, adjustable = false): PlayBadge {
  return { key: 'temptations', short: 'Ring', label: 'Times tempted by the Ring', value, adjustable };
}

/** What a player has become, as both tables' seats say it. */
export const PLAYER_MARKS: Readonly<Record<string, PlayBadge>> = {
  monarch: { key: 'monarch', short: 'Monarch', label: 'The monarch', icon: 'monarch' },
  initiative: { key: 'initiative', short: 'Initiative', label: 'Has the initiative', icon: 'initiative' },
  citys_blessing: { key: 'citys_blessing', short: "City's blessing", label: "The city's blessing", icon: 'citys_blessing' },
  enduring_story: { key: 'enduring_story', short: 'Enduring story', label: 'An enduring story' },
  speed: { key: 'speed', short: 'Speed', label: 'Speed' },
};

/** CR 708.2: public abilities in the supplied values, including on face-up copies. */
export function faceDownAbilityMarks(lines: readonly string[] = []): PlayBadge[] {
  return lines.map((label, index) => ({ key: `face-down-ability-${index}`, short: label, label }));
}

/** Current abilities on a player, with no counter total or stepper. */
export function playerKeywordBadge(key: string): PlayBadge {
  const label = key.charAt(0).toUpperCase() + key.slice(1).replaceAll('_', ' ');
  return { key, short: label, label };
}

/** How many cards a player holds: public (CR 402.3), never stepped by hand. */
export function handBadge(value: PlayAmount): PlayBadge {
  return { key: 'hand', short: 'Hand', label: 'Cards in hand', value, adjustable: false };
}

/** Printed power/toughness, or loyalty when the face has none. */
export function printedStats(face: { readonly power?: string | null; readonly toughness?: string | null; readonly loyalty?: string | null }): string | null {
  return face.power != null && face.toughness != null ? `${face.power}/${face.toughness}` : face.loyalty ?? null;
}

/** A several-faced card's shown face and the other one the preview turns to
 * (Shift): split halves, an adventure and its creature, a double-faced
 * card's back. A one-faced card has no other face. */
export function facePair(faces: readonly PlayFace[], shown: number): Pick<PlayCard, 'face' | 'otherFace'> {
  const face = faces[shown] ?? faces[0]!;
  return { face, otherFace: faces.length > 1 ? faces[shown === 0 ? 1 : 0] ?? null : null };
}

/** A fused split spell is both its halves (CR 702.102b): both names, each
 * half's own lines, then the lines they share (the Fuse reminder) once, and
 * both printed costs side by side (CR 709.4b), never summed. */
export function fusedHalves(halves: readonly Pick<PlayFace, 'name' | 'manaCost' | 'text'>[]): { name: string; manaCost: string | null; text: string } {
  const rows = halves.map((half) => (half.text ?? '').split('\n').filter(Boolean));
  const shared = rows[0]!.filter((line) => rows.every((row) => row.includes(line)));
  return {
    name: halves.map((half) => half.name).join(' // '),
    manaCost: halves.flatMap((half) => half.manaCost ? [half.manaCost] : []).join(' // ') || null,
    text: [...rows.flatMap((row) => row.filter((line) => !shared.includes(line))), ...shared].join('\n'),
  };
}

/** What every player sees of a card in exile face down: a card back with no
 * characteristics (CR 406.3a). */
export const EXILED_FACE_DOWN: PlayFace = { name: 'Face-down card' };

/** A card exiled face down (CR 406.3): its face is no one's to see but a
 * viewer who may look at it. */
export function exiledFaceDown(card: PlayCard, look: boolean): PlayCard {
  return { ...card, face: EXILED_FACE_DOWN, otherFace: null, faceDown: true, hiddenFace: look ? card.face : null,
    manualStats: null, liveStats: null, stackKey: null };
}

/** The face of a card exiled face down that the viewer may look at
 * (CR 406.3), shown face up and marked; null shows its back. */
export function seenFaceDown(card: PlayCard): PlayFace | null {
  return card.faceDown && card.face === EXILED_FACE_DOWN ? card.hiddenFace ?? null : null;
}

const EXILED_TO_CAST = { foretold: 'Foretold', plotted: 'Plotted', warped: 'Warped' } as const;
/** How a card was exiled to be cast later (CR 702.143c, 702.170c, 702.185b):
 * from the turn after `turn` on, when `ready` lights it. */
export function exiledMark(how: keyof typeof EXILED_TO_CAST, turn: number, ready: boolean): PlayBadge {
  return { key: how, short: EXILED_TO_CAST[how], label: `${EXILED_TO_CAST[how]} on turn ${turn}`, tone: ready ? 'accent' : 'neutral' };
}

/** A coin flip, dice roll or random number, as both logs word it (CR 705, 706). */
export type RollRecord =
  | { readonly kind: 'coin'; readonly coins: readonly { readonly heads: boolean; readonly won?: boolean | null }[] }
  | { readonly kind: 'dice'; readonly dice: readonly { readonly sides: number; readonly value: number }[] }
  | { readonly kind: 'number'; readonly min: number; readonly max: number; readonly value: number };

export function rollLine(roll: RollRecord): string {
  if (roll.kind === 'number') return `Rolled a number from ${roll.min} to ${roll.max}: ${roll.value}`;
  if (roll.kind === 'coin') {
    const n = roll.coins.length;
    const faces = roll.coins.map((c) => `${c.heads ? 'heads' : 'tails'}${c.won == null ? '' : c.won ? ' (won)' : ' (lost)'}`).join(', ');
    return `Flipped ${n === 1 ? 'a coin' : `${n} coins`}: ${faces}`;
  }
  const n = roll.dice.length, sides = new Set(roll.dice.map((d) => d.sides));
  const dice = sides.size === 1 ? `${n === 1 ? 'a ' : n}d${roll.dice[0]!.sides}` : roll.dice.map((d) => `d${d.sides}`).join(', ');
  return `Rolled ${dice}: ${roll.dice.map((d) => d.value).join(', ')}`;
}

/** The model with one effect line per card attached to a player, so the
 * Effects panel names whom each enchants and pointing at the line lights
 * both the card and the player's chip. */
export function withPlayerAttachments<M extends PlayTableModel>(model: M): M {
  const names = new Map([[model.player.id ?? 'player', model.player.name], ...(model.opponents ?? []).map((seat) => [seat.id, seat.name] as const)]);
  const added = playerAttachments(model).map(({ card, seat, by }): PlayEffect => ({ by, id: `attached:${card.id}`, text: 'Attached',
    source: { name: card.face.name, image: card.face.image ?? null, id: card.id }, affects: names.get(seat) ?? card.enchanting!.label,
    ends: 'while', endsLabel: 'While attached', duration: 'while attached', seats: [seat], mark: { icon: 'link', tone: 'neutral' } }));
  return added.length ? { ...model, effects: [...model.effects ?? [], ...added] } : model;
}
