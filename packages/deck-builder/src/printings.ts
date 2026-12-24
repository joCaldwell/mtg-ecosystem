// Scryfall Default Cards, https://scryfall.com/docs/api/cards and /card-faces.
// Keep the printing identity on the deck independent of daily catalog churn.
import { setImmediate } from "node:timers/promises";
import type { Database } from "./sqlite.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { FACE, imageKey, scryfallImage } from "./image-source.ts";
import { isPlayablePaper, toCents, type Currency, type Finish, type ScryfallPrinting } from "./prices.ts";
import type { TokenPrinting } from "./token-catalog.ts";

export interface Allocation {
  id: string;
  set: string;
  number: string;
  finish: Finish;
  quantity: number;
}
interface Facts {
  set_name: string;
  artist: string | null;
  released: string;
  frame: string;
  lang: string;
  finishes: Finish[];
  prices: ScryfallPrinting["prices"];
}
interface RecordRow {
  id: string; oracle_id: string; set_code: string; number: string;
  front: number | null; back: number | null; facts: string;
}
type Source = ScryfallPrinting & TokenPrinting & {
  set_name?: string; released_at?: string; finishes?: Finish[]; lang?: string;
  frame?: string; frame_effects?: string[]; full_art?: boolean; border_color?: string;
};

function revision(source: string | undefined | null, id: string, side: string) {
  const key = imageKey(source);
  return key?.startsWith(`grid/${side}/${id}@`) ? Number(key.split("@")[1]) : null;
}

export function stageCatalog(db: Database) {
  const rows = new Map<string, RecordRow>();
  return {
    add(p: Source) {
      if (!p.oracle_id || !p.id || !p.finishes?.length || !isPlayablePaper(p)
          || ["token", "double_faced_token", "emblem", "art_series"].includes(p.layout ?? "")) return;
      const [front, back] = p.card_faces ?? [];
      const facts: Facts = {
        set_name: p.set_name ?? p.set, artist: p.artist ?? null, released: p.released_at ?? "",
        frame: [p.frame, p.full_art && "full art", p.border_color === "borderless" && "borderless", ...(p.frame_effects ?? [])].filter(Boolean).join(" "),
        lang: p.lang ?? "en", finishes: p.finishes, prices: p.prices,
      };
      rows.set(p.id, { id: p.id, oracle_id: p.oracle_id, set_code: p.set.toUpperCase(), number: p.collector_number,
        front: revision((p.image_uris ?? front?.image_uris)?.normal, p.id, "front"),
        back: revision(back?.image_uris?.normal, p.id, "back"), facts: JSON.stringify(facts) });
    },
    async publish() {
      if (!rows.size) return;
      const write = db.prepare(`INSERT INTO printing_catalog VALUES (?,?,?,?,?,?,?)
        ON CONFLICT(id) DO UPDATE SET oracle_id=excluded.oracle_id, set_code=excluded.set_code,
          number=excluded.number, front=excluded.front, back=excluded.back, facts=excluded.facts
        WHERE (oracle_id,set_code,number,front,back,facts) IS NOT
          (excluded.oracle_id,excluded.set_code,excluded.number,excluded.front,excluded.back,excluded.facts)`);
      const remove = db.prepare("DELETE FROM printing_catalog WHERE id=?");
      const page = db.prepare("SELECT id FROM printing_catalog WHERE id > ? ORDER BY id LIMIT 500");
      const it = rows.values();
      let next = it.next();
      while (!next.done) {
        withTransaction(db, () => {
          for (let i = 0; i < 250 && !next.done; i++, next = it.next()) {
            const r = next.value;
            write.run(r.id, r.oracle_id, r.set_code, r.number, r.front, r.back, r.facts);
          }
        });
        await setImmediate();
      }
      let cursor = "";
      for (;;) {
        const ids = page.all(cursor) as { id: string }[];
        if (!ids.length) break;
        withTransaction(db, () => {
          for (const { id } of ids) if (!rows.has(id)) remove.run(id);
        });
        cursor = ids.at(-1)!.id;
        await setImmediate();
      }
    },
  };
}

