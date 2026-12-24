// Scryfall Default Cards, https://scryfall.com/docs/api/cards and /card-faces.
// Keep the printing identity on the deck independent of daily catalog churn.
import { setImmediate, setTimeout } from "node:timers/promises";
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
      // Compare in read-only pages. Even a no-op upsert would contend with
      // the serving process for SQLite's single writer lock.
      const changed = new Map(rows);
      const obsolete: string[] = [];
      const page = db.prepare("SELECT * FROM printing_catalog WHERE id > ? ORDER BY id LIMIT 500");
      let cursor = "";
      for (;;) {
        const current = page.all(cursor) as unknown as RecordRow[];
        if (!current.length) break;
        for (const old of current) {
          const r = rows.get(old.id);
          if (!r) obsolete.push(old.id);
          else if (r.facts === old.facts && r.front === old.front && r.back === old.back
              && r.oracle_id === old.oracle_id && r.set_code === old.set_code && r.number === old.number)
            changed.delete(old.id);
        }
        cursor = current.at(-1)!.id;
        await setImmediate();
      }
      const write = db.prepare(`INSERT INTO printing_catalog VALUES (?,?,?,?,?,?,?)
        ON CONFLICT(id) DO UPDATE SET oracle_id=excluded.oracle_id, set_code=excluded.set_code,
          number=excluded.number, front=excluded.front, back=excluded.back, facts=excluded.facts`);
      const remove = db.prepare("DELETE FROM printing_catalog WHERE id=?");
      const ids = [...changed.keys(), ...obsolete].sort();
      for (let start = 0; start < ids.length; start += 250) {
        withTransaction(db, () => {
          for (const id of ids.slice(start, start + 250)) {
            const r = changed.get(id);
            if (!r) remove.run(id);
            else write.run(r.id, r.oracle_id, r.set_code, r.number, r.front, r.back, r.facts);
          }
        });
        // Leave a window for an editor waiting on the job's write lock.
        await setTimeout(8);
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

export function findPrinting(db: Database, oracle: string, pick: Pick<Allocation, "set" | "number" | "finish"> & { id?: string }, currency: Currency) {
  const r = db.prepare("SELECT * FROM printing_catalog WHERE oracle_id=? AND set_code=? AND number=?")
    .get(oracle, pick.set.toUpperCase(), pick.number) as unknown as RecordRow | undefined;
  if (!r || (pick.id !== undefined && pick.id !== r.id)) return;
  const printing = describe(r, currency);
  if (printing.finishes.some(f => f.finish === pick.finish)) return printing;
}

export function validatePicks(db: Database, oracle: string, picks: (Omit<Allocation, "id"> & { id?: string })[], quantity: number, previous: Allocation[] = []) {
  if (!Array.isArray(picks)) throw new ServiceError("Expected a list of printings.");
  const result: Allocation[] = [];
  for (const p of picks) {
    if (!p || typeof p.set !== "string" || typeof p.number !== "string" || !Number.isSafeInteger(p.quantity)
        || p.quantity < 1 || (quantity -= p.quantity) < 0) throw new ServiceError("Invalid printing or copy count.");
    const found = findPrinting(db, oracle, p, "USD") ?? previous.find(x => x.id === p.id && x.set === p.set && x.number === p.number && x.finish === p.finish);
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
  return { ...p, printing: printing ?? null,
    cents: printing?.finishes.find(f => f.finish === p.finish)?.cents ?? null };
}
export type ChosenPrinting = ReturnType<typeof chosenPrinting>;
