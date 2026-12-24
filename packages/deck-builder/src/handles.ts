import { readFileSync } from "node:fs";

// Only a name the player chose may leave their account (§18.5).
export const PUBLIC_NAME = "CASE WHEN u.name_chosen THEN u.display_name ELSE u.handle END";

// Route names, the tombstone and staff or brand names (contract §19.4). None
// can be registered or chosen by an account.
export const RESERVED_HANDLES = new Set(["admin", "administrator", "api", "settings", "privacy", "terms", "d", "u", "mcp", "deleted_account",
  "mod", "mods", "moderator", "moderators", "official", "support", "help", "helpdesk", "staff", "team", "owner", "operator", "system", "root",
  "security", "safety", "trust", "abuse", "report", "reports", "hidden", "null", "undefined", "anonymous",
  "multiverse", "wotc", "wizards", "wizardsofthecoast", "hasbro", "mtg", "magic", "magicthegathering", "scryfall", "edhrec",
  "archidekt", "moxfield", "discord", "google", "anthropic", "claude"]);
// Long enough never to hide in an innocent handle, so a prefix or suffix
// ("multiverse_support", "the_admin") cannot pose as staff either.
const RESERVED_PARTS = ["admin", "moderator", "multiverse", "wotc", "wizardsofthecoast", "official"];

/** A handle no one may take: reserved exactly (ignoring separators and a
 * number at the end), or containing a staff or brand word. */
export function reservedHandle(handle: string): boolean {
  const bare = handle.toLowerCase().replace(/[_-]/g, "");
  return RESERVED_HANDLES.has(handle.toLowerCase()) || RESERVED_HANDLES.has(bare.replace(/\d+$/, "")) || RESERVED_PARTS.some(p => bare.includes(p));
}

const LIST = readFileSync(new URL("./slurs.txt", import.meta.url), "utf8").split("\n").map(l => l.trim()).filter(l => l && !l.startsWith("#"));
const ANYWHERE = LIST.filter(l => !"=!".includes(l[0]));
const INNOCENT = LIST.filter(l => l.startsWith("!")).map(l => l.slice(1));
const WORDS = new Set(LIST.filter(l => l.startsWith("=")).map(l => l.slice(1)));
const LEET: Record<string, string> = { "0": "o", "1": "i", "3": "e", "4": "a", "5": "s", "7": "t", "8": "b", "9": "g", "@": "a", "$": "s", "!": "i", "|": "l", "+": "t" };

/** The ways a name can be read: digits and symbols as letters (1 as i, and
 * again as l) or as separators; accents dropped; a letter held three or
 * more times read twice. */
function readings(text: string): string[] {
  const base = text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
  return [
    [...base].map(c => LEET[c] ?? c).join(""),
    [...base].map(c => c === "1" ? "l" : LEET[c] ?? c).join(""),
    base,
  ].map(r => r.replace(/(.)\1{2,}/g, "$1$1"));
}

/** True when a handle or display name contains a slur from slurs.txt. */
export function containsSlur(text: string): boolean {
  return readings(text).some(r => {
    const words = r.split(/[^a-z]+/).filter(Boolean);
    const joined = INNOCENT.reduce((s, word) => s.replaceAll(word, " "), words.join(""));
    return ANYWHERE.some(term => joined.includes(term)) || words.some(w => WORDS.has(w) || (w.endsWith("s") && WORDS.has(w.slice(0, -1))));
  });
}

/** Why a chosen handle is refused, in plain words; null when it is fine. */
export function handleProblem(handle: string): string | null {
  if (!/^[a-z0-9_-]{3,24}$/.test(handle)) return "Use 3–24 lowercase letters, digits, underscores or hyphens.";
  if (reservedHandle(handle)) return "That handle is reserved. Choose another.";
  if (containsSlur(handle)) return "That handle isn't allowed here. Choose another.";
  return null;
}
