// The cards that stand for a deck wherever it is listed: its commanders, or in
// a format without them one cover card.
import { creditedArt, type CardArt } from "../art.ts";
import { FORMATS } from "../formats.ts";
import type { Database } from "../sqlite.ts";

/** `cover` is the card itself, credited art or not; null beside commanders. */
export interface DeckFace { commanders: string[]; commander_art: CardArt[]; cover: string | null }
type Row = Parameters<typeof creditedArt>[0] & { deck_id: number };

const UNLED = JSON.stringify(FORMATS.filter((format) => !format.commanders).map((format) => format.id));
const CARDS = `FROM decks d JOIN deck_cards dc ON dc.deck_id = d.id AND dc.maybe = 0 AND dc.quantity > 0 JOIN cards c ON c.oracle_id = dc.oracle_id
  WHERE d.id IN (SELECT value FROM json_each(?))`;
/** The printed front face's types. */
export const FRONT_TYPE = "substr(c.type_line, 1, instr(c.type_line || ' // ', ' // '))";
/** The owner's choice while it is in the deck, else the rarest legendary
 * creature or planeswalker, else the rarest card that isn't a land. */
const COVER = `SELECT * FROM (SELECT d.id AS deck_id, c.oracle_id, c.name, c.image_art_crop, c.artist, row_number() OVER (PARTITION BY d.id ORDER BY
    c.oracle_id IS d.cover_oracle_id DESC, ${FRONT_TYPE} LIKE '%Legendary%Creature%' OR ${FRONT_TYPE} LIKE '%Planeswalker%' DESC,
    CASE c.rarity WHEN 'mythic' THEN 4 WHEN 'rare' THEN 3 WHEN 'uncommon' THEN 2 WHEN 'common' THEN 1 ELSE 0 END DESC,
    dc.quantity DESC, c.name) AS place
  ${CARDS} AND d.format IN (SELECT value FROM json_each(?)) AND (c.oracle_id IS d.cover_oracle_id OR ${FRONT_TYPE} NOT LIKE '%Land%')) WHERE place = 1`;

export function deckFaces(db: Database, ids: readonly number[]): (id: number) => DeckFace {
  const wanted = JSON.stringify([...new Set(ids)]), found = new Map<number, DeckFace>();
  const add = (row: Row, face: Partial<DeckFace>) => {
    const was = found.get(row.deck_id), art = creditedArt(row);
    found.set(row.deck_id, { commanders: [...was?.commanders ?? [], ...face.commanders ?? []],
      commander_art: [...was?.commander_art ?? [], ...art ? [art] : []], cover: face.cover ?? null });
  };
  for (const row of db.prepare(`SELECT d.id AS deck_id, c.oracle_id, c.name, c.image_art_crop, c.artist ${CARDS} AND dc.role = 'commander' ORDER BY c.name`)
    .all(wanted) as unknown as Row[]) add(row, { commanders: [row.name] });
  for (const row of db.prepare(COVER).all(wanted, UNLED) as unknown as Row[]) add(row, { cover: row.oracle_id });
  return (id) => found.get(id) ?? { commanders: [], commander_art: [], cover: null };
}