export function catalogFace(db: Database, face: string) {
  const match = FACE.exec(face);
  return !!match && !!db.prepare(`SELECT 1 FROM printing_catalog WHERE id=? AND ${match[1] === "front" ? "front" : "back"}=?`)
    .get(match[2], Number(match[3]));
}

function describe(row: RecordRow, currency: Currency) {
  const { prices, finishes, ...facts } = JSON.parse(row.facts) as Facts;
  const image = (kind: string, side: "front" | "back") => row[side] == null ? null :
    scryfallImage(`${kind}/${side}/${row.id}@${row[side]}`, false);
  return { ...facts, id: row.id, set: row.set_code, number: row.number,
    image_normal: image("grid", "front"), image_art_crop: image("art", "front"), image_back: image("grid", "back"),
    finishes: finishes.map(finish => {
      const field = (currency.toLowerCase() + (finish === "nonfoil" ? "" : "_" + finish)) as keyof NonNullable<typeof prices>;
      return { finish, cents: toCents(prices?.[field]) };
    }),
  };
}
export type Printing = ReturnType<typeof describe>;
export function listPrintings(db: Database, oracle: string, currency: Currency) {
  const rows = db.prepare("SELECT * FROM printing_catalog WHERE oracle_id=?").all(oracle) as unknown as RecordRow[];
  return rows.map(r => describe(r, currency)).sort((a,b) => b.released.localeCompare(a.released) || a.number.localeCompare(b.number, "en", { numeric: true }));
}

export function findPrinting(db: Database, oracle: string, pick: Pick<Allocation, "set"|"number"|"finish">, currency: Currency) {
  const r = db.prepare("SELECT * FROM printing_catalog WHERE oracle_id=? AND set_code=? AND number=?")
    .get(oracle, pick.set.toUpperCase(), pick.number) as unknown as RecordRow | undefined;
  if (!r) return;
  const printing = describe(r, currency);
  if (printing.finishes.some(f => f.finish === pick.finish)) return printing;
}

export function validatePicks(db: Database, oracle: string, picks: Omit<Allocation, "id">[], quantity: number, previous: Allocation[] = []) {
  if (!Array.isArray(picks)) throw new ServiceError("Expected a list of printings.");
  const result: Allocation[] = [];
  for (const p of picks) {
    if (!p || typeof p.set !== "string" || typeof p.number !== "string" || !Number.isSafeInteger(p.quantity)
        || p.quantity < 1 || (quantity -= p.quantity) < 0) throw new ServiceError("Invalid printing or copy count.");
    const found = findPrinting(db, oracle, p, "USD") ?? previous.find(x => x.set === p.set && x.number === p.number && x.finish === p.finish);
    if (!found) throw new ServiceError("That printing or finish is unavailable for this card.");
    const existing = result.find(x => x.id === found.id && x.finish === p.finish);
    if (existing) existing.quantity += p.quantity;
    else result.push({ id: found.id, set: found.set, number: found.number, finish: p.finish, quantity: p.quantity });
  }
  return result;
}

export function fitCopies(picks: Allocation[], count: number) {
  return picks.flatMap(p => {
    const quantity = Math.min(count, p.quantity);
    count -= quantity;
    return quantity ? [{ ...p, quantity }] : [];
  });
}

export function chosenPrinting(db: Database, oracle: string, p: Allocation, currency: Currency) {
  const printing = findPrinting(db, oracle, p, currency);
  return { ...p, id: printing?.id ?? p.id, printing: printing ?? null,
    cents: printing?.finishes.find(f => f.finish === p.finish)?.cents ?? null };
}
export type ChosenPrinting = ReturnType<typeof chosenPrinting>;
