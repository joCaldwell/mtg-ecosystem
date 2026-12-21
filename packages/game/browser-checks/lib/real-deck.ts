// A real Commander deck for release checks: the Pool B precon (game-engine/rl/
// data/poolb-decks.json) whose commander the engine plays and that keeps the
// most playable cards, cut to those cards and topped up with basics of its
// colours, with each card's exact record from the pinned Oracle source.
import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";
import { repository } from "./product-session-fixture.ts";

/** The Oracle source the archive was cut from (inputs.lock.json, compile-inputs fixture). */
export const ORACLE_SOURCE = "6d478a565f622ff23d8373e31914fe5bcc141b521d5a2f4d23fcdfee90aa20f4";
export interface OracleRecord { oracle_id: string; name: string; color_identity?: string[]; type_line?: string }
export interface RealDeck { precon: string; commander: string; cards: { oracle_id: string; count: number }[]; records: OracleRecord[] }
interface PoolDeck { id: number; name: string; cards: { oracle_id: string; quantity: number; is_commander: boolean }[] }

/** Environment for an installed binary: no MULTIVERSE_CATALOG_DIR, so it reads the download's own `catalog/`. */
export const INSTALL_ENV = Object.fromEntries(Object.entries(process.env).filter(([name]) => name !== "MULTIVERSE_CATALOG_DIR"));

/** The flat release before its first run, or the build the launcher now selects. */
export function installedBuild(launcher: string) {
  const root = join(launcher, ".."), current = join(root, "current");
  return existsSync(current) ? current : root;
}

/** The deck the installed `native` admits, from the download's own catalog. */
export async function realDeck(native: string): Promise<RealDeck> {
  const listed = await promisify(execFile)(native, ["playable"], { encoding: "utf8", maxBuffer: 64 << 20, env: INSTALL_ENV });
  const playable = new Set((JSON.parse(listed.stdout) as { oracle_ids: string[] }).oracle_ids);
  const kept = (deck: PoolDeck) => deck.cards.filter(card => !card.is_commander && playable.has(card.oracle_id));
  const count = (deck: PoolDeck) => kept(deck).reduce((total, card) => total + card.quantity, 0);
  const source = (JSON.parse(readFileSync(join(repository, "packages/game-engine/rl/data/poolb-decks.json"), "utf8")).decks as PoolDeck[])
    .filter(deck => { const commanders = deck.cards.filter(card => card.is_commander); return commanders.length === 1 && playable.has(commanders[0]!.oracle_id); })
    .sort((a, b) => count(b) - count(a) || a.id - b.id)[0];
  if (!source) throw new Error("No Pool B precon has a commander this engine plays");
  const rows = JSON.parse(readFileSync(join(process.env.HOME!, ".local/share/mtg-ecosystem/inputs/sha256", ORACLE_SOURCE), "utf8")) as OracleRecord[];
  const byId = new Map(rows.map(row => [row.oracle_id, row]));
  const commander = source.cards.find(card => card.is_commander)!.oracle_id;
  const colours = byId.get(commander)?.color_identity ?? [];
  const basics = (colours.length ? colours : ["C"]).map(colour => {
    const name = { W: "Plains", U: "Island", B: "Swamp", R: "Mountain", G: "Forest", C: "Wastes" }[colour]!;
    return rows.find(row => row.name === name && row.type_line?.startsWith("Basic Land"))!.oracle_id;
  });
  const counts = new Map<string, number>([[commander, 1], ...kept(source).map(card => [card.oracle_id, card.quantity] as [string, number])]);
  for (let i = 0, missing = 99 - count(source); i < missing; i++) counts.set(basics[i % basics.length]!, (counts.get(basics[i % basics.length]!) ?? 0) + 1);
  const records = [...counts.keys()].map(id => byId.get(id));
  if (!records.every(Boolean)) throw new Error("The pinned Oracle source lacks a deck card");
  return { precon: source.name, commander, cards: [...counts].map(([oracle_id, n]) => ({ oracle_id, count: n })), records: records as OracleRecord[] };
}
