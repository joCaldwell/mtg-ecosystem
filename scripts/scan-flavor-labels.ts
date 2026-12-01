// Reproduce the checked-in receipt against the predecessor lexer:
// sh scripts/engine-env.sh node scripts/scan-flavor-labels.ts BASE_CHECKOUT \
//   "$(python3 -B scripts/inputs.py path oracle-source-f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738.json)"
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

interface Face { name: string; oracle_text?: string }
interface Card extends Face { oracle_id?: string; card_faces?: Face[] }

const [base, file] = process.argv.slice(2);
if (!base || !file) throw new Error("usage: scan-flavor-labels.ts BASE_CHECKOUT PINNED_ORACLE_FILE");
const source = readFileSync(file);
const sourceSha256 = createHash("sha256").update(source).digest("hex");
if (sourceSha256 !== "f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738")
  throw new Error("unexpected Oracle source digest");
const lexerRevision = execFileSync("git", ["-C", base, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
const parserFile = (name: string) => pathToFileURL(resolve(base, "packages/oracle-parser/src", name)).href;
const { lex, LexError } = await import(parserFile("lexer.ts")) as typeof import("../packages/oracle-parser/src/lexer.ts");
const { normalizeOracleText } = await import(parserFile("normalize.ts")) as typeof import("../packages/oracle-parser/src/normalize.ts");

const flavorWitnesses = new Set(["Could you repeat that again?", "Do You Like Squirrels?", "Would You Like A...?"]);

function classify(name: string, prefix: string): string {
  if (flavorWitnesses.has(prefix)) return "flavor label";
  if (name === "Map to Lorthos's Temple" && prefix.startsWith("☐")) return "tracked objective";
  if (name === "Totally Lost in Translation") return "minigame instruction";
  if (name.endsWith(" Bio")) return "biography";
  return "unclassified";
}

function refused(text: string): string[] {
  const blocked: string[] = [];
  while (true) {
    try { lex(text); return blocked; }
    catch (error) {
      if (!(error instanceof LexError)) throw error;
      const char = String.fromCodePoint(text.codePointAt(error.position)!);
      blocked.push(char);
      text = text.slice(0, error.position) + " ".repeat(char.length) + text.slice(error.position + char.length);
    }
  }
}

const cards: Card[] = JSON.parse(source.toString("utf8"));
const candidates = new Set<string>();
const rejected = [];
const modePips = [];
let faces = 0;
for (const card of cards) {
  for (const face of card.card_faces ?? [card]) {
    faces++;
    for (const [index, line] of (face.oracle_text ?? "").split("\n").entries()) {
      const row = { oracleId: card.oracle_id ?? null, name: face.name, lineNumber: index + 1, line };
      if (line.includes("♦") && refused(line).includes("♦"))
        modePips.push({ ...row, character: "♦", classification: "mode-cost pip" });
      if (!/[—–]/u.test(line)) continue;
      for (const normalized of normalizeOracleText(line)) {
        for (const [segment, text] of normalized.split("—").slice(0, -1).entries()) {
          const prefix = text.trim().replace(/^•\s*/u, "");
          if (!/\p{L}/u.test(prefix)) continue;
          candidates.add(prefix);
          const blocked = refused(prefix);
          if (!blocked.length) continue;
          rejected.push({ ...row, segment, prefix, blocked, classification: classify(face.name, prefix) });
        }
      }
    }
  }
}

console.log(JSON.stringify({
  filter: "All cards and faces. Normalize lines with an em or en dash. Lex each letter-containing prefix before a normalized em dash, after trimming one optional bullet. Scan all lines separately for the refused diamond mode-cost pip.",
  sourceSha256, lexerRevision, cards: cards.length, faces, distinctPrefixes: candidates.size,
  rejected, modePips,
}, null, 2));
