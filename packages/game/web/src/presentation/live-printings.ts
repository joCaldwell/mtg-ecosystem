import type { Observation, PrintedCard, PrintedFace, VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { PlayCard, PlayFace } from '@multiverse/game-ui';

/** A player's handle on the table: their seat, as PlaySeat.id. The decision
 * layer keeps a copy (decisions/table-choice.ts); a test pins them equal. */
export function seatHandle(player: number): string {
  return `seat:${player}`;
}

/** A trigger named without looking up a card. CR 309.4c: the room that
 * triggered can belong to a dungeon that has already left. */
export function triggerTitle(trigger: View['stack'][number]['triggered']): string | null {
  const ability = trigger?.ability;
  if (ability?.origin === 'room') return `${ability.room} — ${ability.dungeon}`;
  if (ability?.origin === 'rule') return ability.name;
  // CR 708.2: keep the public line even when the source turns up or leaves.
  return trigger?.ability.origin === 'intrinsic' && trigger.oracle_id == null ? trigger.text ?? null : null;
}


/** The permitted view a live table renders. */
export type View = Observation['view'];
export type VisibleObject = View['objects'][number];
export type VisibleKeyword = NonNullable<VisibleObject['keywords']>[number];
export type ZoneName = VisibleObject['zone']['zone'];

/** A token printing the deck-builder's `/api/token-printings` returns:
 * Scryfall Related Card Objects of a card, resolved by printing id
 * (deck-builder `token-catalog.ts`). */
export interface TokenPrinting {
  readonly oracle_id: string;
  readonly name: string;
  readonly type_line: string;
  readonly oracle_text: string;
  readonly power: string | null;
  readonly toughness: string | null;
  readonly colors: string;
  readonly keywords?: readonly string[];
  readonly image_normal: string | null;
  /** Only a two-faced token's. */
  readonly image_back?: string;
}

/** Each creator card's token printings, by its oracle id. */
export type TokenPrintings = ReadonlyMap<string, readonly TokenPrinting[]>;
export const NO_TOKENS: TokenPrintings = new Map();

export interface Printings {
  readonly cards: ReadonlyMap<string, PrintedCard>;
  readonly tokens: TokenPrintings;
  readonly looks?: Observation['card_looks'];
}

/** An emblem by the card that made it, on the face that says so, or its own
 * name (CR 114). */
export function emblemMaker(emblem: NonNullable<View['emblems']>[number], printed: Printings): string | undefined {
  const faces = (emblem.creator ? printed.cards.get(emblem.creator) : undefined)?.faces;
  // Core writes the loyalty cost before the line with its own minus.
  const line = (emblem.abilities[0] ?? '').replace(/^\S+: /, '');
  return emblem.name ?? (faces?.find((f) => f.oracle_text?.includes(line)) ?? faces?.[0])?.name;
}

/** An emblem's trigger, as the stack and the list of passes name it: by the
 * emblem that has the ability, never by its text. */
export function emblemName(label: string, emblems: View['emblems'], printed: Printings): string {
  const emblem = emblems?.find((e) => e.abilities.includes(label)), maker = emblem && emblemMaker(emblem, printed);
  return maker ? `${maker} emblem` : 'Emblem';
}

export function printedCards(cards: readonly PrintedCard[], tokens: TokenPrintings = NO_TOKENS, looks?: Observation['card_looks']): Printings {
  return { cards: new Map(cards.map((card) => [card.oracle_id, card])), tokens, looks };
}

/** Printed faces without a current object, using the private-zone image rule. */
export function printedFaces(printed: Printings, images: CardImages, oracle: string): PlayFace[] {
  return (printed.cards.get(oracle)?.faces ?? []).map((f): PlayFace => ({
    name: f.name, image: f.image_url ? images(f.image_url, 'hand') : null,
    manaCost: f.mana_cost ?? null, typeLine: f.type_line ?? null, text: f.oracle_text ?? null, stats: null,
  }));
}

const keywordKey = (keywords: readonly string[]) => keywords.map((k) => k.toLowerCase().replaceAll('_', ' ')).sort().join(',');

const subtypeName = (t: TokenPrinting) => t.type_line.endsWith(` — ${t.name}`);

/** A two-faced token printing ("Incubator // Phyrexian") as its front and its back. */
function tokenSides({ keywords: _, image_back, ...t }: TokenPrinting): readonly TokenPrinting[] {
  const names = t.name.split(' // '), lines = t.type_line.split(' // '), texts = t.oracle_text.split('\n//\n');
  return names.length !== 2 ? [] : names.map((name, i) => ({ ...t, name, type_line: lines[i] ?? '', oracle_text: (texts[i] ?? '').replace(`${name}\n`, ''),
    ...(i ? { power: null, toughness: null, image_normal: image_back ?? null } : {}) }));
}

/** A creator's token printings by the token's name: TokenRecipe::token_name
 * keeps explicit names or joins the subtypes and "Token". One side of a
 * two-faced printing stands in where no whole one has the name. */
export const namedPrintings = (related: readonly TokenPrinting[], name: string) => {
  const named = (t: TokenPrinting) => t.name === name || (subtypeName(t) && `${t.name} Token` === name);
  const whole = related.filter(named);
  return whole.length ? whole : related.flatMap(tokenSides).filter(named);
};

/** The faces of a two-faced token (CR 111.10i) as printed, front then back:
 * their names, and their printing where its creator's tokens have it. A
 * token that has become a copy of something else has only that. */
export function tokenFaces({ token, faces, names, copied_oracle_id }: VisibleObject, tokens: TokenPrintings) {
  const up = faces?.active_face === 'back' ? 1 : 0, own = faces && [faces.front_name, faces.back_name];
  if (!token || !own || copied_oracle_id || !names?.includes(own[up]!)) return;
  const related = tokens.get(token.creator_oracle_id ?? '') ?? [], printed = own.map((name) => name.replace(/ Token$/, ''));
  const print = related.find((t) => t.name === printed.join(' // ')), sides = print && tokenSides(print);
  return { up, faces: printed.map((name, i) => ({ name, print: sides?.[i] })) } as const;
}

/** A unique exact printing survives changes to live characteristics. */
export function tokenPrinting(object: VisibleObject, tokens: TokenPrintings): TokenPrinting | undefined {
  const { token, characteristics: c } = object, two = tokenFaces(object, tokens);
  if (two) return two.faces[two.up]!.print;
  // Two-faced but showing neither of its names: a copy of something else.
  if (!token?.creator_oracle_id || object.faces) return;
  const related = tokens.get(token.creator_oracle_id);
  if (!related) return;
  let candidates = namedPrintings(related, token.name);
  if (candidates.length === 1) return candidates[0];

  // Some printings predate a subtype addition ("Wurm" for "Phyrexian
  // Wurm Token"). Only consider whole trailing subtypes of a derived name.
  if (!c || !token.keywords.length) return;
  const subtypes = c.subtypes ?? [];
  if (!candidates.length && token.name === `${subtypes.join(' ')} Token`) {
    const names = subtypes.slice(1).map((_, i) => subtypes.slice(i + 1).join(' '));
    candidates = related.filter((t) => subtypeName(t) && names.includes(t.name));
  }
  // Only recipe keywords can break a tie. When all printings share the
  // same stats and colours, counters and continuous effects must not hide
  // the art. Otherwise require corroboration from the visible object.
  if (candidates.some((t) => !t.keywords)) return;
  const key = keywordKey(token.keywords.map((k) => k.name));
  const matches = candidates.filter((t) => keywordKey(t.keywords!) === key);
  const t = matches[0];
  if (!t || matches.length !== 1) return;
  if (candidates.length > 1 && candidates.every((other) => other.type_line === t.type_line
      && other.power === t.power && other.toughness === t.toughness && other.colors === t.colors)) return t;
  if (t.power === c.power && t.toughness === c.toughness && [...t.colors].sort().join('') === [...c.colors].sort().join('')) return t;
}

/** Standalone inspection has no product session or image route. */
export type CardImages = (url: string, zone: ZoneName) => string | null;
export const textOnlyImages: CardImages = () => null;
const UUID = '[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}';
const SCRYFALL_IMAGE = new RegExp(`^https://cards\\.scryfall\\.io/(?:normal|small|large)/(front|back)/([a-f0-9])/([a-f0-9])/(${UUID})\\.jpg\\?(\\d{1,12})$`);
const LOOK = new RegExp(`^(${UUID})@([0-9]{1,12})(?:@([0-9]{1,12}))?$`);

/** Only the physical card identified in this observation has this printing. */
export function printingImage(printed: Printings, object: VisibleObject, face: PrintedFace, images: CardImages) {
  const normal = face.image_url ? images(face.image_url, object.zone.zone) : null;
  const look = object.oracle_id && !object.token && !object.copied_oracle_id && printed.looks?.[object.handle];
  const match = look && LOOK.exec(look);
  if (!match) return { image: normal };
  const back = object.oracle_id && printed.cards.get(object.oracle_id)?.faces[1] === face && match[3];
  const image = images(`/api/card-images/private/grid/${back ? 'back' : 'front'}/${match[1]}@${back || match[2]}`, object.zone.zone);
  return image && image !== normal ? { image, fallbackImage: normal } : { image: normal };
}

const PRIVATE_GRID = new RegExp(`^/api/card-images/private/grid/(?:front|back)/${UUID}@\\d{1,12}$`);
// A same-origin, root-relative path: `/segment/segment`. Absolute URLs,
// protocol-relative `//host` and `/\host` (browsers read both as a host),
// queries, fragments and dot segments are refused.
const OWN_ORIGIN_ROUTE = /^(?:\/(?!\.{1,2}(?:\/|$))[A-Za-z0-9._~-]+)+$/;
export const isOwnOriginRoute = (route: string): boolean => OWN_ORIGIN_ROUTE.test(route);
/** A routed face's art crop: the image store keeps one beside every grid image. */
export const artOf = (image: string | null | undefined): string | null =>
  image && PRIVATE_GRID.test(image) ? image.replace('/private/grid/', '/private/art/') : null;

/** Every zone, log, effect and stack source shares the private namespace.
 * Native artifacts carry source facts, product token printings are already routed. */
export function ownOriginImages(route: string): CardImages {
  if (route !== '/api/card-images') return textOnlyImages;
  return url => {
    if (PRIVATE_GRID.test(url)) return url;
    const m = SCRYFALL_IMAGE.exec(url);
    if (!m || m[4]![0] !== m[2] || m[4]![1] !== m[3]) return null;
    return route + '/private/grid/' + m[1] + '/' + m[4] + '@' + m[5];
  };
}

/** Each other player's colour on the table, by player: the seats in view
 * order after the viewer's, five colours round. */
export function seatTones(view: Pick<View, 'players' | 'viewer'>): ReadonlyMap<number, number> {
  return new Map(view.players.filter((player) => player.player !== view.viewer).map((player, i) => [player.player, (i % 5) + 1]));
}

/** A printed card a decision source names by `oracle_id` alone. */
export interface PrintedSource {
  readonly oracle_id: string;
  readonly name: string;
  readonly image: string | null;
  readonly text?: string | null;
}

/** Single-face printed cards the seat has seen, for a decision source
 * the viewer is permitted by `oracle_id` without an object handle. A
 * multi-face card is left out: which face applies is unknown without its
 * object. With no object the zone is unknown too, so the image follows the
 * private-zone rule. */
export function printedSources(cards: readonly PrintedCard[], images: CardImages = textOnlyImages, zone: ZoneName = 'hand'): ReadonlyMap<string, PrintedSource> {
  return new Map(cards.flatMap((card) => {
    const face = card.faces.length === 1 ? card.faces[0] : undefined;
    return face ? [[card.oracle_id, { oracle_id: card.oracle_id, name: face.name, image: face.image_url ? images(face.image_url, zone) : null, text: face.oracle_text }] as const] : [];
  }));
}

/** A decision option's image. An object the table shows keeps its own
 * face's image decision, even none (face-down, token, private zone); the
 * printed card stands in only when no object resolves. */
export function decisionImage(card: Pick<PlayCard, 'face'> | undefined, printed: Pick<PlayFace, 'image'> | null | undefined): string | null {
  return card ? card.face.image ?? null : printed?.image ?? null;
}

/** The abilities and triggers a step's stack held or took. */
export const steppedAbilities = ({ observation, events }: { readonly observation: Observation; readonly events?: readonly VisibleTableEvent[] }) =>
  [...observation.view.stack, ...(events ?? []).filter((e) => e.kind === 'pushed')].flatMap((entry) => entry.ability ?? entry.triggered ?? []);

/** What names an ability's token source: a stack row and the host's passes keep it. */
export type TokenNamed = Pick<ReturnType<typeof steppedAbilities>[number], 'source_name' | 'creator_oracle_id'>;

/** The face of a token source that may have left: the name its ability kept
 * (CR 111.4), with the one printing its creator and that name give. */
export function departedToken(source: TokenNamed, tokens: TokenPrintings, images: CardImages): PlayFace | null {
  if (!source.source_name) return null;
  const prints = namedPrintings(tokens.get(source.creator_oracle_id ?? '') ?? [], source.source_name);
  const print = prints.length === 1 ? prints[0] : undefined;
  return { name: source.source_name, image: print?.image_normal ? images(print.image_normal, 'stack') : null, text: print?.oracle_text ?? null };
}

/** The card of an ability's or effect's source. Core names it apart from
 * `oracle_id`, the card the ability is printed on, only when the two differ
 * (CR 113.7a, 113.10); a token `source_name` names has none. */
export const sourceOracle = (row: { readonly oracle_id?: string | null; readonly source_oracle_id?: string | null; readonly source_name?: string | null } | null | undefined): string | null | undefined =>
  row?.source_oracle_id ?? (row?.source_name ? null : row?.oracle_id);

/** What names a stack entry once its object may have left: its ability's
 * source, or what the host kept with a pass (`PilotNamed`). */
export type NamedSource = TokenNamed & NonNullable<Parameters<typeof sourceOracle>[0]>
  & { readonly names?: readonly string[] | null; readonly face_down?: boolean; readonly label?: string | null; readonly emblem?: string | null; readonly text?: string | null };

/** A Room with neither door unlocked has no name (CR 709.5). */
export const LOCKED_ROOM = 'Locked Room';
/** Whether a card's printed faces are a Room's two halves. */
export const isRoom = (faces: readonly { readonly type_line: string | null }[]) => faces.length === 2 && faces.every((half) => half.type_line?.includes('Room'));

/** The one face that prints an ability's line: the side that was up when it triggered or was activated (CR 113.7a). */
export const faceSaying = <F>(faces: readonly F[], line: string | null | undefined, text: (face: F) => string | null | undefined): F | undefined => {
  const some = line ? faces.filter((f) => text(f)?.includes(line)) : [];
  return some.length === 1 ? some[0] : undefined;
};

/** The face of an ability's source without its object, which may have left:
 * its printed card's faces by the names it had or the line it keeps (all,
 * joined and with no text, when unknown), or a token by the name and creator its ability kept. */
export function departedSource(source: NamedSource, printed: Printings, images: CardImages, emblems?: View['emblems']): PlayFace | null {
  const bare = source.label ?? (source.emblem ? emblemName(source.emblem, emblems, printed) : source.face_down ? 'Face-down' : null);
  if (bare) return { name: bare };
  const all = printed.cards.get(sourceOracle(source) ?? '')?.faces ?? [];
  const known = all.filter((f) => source.names?.includes(f.name)), side = faceSaying(all, source.text, (f) => f.oracle_text);
  const faces = known.length ? known : side ? [side] : all, first = faces[0];
  if (!first) return departedToken(source, printed.tokens, images);
  const url = first.image_url ?? all[0]?.image_url;
  const locked = source.names?.length === 0 && isRoom(all);
  return { name: locked ? LOCKED_ROOM : faces.map((f) => f.name).join(' // '), image: url ? images(url, 'stack') : null, text: faces.length === 1 ? first.oracle_text : null };
}

/** Whether core names an ability's or effect's source as a card other than
 * the one `object` shows: the source has become a copy of something else
 * since (CR 113.7a, 707.2), or is face down. Otherwise the object's own face
 * says it better, as a double-faced card's active one does. */
export const namedApart = (object: VisibleObject, oracleId: string | null | undefined): boolean =>
  !!oracleId && (object.face_down || (object.copied_oracle_id ?? object.oracle_id) !== oracleId);
