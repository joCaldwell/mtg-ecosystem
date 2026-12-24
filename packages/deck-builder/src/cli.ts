import { priceSourceLine } from "./mcp/render.ts";
import { localActor } from "./mode.ts";
import { backupDatabase, restoreDatabase } from "./backups.ts";
import { catalogFaces, syncImages } from "./image-sync.ts";
import { s3Store } from "./s3-store.ts";
import { runJob } from "./jobs.ts";
import { openDb, DEFAULT_DB_PATH } from "./db.ts";
import { gameReports } from "./game-reports.ts";
import { Database } from "./sqlite.ts";
import { formatPrice, priceResolver } from "./prices.ts";
import { refreshCardData } from "./refresh.ts";
import { search, SearchError } from "./search/index.ts";
import { logging } from "./logging.ts";

function formatCard(c: {
  name: string;
  mana_cost: string | null;
  type_line: string;
  oracle_text: string;
  power: string | null;
  toughness: string | null;
  loyalty: string | null;
  color_identity: string;
  cents: number | null;
  currency: "USD" | "EUR";
}): string {
  const cost = c.mana_cost ? `  ${c.mana_cost}` : "";
  const pt =
    c.power != null && c.toughness != null
      ? `  [${c.power}/${c.toughness}]`
      : c.loyalty != null
        ? `  [${c.loyalty}]`
        : "";
  const id = c.color_identity || "C";
  const text = c.oracle_text ? "\n  " + c.oracle_text.replaceAll("\n", "\n  ") : "";
  const price = c.cents == null ? "" : `  ${formatPrice(c.cents, c.currency)}`;
  return `${c.name}${cost}  (${c.type_line})${pt}  id:${id}${price}${text}`;
}

async function main() {
  const [cmd, ...rest] = process.argv.slice(2);

  switch (cmd) {
    case "refresh": {
      const db = openDb();
      try {
        await runJob(db, "refresh", async () => {
          await refreshCardData(db, { force: rest.includes("--force") });
          if (!rest.includes("--catalog-only") && process.env.CARD_IMAGES_S3_BUCKET) {
            const store = await s3Store("CARD_IMAGES");
            try { await syncImages(store, catalogFaces(db)); }
            finally { store.close(); }
          }
        });
      } finally { db.close(); }
      break;
    }
    case "backup": {
      const db = openDb();
      try { console.log(await runJob(db, "backup", () => backupDatabase(db))); }
      finally { db.close(); }
      break;
    }
    case "restore": {
      if (rest.length !== 1) throw new Error("Usage: cli.ts restore <backup-file>");
      const result = await restoreDatabase(rest[0]);
      console.log(`Restored ${result.decks} decks to ${DEFAULT_DB_PATH}`);
      break;
    }
    case "search": {
      const query = rest.join(" ").trim();
      if (!query) {
        console.error('Usage: npm run search -- "t:creature id<=g cmc<=2"');
        process.exit(1);
      }
      const db = openDb();
      const count = db.prepare("SELECT count(*) n FROM cards").get() as { n: number };
      if (!count.n) {
        console.error(`Card database at ${DEFAULT_DB_PATH} is empty — run 'npm run refresh' first.`);
        process.exit(1);
      }
      try {
        const { cards, total, closest } = search(db, localActor(), query, { limit: 20 });
        console.log(priceSourceLine(priceResolver(db, localActor())));
        if (closest) console.log("No card has that name. Closest names:\n");
        for (const c of cards) console.log(formatCard(c) + "\n");
        console.log(`${cards.length} of ${total} result(s)`);
      } catch (e) {
        if (e instanceof SearchError) {
          console.error(`Search error: ${e.message}`);
          process.exit(1);
        }
        throw e;
      }
      db.close();
      break;
    }
    case "reports": {
      // Read-only beside the running site: openDb would migrate the file.
      const db = new Database(DEFAULT_DB_PATH, { readOnly: true });
      try { for (const line of gameReports(db)) console.log(line); }
      finally { db.close(); }
      break;
    }
    default:
      console.error("Usage: cli.ts <refresh [--force] | backup | restore <file> | search <query> | reports>");
      process.exit(1);
  }
}

main().catch(error => { logging.failure("job_error", error); process.exitCode = 1; });
